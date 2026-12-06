//! Images through the kitty graphics protocol's Unicode placeholders.
//!
//! Each image is transmitted once with a virtual placement of a fixed number
//! of cells. The visible image is ordinary text: placeholder characters whose
//! foreground color names the image and whose combining marks name the row and
//! column. The text wraps, indents, and passes through pagers like any other
//! text, so inline images can sit inside paragraphs.
//! [`Capabilities::detect_kitty_graphics`](crate::Capabilities::detect_kitty_graphics)
//! tells whether the terminal supports this protocol.
//!
//! Transmissions never enter the rendered text. They wait in [`Graphics`] and
//! [`InterleavedWriter`] writes them just before the next output text, which
//! contains their placeholders. In deferred mode the caller collects them
//! instead and sends them to the terminal directly, for example when the text
//! goes through a pager that would not pass graphics commands on.

mod kitty;
mod picture;
mod source;

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    io::{self, Write},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, OnceLock},
};

use acdc_converters_core::TraversalContext;
use acdc_parser::{SafeMode, ast::DocumentRef};
use resvg::usvg::fontdb;

use self::{
    picture::Picture,
    source::{Access, Location},
};

/// Cell size assumed when the terminal does not report its pixel size.
const FALLBACK_CELL: CellSize = CellSize {
    width: 8,
    height: 16,
};

/// Block image height limit when the terminal does not report its rows.
const FALLBACK_MAX_ROWS: u32 = 24;

/// Advice attached to a warning about an image that could not be displayed.
pub(crate) const FAILURE_ADVICE: &str = "Check that the image exists and is a PNG, JPEG, GIF, WebP, BMP, TIFF, or SVG file. Its alternative text is shown instead.";

/// The directory relative image paths start from: the source file's directory,
/// then the `docdir` attribute, then the working directory.
pub(crate) fn image_base_dir(source_file: Option<&Path>, document: DocumentRef<'_>) -> PathBuf {
    source_file
        .and_then(Path::parent)
        .filter(|dir| !dir.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .or_else(|| {
            document
                .attributes()
                .get("docdir")
                .and_then(|value| value.text())
                .filter(|dir| !dir.is_empty())
                .map(PathBuf::from)
        })
        .unwrap_or_else(|| PathBuf::from("."))
}

impl crate::Converter<'_> {
    /// Place an image when the terminal displays kitty graphics.
    ///
    /// `target` is the image source resolved against `imagesdir`.
    pub(crate) fn place_image(
        &self,
        target: &str,
        traversal: &TraversalContext<'_>,
        fit: Fit,
    ) -> Option<Placement> {
        if !self.appearance.capabilities.kitty_graphics {
            return None;
        }
        self.graphics.borrow_mut().place(
            target,
            self.options.safe_mode(),
            traversal.get("allow-uri-read").is_some(),
            fit,
        )
    }

    /// Columns available to an image at the current list depth.
    pub(crate) fn image_columns(&self) -> u32 {
        let columns = self
            .terminal_width()
            .saturating_sub(self.list_indent.get())
            .max(1);
        u32::try_from(columns).unwrap_or(kitty::MAX_CELLS)
    }
}

/// The pixel size of one terminal cell.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct CellSize {
    pub(crate) width: u32,
    pub(crate) height: u32,
}

/// How many cells an image should occupy.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Fit {
    /// One text row, as wide as the aspect ratio requires.
    Inline { max_cols: u32 },
    /// The requested or natural pixel size, within the available columns and
    /// the terminal height.
    Block {
        width: Option<u32>,
        height: Option<u32>,
        max_cols: u32,
    },
}

/// An image placement, displayed by writing its placeholder rows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Placement {
    id: u32,
    pub(crate) cols: u32,
    pub(crate) rows: u32,
}

impl Placement {
    /// Placeholder text for one row, `0..rows`.
    pub(crate) fn row(self, row: u32) -> String {
        kitty::placeholder_row(self.id, row, self.cols)
    }
}

