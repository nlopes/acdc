use std::{
    fs::File,
    hash::{DefaultHasher, Hash, Hasher},
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock, PoisonError, Weak},
};

use typst::{
    foundations::Bytes,
    layout::Abs,
    text::{Font, FontVariant, FontVariations, FontWeight},
};

use crate::error::Error;

/// Font file extensions Typst can read (sfnt-based; woff2 is not supported).
const FONT_EXTENSIONS: &[&str] = &["ttf", "otf", "ttc", "otc"];

/// Parsed bundled fonts are process-wide. `Font` clones share their parsed
/// representation and `Bytes::new` can directly retain a static asset slice, so
/// subsequent renders neither copy nor reparse the bundle.
static BUNDLED_FONTS: OnceLock<Vec<Font>> = OnceLock::new();

/// Keep the files alive only while compiling. Order, including any repeated
/// face, matters when two directories supply the same family.
#[derive(Default)]
pub(crate) struct DirectoryFonts(Vec<Arc<FontFile>>);

impl DirectoryFonts {
    pub(crate) fn load(dirs: &[impl AsRef<Path>]) -> Result<Self, Error> {
        let mut files = Self::default();
        for dir in dirs {
            collect_dir(dir.as_ref(), &mut files)?;
        }
        Ok(files)
    }

    pub(crate) fn same_files(&self, other: &Self) -> bool {
        self.0.len() == other.0.len() && self.0.iter().zip(&other.0).all(|(a, b)| Arc::ptr_eq(a, b))
    }

    /// Register the caller's fonts before the bundled fallbacks.
    pub(crate) fn faces(&self) -> Vec<Font> {
        let mut fonts = Vec::new();
        for file in &self.0 {
            fonts.extend_from_slice(file.faces());
        }
        fonts.extend_from_slice(bundled());
        fonts
    }

    fn add(&mut self, path: &Path) -> Result<(), Error> {
        // Only a hint. A collision costs a miss and never changes the
        // directory order or skips opening a file.
        static FILES: [FontSlot; 512] = [const { FontSlot(Mutex::new(Weak::new())) }; 512];
        let mut hash = DefaultHasher::new();
        path.hash(&mut hash);
        let [lo, hi, ..] = hash.finish().to_le_bytes();
        let slot = usize::from(u16::from_le_bytes([lo, hi])) % FILES.len();
        let file = match FILES.get(slot) {
            Some(slot) => slot.read(path)?,
            None => FontSlot::default().read(path)?,
        };
        // As with Font::iter, an invalid file contributes no faces. Don't
        // keep its bytes until the last document finishes.
        if !file.faces().is_empty() {
            self.0.push(file);
        }
        Ok(())
    }
}

#[derive(Default)]
struct FontSlot(Mutex<Weak<FontReader>>);

impl FontSlot {
    fn read(&self, path: &Path) -> Result<Arc<FontFile>, Error> {
        let reader = {
            let mut slot = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            let current = slot.upgrade();
            if let Some(reader) = current
                .as_ref()
                .filter(|r| r.path.as_os_str() == path.as_os_str())
            {
                Arc::clone(reader)
            } else {
                let reader = Arc::new(FontReader {
                    path: path.to_owned(),
                    active: Mutex::new(Weak::new()),
                });
                if current.is_none() {
                    *slot = Arc::downgrade(&reader);
                }
                reader
            }
        };
        reader.read().map_err(|source| font_error(path, source))
    }
}

/// A reader belongs to one path. No directory walk or I/O holds a table
/// lock. The first caller reads the file while its peers wait for the data,
/// then they can verify it while Typst computes glyph coverage.
struct FontReader {
    path: PathBuf,
    active: Mutex<Weak<FontFile>>,
}

impl FontReader {
    fn read(self: &Arc<Self>) -> io::Result<Arc<FontFile>> {
        let mut guard = self.active.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(file) = guard.upgrade() {
            // Stagger reads of small faces. Leave large collections free
            // to stream concurrently so their reads don't serialize a batch.
            if file.bytes.len() > 1024 * 1024 {
                drop(guard);
            }
            return Ok(match changed_bytes(&self.path, file.bytes.as_slice())? {
                Some(bytes) => self.file(bytes),
                None => file,
            });
        }
        let file = self.file(std::fs::read(&self.path)?);
        *guard = Arc::downgrade(&file);
        Ok(file)
    }

