//! PDF converter for `AsciiDoc` documents.
//!
//! This converter renders the acdc AST into Typst markup and delegates themed
//! preamble generation, asset resolution, font loading, and PDF compilation to
//! the shared `acdc-pdf-*` crates.
//!
//! Passthrough blocks render as unframed monospace text. Their content is
//! always escaped data and is never interpreted as Typst source.

use std::{
    borrow::Cow,
    cell::LazyCell,
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    convert::Infallible,
    fmt::Write as _,
    fs::{File, write},
    io::Read,
    num::NonZeroUsize,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use acdc_converters_core::{
    BackendProfile, Diagnostics, InlineTextTransform, Options, TimingFormat, TraversalContext,
    Warning, author_name, document_attribute_text,
    icon::{
        IconMode, custom_image_source as admonition_icon_source, image_source as icon_image_source,
    },
    media::resolve_target,
    toc::Config as TocConfig,
    visitor::{BlockVisitor, DocumentVisitor},
};
use acdc_parser::{
    DocumentAttributes, Location, Options as ParserOptions, SafeMode, SectionKind, SourceLocation,
    ast::{
        AdmonitionRef, AttributeValueRef, AttributesRef, BlockKind, BlockRef, CaptionRef,
        ContentRef, ContentRole, DocumentAttributesRef, DocumentRef, IndexTermRef,
        IndexTermRelationshipRef, InlineKind, InlineRef, LocationRef, ParagraphRef, SectionRef,
        SourceKind, SourceRef, TableRowRef,
    },
};
use acdc_pdf_images::{
    Error as ImageError, ImageMap, ResolveConfig, ResolveFailure, SourcePolicy, ValidatedImages,
    resolve,
};
use acdc_pdf_render::{ImagePreparation, NamedDestination, RenderConfig, render_generated_pdf};
use acdc_pdf_theme::{PageNumberingStart, PageOrientation as ThemePageOrientation, Theme};
use acdc_pdf_typst::{
    DocumentLocale, DocumentMetadata, EmitOptions, Error as TypstError, Writer, preamble,
};
mod anchors;
mod block_image;
mod converter;
mod error;
mod heading_index;
mod index;
mod pdf_visitor;
mod theme_config;
mod visitor;

pub use acdc_pdf_images::ImageBatch;
pub use acdc_pdf_render::PreviewSession;
pub use acdc_pdf_typst::{
    PageDimensions, PageGeometryError, PageMargins, PageOrientation, PageSize,
};
pub use error::Error;

use crate::anchors::SectionKey;

/// Format used to load a PDF theme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemeFormat {
    /// acdc's strict native design-token schema.
    #[default]
    Acdc,
    /// Supported Asciidoctor PDF 2.3.15 settings, with conversion warnings.
    Asciidoctor,
}

#[derive(Default)]
struct LoadedTheme {
    theme: Theme,
    page: Option<PageSize>,
    layout: Option<PageOrientation>,
    margin: Option<PageMargins>,
}

impl From<Theme> for LoadedTheme {
    fn from(theme: Theme) -> Self {
        Self {
            page: theme
                .page
                .size_pt
                .and_then(|[width, height]| PageSize::try_custom(width, height).ok()),
            layout: theme.page.layout.map(|layout| match layout {
                ThemePageOrientation::Portrait => PageOrientation::Portrait,
                ThemePageOrientation::Landscape => PageOrientation::Landscape,
            }),
            margin: theme.page.margin_pt.and_then(|[top, right, bottom, left]| {
                PageMargins::try_new(top, right, bottom, left).ok()
            }),
            theme,
        }
    }
}

const PDF_BACKEND: BackendProfile =
    BackendProfile::new("pdf", "html", "pdf", ".pdf").with_htmlsyntax("html");

use pdf_visitor::{PdfVisitor, builtin_icon_glyph};

fn warn_with_advice_at(
    diagnostics: &mut Diagnostics<'_>,
    location: Option<&Location>,
    message: impl Into<Cow<'static, str>>,
    advice: impl Into<Cow<'static, str>>,
) {
    let mut warning = Warning::new(diagnostics.source().clone(), message).with_advice(advice);
    if let Some(location) =
        location.filter(|location| location.start.file.is_none() && location.end.file.is_none())
    {
        warning = warning.at(SourceLocation::at_location(None, location.clone()));
    }
    diagnostics.emit(warning);
}

const MAX_THEME_FILE_BYTES: usize = 1024 * 1024;
const TYPST_RAW_SIZE_EM: f64 = 0.8;
const UNBREAKABLE_HELPER: &str = r"#let _acdc_unbreakable(body) = layout(size => {
  let kept = block(
    width: 100%,
    breakable: false,
    above: 0pt,
    below: 0pt,
    body,
  )
  if measure(kept, width: size.width).height <= size.height {
    kept
  } else {
    body
  }
})

";

/// PDF-specific conversion options.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Debug, Default)]
pub struct PdfOptions {
    /// Explicitly trusted directories to search for sfnt fonts (`ttf`, `otf`, `ttc`, `otc`).
    pub font_dirs: Vec<PathBuf>,
    /// Override the maximum simultaneous remote document-image fetches.
    /// `None` uses the resolver default of two. `Some(1)` selects sequential
    /// fetching, as does `Some(0)`. Source and byte quotas can reduce the batch size.
    /// This setting has no effect without the `network` feature.
    pub remote_image_concurrency: Option<usize>,
    /// Optional header logo. Resolved relative to the current working directory.
    pub logo: Option<PathBuf>,
    /// Optional page-header title. Defaults to the document title when absent.
    pub title: Option<String>,
    /// Optional diagonal watermark stamped on every page.
    pub watermark: Option<String>,
    /// Optional footer timestamp shown with the watermark metadata.
    pub watermark_timestamp: Option<String>,
    /// Optional page size override. Document `:pdf-page-size:` is used next.
    pub page: Option<PageSize>,
    /// Optional initial page layout. Document `:pdf-page-layout:` is used next.
    pub page_layout: Option<PageOrientation>,
    /// Optional page margin override. Document `:pdf-page-margin:` is used next.
    pub page_margin: Option<PageMargins>,
    /// Optional theme YAML file. Omission uses the selected format's bundled default.
    pub theme: Option<PathBuf>,
    /// Format of `theme`. Native acdc YAML is the default. Compatibility
    /// warnings use the normal converter diagnostics. With no file, Asciidoctor
    /// format selects the bundled Asciidoctor default theme.
    pub theme_format: ThemeFormat,
    /// Also write the resolved native theme to this file before rendering.
    /// Document attributes and caller page overrides are not included.
    /// The path must differ from the source document, theme, PDF, and Typst paths.
    pub emit_theme_config: Option<PathBuf>,
    /// Strip the page background, header, and footer.
    pub plain: bool,
    /// Emit an automatic table of contents when the document does not set `:toc:`.
    pub toc: bool,
    /// Treat asset resolution failures as hard errors.
    pub strict_assets: bool,
    /// Also write the generated Typst markup to this path for debugging.
    pub emit_typst: Option<PathBuf>,
}

#[derive(Clone, Copy, Debug)]
struct PageSetup {
    page: PageSize,
    layout: PageOrientation,
    margin: PageMarginSelection,
}

#[derive(Clone, Copy, Debug)]
enum PageMarginSelection {
    Theme,
    Override(PageMargins),
}

#[derive(Clone, Copy, Debug)]
struct PageNumberingPlan {
    start: PageNumberingStart,
    has_title_page: bool,
    has_automatic_toc: bool,
}

impl PageNumberingPlan {
    const fn new(start: PageNumberingStart, has_title_page: bool, has_automatic_toc: bool) -> Self {
        Self {
            start,
            has_title_page,
            has_automatic_toc,
        }
    }

    const fn has_title_page(self) -> bool {
        self.has_title_page
    }

    const fn starts_before_header(self) -> bool {
        if self.has_title_page {
            matches!(
                self.start,
                PageNumberingStart::Cover | PageNumberingStart::Title
            )
        } else {
            self.starts_at_body()
        }
    }

    const fn starts_before_toc(self) -> bool {
        self.has_automatic_toc
            && (matches!(self.start, PageNumberingStart::Toc)
                || !self.has_title_page
                    && matches!(
                        self.start,
                        PageNumberingStart::Cover | PageNumberingStart::Title
                    ))
    }

    const fn starts_after_toc(self) -> bool {
        self.has_automatic_toc && matches!(self.start, PageNumberingStart::AfterToc)
    }

    const fn starts_at_body(self) -> bool {
        matches!(self.start, PageNumberingStart::Body)
            || matches!(self.start, PageNumberingStart::BodyPage(page) if page.get() == 1)
            || !self.has_automatic_toc
                && matches!(
                    self.start,
                    PageNumberingStart::Cover
                        | PageNumberingStart::Title
                        | PageNumberingStart::Toc
                        | PageNumberingStart::AfterToc
                )
    }

    fn conditional_arabic_start(self) -> Option<NonZeroUsize> {
        let PageNumberingStart::BodyPage(page) = self.start else {
            return None;
        };
        if page.get() == 1 {
            return None;
        }
        NonZeroUsize::new(page.get().saturating_add(usize::from(self.has_title_page)))
    }
}

#[derive(Clone, Copy)]
struct TypstSourceConfig<'a> {
    theme: &'a Theme,
    emit_options: &'a EmitOptions,
    page_numbering: PageNumberingPlan,
}

impl<'a> TypstSourceConfig<'a> {
    const fn new(
        theme: &'a Theme,
        emit_options: &'a EmitOptions,
        page_numbering: PageNumberingPlan,
    ) -> Self {
        Self {
            theme,
            emit_options,
            page_numbering,
        }
    }
}

impl PageSetup {
    const fn with_theme_margin(page: PageSize, layout: PageOrientation) -> Self {
        Self {
            page,
            layout,
            margin: PageMarginSelection::Theme,
        }
    }

    const fn with_margin(
        page: PageSize,
        layout: PageOrientation,
        margin: PageMargins,
    ) -> Option<Self> {
        let dimensions = page.dimensions(layout);
        if margin.left_points() + margin.right_points() >= dimensions.width_points()
            || margin.top_points() + margin.bottom_points() >= dimensions.height_points()
        {
            return None;
        }
        Some(Self {
            page,
            layout,
            margin: PageMarginSelection::Override(margin),
        })
    }

    const fn margin_override(self) -> Option<PageMargins> {
        match self.margin {
            PageMarginSelection::Theme => None,
            PageMarginSelection::Override(margin) => Some(margin),
        }
    }
}

enum RenderTarget<'a> {
    File,
    Preview(&'a mut PreviewSession),
    Refresh(&'a mut PreviewSession),
}

impl RenderTarget<'_> {
    fn session(&mut self) -> Option<&mut PreviewSession> {
        match self {
            Self::File => None,
            Self::Preview(session) | Self::Refresh(session) => Some(session),
        }
    }

    fn can_refresh(&self, options: &PdfOptions) -> bool {
        // Themes, logos and fonts can change independently of the document.
        // A request for the generated source must always write that file.
        matches!(self, Self::Refresh(_))
            && options.theme.is_none()
            && options.logo.is_none()
            && options.font_dirs.is_empty()
            && options.emit_typst.is_none()
    }

    fn repeat_with_images(&mut self, assets: &ImageMap, elapsed: Duration) -> Option<RenderedPdf> {
        let Self::Refresh(session) = self else {
            return None;
        };
        let pdf = session.repeat_with_images(assets)?;
        Some(RenderedPdf {
            pdf: pdf.into_owned(),
            resolved_document_image_count: assets.images().count(),
            timings: PdfTimings {
                assets: elapsed,
                emit: Duration::ZERO,
                render: Duration::ZERO,
            },
        })
    }
}

/// A converter from `AsciiDoc` to PDF output.
#[derive(Clone, Debug)]
pub struct Converter {
    options: Options,
    parser_options: ParserOptions,
    pdf_options: PdfOptions,
    image_batch: Option<ImageBatch>,
}

impl Converter {
    /// Override PDF-specific conversion options.
    #[must_use]
    pub fn with_pdf_options(mut self, pdf_options: PdfOptions) -> Self {
        self.pdf_options = pdf_options;
        self
    }

    /// Share successful image checks among converters in the same batch.
    /// Each document still reads its own sources under its own permissions.
    #[must_use]
    pub fn with_image_batch(mut self, batch: &ImageBatch) -> Self {
        self.image_batch = Some(batch.clone());
        self
    }

    #[cfg(test)]
    fn convert_to_typst_source(
        &self,
        doc: DocumentRef<'_>,
        diagnostics: &mut Diagnostics<'_>,
    ) -> Result<String, Error> {
        let prepared = acdc_converters_core::display::prepare(doc)?;
        let doc = prepared.document();
        let loaded = self.load_theme(diagnostics)?;
        let theme = &loaded.theme;
        let page_numbering = self.page_numbering_plan(doc, theme);
        let assets = ImageMap::new();
        let font_dirs = self.pdf_options.font_dirs.clone();
        let emit_options = self.emit_options(doc, None, &font_dirs, &loaded, diagnostics);
        let preparation = collect_pdf_preparation(doc);
        self.emit_typst_source(
            doc,
            &assets,
            &preparation,
            TypstSourceConfig::new(theme, &emit_options, page_numbering),
            diagnostics,
        )
    }

    fn options(&self) -> &Options {
        &self.options
    }