/// Image state shared by every document a converter renders.
pub(crate) struct Graphics {
    cell: CellSize,
    max_rows: u32,
    /// Leave transmissions for the caller instead of writing them before text.
    deferred: bool,
    /// Transmissions not yet written.
    pending: Vec<u8>,
    /// Directory that relative image paths of the current document start from.
    base_dir: PathBuf,
    /// Decoded pictures by source.
    pictures: HashMap<String, Rc<Picture>>,
    /// Sources that failed and were already reported.
    failed: HashSet<String>,
    /// Transmitted placements by source and size.
    placements: HashMap<(String, u32, u32), Placement>,
    ids: HashSet<u32>,
    /// Failures to report through the document's diagnostics.
    warnings: Vec<String>,
    /// System fonts for SVG text, loaded the first time an SVG draws text.
    fonts: OnceLock<Arc<fontdb::Database>>,
}

impl std::fmt::Debug for Graphics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Graphics")
            .field("cell", &self.cell)
            .field("max_rows", &self.max_rows)
            .field("deferred", &self.deferred)
            .field("pending_bytes", &self.pending.len())
            .field("placements", &self.placements.len())
            .finish_non_exhaustive()
    }
}

impl Graphics {
    pub(crate) fn new(cell: Option<CellSize>, max_rows: Option<u32>) -> Self {
        Self {
            cell: cell.unwrap_or(FALLBACK_CELL),
            max_rows: max_rows
                .filter(|rows| *rows > 0)
                .unwrap_or(FALLBACK_MAX_ROWS)
                .min(kitty::MAX_CELLS),
            deferred: false,
            pending: Vec::new(),
            base_dir: PathBuf::from("."),
            pictures: HashMap::new(),
            failed: HashSet::new(),
            placements: HashMap::new(),
            ids: HashSet::new(),
            warnings: Vec::new(),
            fonts: OnceLock::new(),
        }
    }

    /// Read the cell size and row count of the controlling terminal.
    pub(crate) fn detect() -> Self {
        let size = crossterm::terminal::window_size().ok();
        let cell = size.as_ref().and_then(|size| {
            let width = u32::from(size.width).checked_div(u32::from(size.columns))?;
            let height = u32::from(size.height).checked_div(u32::from(size.rows))?;
            (width > 0 && height > 0).then_some(CellSize { width, height })
        });
        Self::new(cell, size.map(|size| u32::from(size.rows)))
    }

    pub(crate) fn set_cell_size(&mut self, cell: CellSize) {
        self.cell = CellSize {
            width: cell.width.max(1),
            height: cell.height.max(1),
        };
    }

    pub(crate) fn set_deferred(&mut self, deferred: bool) {
        self.deferred = deferred;
    }

    /// Set the directory relative paths of the next document start from.
    pub(crate) fn begin_document(&mut self, base_dir: PathBuf) {
        self.base_dir = base_dir;
    }

