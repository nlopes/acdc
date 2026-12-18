use std::{
    cmp::Reverse,
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc, LazyLock, Mutex, OnceLock, PoisonError, Weak,
        atomic::{AtomicBool, Ordering},
    },
};

use acdc_pdf_images::{
    EncodedImage, ImageMap, ImageResolutionReport, LayoutDecoder, ResolveConfig, ResolvedImage,
    resolve_for_layout,
};
use acdc_pdf_theme::{EMOJI_FONT_FAMILY, FontStack};
use rayon::prelude::*;
use time::OffsetDateTime;
use typst::{
    Feature, Library, LibraryExt, World,
    comemo::Track,
    diag::{FileError, FileResult, SourceResult, Warned},
    foundations::{Bytes, Datetime, Duration, StyleChain, Styles},
    syntax::{FileId, Source},
    text::{Font, FontBook, FontFamily, FontList, TextElem, families},
    utils::LazyHash,
    visualize::{ExchangeFormat, RasterImage, SvgImage},
};
use typst_as_lib::conversions::IntoFileId as _;
use typst_layout::PagedDocument;

use crate::{Error, fonts};

/// Decode eligible figures during validation so layout can reuse the pixels.
/// If conversion fails before layout, release the cached images.
#[derive(Default)]
pub struct ImagePreparation<'a> {
    pending: AtomicBool,
    body_font: Option<&'a FontStack>,
}

impl<'a> ImagePreparation<'a> {
    /// Prepare self-contained SVGs using the bundled fonts and the body
    /// font stack from the document theme. For custom font directories
    /// use [`Self::default`] so SVG text is resolved at layout time.
    #[must_use]
    pub fn with_body_font(font: &'a FontStack) -> Self {
        Self {
            pending: AtomicBool::new(false),
            body_font: Some(font),
        }
    }

    /// Resolve document images for an immediate render. The image resolver
    /// checks dimensions and the preparation budget before calling Typst.
    #[must_use]
    pub fn resolve(&mut self, urls: &[&str], config: &ResolveConfig) -> ImageResolutionReport {
        // Another document may have left its cache for this one to use.
        // On early return we must clean it up even if every image was
        // checked by another worker and our own decoder never ran.
        *self.pending.get_mut() = true;
        resolve_for_layout(urls, config, self)
    }

    /// The completed render handled cache eviction for these images.
    pub fn finish(mut self) {
        *self.pending.get_mut() = false;
    }
}

impl LayoutDecoder for ImagePreparation<'_> {
    fn decode_raster(
        &self,
        format: image::ImageFormat,
        data: EncodedImage,
    ) -> Option<Arc<image::DynamicImage>> {
        let format = ExchangeFormat::try_from(format).ok()?;
        self.pending.store(true, Ordering::Relaxed);
        let raster = RasterImage::plain(Bytes::new(data), format).ok()?;
        Some(Arc::clone(raster.dynamic()))
    }

    fn decode_svg(&self, path: &str, data: EncodedImage) -> bool {
        let Some(font) = self.body_font else {
            return false;
        };
        let source = Source::detached("");
        // There are no other images or document files in this world.
        let world = RenderWorld {
            now: OffsetDateTime::now_utc(),
            fonts: &DEFAULT_FONTS,
            source,
            images: HashMap::new(),
        };
        // Match the preamble's bundled font list. Let Typst add its own
        // fallbacks and recheck all dependencies at the actual call site.
        let fonts = font
            .fallback
            .iter()
            .map(String::as_str)
            .chain([EMOJI_FONT_FAMILY])
            .map(FontFamily::new)
            .collect();
        let mut styles = Styles::new();
        styles.set(TextElem::font, FontList(fonts));
        let fonts = families(StyleChain::new(&styles))
            .map(FontFamily::as_str)
            .collect::<Vec<_>>();
        self.pending.store(true, Ordering::Relaxed);
        SvgImage::with_fonts_images(
            Bytes::new(data),
            (&world as &dyn World).track(),
            &fonts,
            Some(path.into_file_id()),
        )
        .is_ok()
    }
}

impl Drop for ImagePreparation<'_> {
    fn drop(&mut self) {
        if *self.pending.get_mut() {
            crate::engine::evict(0);
        }
    }
}

static DEFAULT_FONTS: LazyLock<fonts::Fonts> = LazyLock::new(|| fonts::Fonts::new(Vec::new()));

