use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{LazyLock, OnceLock},
};

use acdc_pdf_images::ImageMap;
use typst::{
    Library, World,
    diag::{FileError, FileResult, SourceResult, Warned},
    foundations::{Bytes, Datetime, Duration},
    syntax::{FileId, Source},
    text::{Font, FontBook},
    utils::LazyHash,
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
    Ok(typst::compile(&world))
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
    use super::ImageFile;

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