    fn document_attributes(&self) -> &DocumentAttributes<'_> {
        self.parser_options.document_attributes()
    }

    /// Render a revision of the active editor document, reusing its Typst
    /// compilation state. See [`PreviewSession`] for the cache lifetime.
    ///
    /// # Errors
    /// Returns an error if preparing, compiling or exporting the document fails.
    pub fn render_preview(
        &self,
        doc: DocumentRef<'_>,
        source_file: Option<&Path>,
        diagnostics: &mut Diagnostics<'_>,
        session: &mut PreviewSession,
    ) -> Result<Vec<u8>, Error> {
        self.render_document_with_session(
            doc,
            source_file,
            diagnostics,
            RenderTarget::Preview(session),
        )
        .map(|rendered| rendered.pdf)
    }

    /// Refresh the last warning-free preview of the same editor revision.
    ///
    /// Use this only when the document, includes, settings, source path and
    /// clock-dependent attributes are unchanged. Image files may have
    /// changed. They are always resolved again. For a different revision
    /// or if any of the other inputs might have changed, use [`Self::render_preview`].
    ///
    /// # Errors
    /// Returns the same errors as [`Self::render_preview`].
    pub fn refresh_preview(
        &self,
        doc: DocumentRef<'_>,
        source_file: Option<&Path>,
        diagnostics: &mut Diagnostics<'_>,
        session: &mut PreviewSession,
    ) -> Result<Vec<u8>, Error> {
        self.render_document_with_session(
            doc,
            source_file,
            diagnostics,
            RenderTarget::Refresh(session),
        )
        .map(|rendered| rendered.pdf)
    }

    fn render_document(
        &self,
        doc: DocumentRef<'_>,
        source_file: Option<&Path>,
        diagnostics: &mut Diagnostics<'_>,
    ) -> Result<RenderedPdf, Error> {
        self.render_document_with_session(doc, source_file, diagnostics, RenderTarget::File)
    }

    fn render_document_with_session(
        &self,
        doc: DocumentRef<'_>,
        source_file: Option<&Path>,
        diagnostics: &mut Diagnostics<'_>,
        mut target: RenderTarget<'_>,
    ) -> Result<RenderedPdf, Error> {
        let prepared = acdc_converters_core::display::prepare(doc)?;
        let doc = prepared.document();
        self.validate_theme_config_paths(source_file, None)?;
        let loaded = self.load_theme(diagnostics)?;
        let theme = &loaded.theme;
        let page_numbering = self.page_numbering_plan(doc, theme);

        if let Some(path) = &self.pdf_options.emit_theme_config {
            Self::write_loaded_theme_config(path, theme)?;
        }

        let asset_start = Instant::now();
        // A refresh of a warning-free revision only needs the image
        // names. Revisit the document for source locations on a failure
        // or if a new render is needed.
        let preparation = LazyCell::new(|| collect_pdf_preparation(doc));
        let refresh = target.can_refresh(&self.pdf_options) && diagnostics.warnings().is_empty();
        let previous = target
            .session()
            .and_then(|session| session.validated_images());
        let urls = previous
            .filter(|_| refresh)
            .and_then(ValidatedImages::local_sources)
            .unwrap_or_else(|| {
                Self::report_unsupported_font_icons(
                    &preparation.unsupported_font_icons,
                    diagnostics,
                );
                preparation.image_urls.iter().map(AsRef::as_ref).collect()
            });

        // Keep validated snapshots alive until Typst finishes reading them.
        // Documents without an image or logo need no temporary directory.
        let mut decoder = if self.pdf_options.font_dirs.is_empty() {
            ImagePreparation::with_body_font(&theme.typography.body_font)
        } else {
            ImagePreparation::default()
        };
        let spool;
        let (assets, resolved_document_image_count, logo) =
            if urls.is_empty() && self.pdf_options.logo.is_none() {
                (ImageMap::new(), 0, None)
            } else {
                spool = tempfile::Builder::new()
                    .prefix("acdc-pdf-images-")
                    .tempdir()?;
                let config = self.document_images(doc, source_file, spool.path(), previous);
                let resolved = decoder.resolve(&urls, &config);
                if !resolved.failures.is_empty() {
                    self.report_image_failures(&preparation, resolved.failures, diagnostics)?;
                }
                let mut assets = resolved.assets;
                let count = assets.images().count();
                let logo = self.resolve_logo(&mut assets, spool.path(), previous, diagnostics)?;
                (assets, count, logo)
            };
        drop(urls);
        let font_dirs = self.pdf_options.font_dirs.clone();
        let asset_duration = asset_start.elapsed();

        if refresh
            && diagnostics.warnings().is_empty()
            && let Some(pdf) = target.repeat_with_images(&assets, asset_duration)
        {
            decoder.finish();
            return Ok(pdf);
        }

        let emit_start = Instant::now();
        let emit_options = self.emit_options(doc, logo, &font_dirs, &loaded, diagnostics);
        let typst = self.emit_typst_source(
            doc,
            &assets,
            &preparation,
            TypstSourceConfig::new(theme, &emit_options, page_numbering),
            diagnostics,
        )?;
        self.write_debug_typst(&typst)?;
        let emit_duration = emit_start.elapsed();

        let render_start = Instant::now();
        let config = RenderConfig {
            font_dirs,
            named_destinations: named_destinations(doc, &preparation.auxiliary_ids),
        };
        drop(preparation);
        let rendered = render_generated_pdf(
            typst,
            &assets,
            &config,
            page_numbering.conditional_arabic_start(),
            target.session(),
        )
        .map_err(|error| error::with_source_labels(error, doc.references(), source_file))?;
        decoder.finish();
        let render_duration = render_start.elapsed();
        for warning in rendered.warnings {
            diagnostics.warn(format!(
                "Typst warning: {}",
                error::source_labels(&warning, doc.references(), source_file)
            ));
        }

        Ok(RenderedPdf {
            pdf: rendered.pdf,
            resolved_document_image_count,
            timings: PdfTimings {
                assets: asset_duration,
                emit: emit_duration,
                render: render_duration,
            },
        })
    }

    fn emit_typst_source(
        &self,
        doc: DocumentRef<'_>,
        assets: &ImageMap,
        preparation: &PdfPreparation<'_>,
        config: TypstSourceConfig<'_>,
        diagnostics: &mut Diagnostics<'_>,
    ) -> Result<String, Error> {
        let mut traversal = TraversalContext::new(doc.attributes());
        let mut visitor = PdfVisitor::new(self, assets, config, doc, diagnostics.reborrow())
            .with_preparation(preparation, &traversal);
        if preparation.has_index_terms {
            heading_index::visit_terms(doc, |traversal, term| {
                visitor.register_heading_index_term(traversal, term)
            })?;
        }
        if preparation.has_tables {
            write_table_strokes(&mut visitor.writer, config.theme);
        }
        if preparation.has_unbreakable_blocks {
            visitor.writer.write_raw_markup(UNBREAKABLE_HELPER);
        }
        if preparation.has_autofit_blocks {
            write_autofit_helper(&mut visitor.writer, config.theme);
        }
        if preparation.needs_admonition_label_helper {
            write_admonition_image_helper(&mut visitor.writer, config.theme);
        }
        DocumentVisitor::visit_document(&mut visitor, &mut traversal, doc)?;
        let mut source = preamble::prepend(visitor.writer, config.theme, config.emit_options);
        source.truncate(source.trim_end_matches('\n').len());
        source.push('\n');
        Ok(source)
    }

    fn load_theme(&self, diagnostics: &mut Diagnostics<'_>) -> Result<LoadedTheme, Error> {
        let yaml = self
            .pdf_options
            .theme
            .as_deref()
            .map(read_theme_file)
            .transpose()?;
        let path = self
            .pdf_options
            .theme
            .as_deref()
            .unwrap_or_else(|| Path::new("bundled Asciidoctor default"));
        match self.pdf_options.theme_format {
            ThemeFormat::Acdc => yaml.map_or_else(
                || Ok(LoadedTheme::default()),
                |yaml| {
                    Theme::from_yaml_str(&yaml)
                        .map(LoadedTheme::from)
                        .map_err(|source| Error::ThemeParse {
                            path: path.to_path_buf(),
                            source,
                        })
                },
            ),
            ThemeFormat::Asciidoctor => {
                let converted = acdc_pdf_theme::asciidoctor::from_yaml_str(
                    yaml.as_deref().unwrap_or("extends: default\n"),
                )
                .map_err(|source| Error::ThemeParse {
                    path: path.to_path_buf(),
                    source,
                })?;
                for warning in converted.warnings {
                    diagnostics.warn_with_advice(
                        format!("PDF theme {}: {}: {}", path.display(), warning.key, warning.message),
                        "See the Asciidoctor PDF theme compatibility map for supported settings and rendering differences.",
                    );
                }
                Ok(LoadedTheme::from(converted.theme))
            }
        }
    }

    fn toc_placement<'a>(&self, toc: &'a TocConfig) -> &'a str {
        if toc.placement() == "none" && self.pdf_options.toc {
            "auto"
        } else {
            toc.placement()
        }
    }

    fn page_numbering_plan(&self, doc: DocumentRef<'_>, theme: &Theme) -> PageNumberingPlan {
        let attributes = self.document_attributes();
        let has_title_page = doc.header().is_some()
            && (attributes.get("title-page").is_some()
                || matches!(
                    attributes.get("doctype"),
                    Some(value) if value.as_str() == Some("book")
                )
                || self.options.doctype() == acdc_converters_core::Doctype::Book);
        let toc = TocConfig::resolve(None, &TraversalContext::new(attributes));
        PageNumberingPlan::new(
            theme.page_numbering_start_at,
            has_title_page,
            has_automatic_toc(doc, self.toc_placement(&toc)),
        )
    }

    fn emit_options(
        &self,
        doc: DocumentRef<'_>,
        logo: Option<String>,
        font_dirs: &[PathBuf],
        theme: &LoadedTheme,
        diagnostics: &mut Diagnostics<'_>,
    ) -> EmitOptions {
        let metadata = document_metadata(doc);
        let page_header_title = self
            .pdf_options
            .title
            .clone()
            .or_else(|| metadata.title.clone());
        let page_setup = self.page_setup(doc, theme, diagnostics);
        EmitOptions {
            metadata,
            locale: document_locale(doc, diagnostics),
            page: page_setup.page,
            page_layout: page_setup.layout,
            page_margin: page_setup.margin_override(),
            plain: self.pdf_options.plain,
            brand_fonts: !font_dirs.is_empty(),
            page_header_title,
            logo,
            watermark: self.pdf_options.watermark.clone(),
            watermark_timestamp: self.pdf_options.watermark_timestamp.clone(),
        }
    }

    fn page_size(
        &self,
        doc: DocumentRef<'_>,
        theme: &LoadedTheme,
        diagnostics: &mut Diagnostics<'_>,
    ) -> PageSize {
        if let Some(page) = self.pdf_options.page {
            return page;
        }
        let Some(value) = document_attribute_text(doc.attributes().get("pdf-page-size")) else {
            return theme.page.unwrap_or(PageSize::A4);
        };
        if let Some(page) = parse_page_size(value) {
            page
        } else {
            diagnostics.warn_with_advice(
                format!("unsupported or invalid PDF page size '{value}', using A4"),
                "Use a supported name or two positive dimensions, such as `:pdf-page-size: 8.5in x 11in`.",
            );
            PageSize::A4
        }
    }

    fn page_margin(
        &self,
        doc: DocumentRef<'_>,
        theme: &LoadedTheme,
        diagnostics: &mut Diagnostics<'_>,
    ) -> Option<PageMargins> {
        if let Some(margin) = self.pdf_options.page_margin {
            return Some(margin);
        }
        let Some(value) = document_attribute_text(doc.attributes().get("pdf-page-margin")) else {
            return theme.margin;
        };
        if value.trim().is_empty() {
            return None;
        }
        if let Some(margin) = parse_page_margin(value) {
            Some(margin)
        } else {
            diagnostics.warn_with_advice(
                format!("invalid PDF page margin '{value}', using theme margins"),
                "Use one to four non-negative measurements, such as `:pdf-page-margin: [1in, 0.75in, 1in, 0.75in]`.",
            );
            None
        }
    }

    fn page_setup(
        &self,
        doc: DocumentRef<'_>,
        theme: &LoadedTheme,
        diagnostics: &mut Diagnostics<'_>,
    ) -> PageSetup {
        let page = self.page_size(doc, theme, diagnostics);
        let page_layout = self.page_layout(doc, theme, diagnostics);
        let theme_setup = theme
            .margin
            .and_then(|margin| PageSetup::with_margin(page, page_layout, margin))
            .unwrap_or_else(|| PageSetup::with_theme_margin(page, page_layout));
        let Some(page_margin) = self.page_margin(doc, theme, diagnostics) else {
            return theme_setup;
        };
        if let Some(page_setup) = PageSetup::with_margin(page, page_layout, page_margin) {
            return page_setup;
        }
        diagnostics.warn_with_advice(
            "PDF page margins do not fit the selected page, using theme margins",
            "Reduce `:pdf-page-margin:` or select a larger `:pdf-page-size:`.",
        );
        theme_setup
    }

    fn page_layout(
        &self,
        doc: DocumentRef<'_>,
        theme: &LoadedTheme,
        diagnostics: &mut Diagnostics<'_>,
    ) -> PageOrientation {
        if let Some(layout) = self.pdf_options.page_layout {
            return layout;
        }
        let Some(value) = document_attribute_text(doc.attributes().get("pdf-page-layout")) else {
            return theme.layout.unwrap_or(PageOrientation::Portrait);
        };
        match value.to_ascii_lowercase().as_str() {
            "landscape" => PageOrientation::Landscape,
            "portrait" => PageOrientation::Portrait,
            other => {
                diagnostics.warn_with_advice(
                    format!("unsupported PDF page layout '{other}', using portrait"),
                    "Use `--page-layout` or `:pdf-page-layout:` with `portrait` or `landscape`.",
                );
                PageOrientation::Portrait
            }
        }
    }

    fn image_validation(
        &self,
        mut config: ResolveConfig,
        previous: Option<&ValidatedImages>,
    ) -> ResolveConfig {
        if let Some(validated) = previous {
            config = config.with_validated_images(validated);
        }
        if let Some(batch) = &self.image_batch {
            config = config.with_image_batch(batch);
        }
        config
    }

    fn document_images(
        &self,
        doc: DocumentRef<'_>,
        source_file: Option<&Path>,
        spool_dir: &Path,
        previous: Option<&ValidatedImages>,
    ) -> ResolveConfig {
        let base_dir = base_dir_for_source(source_file);
        let source_policy = image_source_policy(
            self.options.safe_mode(),
            doc.attributes().contains("allow-uri-read"),
        );
        let config = ResolveConfig::new(base_dir, spool_dir).with_source_policy(source_policy);
        let config = self.image_validation(config, previous);
        if let Some(count) = self.pdf_options.remote_image_concurrency {
            config.with_remote_concurrency(count)
        } else {
            config
        }
    }

    fn report_unsupported_font_icons(
        icons: &[UnsupportedFontIcon],
        diagnostics: &mut Diagnostics<'_>,
    ) {
        for icon in icons {
            warn_with_advice_at(
                diagnostics,
                Some(&icon.location),
                format!(
                    "{} is not a valid icon name in the built-in icon set",
                    icon.name
                ),
                "The PDF will use the icon's alternative text. Use a supported built-in icon or switch to image icon mode and provide the icon file.",
            );
        }
    }

    fn report_image_failures(
        &self,
        preparation: &PdfPreparation<'_>,
        failures: Vec<ResolveFailure>,
        diagnostics: &mut Diagnostics<'_>,
    ) -> Result<(), Error> {
        if failures.is_empty() {
            return Ok(());
        }
        if self.pdf_options.strict_assets {
            return self.report_asset_failures(
                "image",
                "render fallback text for that image",
                failures,
                diagnostics,
            );
        }

        for failure in &failures {
            if let Some(location) = preparation
                .ordinary_image_locations
                .get(failure.url.as_str())
            {
                warn_with_advice_at(
                    diagnostics,
                    Some(location),
                    format!(
                        "image {} could not be embedded: {}",
                        asset_label(&failure.url),
                        failure.error
                    ),
                    "The PDF will render fallback text for that image.",
                );
            }
        }
        if preparation.image_icons.is_empty() {
            return Ok(());
        }
        let failures_by_url = failures
            .iter()
            .map(|failure| (failure.url.as_str(), &failure.error))
            .collect::<HashMap<_, _>>();
        for icon in &preparation.image_icons {
            if let Some(error) = failures_by_url.get(icon.source.as_str()) {
                warn_with_advice_at(
                    diagnostics,
                    Some(&icon.location),
                    format!(
                        "image icon for '{}' not found or not readable at {}: {error}",
                        icon.target,
                        asset_label(&icon.source)
                    ),
                    format!("The PDF will render [{}] instead.", icon.target),
                );
            }
        }
        Ok(())
    }

    fn resolve_logo(
        &self,
        assets: &mut ImageMap,
        spool_dir: &Path,
        previous: Option<&ValidatedImages>,
        diagnostics: &mut Diagnostics<'_>,
    ) -> Result<Option<String>, Error> {
        let Some(logo_path) = &self.pdf_options.logo else {
            return Ok(None);
        };
        let url = logo_path.to_string_lossy();
        // The logo is an explicit converter option rather than a document
        // reference, so safe mode does not block it.
        let config = ResolveConfig::new(
            std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
            spool_dir,
        );
        let config = self.image_validation(config, previous);
        let mut resolved = resolve(&[url.as_ref()], &config);
        if let Some(image) = resolved.assets.get(url.as_ref()) {
            let virtual_path = image.virtual_path.clone();
            assets.extend(resolved.assets);
            return Ok(Some(virtual_path));
        }

        if resolved.failures.is_empty() {
            resolved.failures.push(ResolveFailure {
                url: url.into_owned(),
                error: ImageError::UnknownFormat,
            });
        }
        self.report_asset_failures(
            "logo",
            "omit the header logo",
            resolved.failures,
            diagnostics,
        )?;
        Ok(None)
    }

    fn report_asset_failures(
        &self,
        kind: &str,
        fallback: &str,
        failures: Vec<ResolveFailure>,
        diagnostics: &mut Diagnostics<'_>,
    ) -> Result<(), Error> {
        if failures.is_empty() {
            return Ok(());
        }
        if self.pdf_options.strict_assets {
            let details = failures
                .iter()
                .map(|failure| format!("  {}: {}", asset_label(&failure.url), failure.error))
                .collect::<Vec<_>>()
                .join("\n");
            return Err(Error::AssetResolution(format!(
                "failed to resolve {} {kind}(s):\n{details}",
                failures.len(),
            )));
        }
        for failure in failures {
            diagnostics.warn_with_advice(
                format!(
                    "{kind} {} could not be embedded: {}",
                    asset_label(&failure.url),
                    failure.error
                ),
                format!("The PDF will {fallback}."),
            );
        }
        Ok(())
    }

    fn write_debug_typst(&self, typst: &str) -> Result<(), Error> {
        let Some(path) = &self.pdf_options.emit_typst else {
            return Ok(());
        };
        write(path, typst).map_err(|source| Error::TypstWrite {
            path: path.clone(),
            source,
        })
    }
}

fn parse_page_size(value: &str) -> Option<PageSize> {
    match value.trim().to_ascii_lowercase().as_str() {
        "a3" => Some(PageSize::A3),
        "a4" => Some(PageSize::A4),
        "a5" => Some(PageSize::A5),
        "executive" | "us-executive" => Some(PageSize::Executive),
        "legal" | "us-legal" => Some(PageSize::Legal),
        "letter" | "us-letter" => Some(PageSize::Letter),
        "tabloid" | "us-tabloid" => Some(PageSize::Tabloid),
        _ => parse_custom_page_size(value),
    }
}

fn parse_custom_page_size(value: &str) -> Option<PageSize> {
    let value = value.trim();
    let dimensions = if let Some(inner) = value
        .strip_prefix('[')
        .and_then(|inner| inner.strip_suffix(']'))
    {
        let mut parts = inner.split(',');
        let dimensions = (parts.next(), parts.next());
        if parts.next().is_some() {
            return None;
        }
        dimensions
    } else if let Some((width, height)) = value.split_once('x') {
        if height.contains('x') {
            return None;
        }
        (Some(width), Some(height))
    } else {
        return None;
    };
    let (Some(width), Some(height)) = dimensions else {
        return None;
    };
    PageSize::try_custom(
        parse_measurement_points(width)?,
        parse_measurement_points(height)?,
    )
    .ok()
}

fn parse_page_margin(value: &str) -> Option<PageMargins> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    let measurements = if let Some(inner) = value
        .strip_prefix('[')
        .and_then(|inner| inner.strip_suffix(']'))
    {
        inner.split(',').collect::<Vec<_>>()
    } else if value.starts_with('[') || value.ends_with(']') {
        return None;
    } else {
        vec![value]
    };
    let points = measurements
        .into_iter()
        .map(parse_measurement_points)
        .collect::<Option<Vec<_>>>()?;
    let (top, right, bottom, left) = match points.as_slice() {
        [all] => (*all, *all, *all, *all),
        [vertical, horizontal] => (*vertical, *horizontal, *vertical, *horizontal),
        [top, horizontal, bottom] => (*top, *horizontal, *bottom, *horizontal),
        [top, right, bottom, left] => (*top, *right, *bottom, *left),
        _ => return None,
    };
    PageMargins::try_new(top, right, bottom, left).ok()
}

fn parse_measurement_points(value: &str) -> Option<f64> {
    let value = value.trim();
    let (number, factor) = [
        ("in", 72.0),
        ("cm", 72.0 / 2.54),
        ("mm", 72.0 / 25.4),
        ("pt", 1.0),
        ("px", 0.75),
        ("pc", 12.0),
    ]
    .into_iter()
    .find_map(|(unit, factor)| value.strip_suffix(unit).map(|number| (number, factor)))
    .unwrap_or((value, 1.0));
    if number.is_empty()
        || !number.bytes().any(|byte| byte.is_ascii_digit())
        || number.bytes().filter(|byte| *byte == b'.').count() > 1
        || !number
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'.')
    {
        return None;
    }
    number
        .parse::<f64>()
        .ok()
        .map(|points| points * factor)
        .filter(|points| points.is_finite())
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "validated theme dimensions are clamped before conversion"
)]
fn code_wrap_columns(
    theme: &Theme,
    page: PageSize,
    page_layout: PageOrientation,
    page_margin: Option<PageMargins>,
) -> usize {
    const CM_TO_PT: f64 = 72.0 / 2.54;
    const MONOSPACE_CELL_WIDTH_EM: f64 = 0.6;

    let page_width_pt = page.width_points(page_layout);
    let horizontal_margin_pt = page_margin
        .map_or(2.0 * theme.spacing.margin_x_cm * CM_TO_PT, |margin| {
            margin.left_points() + margin.right_points()
        });
    let content_width_pt = page_width_pt - horizontal_margin_pt - 2.0 * theme.spacing.code_pad_pt;
    let cell_width_pt =
        theme.typography.body_size_pt * theme.typography.code_size_em * MONOSPACE_CELL_WIDTH_EM;
    (content_width_pt / cell_width_pt)
        .floor()
        .clamp(20.0, 160.0) as usize
}

fn write_table_strokes(writer: &mut Writer, theme: &Theme) {
    let table = &theme.table;
    writer.write_raw_markup("#let _acdc_table_color = rgb(");
    writer.write_string_literal(&table.border_color);
    writer.write_raw_markup(")\n");
    let _ = writeln!(
        writer,
        "#let _acdc_border = {}pt + _acdc_table_color
#let _acdc_divider = {}pt + _acdc_table_color
#let _acdc_header_border = (rest: _acdc_border, bottom: _acdc_divider)
#let _acdc_after_header = (rest: _acdc_border, top: _acdc_divider)
#let _acdc_cell = table.cell.with(stroke: _acdc_border)",
        table.border_width_pt, table.header_divider_width_pt,
    );
}

fn write_autofit_helper(writer: &mut Writer, theme: &Theme) {
    let code_measure_size = theme.typography.code_size_em / TYPST_RAW_SIZE_EM;
    let minimum_scale = theme.typography.code_min_size_em / theme.typography.code_size_em;
    let code_padding = 2.0 * theme.spacing.code_pad_pt;
    let _ = writeln!(
        writer,
        r#"#let _acdc_autofit_code(source, body, language: none, extra-width: 0em) = layout(size => {{
  let available = calc.max(0pt, size.width - {code_padding}pt)
  let decoration-width = measure(h(extra-width)).width
  let widest = source.split("\n").map(line => {{
    let code = if language == none {{ raw(line) }} else {{ raw(line, lang: language) }}
    measure(text(size: {code_measure_size}em, code)).width + decoration-width
  }}).fold(0pt, calc.max)
  let scale = if widest > available {{ available / widest }} else {{ 1.0 }}
  text(size: calc.max({minimum_scale}, scale) * 1em, body)
}})
"#,
    );
}

fn write_admonition_image_helper(writer: &mut Writer, theme: &Theme) {
    let spacing = &theme.spacing;
    let _ = write!(
        writer,
        "#let _acdc_image_callout(label, body) = pad(left: {}pt, block(width: 100%, inset: (x: {}pt, y: 4pt), grid(columns: (auto, 1fr), column-gutter: {}pt, align: (x, _) => if x == 0 {{ center + horizon }} else {{ left + top }}, label, grid.cell(stroke: (left: {}pt + rgb(",
        spacing.callout_indent_pt,
        spacing.callout_pad_x_pt,
        spacing.callout_pad_x_pt,
        spacing.border_pt,
    );
    writer.write_string_literal(&theme.palette.border);
    let _ = writeln!(
        writer,
        ")), inset: (left: {}pt), body))))",
        spacing.callout_pad_x_pt,
    );
}

fn read_theme_file(path: &Path) -> Result<String, Error> {
    let file = File::open(path).map_err(|source| Error::ThemeRead {
        path: path.to_path_buf(),
        source,
    })?;
    let metadata = file.metadata().map_err(|source| Error::ThemeRead {
        path: path.to_path_buf(),
        source,
    })?;
    let read_limit = u64::try_from(MAX_THEME_FILE_BYTES).unwrap_or(u64::MAX);
    if metadata.len() > read_limit {
        return Err(Error::ThemeTooLarge {
            path: path.to_path_buf(),
            limit: MAX_THEME_FILE_BYTES,
            actual: Some(metadata.len()),
        });
    }

    let mut yaml = String::new();
    file.take(read_limit.saturating_add(1))
        .read_to_string(&mut yaml)
        .map_err(|source| Error::ThemeRead {
            path: path.to_path_buf(),
            source,
        })?;
    if yaml.len() > MAX_THEME_FILE_BYTES {
        return Err(Error::ThemeTooLarge {
            path: path.to_path_buf(),
            limit: MAX_THEME_FILE_BYTES,
            actual: None,
        });
    }
    Ok(yaml)
}

struct RenderedPdf {
    pdf: Vec<u8>,
    resolved_document_image_count: usize,
    timings: PdfTimings,
}

struct PdfTimings {
    assets: Duration,
    emit: Duration,
    render: Duration,
}

impl PdfTimings {
    fn write_report(&self, resolved_document_image_count: usize, units: TimingFormat) {
        eprintln!(
            "  Resolved {resolved_document_image_count} document PDF image(s) in {}",
            units.format(self.assets)
        );
        eprintln!("  Emitted Typst markup in {}", units.format(self.emit));
        eprintln!("  Rendered PDF in {}", units.format(self.render));
    }
}

fn image_source_policy(safe_mode: SafeMode, allow_uri_read: bool) -> SourcePolicy {
    match safe_mode {
        SafeMode::Unsafe => SourcePolicy::Unrestricted,
        SafeMode::Safe => SourcePolicy::Confined {
            allow_network: true,
        },
        SafeMode::Server => SourcePolicy::Confined {
            allow_network: allow_uri_read,
        },
        SafeMode::Secure => SourcePolicy::DenyAll,
    }
}

fn base_dir_for_source(source_file: Option<&Path>) -> PathBuf {
    source_file
        .and_then(Path::parent)
        .filter(|parent| !parent.as_os_str().is_empty())
        .map_or_else(
            || std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
            Path::to_path_buf,
        )
}

fn document_metadata(doc: DocumentRef<'_>) -> DocumentMetadata {
    let title = doc
        .header()
        .and_then(|header| {
            let transform = InlineTextTransform::default().decode_char_refs(true);
            let mut title = header
                .title()
                .map_or_else(String::new, |title| transform.content_to_string(title));
            if let Some(subtitle) = header.subtitle() {
                let subtitle = transform.content_to_string(subtitle);
                if !subtitle.is_empty() {
                    title.push_str(": ");
                    title.push_str(&subtitle);
                }
            }
            (!title.is_empty()).then_some(title)
        })
        .or_else(|| {
            document_attribute_text(doc.attributes().get("untitled-label")).map(str::to_owned)
        });
    let mut authors = doc
        .header()
        .into_iter()
        .flat_map(acdc_parser::ast::HeaderRef::authors)
        .map(author_name)
        .collect::<Vec<_>>();
    if authors.is_empty()
        && let Some(author) = ["authors", "author"]
            .into_iter()
            .find_map(|name| document_attribute_text(doc.attributes().get(name)))
    {
        authors.push(author.to_owned());
    }

    DocumentMetadata {
        title,
        authors,
        description: metadata_attribute(doc.attributes(), "subject"),
        keywords: metadata_attribute(doc.attributes(), "keywords"),
    }
}

fn document_locale(doc: DocumentRef<'_>, diagnostics: &mut Diagnostics<'_>) -> DocumentLocale {
    let Some(value) = document_attribute_text(doc.attributes().get("lang")) else {
        return DocumentLocale::default();
    };
    if value.is_empty() {
        return DocumentLocale::default();
    }
    let error = match parse_document_locale(value) {
        Ok(locale) => return locale,
        Err(error) => error,
    };

    diagnostics.warn_with_advice(
        format!("{error}; using English for PDF text"),
        "Set `:lang:` to a two- or three-letter language code, optionally followed by `-` or `_` and a two-letter region, for example `pt-BR`.",
    );
    DocumentLocale::default()
}

fn parse_document_locale(value: &str) -> Result<DocumentLocale, TypstError> {
    let (language, region) = value
        .split_once(['-', '_'])
        .map_or((value, None), |(language, region)| (language, Some(region)));
    DocumentLocale::try_from_codes(language, region)
}

fn metadata_attribute(attributes: DocumentAttributesRef<'_>, name: &str) -> Option<String> {
    document_attribute_text(attributes.get(name)).map(str::to_owned)
}

fn has_automatic_toc(doc: DocumentRef<'_>, placement: &str) -> bool {
    doc.toc_entries().next().is_some()
        && matches!(placement, "auto" | "left" | "right" | "top" | "bottom")
}

fn named_destinations<'doc>(
    document: DocumentRef<'doc>,
    auxiliary_ids: &HashSet<&'doc str>,
) -> Vec<NamedDestination> {
    // Public PDF names use AsciiDoc IDs, not the encoded labels used by Typst.
    // The renderer omits catalog entries whose labels were not actually emitted.
    // Caller-built document titles may have an ID without a reference catalog entry.
    let header_id = document
        .header()
        .and_then(acdc_parser::ast::HeaderRef::primary_anchor)
        .map(acdc_parser::ast::AnchorRef::id);
    let mut ids = document
        .references()
        .iter()
        .map(|(id, _)| id)
        .chain(header_id)
        .chain(auxiliary_ids.iter().copied())
        .collect::<Vec<_>>();
    ids.sort_unstable();
    ids.dedup();
    ids.into_iter()
        .map(|id| NamedDestination::new(encode_label(id), id))
        .collect()
}