    /// Take the transmissions collected in deferred mode.
    pub(crate) fn take_deferred(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.pending)
    }

    /// Take the failures to report as warnings.
    pub(crate) fn take_warnings(&mut self) -> Vec<String> {
        std::mem::take(&mut self.warnings)
    }

    /// Place the image at `target`, transmitting it if this size is new.
    ///
    /// Returns `None` if the image may not be read or cannot be displayed. A
    /// failure is recorded as a warning once per source.
    pub(crate) fn place(
        &mut self,
        target: &str,
        safe_mode: SafeMode,
        allow_uri_read: bool,
        fit: Fit,
    ) -> Option<Placement> {
        let base_dir = self.base_dir.clone();
        let access = Access {
            base_dir: &base_dir,
            safe_mode,
            allow_uri_read,
        };
        let location = match source::locate(target, &access) {
            Ok(location) => location?,
            Err(error) => {
                self.warn_once(target.to_owned(), target, &error);
                return None;
            }
        };
        let key = location.key().into_owned();
        let picture = self.picture(&key, target, &location)?;
        let (cols, rows) = cells(picture.size(), self.cell, fit, self.max_rows);
        if let Some(placement) = self.placements.get(&(key.clone(), cols, rows)) {
            return Some(*placement);
        }
        let png = match picture.to_png(cols * self.cell.width, rows * self.cell.height) {
            Ok(png) => png,
            Err(error) => {
                self.warn_once(key, target, &error);
                return None;
            }
        };
        let mut id = kitty::image_id(&png, cols, rows);
        while !self.ids.insert(id) {
            id = (id % 0x00ff_ffff) + 1;
        }
        self.pending
            .extend_from_slice(&kitty::transmit(id, &png, cols, rows));
        let placement = Placement { id, cols, rows };
        self.placements.insert((key, cols, rows), placement);
        Some(placement)
    }

    fn picture(&mut self, key: &str, target: &str, location: &Location<'_>) -> Option<Rc<Picture>> {
        if let Some(picture) = self.pictures.get(key) {
            return Some(Rc::clone(picture));
        }
        if self.failed.contains(key) {
            return None;
        }
        let fonts = &self.fonts;
        let system_fonts = || {
            Arc::clone(fonts.get_or_init(|| {
                let mut database = fontdb::Database::new();
                database.load_system_fonts();
                Arc::new(database)
            }))
        };
        let decoded = location
            .read()
            .and_then(|bytes| Picture::decode(&bytes, &system_fonts));
        match decoded {
            Ok(picture) => {
                let picture = Rc::new(picture);
                self.pictures.insert(key.to_owned(), Rc::clone(&picture));
                Some(picture)
            }
            Err(error) => {
                self.warn_once(key.to_owned(), target, &error);
                None
            }
        }
    }

    fn warn_once(&mut self, key: String, target: &str, error: &str) {
        if self.failed.insert(key) {
            self.warnings
                .push(format!("failed to display image `{target}`: {error}"));
        }
    }

    /// Transmissions to write before the next text, unless deferred.
    fn take_interleaved(&mut self) -> Vec<u8> {
        if self.deferred {
            Vec::new()
        } else {
            std::mem::take(&mut self.pending)
        }
    }
}

/// Compute the cells for a picture of `natural` pixels.
fn cells(natural: (u32, u32), cell: CellSize, fit: Fit, max_rows: u32) -> (u32, u32) {
    let (natural_width, natural_height) =
        (u64::from(natural.0.max(1)), u64::from(natural.1.max(1)));
    let (cell_width, cell_height) = (u64::from(cell.width), u64::from(cell.height));
    let (cols, rows, max_cols, max_rows) = match fit {
        Fit::Inline { max_cols } => {
            // One row of `cell_height` pixels, as wide as the aspect ratio needs.
            let cols = div_round(natural_width * cell_height, natural_height * cell_width);
            (cols, 1, max_cols, 1)
        }
        Fit::Block {
            width,
            height,
            max_cols,
        } => {
            let (width, height) = match (width.map(u64::from), height.map(u64::from)) {
                (Some(width), Some(height)) => (width, height),
                (Some(width), None) => (width, div_round(width * natural_height, natural_width)),
                (None, Some(height)) => (div_round(height * natural_width, natural_height), height),
                (None, None) => (natural_width, natural_height),
            };
            (
                width.div_ceil(cell_width),
                height.div_ceil(cell_height),
                max_cols,
                max_rows,
            )
        }
    };
    let max_cols = u64::from(max_cols.clamp(1, kitty::MAX_CELLS));
    let max_rows = u64::from(max_rows.clamp(1, kitty::MAX_CELLS));
    let (mut cols, mut rows) = (cols.max(1), rows.max(1));
    if cols > max_cols {
        rows = div_round(rows * max_cols, cols).max(1);
        cols = max_cols;
    }
    if rows > max_rows {
        cols = div_round(cols * max_rows, rows).max(1);
        rows = max_rows;
    }
    // Both values are at most `kitty::MAX_CELLS` here.
    (
        u32::try_from(cols).unwrap_or(1),
        u32::try_from(rows).unwrap_or(1),
    )
}

