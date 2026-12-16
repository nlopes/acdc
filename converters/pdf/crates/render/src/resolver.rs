use std::{
    cmp::Reverse,
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex, OnceLock, PoisonError},
};

use acdc_pdf_images::{ImageMap, ResolvedImage};
use rayon::prelude::*;
use typst::{
    Library, World,
    diag::{FileError, FileResult, SourceResult, Warned},
    foundations::{Bytes, Datetime, Duration},
    syntax::{FileId, Source},
    text::{Font, FontBook},
    utils::LazyHash,
    visualize::{ExchangeFormat, RasterImage},
};
use typst_as_lib::{TypstEngine, TypstWorld, conversions::IntoFileId as _};
use typst_layout::PagedDocument;

use crate::{Error, fonts};

fn build_engine(fonts: Vec<Font>) -> TypstEngine {
    TypstEngine::builder()
        .fonts(fonts)
        .with_static_file_resolver([(
            acdc_pdf_theme::HIGHLIGHT_THEME_PATH,
            acdc_pdf_theme::highlight_theme(),
        )])
        .build()
}

/// Share the standard library, bundled fonts and highlight theme. A new
/// world gives each compilation its own source, clock and image paths.
pub(crate) fn compile(
    source: Source,
    assets: &ImageMap,
    font_dirs: &[PathBuf],
) -> Result<Warned<SourceResult<PagedDocument>>, Error> {
    static DEFAULT: LazyLock<TypstEngine> =
        LazyLock::new(|| build_engine(fonts::bundled().to_vec()));
    let custom;
    let engine = if font_dirs.is_empty() {
        &*DEFAULT
    } else {
        custom = build_engine(fonts::load(font_dirs)?);
        &custom
    };
    let world = RenderWorld {
        base: engine.world_builder(source.id()).build()?,
        source,
        images: assets
            .images()
            .map(|image| {
                (
                    image.virtual_path.as_str().into_file_id(),
                    ImageFile::new(&image.path),
                )
            })
            .collect(),
    };
    if world.images.len() > 1 {
        prepare_pngs(assets, &world.images);
    }
    Ok(typst::compile(&world))
}

// Typst decodes figures one at a time during layout. Run the same
// memoized operation on a bounded set of figures while the workers
// are available. The file resolver and Typst still report any errors
// at the original call sites, even if a cached entry has been evicted.
fn prepare_pngs(assets: &ImageMap, images: &HashMap<FileId, ImageFile<'_>>) {
    // Typst caches completed decodes. Two documents can both miss that
    // cache while the first decode is still running. Serialize preparation
    // by Typst file ID so the second request can use the completed result.
    // The fixed table holds no image data. A collision only delays a decode.
    static DECODES: [Mutex<()>; 256] = [const { Mutex::new(()) }; 256];

    let figures = select_pngs(assets.layout_pngs());
    if figures.len() < 2 || rayon::current_num_threads() < 2 {
        return;
    }
    figures.par_iter().for_each(|(image, _, _)| {
        let id = image.virtual_path.as_str().into_file_id();
        if let Some(file) = images.get(&id)
            && let Ok(bytes) = file.read()
        {
            let slot = usize::from(id.into_raw().get()) % DECODES.len();
            let _guard = DECODES
                .get(slot)
                .map(|lock| lock.lock().unwrap_or_else(PoisonError::into_inner));
            let _ = RasterImage::plain(bytes, ExchangeFormat::Png);
        }
    });
}

// Keep small icons and very large frames on the ordinary path. Among
// the rest, spend the budget on the largest compressed streams first.
// The budget covers encoded data, pixels and expanded color profiles.
fn select_pngs<'a>(
    candidates: impl Iterator<Item = (&'a ResolvedImage, usize, usize)>,
) -> Vec<(&'a ResolvedImage, usize, usize)> {
    let mut figures = candidates.collect::<Vec<_>>();
    figures.sort_unstable_by_key(|(image, encoded, _)| (Reverse(*encoded), &image.virtual_path));
    figures.dedup_by_key(|(image, _, _)| &image.virtual_path);
    let mut remaining = 64 * 1024 * 1024;
    figures.retain(|&(_, encoded, decoded)| {
        if !(256 * 1024..=16 * 1024 * 1024).contains(&decoded)
            || encoded.saturating_add(decoded) > remaining
        {
            return false;
        }
        remaining -= encoded + decoded;
        true
    });
    figures
}

struct RenderWorld<'a> {
    base: TypstWorld<'a>,
    source: Source,
    images: HashMap<FileId, ImageFile<'a>>,
}

// Each immutable snapshot belongs to one compilation. Repeated figures
// and Typst's dependency checks can share its bytes and their lazy hash.
struct ImageFile<'a> {
    path: &'a Path,
    bytes: OnceLock<FileResult<Bytes>>,
}

impl<'a> ImageFile<'a> {
    fn new(path: &'a Path) -> Self {
        Self {
            path,
            bytes: OnceLock::new(),
        }
    }

    fn read(&self) -> FileResult<Bytes> {
        self.bytes
            .get_or_init(|| {
                std::fs::read(self.path)
                    .map(Bytes::new)
                    .map_err(|error| FileError::from_io(error, self.path))
            })
            .clone()
    }
}

impl World for RenderWorld<'_> {
    fn library(&self) -> &LazyHash<Library> {
        self.base.library()
    }

    fn book(&self) -> &LazyHash<FontBook> {
        self.base.book()
    }

    fn main(&self) -> FileId {
        self.source.id()
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        if id == self.main() {
            Ok(self.source.clone())
        } else {
            self.base.source(id)
        }
    }

    fn file(&self, id: FileId) -> FileResult<Bytes> {
        // Only the bundled theme and this document's snapshots are visible.
        let Some(image) = self.images.get(&id) else {
            return self.base.file(id);
        };
        image.read()
    }

    fn font(&self, index: usize) -> Option<Font> {
        // TypstWorld indexes the font list directly.
        self.book().info(index)?;
        self.base.font(index)
    }

    fn today(&self, offset: Option<Duration>) -> Option<Datetime> {
        self.base.today(offset)
    }
}