fn collect_pdf_preparation(doc: DocumentRef<'_>) -> PdfPreparation<'_> {
    let mut preparation = PdfPreparation::default();
    let Ok(()) = heading_index::visit_terms(doc, |_, _| {
        preparation.has_index_terms = true;
        Ok::<(), Infallible>(())
    });
    let document = doc;
    let mut traversal = TraversalContext::new(document.attributes());
    if let Some(header) = document.header() {
        for content in header.title().into_iter().chain(header.subtitle()) {
            collect_content_preparation(content, &traversal, &mut preparation, true);
        }
    }
    let mut visitor = PreparationVisitor { preparation };
    let Ok(()) = traversal.visit_blocks(&mut visitor, document.blocks());
    visitor.preparation
}

#[derive(Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "Independent document features select emitted helpers"
)]
struct PdfPreparation<'doc> {
    image_urls: BTreeSet<Cow<'doc, str>>,
    ordinary_image_locations: BTreeMap<Cow<'doc, str>, Location>,
    image_icons: Vec<ImageIconReference>,
    unsupported_font_icons: Vec<UnsupportedFontIcon>,
    has_index_terms: bool,
    has_page_breaks: bool,
    has_tables: bool,
    has_repeatable_labels: bool,
    has_unbreakable_blocks: bool,
    has_autofit_blocks: bool,
    needs_admonition_label_helper: bool,
    // Heading anchors are PDF destinations even though they have no reference text.
    auxiliary_ids: HashSet<&'doc str>,
    populated_index_sections: HashSet<SectionKey<'doc>>,
}

struct ImageIconReference {
    source: String,
    target: String,
    location: Location,
}

struct UnsupportedFontIcon {
    name: String,
    location: Location,
}

// A data URI can contain megabytes of base64. Use the spelling already
// present in the document for both the preparation pass and the emitter.
fn image_source(source: SourceRef<'_>) -> Cow<'_, str> {
    match source.kind() {
        SourceKind::Path(path) => path.to_string_lossy(),
        SourceKind::Name(text) | SourceKind::Url(text) => Cow::Borrowed(text),
        _ => Cow::Owned(source.to_string()),
    }
}

fn is_data_uri(target: &str) -> bool {
    target
        .get(..5)
        .is_some_and(|s| s.eq_ignore_ascii_case("data:"))
}

// Show the reason an embedded image failed without printing its payload.
fn asset_label(target: &str) -> &str {
    if is_data_uri(target) {
        "<data URI>"
    } else {
        target
    }
}

fn image_alt(source: SourceRef<'_>, alt: Option<ContentRef<'_>>) -> String {
    // Embedded images have no filename to use as their default label.
    if alt.is_none() && is_data_uri(&image_source(source)) {
        return "image".to_owned();
    }
    acdc_converters_core::media::image_alt_from_content(source, alt)
}

fn image_target<'doc>(target: Cow<'doc, str>, traversal: &TraversalContext<'_>) -> Cow<'doc, str> {
    // An absolute data URI ignores imagesdir. Only literal spaces require
    // rewriting. Delegate all other targets to the common URI resolver.
    if is_data_uri(&target) && !target.contains(' ') {
        target
    } else {
        Cow::Owned(resolve_target(&target, traversal))
    }
}

impl<'doc> PdfPreparation<'doc> {
    fn insert_image(&mut self, source: Cow<'doc, str>, location: LocationRef<'_>) {
        self.image_urls.insert(source.clone());
        self.ordinary_image_locations
            .entry(source)
            .or_insert_with(|| Location::from(location));
    }

    fn insert_image_icon(
        &mut self,
        source: String,
        target: acdc_parser::ast::SourceRef<'_>,
        location: LocationRef<'_>,
    ) {
        self.insert_named_image_icon(source, target.to_string(), location);
    }

    fn insert_named_image_icon(
        &mut self,
        source: String,
        target: String,
        location: LocationRef<'_>,
    ) {
        self.image_urls.insert(Cow::Owned(source.clone()));
        self.image_icons.push(ImageIconReference {
            source,
            target,
            location: location.into(),
        });
    }
}

struct PreparationVisitor<'doc> {
    preparation: PdfPreparation<'doc>,
}

impl<'doc> PreparationVisitor<'doc> {
    fn collect_section(
        &mut self,
        traversal: &mut TraversalContext<'doc>,
        section: SectionRef<'doc>,
    ) -> Result<(), Infallible> {
        let is_index = section.kind() == SectionKind::Index;
        if let Some(title) = section.title() {
            // An omitted index heading cannot provide a Typst destination.
            let rendered = !is_index
                || (self.preparation.has_index_terms
                    && !section.metadata().options().contains("notitle"));
            collect_content_preparation(title, traversal, &mut self.preparation, rendered);
        }
        if !is_index {
            return traversal.visit_blocks(self, section.blocks());
        }
        if self.preparation.has_index_terms {
            self.preparation
                .populated_index_sections
                .insert(SectionKey::of(section));
        }
        Ok(())
    }

    fn collect_description_list(
        &mut self,
        traversal: &mut TraversalContext<'doc>,
        list: acdc_parser::ast::DescriptionListRef<'doc>,
    ) -> Result<(), Infallible> {
        for item in list.items() {
            for term in item.terms() {
                collect_inline_preparation(term.content(), traversal, &mut self.preparation);
            }
            if let Some(definition) = item.definition() {
                if let Some(principal) = definition.principal() {
                    collect_inline_preparation(principal, traversal, &mut self.preparation);
                }
                traversal.visit_blocks(self, definition.blocks())?;
            }
        }
        Ok(())
    }
}

impl<'doc> BlockVisitor<'doc> for PreparationVisitor<'doc> {
    type Error = Infallible;

    fn before_block(
        &mut self,
        traversal: &mut TraversalContext<'doc>,
        block: BlockRef<'doc>,
    ) -> Result<(), Self::Error> {
        let preparation = &mut self.preparation;
        match block.kind() {
            BlockKind::Paragraph(paragraph) => {
                preparation.has_unbreakable_blocks |= is_unbreakable_paragraph(paragraph);
                preparation.has_autofit_blocks |=
                    matches!(
                        paragraph.metadata().style(),
                        Some("listing" | "literal" | "source")
                    ) && has_autofit_option(paragraph.metadata().options().iter(), traversal);
                collect_metadata_preparation(
                    paragraph.metadata().attributes(),
                    traversal,
                    preparation,
                );
            }
            BlockKind::DescriptionList(_) | BlockKind::CalloutList(_) => {
                collect_optional_preparation(block.metadata().title(), traversal, preparation);
            }
            BlockKind::Admonition(admonition) => {
                collect_admonition_preparation(admonition, traversal, preparation);
            }
            BlockKind::Image(image) => {
                collect_optional_preparation(image.metadata().title(), traversal, preparation);
                collect_optional_preparation(image.alt(), traversal, preparation);
                preparation.insert_image(
                    image_target(image_source(image.source()), traversal),
                    image.location(),
                );
            }
            BlockKind::Audio(audio) => {
                collect_optional_preparation(audio.metadata().title(), traversal, preparation);
            }
            BlockKind::Video(video) => {
                collect_optional_preparation(video.metadata().title(), traversal, preparation);
                if let Some(AttributeValueRef::Text(poster)) =
                    video.metadata().attributes().get("poster")
                    && !poster.is_empty()
                    && !matches!(poster, "youtube" | "vimeo")
                {
                    preparation.insert_image(
                        Cow::Owned(resolve_target(poster, traversal)),
                        video.location(),
                    );
                }
            }
            BlockKind::DelimitedExample(_)
            | BlockKind::DelimitedOpen(_)
            | BlockKind::DelimitedQuote(_)
            | BlockKind::DelimitedSidebar(_)
            | BlockKind::DelimitedTable(_)
            | BlockKind::DelimitedListing(_)
            | BlockKind::DelimitedLiteral(_)
            | BlockKind::DelimitedComment(_)
            | BlockKind::DelimitedPassthrough(_)
            | BlockKind::DelimitedVerse(_)
            | BlockKind::DelimitedStem(_) => {
                preparation.has_unbreakable_blocks |= is_unbreakable_delimited_block(block);
                let metadata = block.metadata();
                preparation.has_autofit_blocks |=
                    matches!(
                        block.kind(),
                        BlockKind::DelimitedListing(_) | BlockKind::DelimitedLiteral(_)
                    ) && has_autofit_option(metadata.options().iter(), traversal);
                collect_optional_preparation(metadata.title(), traversal, preparation);
                collect_metadata_preparation(metadata.attributes(), traversal, preparation);
                let content = if let BlockKind::DelimitedListing(listing) = block.kind() {
                    Some(listing.content())
                } else if let BlockKind::DelimitedLiteral(literal) = block.kind() {
                    Some(literal.content())
                } else {
                    None
                };
                if let Some(content) = content {
                    acdc_converters_core::index::visit_index_inlines(
                        content.inlines(),
                        &mut |term, _| {
                            collect_index_term_preparation(term, traversal, preparation);
                            Ok::<(), Self::Error>(())
                        },
                    )?;
                }
            }
            BlockKind::TableOfContents(_) | BlockKind::PageBreak(_) => {
                preparation.has_page_breaks = true;
            }
            BlockKind::DocumentAttribute(attribute) => {
                preparation.has_page_breaks |= matches!(attribute.name(), "toc" | "toc-placement");
            }
            BlockKind::DiscreteHeading(_)
            | BlockKind::ThematicBreak(_)
            | BlockKind::UnorderedList(_)
            | BlockKind::OrderedList(_)
            | BlockKind::Section(_)
            | BlockKind::Comment(_)
            | _ => {}
        }
        Ok(())
    }

    fn visit_block(
        &mut self,
        traversal: &mut TraversalContext<'doc>,
        block: BlockRef<'doc>,
    ) -> Result<(), Self::Error> {
        let metadata = block.metadata();
        match block.kind() {
            BlockKind::Section(section) => self.collect_section(traversal, section)?,
            BlockKind::Paragraph(paragraph) => {
                collect_optional_preparation(metadata.title(), traversal, &mut self.preparation);
                collect_inline_preparation(paragraph.content(), traversal, &mut self.preparation);
            }
            BlockKind::DelimitedExample(block) => traversal.visit_blocks(self, block.blocks())?,
            BlockKind::DelimitedOpen(block) => traversal.visit_blocks(self, block.blocks())?,
            BlockKind::DelimitedQuote(block) => traversal.visit_blocks(self, block.blocks())?,
            BlockKind::DelimitedSidebar(block) => traversal.visit_blocks(self, block.blocks())?,
            BlockKind::Admonition(block) => traversal.visit_blocks(self, block.blocks())?,
            BlockKind::DelimitedTable(table) => {
                self.preparation.has_tables = true;
                self.preparation.has_repeatable_labels |=
                    table.header().is_some_and(header_may_have_labels);
                for row in table
                    .header()
                    .into_iter()
                    .chain(table.rows())
                    .chain(table.footer())
                {
                    let mut columns = table.columns();
                    for cell in row.cells() {
                        let column_style = columns.next().map_or(
                            acdc_parser::ColumnStyle::Default,
                            acdc_parser::ast::ColumnFormatRef::style,
                        );
                        let style = cell.style().unwrap_or(column_style);
                        if style == acdc_parser::ColumnStyle::AsciiDoc {
                            traversal.with_table_cell(cell, |context| {
                                context.visit_blocks(self, cell.blocks())
                            })?;
                        } else {
                            traversal.visit_blocks(self, cell.blocks())?;
                        }
                    }
                }
            }
            BlockKind::OrderedList(list) => {
                collect_optional_preparation(metadata.title(), traversal, &mut self.preparation);
                for item in list.items() {
                    collect_inline_preparation(item.principal(), traversal, &mut self.preparation);
                    traversal.visit_blocks(self, item.blocks())?;
                }
            }
            BlockKind::UnorderedList(list) => {
                collect_optional_preparation(metadata.title(), traversal, &mut self.preparation);
                for item in list.items() {
                    collect_inline_preparation(item.principal(), traversal, &mut self.preparation);
                    traversal.visit_blocks(self, item.blocks())?;
                }
            }
            BlockKind::DescriptionList(list) => {
                self.collect_description_list(traversal, list)?;
            }
            BlockKind::CalloutList(list) => {
                for item in list.items() {
                    collect_inline_preparation(item.principal(), traversal, &mut self.preparation);
                    traversal.visit_blocks(self, item.blocks())?;
                }
            }
            BlockKind::DiscreteHeading(header) => {
                if let Some(title) = header.title() {
                    collect_content_preparation(title, traversal, &mut self.preparation, true);
                }
            }
            BlockKind::TableOfContents(_)
            | BlockKind::DocumentAttribute(_)
            | BlockKind::ThematicBreak(_)
            | BlockKind::PageBreak(_)
            | BlockKind::Image(_)
            | BlockKind::Audio(_)
            | BlockKind::Video(_)
            | BlockKind::Comment(_)
            | BlockKind::DelimitedComment(_)
            | BlockKind::DelimitedListing(_)
            | BlockKind::DelimitedLiteral(_)
            | BlockKind::DelimitedPassthrough(_)
            | BlockKind::DelimitedVerse(_)
            | BlockKind::DelimitedStem(_)
            | _ => {}
        }
        Ok(())
    }
}

// Typst repeats header cells when a table crosses a page boundary. An
// ordinary text header cannot duplicate a label, so it needn't change
// how cross-references in the rest of the document are resolved.
fn header_may_have_labels(row: TableRowRef<'_>) -> bool {
    row.cells().any(|cell| {
        cell.blocks().any(|block| {
            let BlockKind::Paragraph(paragraph) = block.kind() else {
                return true;
            };
            let metadata = block.metadata();
            !metadata.attributes().is_empty()
                || metadata.anchors().next().is_some()
                || !paragraph.content().inlines().all(is_plain_text)
        })
    })
}

fn is_plain_text(node: InlineRef<'_>) -> bool {
    matches!(
        node.kind(),
        InlineKind::Plain(_)
            | InlineKind::Symbol(_)
            | InlineKind::CharacterReference(_)
            | InlineKind::StandaloneCurvedApostrophe(_)
    )
}

fn collect_admonition_preparation<'doc>(
    admonition: AdmonitionRef<'doc>,
    attributes: &TraversalContext<'_>,
    preparation: &mut PdfPreparation<'doc>,
) {
    preparation.has_unbreakable_blocks |= admonition.metadata().options().contains("unbreakable");
    preparation.needs_admonition_label_helper |= matches!(
        admonition.metadata().caption(),
        Some(CaptionRef::CustomContent(_))
    );
    if IconMode::from_attributes(attributes) != IconMode::Text
        && let Some(AttributeValueRef::Text(icon)) = admonition.metadata().attributes().get("icon")
        && !icon.is_empty()
    {
        preparation.needs_admonition_label_helper = true;
        preparation.insert_named_image_icon(
            admonition_icon_source(attributes, icon),
            icon.to_owned(),
            admonition
                .metadata()
                .location()
                .unwrap_or_else(|| admonition.location()),
        );
    }
    collect_optional_preparation(admonition.metadata().title(), attributes, preparation);
}

fn is_unbreakable_paragraph(paragraph: ParagraphRef<'_>) -> bool {
    paragraph.metadata().options().contains("unbreakable")
        && matches!(
            paragraph.metadata().style(),
            Some("example" | "listing" | "literal" | "quote" | "sidebar" | "source" | "verse")
        )
}

fn is_unbreakable_delimited_block(block: BlockRef<'_>) -> bool {
    block.metadata().options().contains("unbreakable")
        && matches!(
            block.kind(),
            BlockKind::DelimitedExample(_)
                | BlockKind::DelimitedListing(_)
                | BlockKind::DelimitedLiteral(_)
                | BlockKind::DelimitedOpen(_)
                | BlockKind::DelimitedQuote(_)
                | BlockKind::DelimitedSidebar(_)
                | BlockKind::DelimitedStem(_)
                | BlockKind::DelimitedTable(_)
                | BlockKind::DelimitedVerse(_)
        )
}

fn is_page_breakable_table(block: BlockRef<'_>) -> bool {
    matches!(block.kind(), BlockKind::DelimitedTable(table) if !table.metadata().options().contains("unbreakable"))
}

fn has_autofit_option<'a>(
    mut options: impl Iterator<Item = &'a str>,
    attributes: &TraversalContext<'_>,
) -> bool {
    options.any(|option| option == "autofit") || attributes.get("autofit-option").is_some()
}

fn collect_metadata_preparation<'doc>(
    metadata: AttributesRef<'doc>,
    attributes: &TraversalContext<'_>,
    preparation: &mut PdfPreparation<'doc>,
) {
    for name in ["caption", "attribution", "citetitle"] {
        if let Some(AttributeValueRef::Content(content)) = metadata.get(name) {
            collect_inline_preparation(content, attributes, preparation);
        }
    }
}

fn collect_optional_preparation<'doc>(
    content: Option<ContentRef<'doc>>,
    attributes: &TraversalContext<'_>,
    preparation: &mut PdfPreparation<'doc>,
) {
    if let Some(content) = content {
        collect_inline_preparation(content, attributes, preparation);
    }
}

fn collect_inline_preparation<'doc>(
    content: ContentRef<'doc>,
    attributes: &TraversalContext<'_>,
    preparation: &mut PdfPreparation<'doc>,
) {
    collect_content_preparation(content, attributes, preparation, false);
}

fn collect_content_preparation<'doc>(
    content: ContentRef<'doc>,
    attributes: &TraversalContext<'_>,
    preparation: &mut PdfPreparation<'doc>,
    in_heading: bool,
) {
    for node in content.inlines() {
        // Prepare display attributes before macro bodies to retain warning order.
        for field in node.content_fields().filter(|field| {
            matches!(
                field.role(),
                ContentRole::Alt
                    | ContentRole::Tooltip
                    | ContentRole::ButtonLabel
                    | ContentRole::KeyboardKey
                    | ContentRole::MenuTarget
                    | ContentRole::MenuItem
            )
        }) {
            collect_inline_preparation(field.content(), attributes, preparation);
        }
        match node.kind() {
            InlineKind::Image(image) => preparation.insert_image(
                image_target(image_source(image.source()), attributes),
                image.location(),
            ),
            InlineKind::Icon(icon) => match IconMode::from_attributes(attributes) {
                IconMode::Image => {
                    let source = if let Some(AttributeValueRef::Text(value)) =
                        icon.attributes().get("icon")
                    {
                        acdc_converters_core::icon::custom_image_source(attributes, value)
                    } else {
                        icon_image_source(attributes, icon.target())
                    };
                    preparation.insert_image_icon(source, icon.target(), icon.location());
                }
                IconMode::Font => {
                    let icon_name = icon.target().to_string();
                    if builtin_icon_glyph(&icon_name).is_none() {
                        preparation
                            .unsupported_font_icons
                            .push(UnsupportedFontIcon {
                                name: icon_name,
                                location: icon.location().into(),
                            });
                    }
                }
                IconMode::Text | _ => {}
            },
            InlineKind::Anchor(anchor) if in_heading => {
                preparation.auxiliary_ids.insert(anchor.id());
            }
            InlineKind::IndexTerm(_) => preparation.has_index_terms = true,
            InlineKind::Plain(_)
            | InlineKind::Raw(_)
            | InlineKind::Verbatim(_)
            | InlineKind::Formatted(_)
            | InlineKind::StandaloneCurvedApostrophe(_)
            | InlineKind::CharacterReference(_)
            | InlineKind::Symbol(_)
            | InlineKind::LineBreak(_)
            | InlineKind::Anchor(_)
            | InlineKind::Callout(_)
            | InlineKind::Footnote(_)
            | InlineKind::KeyboardShortcut(_)
            | InlineKind::Button(_)
            | InlineKind::MenuPath(_)
            | InlineKind::UrlMacro(_)
            | InlineKind::Link(_)
            | InlineKind::Mailto(_)
            | InlineKind::Autolink(_)
            | InlineKind::CrossReference(_)
            | InlineKind::Passthrough(_)
            | InlineKind::Stem(_)
            | _ => {}
        }
        for field in node.content_fields().filter(|field| {
            matches!(
                field.role(),
                ContentRole::Span
                    | ContentRole::LinkText
                    | ContentRole::Footnote
                    | ContentRole::IndexPrimary
                    | ContentRole::IndexSecondary
                    | ContentRole::IndexTertiary
                    | ContentRole::IndexSee
                    | ContentRole::IndexSeeAlso
            )
        }) {
            collect_content_preparation(field.content(), attributes, preparation, in_heading);
        }
    }
}

fn collect_index_term_preparation<'doc>(
    term: IndexTermRef<'doc>,
    attributes: &TraversalContext<'_>,
    preparation: &mut PdfPreparation<'doc>,
) {
    preparation.has_index_terms = true;
    collect_inline_preparation(term.term(), attributes, preparation);
    collect_optional_preparation(term.secondary(), attributes, preparation);
    collect_optional_preparation(term.tertiary(), attributes, preparation);
    match term.relationship() {
        Some(IndexTermRelationshipRef::See { target }) => {
            collect_inline_preparation(target, attributes, preparation);
        }
        Some(IndexTermRelationshipRef::SeeAlso { targets }) => {
            for target in targets.iter() {
                collect_inline_preparation(target, attributes, preparation);
            }
        }
        None | Some(_) => {}
    }
}

fn encode_label(value: &str) -> String {
    fn hex_digit(n: u8) -> char {
        char::from(if n < 10 { b'0' + n } else { b'a' + (n - 10) })
    }

    let mut out = String::with_capacity(value.len().saturating_mul(2).saturating_add(3));
    out.push_str("id");
    if value.is_empty() {
        return out;
    }
    out.push('-');
    for byte in value.bytes() {
        out.push(hex_digit(byte >> 4));
        out.push(hex_digit(byte & 0x0f));
    }
    out
}

fn encode_bibliography_reference_label(value: &str) -> String {
    format!("bibref-{}", encode_label(value))
}

