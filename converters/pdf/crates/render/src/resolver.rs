use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::LazyLock,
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
                    image.path.as_path(),
                )
            })
            .collect(),
    };
    Ok(typst::compile(&world))
}

struct RenderWorld<'a> {
    base: TypstWorld<'a>,
    source: Source,
    images: HashMap<FileId, &'a Path>,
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
        let Some(path) = self.images.get(&id) else {
            return self.base.file(id);
        };
        let bytes = std::fs::read(path).map_err(|error| FileError::from_io(error, path))?;
        Ok(Bytes::new(bytes))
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