#[cfg(test)]
mod tests {
    use std::{collections::HashMap, fmt::Write as _, fs::File};

    use acdc_pdf_images::{ResolveConfig, resolve};
    use typst_as_lib::conversions::IntoFileId as _;

    use super::{ImageFile, ResolvedImage, prepare_pngs, select_pngs};
    use crate::{RenderConfig, render_pdf};

    #[test]
    fn concurrent_png_preparation_matches_loading_each_figure_on_demand()
    -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let source = tempfile::tempdir()?;
        let names = ["left.png", "right.png"];
        for (name, value) in names.into_iter().zip([10, 20]) {
            let file = File::create(source.path().join(name))?;
            let mut writer = png::Encoder::new(file, 512, 512).write_header()?;
            writer.write_image_data(&vec![value; 512 * 512])?;
            writer.finish()?;
        }
        let render = |prepare: bool| -> Result<_, Box<dyn std::error::Error + Send + Sync>> {
            let spool = tempfile::tempdir()?;
            let assets = resolve(&names, &ResolveConfig::new(source.path(), spool.path())).assets;
            let mut markup = String::new();
            for name in names {
                let image = if prepare {
                    assets.for_layout(name)
                } else {
                    assets.get(name)
                }
                .ok_or("missing snapshot")?;
                writeln!(markup, "#image(\"{}\", width: 40pt)", image.virtual_path)?;
            }
            Ok(render_pdf(&markup, &assets, &RenderConfig::default())?.pdf)
        };
        let expected = render(false)?;
        let pool = rayon::ThreadPoolBuilder::new().num_threads(4).build()?;
        let (left, right) = pool.install(|| rayon::join(|| render(true), || render(true)));
        for pdf in [left, right] {
            assert!(pdf? == expected);
        }
        Ok(())
    }

    #[test]
    fn png_selection_counts_each_snapshot_once_and_bounds_both_sizes() {
        const MIB: usize = 1024 * 1024;
        let image = |name: &str| ResolvedImage {
            virtual_path: name.to_owned(),
            path: name.into(),
        };
        let [first, second, third, over, exact, large, icon] =
            ["a", "b", "c", "d", "e", "f", "g"].map(image);
        let selected = select_pngs(
            [
                (&third, 2 * MIB, 16 * MIB),
                (&second, 3 * MIB, 16 * MIB),
                (&first, 4 * MIB, 16 * MIB),
                (&first, 4 * MIB, 16 * MIB),
                (&over, MIB, 7 * MIB),
                (&exact, MIB, 6 * MIB),
                (&large, 4 * MIB, 16 * MIB + 1),
                (&icon, 128, 1024),
            ]
            .into_iter(),
        );
        let names = selected
            .iter()
            .map(|(image, _, _)| image.virtual_path.as_str())
            .collect::<Vec<_>>();
        assert_eq!(names, ["a", "b", "c", "e"]);
    }

    #[test]
    fn png_preparation_reads_only_distinct_requested_snapshots()
    -> Result<(), Box<dyn std::error::Error>> {
        let source = tempfile::tempdir()?;
        let spool = tempfile::tempdir()?;
        let names = ["first.png", "copy.png", "second.png", "unused.png"];
        for (name, value) in names.into_iter().zip([10, 10, 20, 30]) {
            let file = File::create(source.path().join(name))?;
            let mut writer = png::Encoder::new(file, 512, 512).write_header()?;
            writer.write_image_data(&vec![value; 512 * 512])?;
            writer.finish()?;
        }
        let assets = resolve(&names, &ResolveConfig::new(source.path(), spool.path())).assets;
        let files = assets
            .images()
            .map(|img| {
                (
                    img.virtual_path.as_str().into_file_id(),
                    ImageFile::new(&img.path),
                )
            })
            .collect::<HashMap<_, _>>();
        let loaded = || files.values().filter(|f| f.bytes.get().is_some()).count();
        let workers = rayon::ThreadPoolBuilder::new().num_threads(2).build()?;
        let prepare = || prepare_pngs(&assets, &files);
        assert!(assets.for_layout("first.png").is_some());
        assert!(assets.for_layout("copy.png").is_some());
        workers.install(prepare);
        assert_eq!(loaded(), 0);
        assert!(assets.for_layout("second.png").is_some());
        rayon::ThreadPoolBuilder::new()
            .num_threads(1)
            .build()?
            .install(prepare);
        assert_eq!(loaded(), 0);
        workers.install(prepare);
        assert_eq!(loaded(), 2);
        let unused = assets.get("unused.png").ok_or("missing unused image")?;
        let file = files
            .get(&unused.virtual_path.as_str().into_file_id())
            .ok_or("missing file")?;
        assert!(file.bytes.get().is_none());
        Ok(())
    }

    #[test]
    fn repeated_figures_share_bytes_only_for_one_compilation()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("chart.svg");
        let image = ImageFile::new(&path);
        std::fs::write(&path, "first")?;
        let first = image.read()?;
        let second = image.read()?;
        assert_eq!(first.as_ptr(), second.as_ptr());
        std::fs::write(&path, "later")?;
        assert_eq!(ImageFile::new(&path).read()?.as_slice(), b"later");
        std::fs::remove_file(&path)?;
        assert!(ImageFile::new(&path).read().is_err());
        Ok(())
    }
}