fn encode_footnote_label(value: &str) -> String {
    encode_label(&format!("footnote:{value}"))
}

#[cfg(test)]
mod tests {
    use acdc_converters_core::{Converter as _, Warning, WarningSource};
    use acdc_parser::parse;
    use acdc_pdf_render::render_pdf;
    use lopdf::{Document as PdfDocument, Object};
    use std::{error::Error as StdError, io::Error as IoError};
    use tempfile::{NamedTempFile, tempdir};

    use super::*;

    fn render_warnings(input: &str) -> Result<Vec<Warning>, Box<dyn StdError>> {
        let parsed = parse(
            input,
            &ParserOptions::builder()
                .with_safe_mode(acdc_parser::SafeMode::Unsafe)
                .build()?,
        )?;
        let converter = Converter::new(
            Options::builder()
                .safe_mode(acdc_parser::SafeMode::Unsafe)
                .build(),
            ParserOptions::builder()
                .with_safe_mode(acdc_parser::SafeMode::Unsafe)
                .with_attributes(
                    acdc_parser::DocumentAttributes::from(parsed.document().attributes())
                        .into_inputs(),
                ),
        )?;
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        {
            let mut diagnostics = Diagnostics::new(&source, &mut warnings);
            let rendered = converter.render_document(parsed.document(), None, &mut diagnostics)?;
            assert!(rendered.pdf.starts_with(b"%PDF-"));
        }
        Ok(warnings)
    }

    #[test]
    fn admonition_icon_source_honors_icon_directory_and_type() -> Result<(), Box<dyn StdError>> {
        let mut attributes = std::collections::HashMap::<
            std::borrow::Cow<'_, str>,
            acdc_parser::AttributeValue<'_>,
        >::new();
        attributes.insert("imagesdir".into(), "media".into());
        attributes.insert("icons".into(), "svg".into());

        assert_eq!(
            admonition_icon_source(
                &TraversalContext::new(
                    &ParserOptions::builder()
                        .with_defaults(attributes.clone())
                        .build()?
                        .into_document_attributes()
                ),
                "custom-note"
            ),
            "media/icons/custom-note.svg"
        );
        attributes.insert("iconsdir".into(), "assets/icons/".into());
        assert_eq!(
            admonition_icon_source(
                &TraversalContext::new(
                    &ParserOptions::builder()
                        .with_defaults(attributes.clone())
                        .build()?
                        .into_document_attributes()
                ),
                "custom-note.png"
            ),
            "assets/icons/custom-note.png"
        );
        assert_eq!(
            admonition_icon_source(
                &TraversalContext::new(
                    &ParserOptions::builder()
                        .with_defaults(attributes.clone())
                        .build()?
                        .into_document_attributes()
                ),
                "https://example.com/note"
            ),
            "https://example.com/note.svg"
        );
        Ok(())
    }

    fn rendered_page_count(input: &str) -> Result<usize, Box<dyn StdError>> {
        let parsed = parse(input, &ParserOptions::default())?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?;
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        let typst = converter.convert_to_typst_source(parsed.document(), &mut diagnostics)?;
        let rendered = render_pdf(&typst, &ImageMap::new(), &RenderConfig::default())?;
        let pdf = PdfDocument::load_mem(&rendered.pdf)?;

        assert!(warnings.is_empty(), "{warnings:?}");
        Ok(pdf.get_pages().len())
    }

    fn rendered_page_texts(input: &str) -> Result<Vec<String>, Box<dyn StdError>> {
        let parsed = parse(input, &ParserOptions::default())?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?
        .with_pdf_options(PdfOptions {
            plain: true,
            ..PdfOptions::default()
        });
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        let rendered = converter.render_document(parsed.document(), None, &mut diagnostics)?;
        let pdf = PdfDocument::load_mem(&rendered.pdf)?;
        let pages = pdf
            .get_pages()
            .into_keys()
            .map(|page| pdf.extract_text(&[page]))
            .collect::<Result<Vec<_>, _>>()?;

        assert!(warnings.is_empty(), "{warnings:?}");
        Ok(pages)
    }

    type PageLabelRange = (i64, String, i64);

    fn page_label_ranges(pdf: &PdfDocument) -> Result<Vec<PageLabelRange>, Box<dyn StdError>> {
        let labels = pdf.catalog()?.get(b"PageLabels")?;
        let (_, labels) = pdf.dereference(labels)?;
        let nums = labels.as_dict()?.get(b"Nums")?;
        let (_, nums) = pdf.dereference(nums)?;
        let mut ranges = Vec::new();
        for [page_index, label] in nums.as_array()?.as_chunks::<2>().0 {
            let page_index = page_index.as_i64()?;
            let (_, label) = pdf.dereference(label)?;
            let label = label.as_dict()?;
            let style = String::from_utf8(label.get(b"S")?.as_name()?.to_vec())?;
            let start = match label.get(b"St") {
                Ok(value) => value.as_i64()?,
                Err(_) => 1,
            };
            ranges.push((page_index, style, start));
        }
        Ok(ranges)
    }

    fn page_numbering_theme(start: &str) -> Result<NamedTempFile, Box<dyn StdError>> {
        let theme = include_str!("../crates/theme/assets/theme/default.yaml").replace(
            "page_numbering_start_at: body",
            &format!("page_numbering_start_at: {start}"),
        );
        let file = NamedTempFile::new()?;
        write(file.path(), theme)?;
        Ok(file)
    }

    #[test]
    fn page_numbering_plan_resolves_missing_front_matter_boundaries() {
        let body = PageNumberingPlan::new(PageNumberingStart::Body, false, true);
        assert!(body.starts_before_header());
        assert!(body.starts_at_body());

        let title = PageNumberingPlan::new(PageNumberingStart::Title, true, true);
        assert!(title.starts_before_header());
        assert!(!title.starts_before_toc());

        let missing_title = PageNumberingPlan::new(PageNumberingStart::Title, false, true);
        assert!(!missing_title.starts_before_header());
        assert!(missing_title.starts_before_toc());

        let after_toc = PageNumberingPlan::new(PageNumberingStart::AfterToc, true, true);
        assert!(after_toc.starts_after_toc());
        assert!(!after_toc.starts_at_body());

        let missing_toc = PageNumberingPlan::new(PageNumberingStart::Toc, true, false);
        assert!(missing_toc.starts_at_body());
    }

    #[test]
    fn body_page_numbering_uses_roman_title_and_arabic_body_labels() -> Result<(), Box<dyn StdError>>
    {
        let parsed = parse(
            "= Numbered document\n:title-page:\n\nBody.\n",
            &ParserOptions::default(),
        )?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?;
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);

        let rendered = converter.render_document(parsed.document(), None, &mut diagnostics)?;
        let pdf = PdfDocument::load_mem(&rendered.pdf)?;