// A header with a footnote needs individually tagged, breakable cells.
// Share the library across worlds, including those with custom fonts.
static LIBRARY: LazyLock<LazyHash<Library>> = LazyLock::new(|| {
    LazyHash::new(
        Library::builder()
            .with_features([Feature::A11yExtras].into_iter().collect())
            .build(),
    )
});

static HIGHLIGHT_THEME: LazyLock<(FileId, Bytes)> = LazyLock::new(|| {
    (
        acdc_pdf_theme::HIGHLIGHT_THEME_PATH.into_file_id(),
        Bytes::new(acdc_pdf_theme::highlight_theme()),
    )
});

/// Share a font book only while a compilation with the very same faces
/// in the same order is alive. Each world still has its own files and clock.
struct CustomFonts {
    files: fonts::DirectoryFonts,
    fonts: fonts::Fonts,
}

impl CustomFonts {
    fn load(dirs: &[PathBuf]) -> Result<Arc<Self>, Error> {
        static LAST: Mutex<Weak<CustomFonts>> = Mutex::new(Weak::new());

        let files = fonts::DirectoryFonts::load(dirs)?;
        let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(active) = last.upgrade().filter(|e| files.same_files(&e.files)) {
            return Ok(active);
        }
        let custom = Arc::new(Self {
            fonts: fonts::Fonts::new(files.faces()),
            files,
        });
        *last = Arc::downgrade(&custom);
        Ok(custom)
    }
}