    fn file(self: &Arc<Self>, bytes: Vec<u8>) -> Arc<FontFile> {
        Arc::new(FontFile {
            _reader: Arc::clone(self),
            bytes: Bytes::new(bytes),
            faces: OnceLock::new(),
        })
    }
}

struct FontFile {
    // All links back to a reader or file from the lookup table are weak.
    _reader: Arc<FontReader>,
    bytes: Bytes,
    faces: OnceLock<Vec<Font>>,
}

impl FontFile {
    fn faces(&self) -> &[Font] {
        self.faces
            .get_or_init(|| Font::iter(self.bytes.clone()).collect())
    }
}

/// Compare the entire file, including EOF, without making another copy of
/// a matching collection. On a mismatch keep the prefix we already checked
/// and finish reading from the same open handle.
fn changed_bytes(path: &Path, expected: &[u8]) -> io::Result<Option<Vec<u8>>> {
    let mut buffer = [0; 16 * 1024];
    let mut file = File::open(path)?;
    let mut remaining = expected;
    loop {
        let count = match file.read(&mut buffer) {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            result => result?,
        };
        let (chunk, _) = buffer.split_at(count);
        if count == 0 && remaining.is_empty() {
            return Ok(None);
        }
        if count != 0
            && let Some(suffix) = remaining.strip_prefix(chunk)
        {
            remaining = suffix;
            continue;
        }
        let (prefix, _) = expected.split_at(expected.len() - remaining.len());
        let mut bytes = prefix.to_vec();
        bytes.extend_from_slice(chunk);
        if count != 0 {
            file.read_to_end(&mut bytes)?;
        }
        return Ok(Some(bytes));
    }
}

pub(crate) fn bundled() -> &'static [Font] {
    BUNDLED_FONTS.get_or_init(|| {
        acdc_pdf_theme::embedded_fonts()
            .iter()
            .flat_map(|bytes| Font::iter(Bytes::new(*bytes)))
            .collect()
    })
}

/// Estimate the width of one run of body text in points from the bundled
/// font's horizontal advances. This is a layout hint, without shaping or
/// kerning. Return no estimate if the text requires font fallback.
#[must_use]
pub fn estimated_body_width(text: &str, typography: &acdc_pdf_theme::Typography) -> Option<f64> {
    let family = typography.body_font.fallback.first()?;
    let variant = FontVariant {
        weight: FontWeight::from_number(typography.body_weight),
        ..FontVariant::default()
    };
    let font = bundled().iter().find(|font| {
        font.info().variant == variant && font.info().family.eq_ignore_ascii_case(family)
    })?;
    let instance = font.clone().instantiate(
        variant,
        Abs::pt(typography.body_size_pt),
        &FontVariations::default(),
    );
    let face = instance.ttf();
    let units = f64::from(face.units_per_em());
    let mut width = 0.0;
    for (i, ch) in text.chars().enumerate() {
        let advance = face.glyph_hor_advance(face.glyph_index(ch)?)?;
        if i > 0 {
            width += typography.tracking_em;
        }
        width += f64::from(advance) / units;
    }
    Some(width * typography.body_size_pt)
}

fn collect_dir(dir: &Path, fonts: &mut DirectoryFonts) -> Result<(), Error> {
    // The explicitly configured root may itself be a symlink, but directory
    // entries use `file_type`, which does not follow symlinks. This keeps a
    // symlink cycle inside the tree from becoming an unbounded walk.
    let mut pending = vec![(dir.to_path_buf(), true)];
    while let Some((path, is_dir)) = pending.pop() {
        if is_dir {
            let entries = std::fs::read_dir(&path).map_err(|source| font_error(&path, source))?;
            let mut entries = entries
                .map(|entry| {
                    let entry = entry.map_err(|source| font_error(&path, source))?;
                    let file_type = entry
                        .file_type()
                        .map_err(|source| font_error(&entry.path(), source))?;
                    Ok((entry.path(), file_type.is_dir()))
                })
                .collect::<Result<Vec<_>, Error>>()?;
            entries.sort_unstable_by(|left, right| left.0.cmp(&right.0));
            pending.extend(entries.into_iter().rev());
            continue;
        }
        if is_font_file(&path) {
            fonts.add(&path)?;
        }
    }
    Ok(())
}

fn font_error(path: &Path, source: std::io::Error) -> Error {
    Error::FontDir {
        path: path.display().to_string(),
        source,
    }
}