        assert_eq!(
            page_label_ranges(&pdf)?,
            [(0, "r".to_owned(), 1), (1, "D".to_owned(), 1)]
        );
        assert!(warnings.is_empty(), "{warnings:?}");
        Ok(())
    }

    #[test]
    fn integer_page_numbering_start_labels_body_pages_relative_to_the_body()
    -> Result<(), Box<dyn StdError>> {
        let theme = page_numbering_theme("3")?;
        let parsed = parse(
            "= Numbered document\n:title-page:\n\nBody page one.\n\n<<<\n\nBody page two.\n\n<<<\n\nBody page three.\n",
            &ParserOptions::default(),
        )?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?
        .with_pdf_options(PdfOptions {
            theme: Some(theme.path().to_path_buf()),
            ..PdfOptions::default()
        });
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);

        let rendered = converter.render_document(parsed.document(), None, &mut diagnostics)?;
        let pdf = PdfDocument::load_mem(&rendered.pdf)?;

        assert_eq!(
            page_label_ranges(&pdf)?,
            [(0, "r".to_owned(), 1), (3, "D".to_owned(), 1)]
        );
        assert!(warnings.is_empty(), "{warnings:?}");
        Ok(())
    }

    #[test]
    fn refreshing_after_an_edit_uses_the_new_image_name_even_for_identical_files()
    -> Result<(), Box<dyn StdError>> {
        let dir = tempdir()?;
        let source_file = dir.path().join("report.adoc");
        let original = dir.path().join("original.svg");
        let replacement = dir.path().join("replacement.svg");
        let red = r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><path fill="red" d="M0 0h8v8Z"/></svg>"#;
        write(&original, red)?;
        write(&replacement, red)?;
        let first = parse("image::original.svg[Figure]\n", &ParserOptions::default())?;
        let second = parse(
            "image::replacement.svg[Figure]\n",
            &ParserOptions::default(),
        )?;
        let converter = Converter::new(
            Options::builder()
                .safe_mode(acdc_parser::SafeMode::Server)
                .build(),
            ParserOptions::builder(),
        )?;
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        let mut session = PreviewSession::default();
        let path = Some(source_file.as_path());
        let initial =
            converter.render_preview(first.document(), path, &mut diagnostics, &mut session)?;
        let edited =
            converter.render_preview(second.document(), path, &mut diagnostics, &mut session)?;
        assert!(edited == initial);
        std::fs::remove_file(original)?;
        write(replacement, red.replace("red", "tan"))?;
        let refreshed =
            converter.refresh_preview(second.document(), path, &mut diagnostics, &mut session)?;
        let fresh = converter.render_preview(
            second.document(),
            path,
            &mut diagnostics,
            &mut PreviewSession::default(),
        )?;
        assert!(refreshed != edited);
        assert!(refreshed == fresh);
        assert!(warnings.is_empty(), "{warnings:?}");
        Ok(())
    }

    #[test]
    fn refreshing_images_still_writes_requested_typst_source() -> Result<(), Box<dyn StdError>> {
        let dir = tempdir()?;
        let source_file = dir.path().join("report.adoc");
        let typst = dir.path().join("report.typ");
        write(
            dir.path().join("picture.svg"),
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><circle cx="4" cy="4" r="3"/></svg>"#,
        )?;
        let parsed = parse("image::picture.svg[Spot]\n", &ParserOptions::default())?;
        let converter = Converter::new(
            Options::builder()
                .safe_mode(acdc_parser::SafeMode::Server)
                .build(),
            ParserOptions::builder(),
        )?
        .with_pdf_options(PdfOptions {
            emit_typst: Some(typst.clone()),
            ..PdfOptions::default()
        });
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        let mut session = PreviewSession::default();
        let first = converter.render_preview(
            parsed.document(),
            Some(&source_file),
            &mut diagnostics,
            &mut session,
        )?;
        let expected = std::fs::read_to_string(&typst)?;
        assert!(expected.contains("#docimage("));
        write(&typst, "replaced")?;
        let repeat = converter.refresh_preview(
            parsed.document(),
            Some(&source_file),
            &mut diagnostics,
            &mut session,
        )?;
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(std::fs::read_to_string(&typst)?, expected);
        assert!(repeat == first);
        Ok(())
    }

    #[test]
    fn preview_page_labels_follow_the_requested_transition() -> Result<(), Box<dyn StdError>> {
        let mut session = PreviewSession::default();
        let mut render = |start| {
            render_generated_pdf(
                "First.\n#pagebreak()\nSecond.\n#pagebreak()\nThird.".to_owned(),
                &ImageMap::new(),
                &RenderConfig::default(),
                NonZeroUsize::new(start),
                Some(&mut session),
            )
        };
        let first = render(2)?;
        assert_eq!(
            page_label_ranges(&PdfDocument::load_mem(&first.pdf)?)?,
            [(0, "r".to_owned(), 1), (1, "D".to_owned(), 1)]
        );
        assert_eq!(render(2)?.pdf, first.pdf);
        // The markup stays identical. A start past the last page leaves
        // every label Roman, including the final page.
        let later = render(4)?;
        assert_eq!(
            page_label_ranges(&PdfDocument::load_mem(&later.pdf)?)?,
            [(0, "r".to_owned(), 1)]
        );
        assert_eq!(render(2)?.pdf, first.pdf);
        Ok(())
    }

    #[test]
    fn document_toc_can_precede_body_without_caller_attributes() -> Result<(), Box<dyn StdError>> {
        let parsed = parse(
            "= Guide\n:toc:\n\n== First section\n\nBody.\n",
            &ParserOptions::default(),
        )?;
        let converter = Converter::new(Options::default(), ParserOptions::builder())?;
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        let rendered = converter.render_document(parsed.document(), None, &mut diagnostics)?;
        let pdf = PdfDocument::load_mem(&rendered.pdf)?;
        assert_eq!(pdf.get_pages().len(), 2);
        assert!(pdf.extract_text(&[1])?.contains("First section"));
        assert!(pdf.extract_text(&[2])?.contains("Body."));
        assert!(warnings.is_empty(), "{warnings:?}");
        Ok(())
    }

    #[test]
    fn book_chapters_keep_explicit_breaks_and_footnotes_in_page_flow()
    -> Result<(), Box<dyn StdError>> {
        let converter = Converter::new(
            Options::builder()
                .doctype(acdc_converters_core::Doctype::Book)
                .build(),
            ParserOptions::builder(),
        )?;
        let source = WarningSource::new("pdf");
        for (text, wrapped) in [
            ("Text.", true),
            ("First.\n\n<<<\n\nSecond.", false),
            ("See footnote:[A note.]", false),
        ] {
            let input = format!("= Guide\n\n== First\n\n{text}\n\n== Second\n\nLast.\n");
            let parsed = parse(&input, converter.parser_options())?;
            let typst = converter.convert_to_typst_source(
                parsed.document(),
                &mut Diagnostics::new(&source, &mut Vec::new()),
            )?;
            assert_eq!(
                typst
                    .matches("#pagebreak(weak: true)\n\n#block(width: 100%)[\n")
                    .count(),
                if wrapped { 2 } else { 0 },
                "{typst}"
            );
            let rendered = render_pdf(&typst, &ImageMap::new(), &RenderConfig::default())?;
            let pdf = PdfDocument::load_mem(&rendered.pdf)?;
            assert_eq!(
                pdf.get_pages().len(),
                if text.contains("<<<") { 4 } else { 3 }
            );
        }
        Ok(())
    }

    #[test]
    fn page_breaks_and_footnotes_stay_in_the_page_flow() -> Result<(), Box<dyn StdError>> {
        for input in [
            "First.\n\n<<<\n\nSecond.",
            "= Guide\n\n== Notes\n\nFirst.footnote:[Note.]\n\nSecond.",
            "= Guide\n:toc: preamble\n\nIntro.\n\n== Section\n\nBody.",
            "= Guide\n:toc: macro\n\nIntro.\n\ntoc::[]\n\n== Section\n\nBody.",
        ] {
            let parsed = parse(input, &ParserOptions::default())?;
            let converter = Converter::new(Options::default(), ParserOptions::builder())?;
            let source = WarningSource::new("pdf");
            let mut warnings = Vec::new();
            let mut diagnostics = Diagnostics::new(&source, &mut warnings);
            let typst = converter.convert_to_typst_source(parsed.document(), &mut diagnostics)?;
            assert!(!typst.contains("#show: body => block("), "{input}");
            assert!(warnings.is_empty(), "{warnings:?}");
        }
        Ok(())
    }

    #[test]
    fn after_toc_page_numbering_starts_after_the_automatic_toc() -> Result<(), Box<dyn StdError>> {
        let theme = page_numbering_theme("after-toc")?;
        let parsed = parse(
            "= Numbered document\n:title-page:\n:toc:\n\n== First section\n\nBody.\n",
            &ParserOptions::default(),
        )?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?
        .with_pdf_options(PdfOptions {
            theme: Some(theme.path().to_path_buf()),
            ..PdfOptions::default()
        });
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);

        let typst = converter.convert_to_typst_source(parsed.document(), &mut diagnostics)?;
        let toc = typst
            .find("#_acdc_toc((")
            .ok_or_else(|| IoError::other("automatic TOC was not emitted"))?;
        let arabic = typst
            .find("#set page(numbering: \"1\")")
            .ok_or_else(|| IoError::other("Arabic numbering was not emitted"))?;

        assert!(toc < arabic, "{typst}");
        assert!(warnings.is_empty(), "{warnings:?}");
        Ok(())
    }

    #[test]
    fn multi_page_contents_keep_formatted_titles_and_number_the_body_after_the_last_entry()
    -> Result<(), Box<dyn StdError>> {
        let theme = page_numbering_theme("after-toc")?;
        let mut input = String::from(
            "= Handbook\n:title-page:\n:toc:\n:toc-title: Navigation\n\n[#intro]\n== Opening *chapter*\n\nIntroduction.\n\n",
        );
        for index in 1..=26 {
            writeln!(input, "== Topic{index:02}\n\nDetails.\n")?;
        }
        input.push_str(
            "== Review <<intro,notes>> and the rest of the steps for deploying and supporting a \
             service in a new region with a second team when we also need to preserve the original \
             setup until the changes have reached everyone\n\nConclusion.\n",
        );
        let parsed = parse(&input, &ParserOptions::default())?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?
        .with_pdf_options(PdfOptions {
            theme: Some(theme.path().to_path_buf()),
            ..PdfOptions::default()
        });
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        let rendered = converter.render_document(parsed.document(), None, &mut diagnostics)?;
        let pdf = PdfDocument::load_mem(&rendered.pdf)?;
        // Typst can write one label per page or a range of consecutive labels.
        let labels = page_label_ranges(&pdf)?;
        assert_eq!(labels.first(), Some(&(0, "r".to_owned(), 1)));
        assert_eq!(
            labels.iter().find(|(_, style, _)| style == "D"),
            Some(&(3, "D".to_owned(), 1))
        );
        let contents = pdf.extract_text(&[2, 3])?;
        let contents = contents.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(contents.contains("Opening chapter"), "{contents}");
        for index in 1..=26 {
            assert_eq!(
                contents.matches(&format!("Topic{index:02}")).count(),
                1,
                "{contents}"
            );
        }
        assert!(contents.contains("Review notes"), "{contents}");
        assert!(!contents.contains("Introduction."), "{contents}");
        assert!(pdf.extract_text(&[4])?.contains("Introduction."));
        assert!(warnings.is_empty(), "{warnings:?}");
        Ok(())
    }

    #[test]
    fn editing_titles_across_contents_groups_matches_a_fresh_preview()
    -> Result<(), Box<dyn StdError>> {
        let mut input = String::from("= Guide\n:toc:\n\n");
        for index in 1..=67 {
            writeln!(input, "== Topic{index:02}\n\nDetails.\n")?;
        }
        let edited = input
            .replace("Topic32", "North")
            .replace("Topic33", "South");
        let original = parse(&input, &ParserOptions::default())?;
        let revised = parse(&edited, &ParserOptions::default())?;
        let converter = Converter::new(Options::default(), ParserOptions::builder())?;
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        let typst = converter.convert_to_typst_source(revised.document(), &mut diagnostics)?;
        assert_eq!(typst.matches("..{(\n").count(), 3);

        let mut session = PreviewSession::default();
        let before =
            converter.render_preview(original.document(), None, &mut diagnostics, &mut session)?;
        let after =
            converter.render_preview(revised.document(), None, &mut diagnostics, &mut session)?;
        let fresh = converter.render_preview(
            revised.document(),
            None,
            &mut diagnostics,
            &mut PreviewSession::default(),
        )?;
        assert!(after != before);
        assert!(after == fresh);
        let pdf = PdfDocument::load_mem(&after)?;
        let pages = pdf.get_pages().into_keys().collect::<Vec<_>>();
        let text = pdf.extract_text(&pages)?;
        let headings = text
            .split_whitespace()
            .filter(|word| word.starts_with("Topic") || matches!(*word, "North" | "South"))
            .collect::<Vec<_>>();
        let titles = edited.lines().filter_map(|line| line.strip_prefix("== "));
        assert_eq!(headings, titles.clone().chain(titles).collect::<Vec<_>>());
        assert!(warnings.is_empty(), "{warnings:?}");
        Ok(())
    }

    #[test]
    fn print_index_keeps_roman_pages_separate_and_spans_the_arabic_boundary()
    -> Result<(), Box<dyn StdError>> {
        let theme = page_numbering_theme("5")?;
        let parsed = parse(
            "= Mixed index labels\n:title-page:\n:media: print\n\nBody page one.\n\n<<<\n\n((term))Body page two.\n\n<<<\n\n((term))Body page three.\n\n<<<\n\n((term))Body page four.\n\n<<<\n\n((term))Body page five.\n\n<<<\n\n((term))Body page six.\n\n<<<\n\n((term))Body page seven.\n\n[index]\n== Index\n",
            &ParserOptions::default(),
        )?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?
        .with_pdf_options(PdfOptions {
            theme: Some(theme.path().to_path_buf()),
            plain: true,
            ..PdfOptions::default()
        });
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);

        let rendered = converter.render_document(parsed.document(), None, &mut diagnostics)?;
        let pdf = PdfDocument::load_mem(&rendered.pdf)?;
        let pages = pdf.get_pages().keys().copied().collect::<Vec<_>>();
        let text = pdf.extract_text(&pages)?;
        let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");

        assert!(normalized.contains("term , iii, iv, v-3"), "{text}");
        assert!(warnings.is_empty(), "{warnings:?}");
        Ok(())
    }

    #[test]
    fn ordered_list_reversed_option_reverses_typst_enum() -> Result<(), Box<dyn StdError>> {
        let parsed = parse(
            "[%reversed,start=5]\n. Five\n. Four\n. Three\n",
            &ParserOptions::default(),
        )?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?;
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);

        let typst = converter.convert_to_typst_source(parsed.document(), &mut diagnostics)?;

        assert!(typst.contains(", start: 5, reversed: true)"));
        let rendered = render_pdf(&typst, &ImageMap::new(), &RenderConfig::default())?;
        assert!(rendered.pdf.starts_with(b"%PDF-"));
        assert!(warnings.is_empty(), "{warnings:?}");
        Ok(())
    }

    #[test]
    fn roles_split_only_on_spaces_tabs_and_line_breaks() -> Result<(), Box<dyn StdError>> {
        let input = "[red\u{a0}underline]#R01# [red underline]#R02#\n";
        let parsed = parse(input, &ParserOptions::default())?;
        let converter = Converter::new(Options::default(), ParserOptions::builder())?;
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        let typst = converter.convert_to_typst_source(parsed.document(), &mut diagnostics)?;

        assert_eq!(typst.matches("#underline[").count(), 1, "{typst}");
        let red = "#text(fill: rgb(\"#bf0000\"))[";
        assert_eq!(typst.matches(red).count(), 1, "{typst}");
        let joined = typst.find("R01").ok_or("missing R01")?;
        let split = typst.find("R02").ok_or("missing R02")?;
        let underline = typst.find("#underline[").ok_or("missing underline")?;
        assert!(joined < underline && underline < split, "{typst}");
        Ok(())
    }

    #[test]
    fn page_break_always_option_controls_blank_pages() -> Result<(), Box<dyn StdError>> {
        let default_breaks = "= Default page breaks\n\nFirst page.\n\n<<<\n\n<<<\n\nSecond page.\n";
        let forced_break =
            "= Forced page break\n\nFirst page.\n\n<<<\n\n[%always]\n<<<\n\nSecond page.\n";
        let separated_breaks = "= Separated page breaks\n\nFirst page.\n\n<<<\n\nSecond page.\n\n[%always]\n<<<\n\nThird page.\n";

        let parsed = parse(forced_break, &ParserOptions::default())?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?;
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        let typst = converter.convert_to_typst_source(parsed.document(), &mut diagnostics)?;

        assert!(
            typst.contains("#pagebreak(weak: true)\n\n#pagebreak()\n#pagebreak()"),
            "{typst}"
        );

        assert_eq!(rendered_page_count(default_breaks)?, 2);
        assert_eq!(rendered_page_count(forced_break)?, 3);
        assert_eq!(rendered_page_count(separated_breaks)?, 3);
        Ok(())
    }

    #[test]
    fn document_page_setup_honors_named_size_and_landscape() -> Result<(), Box<dyn StdError>> {
        let parsed = parse(
            "= Page setup\n:pdf-page-size: A3\n:pdf-page-layout: landscape\n\nWide content.\n",
            &ParserOptions::default(),
        )?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?;
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);

        let typst = converter.convert_to_typst_source(parsed.document(), &mut diagnostics)?;

        assert!(
            typst.contains("#set page(paper: \"a3\", flipped: true"),
            "{typst}"
        );
        assert!(
            render_pdf(&typst, &ImageMap::new(), &RenderConfig::default())?
                .pdf
                .starts_with(b"%PDF-")
        );
        assert!(warnings.is_empty(), "{warnings:?}");
        Ok(())
    }

    #[test]
    fn document_page_setup_accepts_supported_named_sizes() -> Result<(), Box<dyn StdError>> {
        for (attribute, paper) in [
            ("A3", "a3"),
            ("A4", "a4"),
            ("A5", "a5"),
            ("Executive", "us-executive"),
            ("Legal", "us-legal"),
            ("Letter", "us-letter"),
            ("Tabloid", "us-tabloid"),
        ] {
            let input = format!("= Page setup\n:pdf-page-size: {attribute}\n\nContent.\n");
            let parsed = parse(&input, &ParserOptions::default())?;
            let converter = Converter::new(
                Options::default(),
                ParserOptions::builder().with_attributes(
                    acdc_parser::DocumentAttributes::from(parsed.document().attributes())
                        .into_inputs(),
                ),
            )?;
            let source = WarningSource::new("pdf");
            let mut warnings = Vec::new();
            let mut diagnostics = Diagnostics::new(&source, &mut warnings);

            let typst = converter.convert_to_typst_source(parsed.document(), &mut diagnostics)?;

            assert!(
                typst.contains(&format!("#set page(paper: \"{paper}\"")),
                "{attribute}: {typst}"
            );
            assert!(warnings.is_empty(), "{attribute}: {warnings:?}");
        }
        Ok(())
    }

    #[test]
    fn document_page_setup_accepts_custom_dimensions_and_margins() -> Result<(), Box<dyn StdError>>
    {
        let parsed = parse(
            "= Page setup\n:pdf-page-size: [8.5in, 11in]\n:pdf-page-layout: landscape\n:pdf-page-margin: [0.5in, 0.75in, 1in, 1.25in]\n\nContent.\n",
            &ParserOptions::default(),
        )?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?;
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);

        let typst = converter.convert_to_typst_source(parsed.document(), &mut diagnostics)?;

        assert!(typst.contains(concat!(
            "#set page(width: 792pt, height: 612pt, ",
            "margin: (top: 36pt, right: 54pt, bottom: 72pt, left: 90pt)",
        )));
        assert!(
            render_pdf(&typst, &ImageMap::new(), &RenderConfig::default())?
                .pdf
                .starts_with(b"%PDF-")
        );
        assert!(warnings.is_empty(), "{warnings:?}");
        Ok(())
    }

    #[test]
    fn page_geometry_parsers_accept_reference_measurement_forms() -> Result<(), Box<dyn StdError>> {
        let custom = PageSize::try_custom(612.0, 792.0)?;
        assert_eq!(parse_page_size("8.5in x 11in"), Some(custom));
        let metric = parse_page_size("[215.9mm, 27.94cm]")
            .ok_or_else(|| IoError::other("metric custom page size did not parse"))?;
        assert!((metric.width_points(PageOrientation::Portrait) - 612.0).abs() < 1e-9);
        assert!((metric.height_points(PageOrientation::Portrait) - 792.0).abs() < 1e-9);
        assert_eq!(
            parse_page_margin("36pt"),
            Some(PageMargins::try_new(36.0, 36.0, 36.0, 36.0)?)
        );
        assert_eq!(
            parse_page_margin("[36pt, 54pt, 72pt]"),
            Some(PageMargins::try_new(36.0, 54.0, 72.0, 54.0)?)
        );
        Ok(())
    }

    #[test]
    fn invalid_page_geometry_warns_and_uses_fallbacks() -> Result<(), Box<dyn StdError>> {
        let parsed = parse(
            "= Page setup\n:pdf-page-size: 0in x 11in\n:pdf-page-margin: [-1in]\n\nContent.\n",
            &ParserOptions::default(),
        )?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?;
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);

        let typst = converter.convert_to_typst_source(parsed.document(), &mut diagnostics)?;

        assert!(
            typst.contains("#set page(paper: \"a4\", margin: (x: 2.5cm, y: 2.5cm)"),
            "{typst}"
        );
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert!(warnings.iter().any(|warning| {
            warning
                .message
                .starts_with("unsupported or invalid PDF page size")
        }));
        assert!(
            warnings
                .iter()
                .any(|warning| warning.message.starts_with("invalid PDF page margin"))
        );
        Ok(())
    }

    #[test]
    fn page_setup_warns_when_margins_consume_the_page() -> Result<(), Box<dyn StdError>> {
        let parsed = parse(
            "= Page setup\n:pdf-page-size: A5\n:pdf-page-margin: 300pt\n\nContent.\n",
            &ParserOptions::default(),
        )?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?;
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);

        let typst = converter.convert_to_typst_source(parsed.document(), &mut diagnostics)?;

        assert!(
            typst.contains("#set page(paper: \"a5\", margin: (x: 2.5cm, y: 2.5cm)"),
            "{typst}"
        );
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert_eq!(
            warnings.first().map(|warning| warning.message.as_ref()),
            Some("PDF page margins do not fit the selected page, using theme margins")
        );
        Ok(())
    }

    #[test]
    fn pdf_options_override_document_page_setup() -> Result<(), Box<dyn StdError>> {
        let parsed = parse(
            "= Page setup\n:pdf-page-size: A3\n:pdf-page-layout: landscape\n:pdf-page-margin: 1in\n\nContent.\n",
            &ParserOptions::default(),
        )?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?
        .with_pdf_options(PdfOptions {
            page: Some(PageSize::A5),
            page_layout: Some(PageOrientation::Portrait),
            page_margin: Some(PageMargins::try_new(36.0, 54.0, 72.0, 90.0)?),
            ..PdfOptions::default()
        });
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);

        let typst = converter.convert_to_typst_source(parsed.document(), &mut diagnostics)?;

        assert!(
            typst.contains(concat!(
                "#set page(paper: \"a5\", ",
                "margin: (top: 36pt, right: 54pt, bottom: 72pt, left: 90pt)",
            )),
            "{typst}"
        );
        assert!(!typst.contains("flipped: true"), "{typst}");
        assert!(warnings.is_empty(), "{warnings:?}");
        Ok(())
    }

    #[test]
    fn unbreakable_option_wraps_only_supported_pdf_block_contexts() -> Result<(), Box<dyn StdError>>
    {
        let supported = parse(
            "[options=unbreakable]\n----\nlisting\n----\n\n[source%unbreakable]\n----\nsource\n----\n\n[%unbreakable]\n....\nliteral\n....\n\n[%unbreakable]\n====\nexample\n====\n\n[%collapsible%unbreakable]\n====\ncollapsible example\n====\n\n[%unbreakable]\n--\nopen\n--\n\n[quote%unbreakable]\n____\nquote\n____\n\n[verse%unbreakable]\n____\nverse\n____\n\n[%unbreakable]\n****\nsidebar\n****\n\n[stem%unbreakable]\n++++\nx\n++++\n\n[%unbreakable]\n|===\n|table\n|===\n\n[%unbreakable]\nNOTE: admonition\n\n[source%unbreakable]\nsource paragraph\n\n[listing%unbreakable]\nlisting paragraph\n\n[literal%unbreakable]\nliteral paragraph\n\n[example%unbreakable]\nexample paragraph\n\n[quote%unbreakable]\nquote paragraph\n\n[verse%unbreakable]\nverse paragraph\n\n[sidebar%unbreakable]\nsidebar paragraph\n",
            &ParserOptions::default(),
        )?;
        let unsupported = parse(
            ":unbreakable-option:\n\n[%unbreakable]\nparagraph\n\n[%unbreakable]\n. list item\n\n[pass%unbreakable]\n++++\npassthrough\n++++\n\n----\nlisting without a local option\n----\n",
            &ParserOptions::default(),
        )?;

        let render = |document: DocumentRef<'_>| -> Result<String, Box<dyn StdError>> {
            let converter = Converter::new(
                Options::default(),
                ParserOptions::builder().with_attributes(
                    acdc_parser::DocumentAttributes::from(document.attributes()).into_inputs(),
                ),
            )?;
            let source = WarningSource::new("pdf");
            let mut warnings = Vec::new();
            let mut diagnostics = Diagnostics::new(&source, &mut warnings);
            let typst = converter.convert_to_typst_source(document, &mut diagnostics)?;
            Ok(typst)
        };

        let helper = "#let _acdc_unbreakable(body) = layout";
        let wrapper = "#_acdc_unbreakable[";
        let supported = render(supported.document())?;
        let unsupported = render(unsupported.document())?;

        assert!(supported.contains(helper));
        assert_eq!(supported.matches(wrapper).count(), 19);
        assert!(!unsupported.contains(helper));
        assert_eq!(unsupported.matches(wrapper).count(), 0);
        assert!(
            render_pdf(&supported, &ImageMap::new(), &RenderConfig::default())?
                .pdf
                .starts_with(b"%PDF-")
        );
        Ok(())
    }

    #[test]
    fn autofit_option_applies_only_to_listing_source_and_literal_contexts()
    -> Result<(), Box<dyn StdError>> {
        let local = parse(
            ".Listing caption\n[options=autofit]\n----\nlisting\n----\n\n[source%autofit]\n----\nsource\n----\n\n[%autofit]\n....\nliteral\n....\n\n[source%autofit]\nsource paragraph\n\n[listing%autofit]\nlisting paragraph\n\n[literal%autofit]\nliteral paragraph\n\n|===\na|\n[source%autofit]\n----\nnested source\n----\n|===\n",
            &ParserOptions::default(),
        )?;
        let global = parse(
            ":autofit-option:\n\n----\nlisting\n----\n\n[source]\n----\nsource\n----\n\n....\nliteral\n....\n\n[source]\nsource paragraph\n\n[listing]\nlisting paragraph\n\n[literal]\nliteral paragraph\n",
            &ParserOptions::default(),
        )?;
        let unsupported = parse(
            ":autofit-option:\n\nordinary paragraph\n\n[example]\nexample paragraph\n\n[quote]\nquote paragraph\n\n[verse]\nverse paragraph\n\n[sidebar]\nsidebar paragraph\n\n[pass]\n++++\npassthrough\n++++\n\n|===\n\nl|literal table cell\n|===\n",
            &ParserOptions::default(),
        )?;

        let render = |document: DocumentRef<'_>| -> Result<String, Box<dyn StdError>> {
            let converter = Converter::new(
                Options::default(),
                ParserOptions::builder().with_attributes(
                    acdc_parser::DocumentAttributes::from(document.attributes()).into_inputs(),
                ),
            )?;
            let source = WarningSource::new("pdf");
            let mut warnings = Vec::new();
            let mut diagnostics = Diagnostics::new(&source, &mut warnings);
            let typst = converter.convert_to_typst_source(document, &mut diagnostics)?;
            assert!(warnings.is_empty(), "{warnings:?}");
            Ok(typst)
        };

        let helper = "#let _acdc_autofit_code";
        let call = "#_acdc_autofit_code";
        let local = render(local.document())?;
        let global = render(global.document())?;
        let unsupported = render(unsupported.document())?;

        assert!(local.contains(helper), "{local}");
        assert_eq!(local.matches(call).count(), 7, "{local}");
        let caption = local
            .find("Listing caption")
            .ok_or_else(|| IoError::other("missing listing caption in generated Typst"))?;
        let first_autofit = local
            .find(call)
            .ok_or_else(|| IoError::other("missing autofit call in generated Typst"))?;
        assert!(caption < first_autofit, "{local}");
        assert!(global.contains(helper), "{global}");
        assert_eq!(global.matches(call).count(), 6, "{global}");
        assert_eq!(unsupported.matches(call).count(), 0, "{unsupported}");
        assert!(
            render_pdf(&local, &ImageMap::new(), &RenderConfig::default())?
                .pdf
                .starts_with(b"%PDF-")
        );
        assert!(
            render_pdf(&global, &ImageMap::new(), &RenderConfig::default())?
                .pdf
                .starts_with(b"%PDF-")
        );
        Ok(())
    }

    #[test]
    fn autofit_preserves_original_lines_and_keeps_minimum_size_fallback_breakable()
    -> Result<(), Box<dyn StdError>> {
        let medium_line = format!("medium-{}-end", "0123456789".repeat(10));
        let oversized_line = format!("oversized-{}-end", "abcdefghij".repeat(40));
        let input = format!(
            ":source-highlighter: rouge\n\n[source%autofit,rust,linenums,start=98,highlight=99]\n----\n{medium_line} <1>\nshort line\nthird line\n----\n<1> Callout explanation.\n\n[%autofit]\n....\n{oversized_line}\n....\n"
        );
        let parsed = parse(&input, &ParserOptions::default())?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?;
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);

        let typst = converter.convert_to_typst_source(parsed.document(), &mut diagnostics)?;

        assert!(typst.contains(&medium_line), "{typst}");
        assert!(typst.contains(&oversized_line), "{typst}");
        assert!(typst.contains("language: \"rust\""), "{typst}");
        assert!(typst.contains("extra-width: 2.6em"), "{typst}");
        assert!(typst.contains(&format!("{medium_line} (1)")), "{typst}");
        assert_eq!(typst.matches("#_acdc_autofit_code").count(), 2, "{typst}");
        assert!(
            render_pdf(&typst, &ImageMap::new(), &RenderConfig::default())?
                .pdf
                .starts_with(b"%PDF-")
        );
        assert!(warnings.is_empty(), "{warnings:?}");
        Ok(())
    }

    #[test]
    fn autofit_uses_theme_code_sizes_and_padding() -> Result<(), Box<dyn StdError>> {
        let parsed = parse(
            "[%autofit]\n----\na code line that requires the autofit helper\n----\n",
            &ParserOptions::default(),
        )?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?;
        let mut theme = Theme::default();
        theme.typography.code_size_em = 0.9;
        theme.typography.code_min_size_em = 0.45;
        theme.spacing.code_pad_pt = 12.5;
        let assets = ImageMap::new();
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        let emit_options = converter.emit_options(
            parsed.document(),
            None,
            &[],
            &LoadedTheme::default(),
            &mut diagnostics,
        );
        let page_numbering = converter.page_numbering_plan(parsed.document(), &theme);

        let typst = converter.emit_typst_source(
            parsed.document(),
            &assets,
            &collect_pdf_preparation(parsed.document()),
            TypstSourceConfig::new(&theme, &emit_options, page_numbering),
            &mut diagnostics,
        )?;

        assert!(typst.contains("text(size: 1.125em, fill:"), "{typst}");
        assert!(typst.contains("size.width - 25pt"), "{typst}");
        assert!(typst.contains("calc.max(0.5, scale)"), "{typst}");
        assert!(
            render_pdf(&typst, &assets, &RenderConfig::default())?
                .pdf
                .starts_with(b"%PDF-")
        );
        assert!(warnings.is_empty(), "{warnings:?}");
        Ok(())
    }

    #[test]
    fn unbreakable_option_moves_fitting_listing_and_preserves_oversized_listing()
    -> Result<(), Box<dyn StdError>> {
        let prefix = "= acdc Move probe\n\nFILL01 filler paragraph.\n\nFILL02 filler paragraph.\n\nFILL03 filler paragraph.\n\nFILL04 filler paragraph.\n\nFILL05 filler paragraph.\n\nFILL06 filler paragraph.\n\nFILL07 filler paragraph.\n\nFILL08 filler paragraph.\n\nFILL09 filler paragraph.\n\nFILL10 filler paragraph.\n\nFILL11 filler paragraph.\n\nFILL12 filler paragraph.\n\nFILL13 filler paragraph.\n\nFILL14 filler paragraph.\n\nFILL15 filler paragraph.\n\nFILL16 filler paragraph.\n\nFILL17 filler paragraph.\n\nFILL18 filler paragraph.\n\nFILL19 filler paragraph.\n\nFILL20 filler paragraph.\n\n.Target caption\n[listing%unbreakable]\n----\n";
        let fitting = format!(
            "{prefix}CODE01 target line\nCODE02 target line\nCODE03 target line\nCODE04 target line\nCODE05 target line\nCODE06 target line\nCODE07 target line\nCODE08 target line\n----\n\nAFTER target.\n"
        );
        let fitting_pages = rendered_page_texts(&fitting)?;
        let first_page = fitting_pages
            .first()
            .ok_or_else(|| IoError::other("missing first page"))?;
        let second_page = fitting_pages
            .get(1)
            .ok_or_else(|| IoError::other("missing second page"))?;

        assert!(first_page.contains("FILL20"), "{fitting_pages:?}");
        assert!(!first_page.contains("Target caption"), "{fitting_pages:?}");
        assert!(second_page.contains("Target caption"), "{fitting_pages:?}");
        assert!(second_page.contains("CODE01"), "{fitting_pages:?}");
        assert!(second_page.contains("CODE08"), "{fitting_pages:?}");

        let mut oversized = String::from(prefix);
        for line in 1..=80 {
            let _ = writeln!(oversized, "CODE{line:02} target line");
        }
        oversized.push_str("----\n\nAFTER target.\n");
        let oversized_pages = rendered_page_texts(&oversized)?;
        let oversized_first_page = oversized_pages
            .first()
            .ok_or_else(|| IoError::other("missing first page"))?;

        assert!(oversized_pages.len() > 1, "{oversized_pages:?}");
        assert!(
            oversized_first_page.contains("CODE01"),
            "{oversized_pages:?}"
        );
        assert!(
            oversized_pages
                .iter()
                .skip(1)
                .any(|page| page.contains("CODE80")),
            "{oversized_pages:?}"
        );
        Ok(())
    }

    #[test]
    fn page_breakable_tables_keep_their_caption_with_the_first_row() -> Result<(), Box<dyn StdError>>
    {
        for metadata in ["[#target-table]", "[#target-table%breakable]"] {
            let mut input = String::from("= Table pagination probe\n\n");
            for line in 1..=24 {
                let _ = writeln!(input, "FILL{line:02} filler paragraph.\n");
            }
            let _ = writeln!(input, ".TARGET TABLE CAPTION\n{metadata}");
            input.push_str(
                "|===\n|FIRST ROW CELL WITH ENOUGH WORDS TO WRAP ACROSS SEVERAL LINES AND REQUIRE MORE VERTICAL SPACE THAN IS LEFT AFTER THE CAPTION\n\n|SECOND ROW\n|===\n\nAFTER TABLE.\n",
            );

            let pages = rendered_page_texts(&input)?;
            let caption_page = pages
                .iter()
                .position(|page| page.contains("TARGET TABLE CAPTION"))
                .ok_or_else(|| IoError::other("missing table caption"))?;
            let first_row_page = pages
                .iter()
                .position(|page| page.contains("FIRST ROW CELL"))
                .ok_or_else(|| IoError::other("missing first table row"))?;

            assert_eq!(caption_page, first_row_page, "{metadata}: {pages:?}");
            let previous_page = caption_page
                .checked_sub(1)
                .and_then(|index| pages.get(index))
                .ok_or_else(|| IoError::other("missing page before table"))?;
            assert!(previous_page.contains("FILL24"), "{metadata}: {pages:?}");
        }
        Ok(())
    }

    #[test]
    fn unhandled_parser_block_warning_is_structured() -> Result<(), Box<dyn StdError>> {
        let parsed = parse("text", &ParserOptions::default())?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?;
        let assets = ImageMap::new();
        let theme = Theme::default();
        let emit_options = EmitOptions {
            page: PageSize::A4,
            page_layout: PageOrientation::Portrait,
            ..EmitOptions::default()
        };
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        {
            let diagnostics = Diagnostics::new(&source, &mut warnings);
            let mut visitor = PdfVisitor::new(
                &converter,
                &assets,
                TypstSourceConfig::new(
                    &theme,
                    &emit_options,
                    PageNumberingPlan::new(theme.page_numbering_start_at, false, false),
                ),
                parsed.document(),
                diagnostics,
            );
            visitor.warn_unsupported_parser_variant("block", None);
        }

        assert_eq!(warnings.len(), 1);
        let warning = warnings
            .first()
            .ok_or_else(|| IoError::other("missing parser variant warning"))?;
        assert_eq!(
            warning.message,
            "an unsupported parser block variant was omitted from PDF output"
        );
        assert_eq!(
            warning.advice(),
            Some(
                "Use the HTML backend or Asciidoctor PDF for this document and report the unsupported construct."
            )
        );
        Ok(())
    }

    fn external_link_targets(pdf: &PdfDocument) -> Vec<String> {
        let mut targets = pdf
            .objects
            .values()
            .filter_map(|object| {
                let link = object.as_dict().ok()?;
                if !matches!(link.get(b"Subtype"), Ok(Object::Name(name)) if name == b"Link") {
                    return None;
                }
                let action = link.get(b"A").ok()?.as_dict().ok()?;
                let uri = action.get(b"URI").ok()?.as_str().ok()?;
                Some(String::from_utf8_lossy(uri).into_owned())
            })
            .collect::<Vec<_>>();
        targets.sort();
        targets
    }

    fn pdf_contains_outline_title(pdf: &PdfDocument, expected: &str) -> bool {
        pdf.objects.values().any(|object| {
            let Ok(dictionary) = object.as_dict() else {
                return false;
            };
            let Ok(title) = dictionary.get(b"Title").and_then(Object::as_str) else {
                return false;
            };
            String::from_utf8_lossy(title) == expected
        })
    }

    #[test]
    fn index_notitle_hides_heading_and_catalog_uses_default_columns()
    -> Result<(), Box<dyn StdError>> {
        let parsed = parse(
            "= Index columns\n\nVisible ((alpha)) and ((beta)).\n\n[index%notitle]\n== Hidden Index\n",
            &ParserOptions::default(),
        )?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?;
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);

        let typst = converter.convert_to_typst_source(parsed.document(), &mut diagnostics)?;

        assert!(!typst.contains("#heading(level: 1)[#\"Hidden Index\"]"));
        assert!(typst.contains(&format!(
            "#metadata(none) <{}>",
            encode_label("_hidden_index")
        )));
        assert!(typst.contains("#columns(2, gutter: 12pt)["));
        let rendered = render_pdf(&typst, &ImageMap::new(), &RenderConfig::default())?;
        assert!(rendered.pdf.starts_with(b"%PDF-"));
        assert!(warnings.is_empty(), "{warnings:?}");
        Ok(())
    }

    #[test]
    fn tall_table_headers_keep_every_paragraph_and_footnote() -> Result<(), Box<dyn StdError>> {
        let converter = Converter::new(Options::default(), ParserOptions::builder())?;
        let source = WarningSource::new("pdf");
        for with_notes in [true, false] {
            let mut input =
                String::from("[cols=\"1,2\",options=\"header\"]\n|===\n|Item |Details\n");
            for i in 0..58 {
                write!(input, "\nEntry{i:02}.")?;
                if with_notes {
                    write!(input, "footnote:[Note{i:02}.]")?;
                }
                input.push('\n');
            }
            input.push_str("\n|First |Second\n|===\n\nAfterwards.\n");
            let parsed = parse(&input, &ParserOptions::default())?;
            let mut warnings = Vec::new();
            let mut diagnostics = Diagnostics::new(&source, &mut warnings);
            let markup = converter.convert_to_typst_source(parsed.document(), &mut diagnostics)?;
            // Check before compiling. Repeating this row with its notes
            // can prevent Typst from ever reaching the first body row.
            assert!(!markup.contains("table.header("));
            let rendered = render_pdf(&markup, &ImageMap::new(), &RenderConfig::default())?;
            assert!(warnings.is_empty(), "{warnings:?}");
            assert!(rendered.warnings.is_empty(), "{:?}", rendered.warnings);
            let pdf = PdfDocument::load_mem(&rendered.pdf)?;
            let pages = pdf.get_pages().into_keys().collect::<Vec<_>>();
            assert!(pages.len() > 1);
            let text = pdf.extract_text(&pages)?;
            for i in 0..58 {
                assert_eq!(text.matches(&format!("Entry{i:02}.")).count(), 1);
                assert_eq!(
                    text.matches(&format!("Note{i:02}.")).count(),
                    usize::from(with_notes)
                );
            }
            for expected in ["Item", "Details", "First", "Second", "Afterwards."] {
                assert_eq!(text.matches(expected).count(), 1, "{expected}");
            }
            let headers = pdf
                .objects
                .values()
                .filter_map(|object| object.as_dict().ok())
                .filter_map(|dict| dict.get(b"S").and_then(Object::as_name).ok())
                .filter(|&role| role == b"TH")
                .count();
            assert_eq!(headers, 2);
        }
        Ok(())
    }

    #[test]
    fn table_headers_can_repeat_a_reference_but_define_a_note_only_once()
    -> Result<(), Box<dyn StdError>> {
        let rows = "|One |Two\n".repeat(90);
        for (start, header, repeats) in [
            ("", "*Label footnote:a[Explanation.]*", false),
            (
                "Intro.footnote:a[Explanation.]",
                "*Label footnote:a[]*",
                true,
            ),
        ] {
            let input = format!(
                "{start}\n\n[cols=\"1,1\",options=\"header\"]\n|===\n|Name |{header}\n{rows}|===\n"
            );
            let pages = rendered_page_texts(&input)?;
            assert!(pages.len() > 1);
            assert_eq!(pages.join("").matches("Explanation.").count(), 1);
            let headers = pages.iter().filter(|page| page.contains("Label")).count();
            assert_eq!(headers, if repeats { pages.len() } else { 1 });
        }
        Ok(())
    }

    #[test]
    fn only_headers_that_may_contain_labels_need_a_first_match_query()
    -> Result<(), Box<dyn StdError>> {
        let converter = Converter::new(Options::default(), ParserOptions::builder())?;
        let source = WarningSource::new("pdf");
        for (header, destination, query) in [
            ("Description", "start", false),
            ("[[here]]Description", "here", true),
            ("[#here]#Description#", "here", true),
        ] {
            let input = format!(
                "= Guide\n\n[#start]\n== Start\n\nSee <<{destination}>>.\n\n[options=header]\n|===\n|{header}\n|Body\n|===\n"
            );
            let parsed = parse(&input, &ParserOptions::default())?;
            let mut warnings = Vec::new();
            let mut diagnostics = Diagnostics::new(&source, &mut warnings);
            let typst = converter.convert_to_typst_source(parsed.document(), &mut diagnostics)?;
            let label = encode_label(destination);
            let expected = if query {
                format!("#context link(query(<{label}>).first().location())")
            } else {
                format!("#link(<{label}>)")
            };
            assert!(typst.contains(&expected), "{typst}");
            assert!(warnings.is_empty(), "{warnings:?}");
        }
        Ok(())
    }

    #[test]
    fn section_notitle_hides_only_the_body_heading() -> Result<(), Box<dyn StdError>> {
        let parsed = parse(
            "= Section metadata\n:toc:\n:sectnums:\n\nSee <<hidden-section>>.\n\n[#hidden-section%notitle]\n== Hidden *Section*\n\nHidden section body.\n\n=== Child Section\n\nChild body.\n\n[discrete#visible-discrete%notitle]\n=== Visible Discrete\n",
            &ParserOptions::default(),
        )?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?;
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);

        let typst = converter.convert_to_typst_source(parsed.document(), &mut diagnostics)?;
        let label = encode_label("hidden-section");

        assert!(
            typst.contains(&format!(
                r##"(label: <{label}>, depth: 0, body: [#"1. "#"Hidden "#strong[#"Section"]]),"##
            )),
            "{typst}"
        );
        assert!(typst.contains(&format!("#link(<{label}>)[")), "{typst}");
        assert!(
            typst.contains(&format!(
                "#place[#hide[#heading(level: 1)[#\"1. \"#\"Hidden \"#strong[#\"Section\"]] <{label}>]]"
            )),
            "{typst}"
        );
        assert!(
            !typst.contains(&format!(
                "\n#heading(level: 1)[#\"1. \"#\"Hidden \"#strong[#\"Section\"]] <{label}>"
            )),
            "{typst}"
        );
        assert!(
            typst.contains("#heading(level: 2)[#\"1.1. \"#\"Child Section\"]"),
            "{typst}"
        );
        assert!(
            typst.contains("#heading(level: 2, outlined: false)[#\"Visible Discrete\"]"),
            "{typst}"
        );

        let rendered = render_pdf(&typst, &ImageMap::new(), &RenderConfig::default())?;
        assert!(rendered.pdf.starts_with(b"%PDF-"));
        let pdf = PdfDocument::load_mem(&rendered.pdf)?;
        let pages = pdf.get_pages().keys().copied().collect::<Vec<_>>();
        let text = pdf.extract_text(&pages)?;
        let normalized_text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        assert_eq!(
            normalized_text.matches("1. Hidden Section").count(),
            1,
            "{normalized_text}"
        );
        assert!(text.contains("Visible Discrete"), "{text}");

        assert!(pdf_contains_outline_title(&pdf, "1. Hidden Section"));
        assert!(warnings.is_empty(), "{warnings:?}");
        Ok(())
    }

    #[test]
    fn lead_role_and_automatic_preamble_lead_use_larger_text() -> Result<(), Box<dyn StdError>> {
        let parsed = parse(
            "= Lead paragraphs\n\nAutomatic lead paragraph.\n\nSecond preamble paragraph.\n\n== Section\n\nNormal section paragraph.\n\n[.lead]\nExplicit lead paragraph.\n",
            &ParserOptions::default(),
        )?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?;
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);

        let typst = converter.convert_to_typst_source(parsed.document(), &mut diagnostics)?;

        assert!(
            typst.contains("#text(size: 1.25em)[#\"Automatic lead paragraph.\"]"),
            "{typst}"
        );
        assert!(
            typst.contains("#text(size: 1.25em)[#\"Explicit lead paragraph.\"]"),
            "{typst}"
        );
        assert!(
            !typst.contains("#text(size: 1.25em)[#\"Second preamble paragraph.\"]"),
            "{typst}"
        );
        assert!(
            !typst.contains("#text(size: 1.25em)[#\"Normal section paragraph.\"]"),
            "{typst}"
        );
        assert!(warnings.is_empty(), "{warnings:?}");
        let rendered = render_pdf(&typst, &ImageMap::new(), &RenderConfig::default())?;
        assert!(rendered.pdf.starts_with(b"%PDF-"));

        let parsed = parse(
            "= Existing role\n\n[.other]\nRole prevents automatic lead.\n\n== Section\n",
            &ParserOptions::default(),
        )?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?;
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);

        let typst = converter.convert_to_typst_source(parsed.document(), &mut diagnostics)?;

        assert!(
            !typst.contains("#text(size: 1.25em)[#\"Role prevents automatic lead.\"]"),
            "{typst}"
        );
        assert!(warnings.is_empty(), "{warnings:?}");
        Ok(())
    }

    #[test]
    fn index_catalog_uses_custom_theme_columns_and_gap() -> Result<(), Box<dyn StdError>> {
        let parsed = parse(
            "Visible ((alpha)) and ((beta)).\n\n[index]\n== Index\n",
            &ParserOptions::default(),
        )?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?;
        let mut theme = Theme::default();
        theme.index.columns = 3;
        theme.index.column_gap_pt = None;
        theme.typography.body_size_pt = 12.5;
        let assets = ImageMap::new();
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        let emit_options = converter.emit_options(
            parsed.document(),
            None,
            &[],
            &LoadedTheme::default(),
            &mut diagnostics,
        );
        let page_numbering = converter.page_numbering_plan(parsed.document(), &theme);

        let typst_with_default_gap = converter.emit_typst_source(
            parsed.document(),
            &assets,
            &collect_pdf_preparation(parsed.document()),
            TypstSourceConfig::new(&theme, &emit_options, page_numbering),
            &mut diagnostics,
        )?;
        assert!(typst_with_default_gap.contains("#columns(3, gutter: 12.5pt)["));

        theme.index.column_gap_pt = Some(18.5);
        let typst = converter.emit_typst_source(
            parsed.document(),
            &assets,
            &collect_pdf_preparation(parsed.document()),
            TypstSourceConfig::new(&theme, &emit_options, page_numbering),
            &mut diagnostics,
        )?;
        assert!(typst.contains("#columns(3, gutter: 18.5pt)["));
        let rendered = render_pdf(&typst, &assets, &RenderConfig::default())?;
        assert!(rendered.pdf.starts_with(b"%PDF-"));

        theme.index.columns = 1;
        let single_column_typst = converter.emit_typst_source(
            parsed.document(),
            &assets,
            &collect_pdf_preparation(parsed.document()),
            TypstSourceConfig::new(&theme, &emit_options, page_numbering),
            &mut diagnostics,
        )?;
        assert!(!single_column_typst.contains("#columns("));
        assert!(warnings.is_empty(), "{warnings:?}");
        Ok(())
    }

    #[test]
    fn print_media_index_uses_plain_unique_page_ranges() -> Result<(), Box<dyn StdError>> {
        let parsed = parse(
            "= Print index\n:media: print\n:index-pagenum-sequence-style: page\n\nFirst ((term)) and same-page ((term)).\n\n<<<\n\nSecond ((term)).\n\n<<<\n\nA page without the indexed term.\n\n<<<\n\nFourth ((term)).\n\n[index]\n== Index\n",
            &ParserOptions::default(),
        )?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?;
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);

        let typst = converter.convert_to_typst_source(parsed.document(), &mut diagnostics)?;

        assert!(typst.contains(
            "#_acdc_index_pages((<__indexterm-1>,<__indexterm-2>,<__indexterm-3>,<__indexterm-4>,), \"print\")"
        ));
        let rendered = render_pdf(&typst, &ImageMap::new(), &RenderConfig::default())?;
        let pdf = PdfDocument::load_mem(&rendered.pdf)?;
        let pages = pdf.get_pages().keys().copied().collect::<Vec<_>>();
        let text = pdf.extract_text(&pages)?;
        let normalized_text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(normalized_text.contains("T term , 1-2, 4"), "{text}");
        let link_annotations = pdf
            .objects
            .values()
            .filter(|object| {
                object.as_dict().is_ok_and(|dictionary| {
                    matches!(dictionary.get(b"Subtype"), Ok(Object::Name(name)) if name == b"Link")
                })
            })
            .count();
        assert_eq!(link_annotations, 0);
        assert!(warnings.is_empty(), "{warnings:?}");
        Ok(())
    }

    #[test]
    fn audio_blocks_render_clickable_static_fallbacks() -> Result<(), Box<dyn StdError>> {
        let parsed = parse(
            "= Audio fallbacks\n:imagesdir: media library\n\n.Local episode\n[[local-audio]]\naudio::clips/demo episode.mp3[]\n\naudio::https://example.com/podcast episode.mp3[start=5,end=10,opts=\"autoplay,loop,nocontrols\"]\n",
            &ParserOptions::default(),
        )?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?;
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);

        let typst = converter.convert_to_typst_source(parsed.document(), &mut diagnostics)?;

        assert!(typst.contains(
            "#\"►\u{a0}\"#link(\"media%20library/clips/demo%20episode.mp3\")[#\"media%20library/clips/demo%20episode.mp3\"]#\" \"#emph[#\"(audio)\"]"
        ));
        assert!(typst.contains(
            "#\"►\u{a0}\"#link(\"https://example.com/podcast%20episode.mp3\")[#\"https://example.com/podcast%20episode.mp3\"]#\" \"#emph[#\"(audio)\"]"
        ));
        assert!(typst.contains("#imagecaption[#\"Local episode\"]"));
        assert_eq!(warnings.len(), 1);
        let warning = warnings
            .first()
            .ok_or_else(|| IoError::other("missing static media fallback warning"))?;
        assert_eq!(
            warning.message,
            "interactive media playback is unavailable in static PDF output; rendering clickable source links",
        );
        assert_eq!(
            warning.advice(),
            Some("Use the HTML backend when in-document playback is required."),
        );
        assert_eq!(
            warning
                .source_location()
                .map(|location| location.location.start.line),
            Some(4)
        );

        let rendered = render_pdf(&typst, &ImageMap::new(), &RenderConfig::default())?;
        let pdf = PdfDocument::load_mem(&rendered.pdf)?;
        let pages = pdf.get_pages().keys().copied().collect::<Vec<_>>();
        let text = pdf.extract_text(&pages)?;
        let normalized_text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(normalized_text.contains("Audio fallbacks"), "{text}");
        assert!(
            normalized_text
                .contains("media%20library/clips/demo%20episode.mp3 (audio) Local episode"),
            "{text}",
        );
        assert!(
            normalized_text.contains("https://example.com/podcast%20episode.mp3 (audio)"),
            "{text}",
        );
        let targets = external_link_targets(&pdf);
        assert_eq!(
            targets,
            [
                "https://example.com/podcast%20episode.mp3".to_string(),
                "media%20library/clips/demo%20episode.mp3".to_string(),
            ]
        );
        Ok(())
    }

    #[test]
    fn video_blocks_preserve_clickable_static_sources() -> Result<(), Box<dyn StdError>> {
        let parsed = parse(
            "= Video fallbacks\n:imagesdir: media\n\n.Local formats\n[[local-video]]\nvideo::clips/demo clip.mp4,clips/demo clip.webm[]\n\nvideo::https://media.example.test/demo clip.mp4[]\n\nvideo::dQw4w9WgXcQ[youtube,start=10,end=20,opts=\"autoplay,loop\"]\n\nvideo::76979871[vimeo,start=10,opts=muted]\n",
            &ParserOptions::default(),
        )?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?;
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);

        let typst = converter.convert_to_typst_source(parsed.document(), &mut diagnostics)?;

        for (target, kind) in [
            (
                "media/clips/demo%20clip.mp4,clips/demo%20clip.webm",
                "video",
            ),
            ("https://media.example.test/demo%20clip.mp4", "video"),
            (
                "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=10&end=20",
                "YouTube video",
            ),
            ("https://vimeo.com/76979871#t=10", "Vimeo video"),
        ] {
            assert!(
                typst.contains(&format!(
                    "#link(\"{target}\")[#\"{target}\"]#\" \"#emph[#\"({kind})\"]"
                )),
                "missing {target} in generated Typst",
            );
        }
        assert!(typst.contains("#imagecaption[#\"Local formats\"]"));
        assert_eq!(warnings.len(), 1);
        assert_eq!(
            warnings.first().map(|warning| warning.message.as_ref()),
            Some(
                "interactive media playback is unavailable in static PDF output; rendering clickable source links"
            ),
        );

        let rendered = render_pdf(&typst, &ImageMap::new(), &RenderConfig::default())?;
        let pdf = PdfDocument::load_mem(&rendered.pdf)?;
        assert_eq!(
            external_link_targets(&pdf),
            [
                "https://media.example.test/demo%20clip.mp4".to_string(),
                "https://vimeo.com/76979871#t=10".to_string(),
                "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=10&end=20".to_string(),
                "media/clips/demo%20clip.mp4,clips/demo%20clip.webm".to_string(),
            ]
        );
        Ok(())
    }

    #[test]
    fn video_poster_is_a_linked_static_fallback() -> Result<(), Box<dyn StdError>> {
        let directory = tempdir()?;
        let media_directory = directory.path().join("media library");
        std::fs::create_dir(&media_directory)?;
        write(
            media_directory.join("poster file.svg"),
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="160" height="90"><rect width="160" height="90" fill="#334155"/></svg>"##,
        )?;
        let parsed = parse(
            "= Video poster\n:imagesdir: media library\n\n.Poster title\n[[poster-video]]\nvideo::demo.mp4[poster=poster file.svg]\n",
            &ParserOptions::builder()
                .with_safe_mode(acdc_parser::SafeMode::Unsafe)
                .build()?,
        )?;
        let typst_path = directory.path().join("video-poster.typ");
        let converter = Converter::new(
            Options::builder()
                .safe_mode(acdc_parser::SafeMode::Unsafe)
                .build(),
            ParserOptions::builder()
                .with_safe_mode(acdc_parser::SafeMode::Unsafe)
                .with_attributes(
                    acdc_parser::DocumentAttributes::from(parsed.document().attributes())
                        .into_inputs(),
                ),
        )?
        .with_pdf_options(PdfOptions {
            emit_typst: Some(typst_path.clone()),
            ..PdfOptions::default()
        });
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);

        let rendered = converter.render_document(
            parsed.document(),
            Some(&directory.path().join("document.adoc")),
            &mut diagnostics,
        )?;

        assert_eq!(rendered.resolved_document_image_count, 1);
        let typst = std::fs::read_to_string(typst_path)?;
        assert!(
            typst.contains("alt: \"poster file\", destination: \"media%20library/demo.mp4\")"),
            "{typst}",
        );
        assert!(typst.contains("#imagecaption[#\"Poster title\"]"));
        assert!(!typst.contains("Figure 1."));
        assert!(!typst.contains("#\"demo.mp4\""));
        assert_eq!(warnings.len(), 1);
        assert_eq!(
            warnings.first().map(|warning| warning.message.as_ref()),
            Some(
                "interactive media playback is unavailable in static PDF output; rendering clickable source links"
            ),
        );

        let pdf = PdfDocument::load_mem(&rendered.pdf)?;
        assert_eq!(
            external_link_targets(&pdf),
            ["media%20library/demo.mp4".to_string()]
        );
        Ok(())
    }

    #[test]
    fn inline_icon_failures_warn_for_each_macro_occurrence() -> Result<(), Box<dyn StdError>> {
        let font_warnings = render_warnings(
            ":icons: font\n\nicon:not-a-real-icon[] icon:another-missing[alt=Custom,size=2x,title=Title] icon:not-a-real-icon[] icon:heart[alt=Love,size=2x,title=Title]\n",
        )?;
        assert_eq!(font_warnings.len(), 3);
        assert_eq!(
            font_warnings
                .iter()
                .filter_map(Warning::source_location)
                .map(|location| location.location.start.line)
                .collect::<Vec<_>>(),
            [3, 3, 3]
        );
        assert_eq!(
            font_warnings
                .iter()
                .map(|warning| warning.message.as_ref())
                .collect::<Vec<_>>(),
            [
                "not-a-real-icon is not a valid icon name in the built-in icon set",
                "another-missing is not a valid icon name in the built-in icon set",
                "not-a-real-icon is not a valid icon name in the built-in icon set",
            ]
        );

        let directory = tempdir()?;
        write(
            directory.path().join("heart.svg"),
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><path d="M0 0h10v10H0z"/></svg>"#,
        )?;
        let image_warnings = render_warnings(&format!(
            ":icons: svg\n:iconsdir: {}\n\nicon:not-a-real-icon[] icon:another-missing[alt=Custom,size=2x,title=Title] icon:not-a-real-icon[] icon:heart[alt=Love,size=2x,title=Title]\n",
            directory.path().display()
        ))?;
        assert_eq!(image_warnings.len(), 3);
        assert_eq!(
            image_warnings
                .iter()
                .filter_map(Warning::source_location)
                .map(|location| location.location.start.line)
                .collect::<Vec<_>>(),
            [4, 4, 4]
        );
        assert!(
            image_warnings
                .iter()
                .all(|warning| { warning.message.starts_with("image icon for '") })
        );
        assert_eq!(
            image_warnings
                .iter()
                .map(|warning| {
                    if warning.message.contains("'not-a-real-icon'") {
                        Some("not-a-real-icon")
                    } else if warning.message.contains("'another-missing'") {
                        Some("another-missing")
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>(),
            [
                Some("not-a-real-icon"),
                Some("another-missing"),
                Some("not-a-real-icon"),
            ]
        );

        let text_warnings = render_warnings(
            "icon:not-a-real-icon[] icon:not-a-real-icon[alt=Custom,size=2x,title=Title]\n",
        )?;
        assert!(text_warnings.is_empty(), "{text_warnings:?}");

        let attribution_warnings = render_warnings(
            ":icons: font\n\n[quote, 'icon:not-a-real-icon[]', 'icon:another-missing[]']\n____\nQuoted text.\n____\n",
        )?;
        assert_eq!(
            attribution_warnings
                .iter()
                .map(|warning| warning.message.as_ref())
                .collect::<Vec<_>>(),
            [
                "not-a-real-icon is not a valid icon name in the built-in icon set",
                "another-missing is not a valid icon name in the built-in icon set",
            ]
        );
        Ok(())
    }

    #[test]
    fn captioned_block_xrefs_honor_source_order_styles() -> Result<(), Box<dyn StdError>> {
        let parsed = parse(
            "= Caption cross-references\n:figure-caption: BeforeFigure\n:table-caption: BeforeTable\n:xrefstyle: short\n\nForward short: <<figure-target>> and <<table-target>>.\n\n:xrefstyle: full\n\nForward full: <<figure-target>> and <<table-target>>.\n\n:xrefstyle: basic\n\nBasic: <<figure-target>> and <<table-target>>.\n\n:figure-caption: TargetFigure\n:table-caption: TargetTable\n\n[[figure-target]]\n.A figure title\nimage::missing-reference-image.svg[Missing]\n\n[[table-target]]\n.A table title\n|===\n|Cell\n|===\n\n:figure-caption: AfterFigure\n:table-caption: AfterTable\n:xrefstyle: short\n\nBackward short: <<figure-target>> and <<table-target>>.\n\n:xrefstyle: full\n\nBackward full: <<figure-target>> and <<table-target>>.\n",
            &ParserOptions::default(),
        )?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?;
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);

        let rendered = converter.render_document(parsed.document(), None, &mut diagnostics)?;
        let pdf = PdfDocument::load_mem(&rendered.pdf)?;
        let pages = pdf.get_pages().keys().copied().collect::<Vec<_>>();
        let text = pdf.extract_text(&pages)?;
        let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut failures = Vec::new();
        for expected in [
            "Forward short: TargetFigure 1 and BeforeTable 1",
            "Forward full: TargetFigure 1, “A figure title” and BeforeTable 1, “A table title”",
            "Basic: A figure title and A table title",
            "Backward short: TargetFigure 1 and AfterTable 1",
            "Backward full: TargetFigure 1, “A figure title” and AfterTable 1, “A table title”",
        ] {
            if !normalized.contains(expected) {
                failures.push(format!("expected {expected:?} in {text:?}"));
            }
        }

        assert!(failures.is_empty(), "{}", failures.join("\n"));
        Ok(())
    }

    #[test]
    fn interdocument_xref_macros_link_to_other_pdf_documents() -> Result<(), Box<dyn StdError>> {
        let parsed = parse(
            "Empty: xref:Other.adoc[].\n\nExplicit: xref:Other.adoc[Other].\n\nShorthand: <<Other.adoc>>.\n\nFragment: xref:Foo#Bar[].\n\n== Other.adoc\n\n== Foo#Bar\n",
            &ParserOptions::default(),
        )?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?;
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);

        let typst = converter.convert_to_typst_source(parsed.document(), &mut diagnostics)?;
        for expected in [
            "#link(\"Other.pdf\")[#\"Other.pdf\"]".to_string(),
            "#link(\"Other.pdf\")[#\"Other\"]".to_string(),
            format!("#link(<{}>)[#\"Other.adoc\"]", encode_label("_other_adoc")),
            "#link(\"Foo.pdf#Bar\")[#\"Foo.pdf\"]".to_string(),
        ] {
            assert!(
                typst.contains(&expected),
                "expected {expected:?} in {typst}"
            );
        }

        let rendered = render_pdf(&typst, &ImageMap::new(), &RenderConfig::default())?;
        let pdf = PdfDocument::load_mem(&rendered.pdf)?;
        assert_eq!(
            external_link_targets(&pdf),
            ["Foo.pdf#Bar", "Other.pdf", "Other.pdf"]
        );
        assert!(warnings.is_empty(), "{warnings:?}");
        Ok(())
    }

    #[test]
    fn compat_mode_keeps_natural_reference_unresolved() -> Result<(), Box<dyn StdError>> {
        let parsed = parse(
            "= Document\n:compat-mode:\n\nNatural: <<Syntax Highlighting>>.\n\nExplicit: <<_syntax_highlighting>>.\n\n== Syntax Highlighting\n",
            &ParserOptions::default(),
        )?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?;
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);

        let typst = converter.convert_to_typst_source(parsed.document(), &mut diagnostics)?;
        let section_label = encode_label("_syntax_highlighting");
        assert!(typst.contains("#\"[Syntax Highlighting]\""), "{typst}");
        assert_eq!(
            typst.matches(&format!("#link(<{section_label}>)")).count(),
            1
        );

        let rendered = render_pdf(&typst, &ImageMap::new(), &RenderConfig::default())?;
        let pdf = PdfDocument::load_mem(&rendered.pdf)?;
        let pages = pdf.get_pages().keys().copied().collect::<Vec<_>>();
        let text = pdf.extract_text(&pages)?;
        let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(
            normalized.contains("Natural: [Syntax Highlighting]."),
            "{text}"
        );
        assert!(
            normalized.contains("Explicit: Syntax Highlighting"),
            "{text}"
        );
        let link_annotations = pdf
            .objects
            .values()
            .filter(|object| {
                object.as_dict().is_ok_and(|dictionary| {
                    matches!(dictionary.get(b"Subtype"), Ok(Object::Name(name)) if name == b"Link")
                })
            })
            .count();
        assert_eq!(link_annotations, 1);
        assert!(warnings.is_empty(), "{warnings:?}");
        Ok(())
    }

    #[test]
    fn passthroughs_are_restored_before_natural_xref_resolution() -> Result<(), Box<dyn StdError>> {
        let parsed = parse(
            "Title macro: <<Pass raw Title>>.\nTitle plus: <<Plus raw Title>>.\nTarget macro: <<Target pass:[raw] Title>>.\nTarget plus: <<Target +raw+ Title>>.\nMissing macro: <<Missing pass:[raw] Title>>.\nMissing plus: <<Missing +raw+ Title>>.\nControl: <<Control Title>>.\n\n== Pass pass:[raw] Title\n\n== Plus +raw+ Title\n\n== Target raw Title\n\n== Control Title\n",
            &ParserOptions::default(),
        )?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?;
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);

        let typst = converter.convert_to_typst_source(parsed.document(), &mut diagnostics)?;
        for (target, count) in [
            ("_pass_raw_title", 1),
            ("_plus_raw_title", 1),
            ("_control_title", 1),
        ] {
            let label = encode_label(target);
            assert_eq!(typst.matches(&format!("#link(<{label}>)")).count(), count);
        }
        assert_eq!(typst.matches("#\"[Target raw Title]\"").count(), 2);
        assert_eq!(typst.matches("#\"[Missing raw Title]\"").count(), 2);
        assert!(!typst.contains('\u{fffd}'), "{typst}");

        let rendered = render_pdf(&typst, &ImageMap::new(), &RenderConfig::default())?;
        let pdf = PdfDocument::load_mem(&rendered.pdf)?;
        let pages = pdf.get_pages().keys().copied().collect::<Vec<_>>();
        let text = pdf.extract_text(&pages)?;
        let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
        for expected in [
            "Title macro: Pass raw Title",
            "Title plus: Plus raw Title",
            "Target macro: [Target raw Title].",
            "Target plus: [Target raw Title].",
            "Missing macro: [Missing raw Title].",
            "Missing plus: [Missing raw Title].",
            "Control: Control Title",
        ] {
            assert!(
                normalized.contains(expected),
                "expected {expected:?} in {text:?}"
            );
        }
        let link_annotations = pdf
            .objects
            .values()
            .filter(|object| {
                object.as_dict().is_ok_and(|dictionary| {
                    matches!(dictionary.get(b"Subtype"), Ok(Object::Name(name)) if name == b"Link")
                })
            })
            .count();
        assert_eq!(link_annotations, 3);
        assert!(warnings.is_empty(), "{warnings:?}");
        Ok(())
    }

    #[test]
    fn captions_and_cross_reference_text_preserve_inline_formatting()
    -> Result<(), Box<dyn StdError>> {
        let parsed = parse(
            "= Formatted captions and references\n:subject-name: Ada\n:xrefstyle: basic\n\nBasic: <<table-target>>.\n\nExplicit: xref:table-target[Own *bold* _italic_ `mono` {subject-name} link:https://example.com[link]].\n\n:xrefstyle: full\n\nFull: <<table-target>>.\n\n[[table-target]]\n.Caption *bold* _italic_ `mono` {subject-name}\n|===\n|Cell\n|===\n",
            &ParserOptions::default(),
        )?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?;
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);

        let typst = converter.convert_to_typst_source(parsed.document(), &mut diagnostics)?;
        for expected in [
            "#link(<id-7461626c652d746172676574>)[#\"Caption \"#strong[#\"bold\"]#\" \"#emph[#\"italic\"]#\" \"#raw(\"mono\")#\" Ada\"]",
            "#link(<id-7461626c652d746172676574>)[#\"Own \"#strong[#\"bold\"]#\" \"#emph[#\"italic\"]#\" \"#raw(\"mono\")#\" Ada \"#link(\"https://example.com\")[#\"link\"]]",
            "#link(<id-7461626c652d746172676574>)[#\"Table 1\"#\", “\"#\"Caption \"#strong[#\"bold\"]#\" \"#emph[#\"italic\"]#\" \"#raw(\"mono\")#\" Ada\"#\"”\"]",
            "#blocktitle[#\"Table 1. \"#\"Caption \"#strong[#\"bold\"]#\" \"#emph[#\"italic\"]#\" \"#raw(\"mono\")#\" Ada\"]",
        ] {
            assert!(typst.contains(expected), "expected {expected:?} in {typst}");
        }

        let rendered = converter.render_document(parsed.document(), None, &mut diagnostics)?;
        let pdf = PdfDocument::load_mem(&rendered.pdf)?;
        let pages = pdf.get_pages().keys().copied().collect::<Vec<_>>();
        let text = pdf.extract_text(&pages)?;
        let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
        for expected in [
            "Basic: Caption bold italic mono Ada",
            "Explicit: Own bold italic mono Ada link",
            "Full: Table 1, “Caption bold italic mono Ada”",
            "Table 1. Caption bold italic mono Ada",
        ] {
            assert!(
                normalized.contains(expected),
                "expected {expected:?} in {text:?}"
            );
        }
        Ok(())
    }

    #[test]
    fn document_title_id_is_a_pdf_destination_and_reference_target() -> Result<(), Box<dyn StdError>>
    {
        let parsed = parse(
            "[[unused-header-anchor]]\n[[document-header]]\n= Main *Title*: Subtitle _Details_\n\nSee <<document-header>>.\n",
            &ParserOptions::default(),
        )?;
        assert!(parsed.warnings().is_empty(), "{:?}", parsed.warnings());

        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?;
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        let rendered = converter.render_document(parsed.document(), None, &mut diagnostics)?;
        let pdf = PdfDocument::load_mem(&rendered.pdf)?;

        let (_, names) = pdf.dereference(pdf.catalog()?.get(b"Names")?)?;
        let (_, destinations) = pdf.dereference(names.as_dict()?.get(b"Dests")?)?;
        let (_, entries) = pdf.dereference(destinations.as_dict()?.get(b"Names")?)?;
        let destination_names = entries
            .as_array()?
            .as_chunks::<2>()
            .0
            .iter()
            .map(|[name, _]| lopdf::decode_text_string(name))
            .collect::<Result<Vec<_>, _>>()?;
        assert!(
            destination_names.contains(&"document-header".to_owned()),
            "{destination_names:?}"
        );
        assert!(
            !destination_names.contains(&"unused-header-anchor".to_owned()),
            "{destination_names:?}"
        );

        let pages = pdf.get_pages().keys().copied().collect::<Vec<_>>();
        let text = pdf.extract_text(&pages)?;
        let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(
            normalized.contains("See Main Title : Subtitle Details ."),
            "{text}"
        );
        assert!(warnings.is_empty(), "{warnings:?}");
        Ok(())
    }

    #[test]
    fn pdf_labels_encode_each_utf8_byte_as_two_lowercase_digits() {
        assert_eq!(encode_label("\0\n \u{7f}é🦀"), "id-000a207fc3a9f09fa680");
    }

    #[test]
    fn labels_are_typst_safe_and_collision_resistant() {
        assert_eq!(encode_label(""), "id");
        assert_eq!(encode_label("a.b"), "id-612e62");
        assert_ne!(encode_label("a.b"), encode_label("a/b"));
        assert_ne!(encode_label("é"), encode_label("è"));
        assert!(
            encode_label("punctuation / and unicode 🦀")
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || character == '-')
        );
    }

    #[test]
    fn explicit_page_header_title_does_not_replace_document_metadata()
    -> Result<(), Box<dyn StdError>> {
        let parsed = parse(
            "= Main *Title*: Subtitle _Part_\n\nBody.\n",
            &ParserOptions::default(),
        )?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?
        .with_pdf_options(PdfOptions {
            title: Some("Explicit Header".to_owned()),
            ..PdfOptions::default()
        });
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);

        let options = converter.emit_options(
            parsed.document(),
            None,
            &[],
            &LoadedTheme::default(),
            &mut diagnostics,
        );

        assert_eq!(
            options.page_header_title.as_deref(),
            Some("Explicit Header")
        );
        assert_eq!(
            options.metadata.title.as_deref(),
            Some("Main Title: Subtitle Part")
        );
        assert!(warnings.is_empty(), "{warnings:?}");
        Ok(())
    }

    #[test]
    fn document_language_maps_to_typst_language_and_region() {
        for (value, language, region) in [
            ("pt", "pt", None),
            ("PT-br", "pt", Some("BR")),
            ("pt_BR", "pt", Some("BR")),
            ("eng-US", "eng", Some("US")),
        ] {
            assert_eq!(
                parse_document_locale(value),
                DocumentLocale::try_from_codes(language, region),
            );
        }

        assert_eq!(
            parse_document_locale("english"),
            Err(TypstError::InvalidLanguage {
                value: "english".to_owned(),
            }),
        );
        for (value, region) in [
            ("pt-BRA", "BRA"),
            ("pt-BR-extra", "BR-extra"),
            ("pt_BR-extra", "BR-extra"),
        ] {
            assert_eq!(
                parse_document_locale(value),
                Err(TypstError::InvalidRegion {
                    value: region.to_owned(),
                }),
            );
        }
    }

    #[test]
    fn unsupported_document_language_warns_and_uses_english() -> Result<(), Box<dyn StdError>> {
        let parsed = parse(
            "= Invalid Language\n:lang: english\n\nBody.\n",
            &ParserOptions::default(),
        )?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?;
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);

        let options = converter.emit_options(
            parsed.document(),
            None,
            &[],
            &LoadedTheme::default(),
            &mut diagnostics,
        );

        assert_eq!(options.locale, DocumentLocale::default());
        assert_eq!(warnings.len(), 1);
        let warning = warnings
            .first()
            .ok_or_else(|| IoError::other("missing document language warning"))?;
        assert_eq!(
            warning.message,
            "invalid language code `english`: expected two or three ASCII letters; using English for PDF text",
        );
        assert_eq!(
            warning.advice(),
            Some(
                "Set `:lang:` to a two- or three-letter language code, optionally followed by `-` or `_` and a two-letter region, for example `pt-BR`."
            )
        );
        Ok(())
    }

    #[test]
    fn named_footnote_references_preserve_parser_assigned_numbers() -> Result<(), Box<dyn StdError>>
    {
        let parsed = parse(
            "Alpha marker.footnote:alpha[Alpha note.]\n\nBeta marker.footnote:beta[Beta note.]\n\nAlpha repeat.footnote:alpha[].\n\nBeta repeat.footnote:beta[].\n",
            &ParserOptions::default(),
        )?;
        assert_eq!(
            parsed
                .document()
                .footnotes()
                .map(acdc_parser::ast::FootnoteDefinitionRef::number)
                .collect::<Vec<_>>(),
            [1, 2]
        );

        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?;
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        let rendered = converter.render_document(parsed.document(), None, &mut diagnostics)?;

        assert!(rendered.pdf.starts_with(b"%PDF-"));
        let pdf = PdfDocument::load_mem(&rendered.pdf)?;
        let pages = pdf.get_pages().keys().copied().collect::<Vec<_>>();
        let text = pdf.extract_text(&pages)?;
        let lines = text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>();

        let alpha_marker = lines
            .iter()
            .position(|line| *line == "Alpha marker.")
            .ok_or_else(|| IoError::other("missing alpha marker"))?;
        let beta_marker = lines
            .iter()
            .position(|line| *line == "Beta marker.")
            .ok_or_else(|| IoError::other("missing beta marker"))?;
        let alpha_repeat = lines
            .iter()
            .position(|line| *line == "Alpha repeat.")
            .ok_or_else(|| IoError::other("missing alpha repeat"))?;
        let beta_repeat = lines
            .iter()
            .position(|line| *line == "Beta repeat.")
            .ok_or_else(|| IoError::other("missing beta repeat"))?;
        assert_eq!(lines.get(alpha_marker + 1), Some(&"1"), "{text}");
        assert_eq!(lines.get(beta_marker + 1), Some(&"2"), "{text}");
        assert_eq!(lines.get(alpha_repeat + 1), Some(&"1"), "{text}");
        assert_eq!(lines.get(beta_repeat + 1), Some(&"2"), "{text}");

        let alpha_note = lines
            .iter()
            .position(|line| *line == "Alpha note.")
            .ok_or_else(|| IoError::other("missing alpha footnote"))?;
        let beta_note = lines
            .iter()
            .position(|line| *line == "Beta note.")
            .ok_or_else(|| IoError::other("missing beta footnote"))?;
        assert_eq!(
            alpha_note.checked_sub(1).and_then(|index| lines.get(index)),
            Some(&"1"),
            "{text}"
        );
        assert_eq!(
            beta_note.checked_sub(1).and_then(|index| lines.get(index)),
            Some(&"2"),
            "{text}"
        );
        assert!(warnings.is_empty(), "{warnings:?}");
        Ok(())
    }

    #[test]
    fn covers_unnamed_and_named_footnote_reference_matrix() -> Result<(), Box<dyn StdError>> {
        let parsed = parse(
            "Unnamed marker.footnote:[Anonymous note.]\n\nSingle definition.footnote:single[Single note.]\n\nSingle reference.footnote:single[].\n\nMultiple definition.footnote:multiple[Multiple note.]\n\nMultiple reference one.footnote:multiple[].\n\nMultiple reference two.footnote:multiple[].\n",
            &ParserOptions::default(),
        )?;
        assert_eq!(
            parsed
                .document()
                .footnotes()
                .map(acdc_parser::ast::FootnoteDefinitionRef::id)
                .collect::<Vec<_>>(),
            [None, Some("single"), Some("multiple")]
        );

        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?;
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        let rendered = converter.render_document(parsed.document(), None, &mut diagnostics)?;
        assert!(rendered.pdf.starts_with(b"%PDF-"));
        let pdf = PdfDocument::load_mem(&rendered.pdf)?;
        let pages = pdf.get_pages().keys().copied().collect::<Vec<_>>();
        let text = pdf.extract_text(&pages)?;
        for expected in [
            "Anonymous note.",
            "Single note.",
            "Multiple note.",
            "Single reference.",
            "Multiple reference one.",
            "Multiple reference two.",
        ] {
            assert!(text.contains(expected), "missing {expected}: {text}");
        }
        assert!(warnings.is_empty(), "{warnings:?}");
        Ok(())
    }

    #[test]
    fn supports_footnotes_in_formatted_text_table_cells_titles_and_list_items()
    -> Result<(), Box<dyn StdError>> {
        let parsed = parse(
            "= Document\n\n== Heading footnote:title[Title note.]\n\nA *formatted footnote:formatted[Formatted note.]*.\n\n|===\n|Cell footnote:cell[Cell note.]\n|===\n\n* Item footnote:list[List note.]\n\nReferences footnote:title[], footnote:formatted[], footnote:cell[], and footnote:list[].\n",
            &ParserOptions::default(),
        )?;
        assert_eq!(
            parsed
                .document()
                .footnotes()
                .map(|footnote| (footnote.id(), footnote.number()))
                .collect::<Vec<_>>(),
            [
                (Some("title"), 1),
                (Some("formatted"), 2),
                (Some("cell"), 3),
                (Some("list"), 4)
            ]
        );

        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?;
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        let rendered = converter.render_document(parsed.document(), None, &mut diagnostics)?;
        assert!(rendered.pdf.starts_with(b"%PDF-"));
        let pdf = PdfDocument::load_mem(&rendered.pdf)?;
        let pages = pdf.get_pages().keys().copied().collect::<Vec<_>>();
        let text = pdf.extract_text(&pages)?;
        for expected in [
            "Heading",
            "formatted",
            "Cell",
            "Item",
            "Title note.",
            "Formatted note.",
            "Cell note.",
            "List note.",
        ] {
            assert!(text.contains(expected), "missing {expected}: {text}");
        }
        assert!(warnings.is_empty(), "{warnings:?}");
        Ok(())
    }

    #[test]
    fn pdf_safe_modes_map_to_image_source_policy() {
        assert_eq!(
            image_source_policy(SafeMode::Unsafe, false),
            SourcePolicy::Unrestricted
        );
        assert_eq!(
            image_source_policy(SafeMode::Safe, false),
            SourcePolicy::Confined {
                allow_network: true
            }
        );
        assert_eq!(
            image_source_policy(SafeMode::Server, false),
            SourcePolicy::Confined {
                allow_network: false
            }
        );
        assert_eq!(
            image_source_policy(SafeMode::Server, true),
            SourcePolicy::Confined {
                allow_network: true
            }
        );
        assert_eq!(
            image_source_policy(SafeMode::Secure, true),
            SourcePolicy::DenyAll
        );
    }

    #[test]
    fn oversized_theme_file_is_rejected_with_path_and_size() -> Result<(), Box<dyn StdError>> {
        let theme_file = NamedTempFile::new()?;
        let oversized = u64::try_from(MAX_THEME_FILE_BYTES)?.saturating_add(1);
        theme_file.as_file().set_len(oversized)?;

        let Err(Error::ThemeTooLarge {
            path,
            limit,
            actual,
        }) = read_theme_file(theme_file.path())
        else {
            return Err(IoError::other("oversized theme unexpectedly accepted").into());
        };
        assert_eq!(path, theme_file.path());
        assert_eq!(limit, MAX_THEME_FILE_BYTES);
        assert_eq!(actual, Some(oversized));
        Ok(())
    }

    #[test]
    fn invalid_custom_theme_reports_its_path() -> Result<(), Box<dyn StdError>> {
        let theme_file = NamedTempFile::new()?;
        write(theme_file.path(), "palette: [")?;
        let parsed = parse("A paragraph.\n", &ParserOptions::default())?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?
        .with_pdf_options(PdfOptions {
            theme: Some(theme_file.path().to_path_buf()),
            ..PdfOptions::default()
        });
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);

        let Err(Error::ThemeParse { path, .. }) =
            converter.convert_to_typst_source(parsed.document(), &mut diagnostics)
        else {
            return Err(IoError::other("invalid theme unexpectedly accepted").into());
        };
        assert_eq!(path, theme_file.path());
        Ok(())
    }

    #[test]
    fn emitted_typst_ends_with_one_newline() -> Result<(), Box<dyn StdError>> {
        let parsed = parse("A paragraph.\n", &ParserOptions::default())?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?;
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);

        let typst = converter.convert_to_typst_source(parsed.document(), &mut diagnostics)?;

        assert!(typst.ends_with('\n'));
        assert!(!typst.ends_with("\n\n"));
        Ok(())
    }

    #[test]
    fn block_image_float_fallback_warns_for_each_block_image() -> Result<(), Box<dyn StdError>> {
        let parsed = parse(
            "image::one.svg[float=left]\n\nimage::two.svg[float=right]\n\nimage::three.svg[float=invalid]\n\nBefore image:four.svg[float=left] after.\n",
            &ParserOptions::default(),
        )?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?;
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);

        let _ = converter.convert_to_typst_source(parsed.document(), &mut diagnostics)?;

        assert_eq!(warnings.len(), 2);
        assert_eq!(
            warnings
                .iter()
                .filter_map(Warning::source_location)
                .map(|location| location.location.start.line)
                .collect::<Vec<_>>(),
            [1, 3]
        );
        for warning in warnings {
            assert_eq!(
                warning.message,
                "block image side wrapping is not yet supported by the PDF backend, rendering the image on the requested side with following content below it",
            );
            assert_eq!(
                warning.advice(),
                Some(
                    "Use the HTML backend or Asciidoctor PDF for this feature until PDF backend support is added."
                ),
            );
        }
        Ok(())
    }

    #[test]
    fn hostile_theme_font_name_remains_literal_typst_data() -> Result<(), Box<dyn StdError>> {
        let hostile = r#"Acme"), size: 1pt)#undefined_function()//"#;
        let mut theme = Theme::default();
        theme
            .typography
            .body_font
            .fallback
            .insert(0, hostile.to_owned());
        let parsed = parse("A paragraph.\n", &ParserOptions::default())?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?;
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);

        let assets = ImageMap::new();
        let emit_options = converter.emit_options(
            parsed.document(),
            None,
            &[],
            &LoadedTheme::default(),
            &mut diagnostics,
        );
        let page_numbering = converter.page_numbering_plan(parsed.document(), &theme);
        let typst = converter.emit_typst_source(
            parsed.document(),
            &assets,
            &collect_pdf_preparation(parsed.document()),
            TypstSourceConfig::new(&theme, &emit_options, page_numbering),
            &mut diagnostics,
        )?;
        assert!(
            typst.contains(r#""Acme\"), size: 1pt)#undefined_function()//", "IBM Plex Serif""#)
        );

        // If the quote in the family name closed its string, the deliberately
        // undefined function above would make compilation fail. A valid PDF is
        // therefore an end-to-end assertion that the payload remained data.
        let rendered = render_pdf(&typst, &assets, &RenderConfig::default())?;
        assert!(rendered.pdf.starts_with(b"%PDF-"));
        Ok(())
    }

    #[test]
    fn stem_content_is_escaped_literal_text_with_warnings() -> Result<(), Box<dyn StdError>> {
        let input =
            "stem:[#panic() $ x \\\\ path]\n\n[stem]\n++++\n#panic() $ [y] \\\\ path\n++++\n";
        let parsed = parse(input, &ParserOptions::default())?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?;
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);

        let rendered = converter.render_document(parsed.document(), None, &mut diagnostics)?;
        assert!(rendered.pdf.starts_with(b"%PDF-"));
        assert_eq!(warnings.len(), 2);
        assert!(
            warnings
                .iter()
                .all(|warning| warning.message.contains("stem content"))
        );
        assert_eq!(
            warnings
                .iter()
                .filter_map(Warning::source_location)
                .map(|location| location.location.start.line)
                .collect::<Vec<_>>(),
            [1, 3]
        );
        Ok(())
    }

    #[test]
    fn table_cell_placement_preserves_overrides_and_gaps() -> Result<(), Box<dyn StdError>> {
        let converter = Converter::new(Options::default(), ParserOptions::builder())?;
        let source = WarningSource::new("pdf");
        for (input, automatic, explicit) in [
            (
                "[cols=\"1,1\",options=header]\n|===\n|A |B\n|C |D\n|E >|F\n|G |H\n|===\n",
                3,
                "table.cell(x: 1, y: 2, align:",
            ),
            (
                "[cols=\"1,1\"]\n|===\n.2+|AB |C\n|D\n|E |F\n|===\n",
                0,
                "table.cell(x: 1, y: 1",
            ),
            (
                "[cols=\"1,1\"]\n|===\n2+|AB\n|C |D\n|===\n",
                0,
                "colspan: 2",
            ),
            (
                "[cols=\"1,1\",stripes=even]\n|===\n|A |B\n|C |D\n|===\n",
                0,
                "table.cell(x: 1, y: 1",
            ),
        ] {
            let parsed = parse(input, converter.parser_options())?;
            let markup = converter.convert_to_typst_source(
                parsed.document(),
                &mut Diagnostics::new(&source, &mut Vec::new()),
            )?;
            let (_, table) = markup.split_once("#table(").ok_or("missing table")?;
            assert_eq!(table.matches("_acdc_cell[").count(), automatic, "{table}");
            assert!(table.contains(explicit), "{table}");
            let rendered = render_pdf(&markup, &ImageMap::new(), &RenderConfig::default())?;
            assert!(rendered.warnings.is_empty(), "{:?}", rendered.warnings);
        }
        Ok(())
    }

    #[test]
    fn zero_width_table_warning_has_source_context_and_advice() -> Result<(), Box<dyn StdError>> {
        let warnings = render_warnings("[width=0%]\n|===\n|Cell\n|===\n")?;

        assert_eq!(warnings.len(), 1);
        let warning = warnings
            .first()
            .ok_or_else(|| IoError::other("missing zero-width table warning"))?;
        assert_eq!(
            warning.message,
            "cannot fit contents of table cell into a table with a width of 0%; omitting the table"
        );
        assert_eq!(
            warning
                .source_location()
                .map(|location| location.location.start.line),
            Some(1)
        );
        assert_eq!(
            warning.advice(),
            Some("Set the table width to a value greater than 0% to include it in the PDF.")
        );
        Ok(())
    }

    #[test]
    fn strict_assets_rejects_only_asset_failures() -> Result<(), Box<dyn StdError>> {
        let fallback = parse("stem:[x]\n", &ParserOptions::default())?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(fallback.document().attributes())
                    .into_inputs(),
            ),
        )?
        .with_pdf_options(PdfOptions {
            strict_assets: true,
            ..PdfOptions::default()
        });
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        {
            let mut diagnostics = Diagnostics::new(&source, &mut warnings);
            let rendered =
                converter.render_document(fallback.document(), None, &mut diagnostics)?;
            assert!(rendered.pdf.starts_with(b"%PDF-"));
        }
        assert_eq!(warnings.len(), 1);

        let missing = parse(
            "image::missing-strict-asset.png[]\n",
            &ParserOptions::default(),
        )?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(missing.document().attributes())
                    .into_inputs(),
            ),
        )?
        .with_pdf_options(PdfOptions {
            strict_assets: true,
            ..PdfOptions::default()
        });
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        let result = converter.render_document(missing.document(), None, &mut diagnostics);

        assert!(matches!(result, Err(Error::AssetResolution(_))));
        assert_eq!(warnings.len(), 1);
        Ok(())
    }

    #[test]
    fn embedded_image_failures_do_not_print_the_payload() -> Result<(), Box<dyn StdError>> {
        let payload = "Wm9v".repeat(2048);
        let input = format!(
            ":a: data:image/png;base64,{payload}\n:b: DaTa:image/png;base64,{payload}\n\n\
             .Daily report\nimage::{{a}}[Status,link=https://example.org]\n\n\
             image::{{b}}[]\n\nAfter the drawing.\n"
        );
        let parsed = parse(&input, &ParserOptions::default())?;
        let converter = Converter::new(Options::default(), ParserOptions::builder())?;
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let rendered = converter.render_document(
            parsed.document(),
            None,
            &mut Diagnostics::new(&source, &mut warnings),
        )?;
        assert_eq!(warnings.len(), 2);
        for warning in &warnings {
            assert!(warning.source_location().is_some());
            assert!(warning.message.contains("data URI"));
            assert!(!warning.message.contains("Wm9v"));
        }
        let pdf = PdfDocument::load_mem(&rendered.pdf)?;
        assert_eq!(pdf.get_pages().len(), 1);
        let text = pdf.extract_text(&[1])?;
        for expected in ["Daily report", "[Status]", "[image]", "After the drawing."] {
            assert!(text.contains(expected), "{text}");
        }
        assert!(
            external_link_targets(&pdf)
                .iter()
                .any(|url| url.starts_with("https://example.org"))
        );
        assert!(!text.contains("Wm9v"));
        assert!(!text.contains(" | "));
        Ok(())
    }

    #[test]
    fn strict_embedded_image_errors_keep_the_reason_without_the_payload()
    -> Result<(), Box<dyn StdError>> {
        let parsed = parse(
            ":diagram: data:image/png;base64,something!\n\nimage::{diagram}[Status]\n",
            &ParserOptions::default(),
        )?;
        let converter = Converter::new(
            Options::builder().safe_mode(SafeMode::Server).build(),
            ParserOptions::builder().with_safe_mode(SafeMode::Server),
        )?
        .with_pdf_options(PdfOptions {
            strict_assets: true,
            ..PdfOptions::default()
        });
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let result = converter.render_document(
            parsed.document(),
            None,
            &mut Diagnostics::new(&source, &mut warnings),
        );
        let Err(Error::AssetResolution(details)) = result else {
            return Err("expected an asset resolution error".into());
        };
        assert!(details.contains("invalid data URI"), "{details}");
        assert!(!details.contains("something!"));
        assert!(warnings.is_empty(), "{warnings:?}");
        Ok(())
    }

    #[test]
    fn image_quotas_keep_partial_results_and_use_structured_asset_failures()
    -> Result<(), Box<dyn StdError>> {
        let root = tempfile::tempdir()?;
        std::fs::write(
            root.path().join("first.svg"),
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"/>"#,
        )?;
        let parsed = parse(
            "image::first.svg[]\n\nimage::second.svg[]\n",
            &ParserOptions::default(),
        )?;
        let preparation = collect_pdf_preparation(parsed.document());
        let urls = preparation
            .image_urls
            .iter()
            .map(AsRef::as_ref)
            .collect::<Vec<_>>();
        let config = ResolveConfig::new(root.path(), root.path().join("spool")).with_max_sources(1);
        let resolved = resolve(&urls, &config);
        assert!(resolved.assets.get("first.svg").is_some());
        assert!(resolved.assets.get("second.svg").is_none());

        let converter = Converter::new(Options::default(), ParserOptions::builder())?;
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        {
            let mut diagnostics = Diagnostics::new(&source, &mut warnings);
            converter.report_image_failures(&preparation, resolved.failures, &mut diagnostics)?;
        }
        assert_eq!(warnings.len(), 1);
        let warning = warnings.first().ok_or("quota warning missing")?;
        assert_eq!(
            warning.message,
            "image second.svg could not be embedded: document image source limit of 1 reached"
        );
        assert_eq!(
            warning
                .source_location()
                .map(|location| location.location.start.line),
            Some(3)
        );
        assert_eq!(
            warning.advice(),
            Some("The PDF will render fallback text for that image.")
        );

        let converter = converter.with_pdf_options(PdfOptions {
            strict_assets: true,
            ..PdfOptions::default()
        });
        let resolved = resolve(&urls, &config);
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        assert!(matches!(
            converter.report_image_failures(&preparation, resolved.failures, &mut diagnostics),
            Err(Error::AssetResolution(message)) if message.contains("document image source limit of 1 reached")
        ));
        assert_eq!(warnings.len(), 1);
        Ok(())
    }

    #[test]
    fn embedded_image_targets_share_the_original_uri() -> Result<(), Box<dyn StdError>> {
        let data = "data:image/png;base64,Ynll";
        let input =
            format!("= Title\n:imagesdir: elsewhere\n:chart: {data}\n\nimage::{{chart}}[Figure]\n");
        let parsed = parse(&input, &ParserOptions::default())?;
        let preparation = collect_pdf_preparation(parsed.document());
        let Some(Cow::Borrowed(uri)) = preparation.image_urls.first() else {
            return Err("expected a borrowed data URI".into());
        };
        assert_eq!(*uri, data);
        assert!(preparation.ordinary_image_locations.contains_key(data));

        let traversal = TraversalContext::new(parsed.document().attributes());
        for target in [
            "DATA:image/svg+xml,%3Csvg%2F%3E",
            "Data:text/plain,a b",
            "archive/data:sample.png",
            "photo with spaces.png",
            "file:///tmp/plot.png",
            "d",
            "图例",
        ] {
            assert_eq!(
                image_target(target.into(), &traversal),
                resolve_target(target, &traversal)
            );
        }
        Ok(())
    }

    #[test]
    fn image_collection_matches_rendered_titles_and_skips_verbatim_content()
    -> Result<(), Box<dyn StdError>> {
        let parsed = parse(
            "= Header: image:subtitle.png[] Subtitle\n:imagesdir: media library\n\n. image:paragraph-title.png[]\nParagraph image:body.png[] and image:body.png[] again.\n\n.List image:list-title.png[]\n* item\n\n== image:section.png[] Section\n\n.Block image:block-title.png[]\n....\nimage:literal.png[]\n....\n\n////\nimage:comment.png[]\n////\n",
            &ParserOptions::default(),
        )?;

        assert_eq!(
            collect_pdf_preparation(parsed.document())
                .image_urls
                .into_iter()
                .collect::<Vec<_>>(),
            vec![
                "media%20library/block-title.png",
                "media%20library/body.png",
                "media%20library/list-title.png",
                "media%20library/paragraph-title.png",
                "media%20library/section.png",
                "media%20library/subtitle.png",
            ]
        );
        Ok(())
    }

    #[rstest::rstest]
    fn preparation_retains_nested_asset_locations(
        #[values(
            acdc_parser::CompatibilityMode::Asciidoctor,
            acdc_parser::CompatibilityMode::Draft
        )]
        mode: acdc_parser::CompatibilityMode,
    ) -> Result<(), Box<dyn StdError>> {
        let source = "= Assets\n:imagesdir: outer\n:icons: svg\n\n[NOTE,icon=missing.svg]\n====\nNote.\n====\n\n[cols=\"a,a\"]\n|===\na|\nCell.\n\n:imagesdir: inner\n\nimage:cell.svg[]\n\na|\nimage:sibling.svg[]\n|===\n\nimage:tail.svg[]\n";
        let parsed = parse(
            source,
            &ParserOptions::builder()
                .with_compatibility_mode(mode)
                .build()?,
        )?;
        let preparation = collect_pdf_preparation(parsed.document());
        assert_eq!(
            preparation.image_urls.into_iter().collect::<Vec<_>>(),
            [
                "outer/cell.svg",
                "outer/icons/missing.svg",
                "outer/sibling.svg",
                "outer/tail.svg"
            ]
        );
        assert!(preparation.needs_admonition_label_helper);
        let icon = preparation.image_icons.first().ok_or("missing icon")?;
        assert_eq!(icon.location.start.line, 5);
        assert_eq!(icon.location.start.column, 1);
        assert!(icon.location.absolute_end < source.find("====").ok_or("delimiter")?);
        for (target, authored) in [
            ("outer/cell.svg", "image:cell.svg"),
            ("outer/sibling.svg", "image:sibling.svg"),
            ("outer/tail.svg", "image:tail.svg"),
        ] {
            let location = preparation
                .ordinary_image_locations
                .get(target)
                .ok_or("image location")?;
            assert_eq!(
                location.absolute_start,
                source.find(authored).ok_or("source target")?
            );
        }
        Ok(())
    }

    #[test]
    fn canonical_body_attributes_apply_in_source_order() -> Result<(), Box<dyn StdError>> {
        let parsed = parse(
            include_str!("../../../acdc-parser/fixtures/tests/document_attributes_consumers.adoc"),
            &ParserOptions::default(),
        )?;

        let images = collect_pdf_preparation(parsed.document()).image_urls;
        assert!(images.contains("images/header/before.png"));
        assert!(images.contains("images/body/after.png"));
        Ok(())
    }

    #[test]
    fn renders_simple_pdf_bytes() -> Result<(), Box<dyn StdError>> {
        let parsed = parse(
            "= Title\n\n== Section\n\nA paragraph.\n",
            &ParserOptions::default(),
        )?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?;
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        let rendered = converter.render_document(parsed.document(), None, &mut diagnostics)?;

        assert!(rendered.pdf.starts_with(b"%PDF-"));
        let pdf = PdfDocument::load_mem(&rendered.pdf)?;
        assert!(!pdf.get_pages().is_empty());
        Ok(())
    }

    #[test]
    fn logo_failure_advice_describes_omission() -> Result<(), Box<dyn StdError>> {
        let parsed = parse("A paragraph.\n", &ParserOptions::default())?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?
        .with_pdf_options(PdfOptions {
            logo: Some(PathBuf::from("missing-pdf-logo.png")),
            ..PdfOptions::default()
        });
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        {
            let mut diagnostics = Diagnostics::new(&source, &mut warnings);
            let rendered = converter.render_document(parsed.document(), None, &mut diagnostics)?;
            assert!(rendered.pdf.starts_with(b"%PDF-"));
        }

        assert_eq!(warnings.len(), 1);
        assert_eq!(
            warnings.first().and_then(|warning| warning.advice()),
            Some("The PDF will omit the header logo.")
        );
        Ok(())
    }

    #[test]
    fn timing_count_includes_only_resolved_document_images() -> Result<(), Box<dyn StdError>> {
        let dir = tempdir()?;
        write(
            dir.path().join("resolved.png"),
            include_bytes!("../../terminal/images/simple.adoc.png"),
        )?;
        let parsed = parse(
            "image::resolved.png[]\n\nimage::missing.png[]\n",
            &ParserOptions::builder()
                .with_safe_mode(acdc_parser::SafeMode::Unsafe)
                .build()?,
        )?;
        let converter = Converter::new(
            Options::builder()
                .safe_mode(acdc_parser::SafeMode::Unsafe)
                .build(),
            ParserOptions::builder()
                .with_safe_mode(acdc_parser::SafeMode::Unsafe)
                .with_attributes(
                    acdc_parser::DocumentAttributes::from(parsed.document().attributes())
                        .into_inputs(),
                ),
        )?;
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);

        let rendered = converter.render_document(
            parsed.document(),
            Some(&dir.path().join("document.adoc")),
            &mut diagnostics,
        )?;
        assert_eq!(rendered.resolved_document_image_count, 1);
        assert_eq!(warnings.len(), 1);
        assert_eq!(
            warnings
                .first()
                .and_then(Warning::source_location)
                .map(|location| location.location.start.line),
            Some(3)
        );
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn ambient_font_directories_are_not_read() -> Result<(), Box<dyn StdError>> {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = tempdir()?;
        let fonts = dir.path().join("fonts");
        std::fs::create_dir(&fonts)?;
        std::fs::set_permissions(&fonts, std::fs::Permissions::from_mode(0o000))?;
        let parsed = parse("A paragraph.\n", &ParserOptions::default())?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?;
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        let source_file = dir.path().join("document.adoc");

        let result =
            converter.render_document(parsed.document(), Some(&source_file), &mut diagnostics);
        std::fs::set_permissions(&fonts, std::fs::Permissions::from_mode(0o755))?;
        assert!(result?.pdf.starts_with(b"%PDF-"));
        Ok(())
    }
    #[test]
    fn character_references_render_as_typst_text() -> Result<(), Box<dyn StdError>> {
        let parsed = parse(
            "&#169;&amp;&unknown; *&#169;&amp;&unknown;*\n",
            &ParserOptions::default(),
        )?;
        let converter = Converter::new(Options::default(), ParserOptions::builder())?;
        let source = WarningSource::new("pdf");
        let mut warnings = Vec::new();
        let typst = converter.convert_to_typst_source(
            parsed.document(),
            &mut Diagnostics::new(&source, &mut warnings),
        )?;
        for text in ["©", "&", "&unknown;"] {
            assert!(typst.matches(&format!("#{text:?}")).count() >= 2, "{typst}");
        }
        assert!(warnings.is_empty(), "{warnings:?}");
        Ok(())
    }
}