/// Share the standard library, bundled fonts and highlight theme. A new
/// world gives each compilation its own source, clock and image paths.
pub(crate) fn compile(
    source: Source,
    assets: &ImageMap,
    font_dirs: &[PathBuf],
) -> Result<Warned<SourceResult<PagedDocument>>, Error> {
    let custom;
    let fonts = if font_dirs.is_empty() {
        &*DEFAULT_FONTS
    } else {
        custom = CustomFonts::load(font_dirs)?;
        &custom.fonts
    };
    let world = RenderWorld {
        now: OffsetDateTime::now_utc(),
        fonts,
        source,
        images: assets
            .layout_files()
            .map(|(image, prepared)| {
                let file = ImageFile {
                    prepared,
                    ..ImageFile::new(&image.path)
                };
                (image.virtual_path.as_str().into_file_id(), file)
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

    let figures = select_pngs(assets.layout_pngs(), assets.remaining_preparation_bytes());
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
    mut remaining: usize,
) -> Vec<(&'a ResolvedImage, usize, usize)> {
    let mut figures = candidates.collect::<Vec<_>>();
    figures.sort_unstable_by_key(|(image, encoded, _)| (Reverse(*encoded), &image.virtual_path));
    figures.dedup_by_key(|(image, _, _)| &image.virtual_path);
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
    now: OffsetDateTime,
    fonts: &'a fonts::Fonts,
    source: Source,
    images: HashMap<FileId, ImageFile<'a>>,
}

// Each immutable snapshot belongs to one compilation. Repeated figures
// and Typst's dependency checks can share its bytes and their lazy hash.
struct ImageFile<'a> {
    path: &'a Path,
    bytes: OnceLock<FileResult<Bytes>>,
    prepared: Option<EncodedImage>,
}

impl<'a> ImageFile<'a> {
    fn new(path: &'a Path) -> Self {
        Self {
            path,
            bytes: OnceLock::new(),
            prepared: None,
        }
    }

    fn read(&self) -> FileResult<Bytes> {
        self.bytes
            .get_or_init(|| {
                let bytes = std::fs::read(self.path)
                    .map_err(|error| FileError::from_io(error, self.path))?;
                // Recheck the file even when the renderer already holds
                // the same bytes. Snapshots can change or disappear.
                if let Some(prepared) = &self.prepared
                    && prepared.as_ref() == bytes.as_slice()
                {
                    return Ok(Bytes::new(prepared.clone()));
                }
                Ok(Bytes::new(bytes))
            })
            .clone()
    }
}

impl World for RenderWorld<'_> {
    fn library(&self) -> &LazyHash<Library> {
        &LIBRARY
    }

    fn book(&self) -> &LazyHash<FontBook> {
        &self.fonts.book
    }

    fn main(&self) -> FileId {
        self.source.id()
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        if id == self.main() {
            Ok(self.source.clone())
        } else {
            Err(FileError::NotFound(id.vpath().get_without_slash().into()))
        }
    }

    fn file(&self, id: FileId) -> FileResult<Bytes> {
        // Only the bundled theme and this document's snapshots are visible.
        if let Some(image) = self.images.get(&id) {
            image.read()
        } else if id == HIGHLIGHT_THEME.0 {
            Ok(HIGHLIGHT_THEME.1.clone())
        } else {
            Err(FileError::NotFound(id.vpath().get_without_slash().into()))
        }
    }

    fn font(&self, index: usize) -> Option<Font> {
        self.fonts.get(index)
    }

    fn today(&self, offset: Option<Duration>) -> Option<Datetime> {
        let date = match offset {
            Some(offset) => self.now.checked_add(offset.into())?,
            None => self.now,
        };
        Datetime::from_ymd(date.year(), date.month().into(), date.day())
    }
}

#[cfg(test)]
mod tests {
    use std::{collections::HashMap, fmt::Write as _, fs::File};

    use acdc_pdf_images::{ImageMap, ResolveConfig, resolve};
    use time::{Duration, OffsetDateTime};
    use typst::{World, foundations::Datetime, syntax::Source};
    use typst_as_lib::conversions::IntoFileId as _;

    use super::{
        DEFAULT_FONTS, ImageFile, ImagePreparation, RenderWorld, ResolvedImage, prepare_pngs,
        select_pngs,
    };
    use crate::{RenderConfig, render_pdf};

    #[test]
    fn a_render_keeps_one_clock_and_only_its_own_files() -> Result<(), Box<dyn std::error::Error>> {
        let world = RenderWorld {
            now: OffsetDateTime::UNIX_EPOCH + Duration::minutes(15),
            fonts: &DEFAULT_FONTS,
            source: Source::detached("The article"),
            images: HashMap::new(),
        };
        assert_eq!(world.today(None), Datetime::from_ymd(1970, 1, 1));
        assert_eq!(
            world.today(Some(Duration::minutes(-30).into())),
            Datetime::from_ymd(1969, 12, 31)
        );
        assert_eq!(world.today(Some(Duration::MAX.into())), None);
        assert_eq!(world.source(world.main())?.text(), "The article");
        let theme = acdc_pdf_theme::HIGHLIGHT_THEME_PATH.into_file_id();
        assert_eq!(
            world.file(theme)?.as_slice(),
            acdc_pdf_theme::highlight_theme()
        );
        assert!(world.source(theme).is_err());
        let missing = "/another-document.typ".into_file_id();
        assert!(world.file(missing).is_err());
        assert!(world.source(missing).is_err());
        Ok(())
    }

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
            ImageMap::new().remaining_preparation_bytes(),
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

    fn drawing(label: &str) -> String {
        let lines = "<rect width=\"20\" height=\"12\"/>".repeat(300);
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="160" height="100">{lines}<text x="30" y="50">{label}</text></svg>"#
        )
    }

    #[test]
    fn prepared_svg_uses_the_body_fonts_and_reads_the_current_snapshot()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let config = ResolveConfig::new(root, root.join("images"));
        let names = ["diagram.svg"];
        let file = root.join("diagram.svg");
        std::fs::write(&file, drawing("North"))?;
        let plain = resolve(&names, &config);
        let path = &plain
            .assets
            .get("diagram.svg")
            .ok_or("missing drawing")?
            .virtual_path;
        let markup = format!(
            r#"#set text(font: ("IBM Plex Sans", "Noto Color Emoji"))
#image("{path}")"#
        );
        let render = |assets| render_pdf(&markup, assets, &RenderConfig::default());
        let expected = render(&plain.assets)?;
        let mut theme = acdc_pdf_theme::Theme::default();
        theme.typography.body_font.fallback = vec!["IBM Plex Sans".into()];
        let mut preparation = ImagePreparation::with_body_font(&theme.typography.body_font);
        let prepared = preparation.resolve(&names, &config);
        assert!(prepared.failures.is_empty());
        let (image, bytes) = prepared
            .assets
            .layout_files()
            .next()
            .ok_or("missing prepared image")?;
        assert!(bytes.is_some());
        let current = render(&prepared.assets)?;
        preparation.finish();
        assert_eq!(current.warnings, expected.warnings);
        assert!(current.pdf == expected.pdf);
        std::fs::write(&image.path, drawing("South"))?;
        let updated = render(&prepared.assets)?;
        assert!(updated.pdf != current.pdf);
        assert!(updated.pdf == render(&plain.assets)?.pdf);
        std::fs::remove_file(&image.path)?;
        assert!(render(&prepared.assets).is_err());
        Ok(())
    }

    #[test]
    fn failed_svg_parse_keeps_the_image_warning() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let config = ResolveConfig::new(root, root.join("images"));
        let names = ["invalid.svg", "valid.svg"];
        std::fs::write(root.join("invalid.svg"), drawing("&unknown;"))?;
        std::fs::write(root.join("valid.svg"), drawing("North"))?;
        let theme = acdc_pdf_theme::Theme::default();
        let mut preparation = ImagePreparation::with_body_font(&theme.typography.body_font);
        let result = preparation.resolve(&names, &config);
        let expected = resolve(&names, &config);
        assert_eq!(
            result.assets.validated_images(),
            expected.assets.validated_images()
        );
        let [invalid] = result.failures.as_slice() else {
            return Err("expected one warning".into());
        };
        let [plain] = expected.failures.as_slice() else {
            return Err("expected one warning".into());
        };
        assert_eq!(invalid.url, "invalid.svg");
        assert_eq!(invalid.error.to_string(), plain.error.to_string());
        Ok(())
    }

    fn sample_photos(folder: &std::path::Path) -> image::ImageResult<()> {
        let photo = image::DynamicImage::new_rgb8(384, 256);
        photo.save(folder.join("photo.jpg"))?;
        photo.save(folder.join("chart.png"))
    }

    #[test]
    fn layout_reuses_the_original_allocation_only_for_an_unchanged_snapshot()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        sample_photos(dir.path())?;
        let config = ResolveConfig::new(dir.path(), dir.path().join("snapshots"));
        let mut preparation = ImagePreparation::default();
        let report = preparation.resolve(&["photo.jpg"], &config);
        assert!(report.failures.is_empty());
        let (image, prepared) = report.assets.layout_files().next().ok_or("missing photo")?;
        let data = prepared.ok_or("no cached photo")?;
        let read = || {
            ImageFile {
                prepared: Some(data.clone()),
                ..ImageFile::new(&image.path)
            }
            .read()
        };
        assert_eq!(read()?.as_ptr(), data.as_ref().as_ptr());
        let mut changed = data.as_ref().to_vec();
        *changed.last_mut().ok_or("empty JPEG")? ^= 1;
        std::fs::write(&image.path, &changed)?;
        assert_eq!(read()?.as_slice(), changed);
        std::fs::remove_file(&image.path)?;
        assert!(read().is_err());
        Ok(())
    }

    #[test]
    fn stopping_before_layout_releases_prepared_images() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        sample_photos(dir.path())?;
        let config = ResolveConfig::new(dir.path(), dir.path().join("snapshots"));
        let mut preparation = ImagePreparation::default();
        let report = preparation.resolve(&["photo.jpg", "missing.png", "chart.png"], &config);
        assert_eq!(report.failures.len(), 1);
        assert_eq!(
            report
                .assets
                .layout_files()
                .filter(|(_, bytes)| bytes.is_some())
                .count(),
            2
        );
        // A strict conversion can stop at the missing file without rendering.
        drop(preparation);
        assert!(
            report
                .assets
                .layout_files()
                .all(|(_, bytes)| bytes.is_none())
        );
        Ok(())
    }

    #[test]
    fn prepared_photos_and_charts_render_like_ordinary_snapshots()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        sample_photos(dir.path())?;
        let config = ResolveConfig::new(dir.path(), dir.path().join("snapshots"));
        let names = ["chart.png", "photo.jpg"];
        let plain = resolve(&names, &config);
        let mut markup = String::new();
        for name in names {
            let image = plain.assets.get(name).ok_or("missing image")?;
            writeln!(markup, "#image(\"{}\", width: 40pt)", image.virtual_path)?;
        }
        let options = RenderConfig::default();
        let expected = render_pdf(&markup, &plain.assets, &options)?;
        let mut preparation = ImagePreparation::default();
        let prepared = preparation.resolve(&names, &config);
        assert!(prepared.failures.is_empty());
        let result = render_pdf(&markup, &prepared.assets, &options)?;
        preparation.finish();
        assert_eq!(result.warnings, expected.warnings);
        assert!(result.pdf == expected.pdf);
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