fn div_round(numerator: u64, denominator: u64) -> u64 {
    (2 * numerator + denominator) / (2 * denominator).max(1)
}

/// Writes pending transmissions before each write of output text.
pub(crate) struct InterleavedWriter<W> {
    inner: W,
    graphics: Rc<RefCell<Graphics>>,
}

impl<W: Write> InterleavedWriter<W> {
    pub(crate) fn new(inner: W, graphics: Rc<RefCell<Graphics>>) -> Self {
        Self { inner, graphics }
    }

    /// Write any transmissions still pending and flush.
    pub(crate) fn finish(mut self) -> io::Result<()> {
        self.write_pending()?;
        self.inner.flush()
    }

    fn write_pending(&mut self) -> io::Result<()> {
        let pending = self.graphics.borrow_mut().take_interleaved();
        if pending.is_empty() {
            Ok(())
        } else {
            self.inner.write_all(&pending)
        }
    }
}

impl<W: Write> Write for InterleavedWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.write_pending()?;
        self.inner.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CELL: CellSize = CellSize {
        width: 10,
        height: 20,
    };

    #[test]
    fn inline_images_take_one_row_at_their_aspect_ratio() {
        // A 90 × 20 badge in 10 × 20 cells.
        assert_eq!(
            cells((90, 20), CELL, Fit::Inline { max_cols: 80 }, 24),
            (9, 1)
        );
        // A square icon.
        assert_eq!(
            cells((16, 16), CELL, Fit::Inline { max_cols: 80 }, 24),
            (2, 1)
        );
        // A banner is limited to the available width.
        assert_eq!(
            cells((4000, 20), CELL, Fit::Inline { max_cols: 30 }, 24),
            (30, 1)
        );
    }

    #[test]
    fn block_images_use_their_natural_size() {
        let fit = Fit::Block {
            width: None,
            height: None,
            max_cols: 80,
        };
        assert_eq!(cells((200, 100), CELL, fit, 24), (20, 5));
        assert_eq!(cells((1, 1), CELL, fit, 24), (1, 1));
    }

    #[test]
    fn block_dimensions_are_pixels() {
        let width_only = Fit::Block {
            width: Some(300),
            height: None,
            max_cols: 80,
        };
        assert_eq!(cells((200, 100), CELL, width_only, 24), (30, 8));
        let height_only = Fit::Block {
            width: None,
            height: Some(40),
            max_cols: 80,
        };
        assert_eq!(cells((200, 100), CELL, height_only, 24), (8, 2));
    }

    #[test]
    fn block_images_fit_the_width_and_terminal_height() {
        let wide = Fit::Block {
            width: None,
            height: None,
            max_cols: 40,
        };
        assert_eq!(cells((2000, 1000), CELL, wide, 100), (40, 10));
        assert_eq!(cells((1000, 4000), CELL, wide, 24), (12, 24));
    }

    #[test]
    fn deferred_transmissions_wait_for_the_caller() -> io::Result<()> {
        let graphics = Rc::new(RefCell::new(Graphics::new(Some(CELL), None)));
        graphics.borrow_mut().pending.extend_from_slice(b"<gfx>");

        let mut writer = InterleavedWriter::new(Vec::new(), Rc::clone(&graphics));
        writer.write_all(b"text")?;
        assert_eq!(writer.inner, b"<gfx>text");

        graphics.borrow_mut().set_deferred(true);
        graphics.borrow_mut().pending.extend_from_slice(b"<more>");
        writer.write_all(b"!")?;
        assert_eq!(writer.inner, b"<gfx>text!");
        assert_eq!(graphics.borrow_mut().take_deferred(), b"<more>");
        Ok(())
    }
}