fn is_font_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase)
        .is_some_and(|ext| FONT_EXTENSIONS.contains(&ext.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(dirs: &[impl AsRef<Path>]) -> Result<Vec<Font>, Error> {
        Ok(DirectoryFonts::load(dirs)?.faces())
    }

    #[test]
    fn only_overlapping_loads_share_a_font_file() -> Result<(), Box<dyn std::error::Error>> {
        let slot = FontSlot::default();
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("typeface.ttf");
        std::fs::write(&path, embedded_font(0)?)?;
        let start = std::sync::Barrier::new(4);
        let files = std::thread::scope(|scope| {
            let workers = (0..4)
                .map(|_| {
                    scope.spawn(|| {
                        start.wait();
                        slot.read(&path)
                    })
                })
                .collect::<Vec<_>>();
            workers
                .into_iter()
                .map(|worker| Ok(worker.join().map_err(|_| "font loader panicked")??))
                .collect::<Result<Vec<_>, Box<dyn std::error::Error>>>()
        })?;
        let first = files.first().ok_or("no files")?;
        assert!(files.iter().all(|other| Arc::ptr_eq(first, other)));
        let observer = Arc::downgrade(first);
        drop(files);
        assert!(observer.upgrade().is_none());
        Ok(())
    }

    #[test]
    fn active_font_files_must_match_every_byte() -> Result<(), Box<dyn std::error::Error>> {
        let slot = FontSlot::default();
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("typeface.ttf");
        let mut bytes = embedded_font(0)?.to_vec();
        // Keep the font intact but change a byte after the last table.
        bytes.push(0);
        std::fs::write(&path, &bytes)?;
        let first = slot.read(&path)?;
        assert_eq!(first.faces().len(), 1);
        *bytes.last_mut().ok_or("empty font")? = 1;
        std::fs::write(&path, &bytes)?;
        let changed = slot.read(&path)?;
        assert!(!Arc::ptr_eq(&first, &changed));
        assert_eq!(
            changed
                .faces()
                .first()
                .ok_or("missing face")?
                .data()
                .as_slice(),
            bytes
        );
        std::fs::write(&path, embedded_font(0)?)?;
        let shorter = slot.read(&path)?;
        assert!(!Arc::ptr_eq(&first, &shorter));
        assert_eq!(
            shorter
                .faces()
                .first()
                .ok_or("missing face")?
                .data()
                .as_slice(),
            embedded_font(0)?
        );
        bytes.push(2);
        std::fs::write(&path, &bytes)?;
        let longer = slot.read(&path)?;
        assert_eq!(
            longer
                .faces()
                .first()
                .ok_or("missing face")?
                .data()
                .as_slice(),
            bytes
        );
        std::fs::write(&path, b"not a font")?;
        assert_eq!(slot.read(&path)?.faces(), []);
        std::fs::remove_file(&path)?;
        assert!(matches!(slot.read(&path), Err(Error::FontDir { .. })));
        Ok(())
    }

    #[test]
    fn unrelated_paths_can_use_the_same_font_slot() -> Result<(), Box<dyn std::error::Error>> {
        let slot = FontSlot::default();
        let dir = tempfile::tempdir()?;
        let first = dir.path().join("sans.ttf");
        let second = dir.path().join("serif.ttf");
        std::fs::write(&first, embedded_font(0)?)?;
        std::fs::write(&second, embedded_font(5)?)?;
        let sans = slot.read(&first)?;
        let serif = slot.read(&second)?;
        assert_eq!(
            sans.faces().first().ok_or("missing sans")?.info().family,
            "IBM Plex Sans"
        );
        assert_eq!(
            serif.faces().first().ok_or("missing serif")?.info().family,
            "IBM Plex Serif"
        );
        assert!(Arc::ptr_eq(&sans, &slot.read(&first)?));
        Ok(())
    }

    #[test]
    fn font_book_reuse_requires_the_same_faces_in_the_same_order()
    -> Result<(), Box<dyn std::error::Error>> {
        let slot = FontSlot::default();
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("typeface.ttf");
        std::fs::write(&path, embedded_font(0)?)?;
        let sans = slot.read(&path)?;
        std::fs::write(&path, embedded_font(5)?)?;
        let serif = slot.read(&path)?;
        let first = DirectoryFonts(vec![Arc::clone(&sans), Arc::clone(&serif)]);
        let identical = DirectoryFonts(vec![Arc::clone(&sans), Arc::clone(&serif)]);
        let reversed = DirectoryFonts(vec![Arc::clone(&serif), Arc::clone(&sans)]);
        let shorter = DirectoryFonts(vec![sans]);
        let changed = DirectoryFonts(vec![Arc::clone(&serif), serif]);
        assert!(first.same_files(&identical));
        assert!(!first.same_files(&reversed));
        assert!(!first.same_files(&shorter));
        assert!(!first.same_files(&changed));
        assert_eq!(
            changed
                .faces()
                .first()
                .ok_or("missing serif")?
                .info()
                .family,
            "IBM Plex Serif"
        );
        Ok(())
    }

    #[test]
    fn large_font_checks_keep_the_prefix_and_the_rest_of_a_changed_file()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("collection.ttc");
        let mut bytes = vec![42; 2 * 1024 * 1024];
        std::fs::write(&path, &bytes)?;
        let slot = FontSlot::default();
        let first = slot.read(&path)?;
        assert!(Arc::ptr_eq(&first, &slot.read(&path)?));
        *bytes.get_mut(1024 * 1024 + 4).ok_or("missing byte")? = 70;
        std::fs::write(&path, &bytes)?;
        let second = slot.read(&path)?;
        assert!(second.bytes.as_slice() == bytes);
        assert!(first.bytes.as_slice() != bytes);
        bytes.clear();
        std::fs::write(&path, &bytes)?;
        assert_eq!(slot.read(&path)?.bytes.as_slice(), b"");
        Ok(())
    }

    fn embedded_font(index: usize) -> Result<&'static [u8], std::io::Error> {
        acdc_pdf_theme::embedded_fonts()
            .get(index)
            .copied()
            .ok_or_else(|| std::io::Error::other(format!("missing embedded font {index}")))
    }

    #[test]
    fn body_width_estimate_respects_the_face_and_missing_glyphs()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut typography = acdc_pdf_theme::Theme::default().typography;
        let narrow = estimated_body_width("ill", &typography).ok_or("missing regular face")?;
        let wide = estimated_body_width("WWW", &typography).ok_or("missing regular face")?;
        assert!(wide > narrow);
        assert!(estimated_body_width("🙂", &typography).is_none());
        typography.tracking_em = 0.1;
        let spaced = estimated_body_width("WWW", &typography).ok_or("missing regular face")?;
        assert!((spaced - wide - 0.2 * typography.body_size_pt).abs() < 1e-8);
        typography.body_font.fallback = vec!["Missing face".into()];
        assert!(estimated_body_width("Title", &typography).is_none());
        Ok(())
    }

    #[test]
    fn bundled_fonts_reuse_static_bytes_and_parsed_faces() -> Result<(), Error> {
        let first = load(&[] as &[&Path])?;
        let second = load(&[] as &[&Path])?;

        assert_eq!(first.len(), acdc_pdf_theme::embedded_fonts().len());
        assert_eq!(second.len(), first.len());
        for ((first_font, second_font), bytes) in first
            .iter()
            .zip(second.iter())
            .zip(acdc_pdf_theme::embedded_fonts())
        {
            assert_eq!(first_font.data().as_ptr(), bytes.as_ptr());
            assert_eq!(second_font.data().as_ptr(), first_font.data().as_ptr());
        }
        Ok(())
    }

    #[test]
    fn custom_fonts_load_in_stable_path_order() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let nested = dir.path().join("a");
        std::fs::create_dir(&nested)?;
        std::fs::write(nested.join("sans.ttf"), embedded_font(0)?)?;
        std::fs::write(dir.path().join("z-serif.ttf"), embedded_font(5)?)?;

        let fonts = load(&[dir.path()])?;
        let [first, second, ..] = fonts.as_slice() else {
            return Err(std::io::Error::other("expected two custom fonts").into());
        };

        assert_eq!(first.info().family, "IBM Plex Sans");
        assert_eq!(second.info().family, "IBM Plex Serif");
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn directory_symlink_cycles_are_not_followed() -> Result<(), Box<dyn std::error::Error>> {
        use std::os::unix::fs::symlink;

        let dir = tempfile::tempdir()?;
        std::fs::write(dir.path().join("font.ttf"), embedded_font(0)?)?;
        symlink(dir.path(), dir.path().join("cycle"))?;

        let fonts = load(&[dir.path()])?;

        assert_eq!(fonts.len(), acdc_pdf_theme::embedded_fonts().len() + 1);
        Ok(())
    }
}
