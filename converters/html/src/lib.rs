use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    rc::Rc,
};

use acdc_converters_core::{
    BackendProfile, Converter as _, Diagnostics, Options, TraversalContext, WarningSource,
    pipeline::Extensions, section::contains_index_section, subtree::LocatedSubtree,
    visitor::DocumentVisitor, xref::XrefGuard,
};
#[cfg(feature = "highlighting")]
use acdc_converters_core::{
    code::highlighting,
    substitutions::{Replacements, TextBoundaries, apply_passthrough_replacements_iter},
};

use acdc_parser::{
    AttributeValue, CaptionKind, DocumentAttributes, Options as ParserOptions, SafeMode,
    Substitution,
    ast::{
        AttributeValueRef, AttributesRef, ContentRef, DocumentAttributesRef, DocumentRef,
        ElementIdRef, ReferencesRef, TocEntryRef,
    },
};

#[cfg(feature = "highlighting")]
use acdc_parser::ast::{InlineKind, InlineRef, RawRef};

#[cfg(feature = "highlighting")]
use crate::source::{SourceInline, SourceInlines};

mod admonition;
mod audio;
mod callouts;
mod color_scheme;
mod constants;
mod csp;
mod delimited;
mod docinfo;
mod document;
mod error;
mod extensions;
mod html_visitor;
mod icon;
mod image;
mod image_assets;
mod image_helpers;
mod index;
mod inlines;
mod list;
mod paragraph;
mod section;
mod source;
mod source_indent;
mod stylesheet;
mod syntax;
mod table;
#[cfg(test)]
mod test_support;
mod toc;
mod video;

pub(crate) use acdc_converters_core::ColorScheme;
/// The part of a document [`Converter::convert_subtree_to_writer`] renders, and
/// why it isn't in its document.
pub use acdc_converters_core::subtree::{Subtree, SubtreeError};
/// The inline terminal-replay player script and its CSP `script-src` hash, for
/// embedded-mode consumers and hosts that allowlist it without `'unsafe-inline'`.
#[cfg(feature = "terminal")]
pub use acdc_extensions_terminal::{
    REPLAY_PLAYER_SCRIPT, REPLAY_PLAYER_SCRIPT_CSP_HASH, extension as terminal_extension,
};
pub(crate) use csp::CspFeatures;
pub use error::Error;
use html_visitor::HtmlVisitor;
pub use html_visitor::uses_stem;
/// The `MathJax` assets acdc emits when `:stem:` is set, exposed so embedded-mode
/// consumers can reproduce them: the inline configuration `<script>`, its CSP
/// hash, and the loader URL.
pub use html_visitor::{MATHJAX_CONFIG_CSP_HASH, MATHJAX_CONFIG_SCRIPT, MATHJAX_LOADER_URL};

/// HTML output flavour, owned by the html converter.
///
/// `Standard` is the asciidoctor-compatible div-based markup; `Semantic`
/// uses `<section>`, `<aside>`, `<figure>`, ARIA roles, etc. Pick a variant
/// via [`Converter::with_variant`], or rely on the default
/// [`Converter::new`] uses (`Standard`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HtmlVariant {
    /// Standard HTML output (asciidoctor-compatible div-based markup).
    #[default]
    Standard,
    /// Semantic HTML5 output (`<section>`, `<aside>`, `<figure>`, ARIA roles).
    Semantic,
}

impl std::str::FromStr for HtmlVariant {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_ref() {
            "standard" => Ok(Self::Standard),
            "semantic" => Ok(Self::Semantic),
            _ => Err(format!(
                "invalid html variant: '{s}', expected: standard, semantic"
            )),
        }
    }
}

impl HtmlVariant {
    /// Lower-case static name for this variant (`"standard"` / `"semantic"`).
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Semantic => "semantic",
        }
    }

    const fn backend_profile(self) -> BackendProfile {
        let backend = match self {
            Self::Standard => "html5",
            Self::Semantic => "html5s",
        };
        BackendProfile::new(backend, "html", "html", ".html").with_htmlsyntax("html")
    }
}

impl std::fmt::Display for HtmlVariant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// An entry in the index catalog, collected during document traversal.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct IndexTermLabel {
    plain: String,
    html: String,
}

#[derive(Clone, Debug)]
struct IndexTermEntry {
    primary: IndexTermLabel,
    secondary: Option<IndexTermLabel>,
    tertiary: Option<IndexTermLabel>,
    relationship: IndexCatalogRelationship,
    anchor_id: String,
    /// Plain-text title of the section the term occurs in, used as the
    /// back-link label. `None` for terms outside any section (e.g. the
    /// preamble), which fall back to the document title.
    section_title: Option<String>,
}

#[derive(Clone, Debug)]
enum IndexCatalogRelationship {
    None,
    See(IndexTermLabel),
    SeeAlso(Vec<IndexTermLabel>),
}

#[derive(Clone, Debug)]
pub struct Converter<'a> {
    options: Options,
    parser_options: ParserOptions,
    toc_entries: Vec<TocEntryRef<'a>>,
    /// The document's cross-reference targets keyed by ID (sections and titled
    /// blocks), for `<<id>>` resolution. `None` until a document is bound.
    /// `toc_entries` keeps the table of contents in document order.
    references: Option<ReferencesRef<'a>>,
    /// Keeps a cross-reference inside a resolved target's text from recursing.
    xref_guard: XrefGuard,
    /// Fallback counter for example captions the parser did not number.
    example_counter: Rc<Cell<u32>>,
    /// Fallback counter for table captions the parser did not number.
    table_counter: Rc<Cell<u32>>,
    /// Fallback counter for figure captions the parser did not number.
    figure_counter: Rc<Cell<u32>>,
    /// Fallback counter for listing and source captions the parser did not number.
    listing_counter: Rc<Cell<u32>>,
    /// Shared counter for generating unique index term anchor IDs.
    index_term_counter: Rc<Cell<usize>>,
    index_catalog_counter: Rc<Cell<usize>>,
    /// Index occurrences collected during rendering, shared by nested visitors.
    index_entries: Rc<RefCell<Vec<IndexTermEntry>>>,
    /// Whether the header opts into a catalog and the section hierarchy has a seed.
    generate_index: bool,
    selected_extensions: Option<Box<Extensions>>,
    extension_script_hashes: Vec<&'static str>,
    /// Selected block renderers. Dispatch is re-entrant: nested blocks borrow
    /// the session again while an outer block is still rendering.
    render_session: Option<Rc<acdc_converters_core::render::RenderSession>>,
    /// HTML output variant (Standard or Semantic).
    variant: HtmlVariant,
    /// Syntax highlighting settings, resolved on first use.
    #[cfg(feature = "highlighting")]
    highlight_settings: std::cell::OnceCell<HighlightSettings>,
}

impl<'a> Converter<'a> {
    /// Get a reference to the document attributes
    #[must_use]
    pub fn document_attributes(&self) -> &DocumentAttributes<'a> {
        self.parser_options.document_attributes()
    }

    /// The document's syntax highlighting settings, resolved on first use.
    ///
    /// Header attributes fix them for the whole conversion, so source blocks
    /// share one resolution. Only the first call reports theme warnings.
    #[cfg(feature = "highlighting")]
    fn highlight_settings(&self, diagnostics: &mut Diagnostics<'_>) -> &HighlightSettings {
        self.highlight_settings.get_or_init(|| {
            resolve_highlight_settings(self.document_attributes().into(), Some(diagnostics))
        })
    }

    /// Index occurrences collected up to the current rendering position.
    #[must_use]
    fn index_entries(&self) -> &Rc<RefCell<Vec<IndexTermEntry>>> {
        &self.index_entries
    }

    /// Whether acdc's index catalog should be generated (the `:acdc-index:`
    /// attribute is set and the document seeds an `[index]` section).
    #[must_use]
    fn generate_index(&self) -> bool {
        self.generate_index
    }

    /// Get the HTML output variant.
    #[must_use]
    pub fn variant(&self) -> HtmlVariant {
        self.variant
    }

    /// Override the HTML output variant.
    ///
    /// Useful for callers that build the converter through the [`acdc_converters_core::Converter`]
    /// trait but want to flip to semantic output without going through
    /// [`Backend::Html5s`].
    ///
    /// # Errors
    ///
    /// Returns an error if an attribute cannot be rebuilt for the selected backend.
    pub fn with_variant(mut self, variant: HtmlVariant) -> Result<Self, Error> {
        self.variant = variant;
        self.parser_options = variant
            .backend_profile()
            .apply(
                self.parser_options.into_builder(),
                self.options.doctype(),
                self.options.embedded(),
            )
            .build()
            .map_err(acdc_parser::Error::from)?;
        Ok(self)
    }

    fn next_caption_number(&self, kind: CaptionKind) -> u32 {
        let counter = match kind {
            CaptionKind::Figure => &self.figure_counter,
            CaptionKind::Listing => &self.listing_counter,
            CaptionKind::Table => &self.table_counter,
            CaptionKind::Example | _ => &self.example_counter,
        };
        let number = counter.get() + 1;
        counter.set(number);
        number
    }

    /// Generate a unique anchor ID for an index term and collect the entry,
    /// recording the section it occurs in for the back-link label.
    #[must_use]
    fn add_index_entry(
        &self,
        primary: IndexTermLabel,
        secondary: Option<IndexTermLabel>,
        tertiary: Option<IndexTermLabel>,
        relationship: IndexCatalogRelationship,
        section_title: Option<String>,
    ) -> String {
        let count = self.index_term_counter.get();
        self.index_term_counter.set(count + 1);
        let anchor_id = format!("_indexterm_{count}");

        self.index_entries.borrow_mut().push(IndexTermEntry {
            primary,
            secondary,
            tertiary,
            relationship,
            anchor_id: anchor_id.clone(),
            section_title,
        });

        anchor_id
    }

    /// The converter for one conversion of `document`, with its attributes,
    /// table of contents, reference targets and caption counters.
    fn for_document<'doc>(
        &self,
        document: DocumentRef<'doc>,
        extensions: &Extensions,
    ) -> Converter<'doc> {
        let mut builder = ParserOptions::builder();
        if let Some(base) = self.parser_options.base_dir() {
            builder = builder.with_base_dir(base);
        }
        let parser_options = builder.build_with_document_attributes(document.attributes().into());
        Converter {
            toc_entries: document.toc_entries().collect(),
            references: Some(document.references()),
            xref_guard: XrefGuard::default(),
            parser_options,
            generate_index: index_generation_enabled(document.attributes())
                && contains_index_section(document.blocks()),
            options: self.options.clone(),
            example_counter: Rc::new(Cell::new(
                document.highest_caption_number(CaptionKind::Example),
            )),
            table_counter: Rc::new(Cell::new(
                document.highest_caption_number(CaptionKind::Table),
            )),
            figure_counter: Rc::new(Cell::new(
                document.highest_caption_number(CaptionKind::Figure),
            )),
            listing_counter: Rc::new(Cell::new(
                document.highest_caption_number(CaptionKind::Listing),
            )),
            index_term_counter: Rc::new(Cell::new(0)),
            index_catalog_counter: Rc::new(Cell::new(0)),
            index_entries: Rc::new(RefCell::new(Vec::new())),
            selected_extensions: None,
            extension_script_hashes: extensions.html_script_hashes().collect(),
            render_session: extensions.render_session("html").map(Rc::new),
            variant: self.variant,
            #[cfg(feature = "highlighting")]
            highlight_settings: std::cell::OnceCell::new(),
        }
    }

    /// Convert a document to HTML, writing to the provided writer.
    ///
    /// # Errors
    ///
    /// Returns an error if document conversion or writing fails.
    pub fn convert_to_writer<W: Write>(
        &self,
        doc: DocumentRef<'_>,
        writer: W,
        options: &RenderOptions,
        diagnostics: &mut Diagnostics<'_>,
    ) -> Result<(), Error> {
        self.convert_to_writer_with_extensions(
            doc,
            writer,
            options,
            &Extensions::default(),
            diagnostics,
        )
    }

    /// Convert with explicit extensions and HTML-specific render options.
    /// Use a pipeline for source parsing and configured file/stdout routing.
    /// Each call expands the selected inline macros, starts fresh render
    /// handlers and leaves parsed storage unchanged.
    ///
    /// # Errors
    /// Returns display, inline macro, native renderer, conversion, or output errors.
    pub fn convert_to_writer_with_extensions<W: Write>(
        &self,
        doc: DocumentRef<'_>,
        writer: W,
        options: &RenderOptions,
        extensions: &Extensions,
        diagnostics: &mut Diagnostics<'_>,
    ) -> Result<(), Error> {
        let prepared = extensions.prepare(self, doc, diagnostics)?;
        let doc = prepared.document();
        let mut traversal = TraversalContext::new(doc.attributes());
        let mut visitor = HtmlVisitor::new(
            writer,
            Rc::new(self.for_document(doc, extensions)),
            options.clone(),
            diagnostics.reborrow(),
        );
        if !options.embedded {
            visitor.docinfo_processors = extensions.docinfo_processors("html");
        }
        DocumentVisitor::visit_document(&mut visitor, &mut traversal, doc)
    }

    /// Convert one part of a document to embedded HTML, writing to the
    /// provided writer. A converter obtained from a pipeline uses the pipeline's
    /// selected block renderers.
    ///
    /// The part renders as it does in the whole document's embedded output,
    /// so pages split from one document share its numbering and links:
    ///
    /// - Section, figure, table, example and listing numbers stay
    ///   document-wide.
    /// - Body attribute entries before the part apply first.
    /// - Footnotes keep their document-wide numbers. The output ends with the
    ///   definitions of the footnotes the part links to, and no others.
    /// - Cross-references to targets outside the part link to `#id`, as in
    ///   the whole document.
    ///
    /// The output has no header, table of contents or preamble wrapper, and
    /// `options.embedded` is ignored. With `:acdc-index:`, index term anchors
    /// and an index section's catalog only cover the part.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Subtree`] if the part isn't in the document, or an
    /// error if conversion or writing fails.
    pub fn convert_subtree_to_writer<'doc, W: Write>(
        &self,
        doc: DocumentRef<'doc>,
        subtree: Subtree<'doc>,
        writer: W,
        options: &RenderOptions,
        diagnostics: &mut Diagnostics<'_>,
    ) -> Result<(), Error> {
        LocatedSubtree::find(doc, subtree)?.with_prepared_displays(|subtree| {
            let doc = subtree.document();
            let mut traversal = TraversalContext::new(doc.attributes());
            let converter = self.for_document(
                doc,
                self.selected_extensions
                    .as_deref()
                    .unwrap_or(&Extensions::default()),
            );
            let mut visitor = HtmlVisitor::new(
                writer,
                Rc::new(converter),
                RenderOptions {
                    embedded: true,
                    ..options.clone()
                },
                diagnostics.reborrow(),
            );
            DocumentVisitor::visit_subtree(&mut visitor, &mut traversal, subtree)
        })
    }

    /// Convert a document to an HTML string.
    ///
    /// Use `RenderOptions::embedded` to control whether output includes the full
    /// document frame (DOCTYPE, html, head, body) or just embeddable content.
    ///
    /// Any warnings emitted during conversion are discarded; callers that need
    /// to surface them should use [`Self::convert_to_writer`] with their own
    /// [`Diagnostics`].
    ///
    /// # Errors
    ///
    /// Returns an error if document conversion fails.
    pub fn convert_to_string(
        &self,
        doc: DocumentRef<'_>,
        options: &RenderOptions,
    ) -> Result<String, Error> {
        let mut output = Vec::new();
        let source = WarningSource::new("html").with_variant(self.variant.as_str());
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        self.convert_to_writer(doc, &mut output, options, &mut diagnostics)?;
        Ok(String::from_utf8(output)?)
    }

    /// Convert one part of a document to an embedded HTML string.
    ///
    /// See [`Self::convert_subtree_to_writer`] for what the part keeps from the
    /// whole document. Any warnings emitted during conversion are discarded.
    ///
    /// Split a book into one page per chapter:
    ///
    /// ```
    /// use acdc_converters_core::{Converter as _, Options};
    /// use acdc_converters_html::{Converter, RenderOptions, Subtree};
    /// use acdc_parser::{Options as ParserOptions, ast::BlockKind, parse};
    ///
    /// let parsed = parse(
    ///     "= Book\n:sectnums:\n\n\
    ///      == One\n\nFirst.footnote:[A note.]\n\n\
    ///      == Two\n\nSecond.footnote:[Another note.]\n",
    ///     &ParserOptions::default(),
    /// )?;
    /// let document = parsed.document();
    /// let converter = Converter::new(Options::default(), ParserOptions::builder())?;
    /// let mut pages = Vec::new();
    /// for block in document.blocks() {
    ///     if let BlockKind::Section(chapter) = block.kind() {
    ///         let html = converter.convert_subtree_to_string(
    ///             document,
    ///             Subtree::Section(chapter),
    ///             &RenderOptions::default(),
    ///         )?;
    ///         pages.push(html);
    ///     }
    /// }
    /// assert_eq!(pages.len(), 2);
    /// // The second chapter keeps its number and its footnote's number, and
    /// // only defines its own footnote.
    /// assert!(pages[1].contains(r#"<h2 id="_two">2. Two</h2>"#));
    /// assert!(pages[1].contains(r#"<div class="footnote" id="_footnotedef_2">"#));
    /// assert!(!pages[1].contains("_footnotedef_1"));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    ///
    /// Returns an error if the part isn't in the document or conversion fails.
    pub fn convert_subtree_to_string<'doc>(
        &self,
        doc: DocumentRef<'doc>,
        subtree: Subtree<'doc>,
        options: &RenderOptions,
    ) -> Result<String, Error> {
        let mut output = Vec::new();
        let source = WarningSource::new("html").with_variant(self.variant.as_str());
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        self.convert_subtree_to_writer(doc, subtree, &mut output, options, &mut diagnostics)?;
        Ok(String::from_utf8(output)?)
    }
}

#[derive(Debug, Clone, Default)]
#[allow(clippy::struct_excessive_bools)]
pub struct RenderOptions {
    pub last_updated: Option<chrono::DateTime<chrono::Utc>>,
    pub inlines_basic: bool,
    pub inlines_verbatim: bool,
    /// When true, output embeddable document (no DOCTYPE, html, head, body wrapper).
    /// Follows Asciidoctor's embedded mode behavior - excludes header/footer frame
    /// but keeps body content structure including wrapper divs.
    pub embedded: bool,
    /// Render links inside a TOC or generated cross-reference label as content.
    /// The enclosing anchor supplies the destination.
    pub toc_mode: bool,
    /// When true, we are inside an inline formatting span (bold, italic, monospace, etc.).
    /// Em-dash boundary replacement at string start/end is suppressed inside spans,
    /// matching asciidoctor's behavior where quotes runs before replacements.
    pub in_inline_span: bool,
    /// Directory of the source document, used to resolve stylesheets and image assets.
    pub source_dir: Option<PathBuf>,
    /// Stem of the source document filename (e.g., `"mydoc"` for `mydoc.adoc`),
    /// used to locate private docinfo files like `mydoc-docinfo.html`.
    pub docname: Option<String>,
    /// When true, remaining newlines in paragraph text are converted to `<br>`.
    /// Parsed hard breaks are already represented by inline line-break nodes.
    pub hardbreaks: bool,
}

const COPYCSS_DEFAULT: &str = "";
const STYLESDIR_DEFAULT: &str = ".";
const STYLESHEET_DEFAULT: &str = "";
/// Default filename for the syntax highlighting stylesheet (class-based mode).
/// Analogous to asciidoctor's `asciidoctor-coderay.css` / `asciidoctor-pygments.css`.
#[cfg(feature = "highlighting")]
const HIGHLIGHT_STYLESHEET: &str = "acdc-highlight.css";
// NOTE: If you change the values below, you need to also change them in `load_css`
const STYLESHEET_LIGHT_MODE: &str = "asciidoctor-light-mode.css";
const STYLESHEET_DARK_MODE: &str = "asciidoctor-dark-mode.css";
const STYLESHEET_AUTO_MODE: &str = "asciidoctor-auto-mode.css";
const STYLESHEET_HTML5S_LIGHT_MODE: &str = "html5s-light-mode.css";
const STYLESHEET_HTML5S_DARK_MODE: &str = "html5s-dark-mode.css";
const STYLESHEET_HTML5S_AUTO_MODE: &str = "html5s-auto-mode.css";
const WEBFONTS_DEFAULT: &str = "";

/// Stylesheet I/O failures all advise the same fix; centralize the wording.
const STYLESHEET_ADVICE: &str =
    "Check stylesheet paths and filesystem permissions, then rerun the conversion.";

/// Whether acdc's index generation is opted into via the `:acdc-index:`
/// document attribute. Index generation is an acdc extension over asciidoctor's
/// html5 backend (see `crate::index`), so it is off unless the author asks for
/// it. Treated as a boolean attribute: present and not soft-unset (`:!acdc-index:`)
/// turns it on.
fn index_generation_enabled<'doc>(attributes: impl Into<DocumentAttributesRef<'doc>>) -> bool {
    attributes.into().get("acdc-index").is_some()
}

fn load_css(scheme: ColorScheme, variant: HtmlVariant) -> &'static str {
    match (variant, scheme) {
        (HtmlVariant::Semantic, ColorScheme::Dark) => {
            include_str!("../static/html5s-dark-mode.css")
        }
        (HtmlVariant::Semantic, ColorScheme::Light) => {
            include_str!("../static/html5s-light-mode.css")
        }
        (HtmlVariant::Standard, ColorScheme::Dark) => {
            include_str!("../static/asciidoctor-dark-mode.css")
        }
        (HtmlVariant::Standard, ColorScheme::Light) => {
            include_str!("../static/asciidoctor-light-mode.css")
        }
        (HtmlVariant::Semantic | HtmlVariant::Standard, ColorScheme::Auto) => {
            color_scheme::auto_stylesheet(variant)
        }
    }
}

/// The file name of the built-in stylesheet for a variant and color scheme.
const fn default_stylesheet_name(variant: HtmlVariant, scheme: ColorScheme) -> &'static str {
    match (variant, scheme) {
        (HtmlVariant::Semantic, ColorScheme::Dark) => STYLESHEET_HTML5S_DARK_MODE,
        (HtmlVariant::Semantic, ColorScheme::Light) => STYLESHEET_HTML5S_LIGHT_MODE,
        (HtmlVariant::Semantic, ColorScheme::Auto) => STYLESHEET_HTML5S_AUTO_MODE,
        (HtmlVariant::Standard, ColorScheme::Dark) => STYLESHEET_DARK_MODE,
        (HtmlVariant::Standard, ColorScheme::Light) => STYLESHEET_LIGHT_MODE,
        (HtmlVariant::Standard, ColorScheme::Auto) => STYLESHEET_AUTO_MODE,
    }
}

/// An empty value requests the default highlighter.
#[cfg(feature = "highlighting")]
fn source_highlighter(attributes: DocumentAttributesRef<'_>) -> Option<&str> {
    attributes
        .get("source-highlighter")
        .map(|value| value.text().unwrap_or_default())
        .filter(|&name| name != "none")
}

/// Resolved syntax highlighting settings for a document.
#[cfg(feature = "highlighting")]
#[derive(Clone, Debug)]
struct HighlightSettings {
    themes: highlighting::Themes,
    /// The compiled `themes`, looked up with them.
    compiled: Option<syntax::CompiledThemes>,
    mode: syntax::HighlightMode,
    contrast: syntax::Contrast,
}

/// Resolve the syntax highlighting themes and mode from document attributes.
///
/// - `:highlight-style:` overrides the theme (falls back to light/dark default).
///   `<light>,<dark>` follows the reader's color scheme with `:dark-mode: auto`;
///   light and dark pages use one side.
/// - `:highlight-css: class` switches to CSS-class mode (default is inline).
/// - `:dark-mode: auto` defaults to the `github-light,github-dark` pair.
#[cfg(feature = "highlighting")]
fn resolve_highlight_settings(
    document_attributes: acdc_parser::ast::DocumentAttributesRef<'_>,
    diagnostics: Option<&mut Diagnostics<'_>>,
) -> HighlightSettings {
    let requested = document_attributes
        .get("highlight-style")
        .and_then(|value| value.text())
        .filter(|value| !value.is_empty());
    let scheme = ColorScheme::from_attributes(document_attributes);
    let themes = highlighting::resolve_themes(requested, scheme, diagnostics);
    let compiled = syntax::compiled_themes(highlighting::theme_refs(&themes));
    let contrast = syntax::Contrast::for_page(scheme);

    HighlightSettings {
        themes,
        compiled,
        mode: highlight_mode(document_attributes),
        contrast,
    }
}

#[cfg(feature = "highlighting")]
fn highlight_mode(
    document_attributes: acdc_parser::ast::DocumentAttributesRef<'_>,
) -> syntax::HighlightMode {
    if document_attributes
        .get("highlight-css")
        .and_then(|value| value.text())
        == Some("class")
    {
        syntax::HighlightMode::Class
    } else {
        syntax::HighlightMode::Inline
    }
}

impl<'a> acdc_converters_core::Converter<'a> for Converter<'a> {
    type Error = Error;

    fn document_attributes_defaults() -> &'static [(&'static str, AttributeValue<'static>)] {
        &[
            (
                "copycss",
                AttributeValue::String(Cow::Borrowed(COPYCSS_DEFAULT)),
            ),
            (
                "stylesdir",
                AttributeValue::String(Cow::Borrowed(STYLESDIR_DEFAULT)),
            ),
            (
                "stylesheet",
                AttributeValue::String(Cow::Borrowed(STYLESHEET_DEFAULT)),
            ),
            (
                "webfonts",
                AttributeValue::String(Cow::Borrowed(WEBFONTS_DEFAULT)),
            ),
        ]
    }

    fn new(
        options: Options,
        parser_options: acdc_parser::OptionsBuilder,
    ) -> Result<Self, Self::Error> {
        // Default to standard HTML; callers wanting semantic output use
        // [`Converter::with_variant`] (or [`Converter::new_with_variant`]).
        Self::new_with_variant(options, parser_options, HtmlVariant::default())
    }

    fn options(&self) -> &Options {
        &self.options
    }

    fn parser_options(&self) -> &ParserOptions {
        &self.parser_options
    }

    fn derive_output_path(
        &self,
        input: &Path,
        _doc: DocumentRef<'_>,
    ) -> Result<Option<PathBuf>, Error> {
        let html_path = input.with_extension("html");
        // Avoid overwriting the input file
        if html_path == input {
            return Err(Error::OutputPathSameAsInput(input.to_path_buf()));
        }
        Ok(Some(html_path))
    }

    fn write_to<W: Write>(
        &self,
        doc: DocumentRef<'_>,
        writer: W,
        source_file: Option<&Path>,
        output_path: Option<&Path>,
        diagnostics: &mut Diagnostics<'_>,
    ) -> Result<(), Self::Error> {
        self.write_to_with_extensions(
            doc,
            writer,
            source_file,
            output_path,
            self.selected_extensions
                .as_deref()
                .unwrap_or(&Extensions::default()),
            diagnostics,
        )
    }

    fn set_render_extensions(&mut self, extensions: &Extensions) {
        self.selected_extensions = extensions
            .has_render_hooks("html", !self.options.embedded())
            .then(|| Box::new(extensions.clone()));
    }

    fn write_to_with_extensions<W: Write>(
        &self,
        doc: DocumentRef<'_>,
        writer: W,
        source_file: Option<&Path>,
        output_path: Option<&Path>,
        extensions: &Extensions,
        diagnostics: &mut Diagnostics<'_>,
    ) -> Result<(), Self::Error> {
        let render_options = RenderOptions {
            last_updated: source_file.and_then(|f| {
                std::fs::metadata(f)
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .map(chrono::DateTime::from)
            }),
            embedded: self.options.embedded(),
            source_dir: source_file.and_then(|f| f.parent().map(Path::to_path_buf)),
            docname: source_file
                .and_then(|f| f.file_stem())
                .and_then(|s| s.to_str())
                .map(String::from),
            ..RenderOptions::default()
        };
        self.convert_to_writer_with_extensions(
            doc,
            writer,
            &render_options,
            extensions,
            diagnostics,
        )?;

        // Embedded fragments have no <head> to link companion stylesheets from.
        if let Some(output_path) = output_path
            && !self.options.embedded()
        {
            self.handle_copycss(
                doc.attributes(),
                render_options.source_dir.as_deref(),
                output_path,
                diagnostics,
            );
            #[cfg(feature = "highlighting")]
            self.handle_copy_syntax_css(doc.attributes(), output_path, diagnostics);
        }
        Ok(())
    }

    fn name(&self) -> &'static str {
        match self.variant {
            HtmlVariant::Semantic => "html5s",
            HtmlVariant::Standard => "html",
        }
    }

    fn warning_source(&self) -> WarningSource {
        WarningSource::new("html").with_variant(self.variant.as_str())
    }
}

impl Converter<'_> {
    /// Create a converter with a specific HTML variant.
    ///
    /// Useful for tests and callers that construct `Converter` directly
    /// without going through the `Converter` trait.
    ///
    /// # Errors
    ///
    /// Returns an error if an attribute value is invalid.
    pub fn new_with_variant(
        options: Options,
        parser_options: acdc_parser::OptionsBuilder,
        variant: HtmlVariant,
    ) -> Result<Self, Error> {
        let mut parser_options = parser_options;
        for (name, value) in Self::document_attributes_defaults() {
            if parser_options.attribute(name).is_none() {
                parser_options = parser_options.with_default_attribute(*name, value.clone());
            }
        }
        parser_options =
            variant
                .backend_profile()
                .apply(parser_options, options.doctype(), options.embedded());

        let parser_options = parser_options.build().map_err(acdc_parser::Error::from)?;
        Ok(Self {
            options,
            parser_options,
            toc_entries: vec![],
            references: None,
            xref_guard: XrefGuard::default(),
            example_counter: Rc::new(Cell::new(0)),
            table_counter: Rc::new(Cell::new(0)),
            figure_counter: Rc::new(Cell::new(0)),
            listing_counter: Rc::new(Cell::new(0)),
            index_term_counter: Rc::new(Cell::new(0)),
            index_catalog_counter: Rc::new(Cell::new(0)),
            index_entries: Rc::new(RefCell::new(Vec::new())),
            generate_index: false,
            selected_extensions: None,
            extension_script_hashes: Vec::new(),
            render_session: None,
            variant,
            #[cfg(feature = "highlighting")]
            highlight_settings: std::cell::OnceCell::new(),
        })
    }

    fn stylesheet_base<'b>(&'b self, source_dir: Option<&'b Path>) -> &'b Path {
        if self.options.safe_mode() == SafeMode::Unsafe {
            source_dir
        } else {
            self.parser_options.base_dir().or(source_dir)
        }
        .unwrap_or(Path::new("."))
    }

    /// Handle copying CSS if linkcss and copycss are set.
    ///
    /// When the default (built-in) stylesheet is active, the CSS content is written
    /// directly to disk since there is no source file to copy.  When `copycss` has a
    /// non-empty string value it is used as the source path override (the file to read
    /// from), decoupling the source location from the output reference.
    fn handle_copycss(
        &self,
        attributes: acdc_parser::ast::DocumentAttributesRef<'_>,
        source_dir: Option<&Path>,
        html_path: &Path,
        diagnostics: &mut Diagnostics<'_>,
    ) {
        // No-stylesheet mode — nothing to copy
        let stylesheet_disabled =
            !attributes.contains("stylesheet") && attributes.is_explicit("stylesheet");
        if stylesheet_disabled {
            return;
        }

        if !attributes.contains("linkcss") || !attributes.contains("copycss") {
            return;
        }

        let Some(stylesdir) = local_stylesdir(attributes) else {
            return;
        };
        let scheme = ColorScheme::from_attributes(attributes);
        let custom_stylesheet = attributes
            .get("stylesheet")
            .and_then(|value| value.text())
            .filter(|value| !value.is_empty());
        let stylesheet =
            custom_stylesheet.unwrap_or_else(|| default_stylesheet_name(self.variant, scheme));
        let output_dir = html_path.parent().unwrap_or_else(|| Path::new("."));
        let mode = self.options.safe_mode();
        let stylesheet_path = Path::new(stylesdir).join(stylesheet);
        let destination = if mode == SafeMode::Unsafe {
            Path::new(stylesheet)
        } else {
            &stylesheet_path
        };
        let Some(dest_path) = stylesheet::resolve(mode, output_dir, destination, diagnostics)
        else {
            return;
        };
        let copycss_source = attributes
            .get("copycss")
            .and_then(|value| value.text())
            .filter(|value| !value.is_empty());
        let result = if let Some(target) = copycss_source
            .map(Path::new)
            .or(custom_stylesheet.map(|_| stylesheet_path.as_path()))
        {
            let base = if mode == SafeMode::Unsafe {
                Path::new("")
            } else {
                self.stylesheet_base(source_dir)
            };
            let Some(source) = stylesheet::resolve(mode, base, target, diagnostics) else {
                return;
            };
            match source.is_file() {
                Ok(true) => {}
                _ if mode == SafeMode::Unsafe => return,
                Err(error)
                    if error.kind() == ErrorKind::NotFound
                        && copycss_source.is_none()
                        && matches!(dest_path.is_file(), Ok(true)) =>
                {
                    return;
                }
                result => {
                    let detail = result.map_or_else(
                        |error| error.to_string(),
                        |_| "expected a regular file".to_owned(),
                    );
                    diagnostics.warn_with_advice(
                        format!(
                            "stylesheet does not exist or cannot be read: {}: {detail}",
                            source.display()
                        ),
                        STYLESHEET_ADVICE,
                    );
                    return;
                }
            }
            if source.same_path(&dest_path) {
                return;
            }
            dest_path.copy_from(&source, mode >= SafeMode::Safe)
        } else {
            dest_path.write(load_css(scheme, self.variant), mode >= SafeMode::Safe)
        };
        if let Err(error) = result {
            diagnostics.warn_with_advice(
                format!(
                    "failed to write stylesheet to {}: {error}",
                    dest_path.display()
                ),
                STYLESHEET_ADVICE,
            );
        }
    }

    /// Write the highlighting stylesheet in `stylesdir` when `linkcss` is set
    /// and class-based syntax highlighting is active.
    ///
    /// Analogous to how asciidoctor writes `asciidoctor-coderay.css` /
    /// `asciidoctor-pygments.css` alongside the output.
    #[cfg(feature = "highlighting")]
    fn handle_copy_syntax_css(
        &self,
        attributes: acdc_parser::ast::DocumentAttributesRef<'_>,
        html_path: &Path,
        diagnostics: &mut Diagnostics<'_>,
    ) {
        let linkcss = attributes.get("linkcss").is_some();
        if !linkcss {
            return;
        }

        if source_highlighter(attributes).is_none() {
            return;
        }

        if highlight_mode(attributes) != syntax::HighlightMode::Class {
            return;
        }

        let Some(stylesdir) = local_stylesdir(attributes) else {
            return;
        };
        let HighlightSettings {
            themes, contrast, ..
        } = crate::resolve_highlight_settings(attributes, Some(&mut *diagnostics));

        let Ok(css) = syntax::highlight_css(highlighting::theme_refs(&themes), contrast) else {
            return;
        };

        let output_dir = html_path.parent().unwrap_or_else(|| Path::new("."));

        let target = Path::new(stylesdir).join(HIGHLIGHT_STYLESHEET);
        let Some(dest_path) =
            stylesheet::resolve(self.options.safe_mode(), output_dir, &target, diagnostics)
        else {
            return;
        };
        if let Err(e) = dest_path.write(css, true) {
            diagnostics.warn_with_advice(
                format!(
                    "could not write syntax highlighting stylesheet {}: {e}",
                    dest_path.display()
                ),
                STYLESHEET_ADVICE,
            );
        } else {
            tracing::debug!(
                "Wrote syntax highlighting stylesheet to {}",
                dest_path.display()
            );
        }
    }
}

/// Return the directory for local writes. The HTML can still link to a URL.
fn local_stylesdir(attributes: DocumentAttributesRef<'_>) -> Option<&str> {
    let stylesdir = attributes
        .get("stylesdir")
        .and_then(|value| value.text())
        .unwrap_or(STYLESDIR_DEFAULT);
    // A single letter scheme can be a Windows drive letter.
    let is_url = stylesdir.starts_with("//")
        || url::Url::parse(stylesdir).is_ok_and(|url| url.scheme().len() > 1);
    (!is_url).then_some(stylesdir)
}

fn write_element_id<W: std::io::Write + ?Sized>(
    writer: &mut W,
    id: Option<ElementIdRef<'_>>,
) -> Result<(), std::io::Error> {
    write_id(writer, id.map(ElementIdRef::as_str))
}

fn write_id<W: Write + ?Sized>(writer: &mut W, id: Option<&str>) -> Result<(), std::io::Error> {
    if let Some(id) = id {
        write!(writer, " id=\"{}\"", inlines::escape_attribute(id))?;
    }
    Ok(())
}

/// Build an escaped HTML class value.
fn build_class<'a>(
    base: impl Into<Cow<'a, str>>,
    roles: impl IntoIterator<Item = impl AsRef<str>>,
) -> Cow<'a, str> {
    let mut class = base.into();
    let mut separator = if class.is_empty() { "" } else { " " };
    for role in roles {
        let value = class.to_mut();
        value.push_str(separator);
        value.push_str(role.as_ref());
        separator = " ";
    }
    match inlines::escape_attribute_preserving_references(&class) {
        Cow::Borrowed(_) => class,
        Cow::Owned(escaped) => Cow::Owned(escaped),
    }
}

#[cfg(feature = "highlighting")]
fn is_formatted_code_inline(node: InlineRef<'_>) -> bool {
    matches!(
        node.kind(),
        InlineKind::Formatted(_)
            | InlineKind::StandaloneCurvedApostrophe(_)
            | InlineKind::CharacterReference(_)
            | InlineKind::Symbol(_)
    )
}

/// Whether raw text renders its typography or markup before highlighting
/// discards its profile. A lone bracket still uses escaping to avoid broken tags.
#[cfg(feature = "highlighting")]
fn renders_raw_label(raw: RawRef<'_>, text: &str) -> bool {
    raw.substitutions()
        .any(|sub| sub == Substitution::Replacements)
        || (raw.substitutions().next().is_none()
            && text.contains(['<', '>', '&'])
            && !matches!(text, "<" | ">"))
}

/// The resolved text of a piece rendered outside the highlighter, or `None`
/// when the highlighter handles it.
#[cfg(feature = "highlighting")]
fn code_label(
    inline: SourceInline<'_>,
    boundaries: TextBoundaries,
    references: ReferencesRef<'_>,
    links: acdc_converters_core::xref::InterdocumentLinks<'_>,
) -> Option<String> {
    let raw = inline
        .raw()
        .is_some_and(|(raw, text)| renders_raw_label(raw, text));
    let Some(node) = inline.parsed() else {
        // Replacement text has no links to resolve.
        let (raw_node, text) = inline.raw().filter(|_| raw)?;
        return Some(
            apply_passthrough_replacements_iter(
                text,
                raw_node.substitutions(),
                &Replacements::unicode(),
                boundaries,
            )
            .into_owned(),
        );
    };
    let (mut text, linked) =
        acdc_converters_core::code::code_inline_text(std::iter::once(node), references, links);
    let formatted = is_formatted_code_inline(node);
    if raw {
        text.clear();
        let _ = acdc_converters_core::InlineTextTransform::default()
            .line_break("\n")
            .rendered()
            .text_boundaries(boundaries)
            .write_inlines(&mut text, std::iter::once(node));
    }
    (linked || formatted || raw).then_some(text)
}

/// Preserve parsed formatting and macros while the surrounding code is highlighted.
#[cfg(feature = "highlighting")]
fn capture_code_inlines<'a, W: std::io::Write>(
    traversal: &mut TraversalContext<'a>,
    inlines: SourceInlines<'_>,
    visitor: &mut HtmlVisitor<'a, '_, W>,
    subs: &[Substitution],
    references: ReferencesRef<'_>,
) -> Result<syntax::CapturedInlines, Error> {
    let text_boundaries = TextBoundaries::BOTH.with_ordinary_replacements(false);
    // The highlighter only tokenizes these labels. Each linked label is then
    // replaced by its captured link, which applies the file attributes, so the
    // labels keep the plain output suffix and the existing token boundaries.
    let suffix = visitor
        .converter
        .variant()
        .backend_profile()
        .outfilesuffix();
    let interdocument_links = acdc_converters_core::xref::InterdocumentLinks::new(suffix);
    let mut captured = syntax::CapturedInlines::default();
    let mut offset = 0;
    for (index, piece) in inlines.iter().enumerate() {
        let single = SourceInlines::pieces(std::slice::from_ref(&piece));
        let boundaries = inlines.boundaries(text_boundaries, index);
        if let Some(label) = code_label(piece, boundaries, references, interdocument_links) {
            let mut options = visitor.render_options.clone();
            options.embedded = true;
            options.inlines_verbatim = true;
            let html = visitor.capture_with(options, subs, |capture| {
                capture.text_boundaries = boundaries;
                capture.visit_source_inlines(traversal, single)
            })?;
            captured.links.push(syntax::HighlightedLink {
                range: offset..offset + label.len(),
                html,
                outside_spans: piece
                    .raw()
                    .is_some_and(|(raw, _)| raw.substitutions().next().is_none()),
            });
            offset += label.len();
            captured.labels.push((index, label));
        } else {
            let text = syntax::extract_text_and_callouts(single.iter(), boundaries, single, None).0;
            // Captured labels register their own terms during rendering. Register
            // ordinary terms in the same pass, at their displayed byte offsets;
            // inserting anchors after line decoration can target the line gutter
            // or split a multiline link.
            acdc_converters_core::index::visit_index_inlines(
                piece.parsed().into_iter(),
                &mut |term, term_offset| {
                    if let Some(id) = visitor.register_indexterm(
                        traversal,
                        term,
                        &RenderOptions::default(),
                        subs,
                    )? {
                        let start = offset + term_offset;
                        captured.links.push(syntax::HighlightedLink {
                            range: start..start,
                            html: format!("<a id=\"{}\"></a>", inlines::escape_attribute(&id)),
                            outside_spans: false,
                        });
                    }
                    Ok::<(), Error>(())
                },
            )?;
            offset += text.len();
        }
    }
    Ok(captured)
}

#[cfg(feature = "highlighting")]
fn render_highlighted_code<'a, W: std::io::Write>(
    traversal: &mut TraversalContext<'a>,
    inlines: SourceInlines<'_>,
    attributes: Option<AttributesRef<'_>>,
    visitor: &mut HtmlVisitor<'a, '_, W>,
    subs: &[Substitution],
    references: ReferencesRef<'_>,
    options: syntax::HighlightOptions<'_>,
) -> Result<(), Error> {
    let captured = capture_code_inlines(traversal, inlines, visitor, subs, references)?;
    // Split-borrow writer and diagnostics so highlight_code can have both
    // without overlapping &mut self calls on the visitor.
    syntax::highlight_code(
        &mut visitor.writer,
        inlines,
        attributes,
        options,
        &captured,
        Some(&mut visitor.diagnostics),
    )
}

// Source language and section signifiers are inherited by table cells. Only
// an accepted document entry can override their header value during traversal.
fn document_supplied_setting(traversal: &TraversalContext<'_>, name: &str) -> bool {
    traversal.overrides_header(name) || traversal.header().has_document_assignment(name)
}

/// Render a `<pre>` (and optional `<code>`) element for listing/source content.
///
/// With an active source highlighter, this applies syntax and source-line
/// decoration. Otherwise it visits the inlines directly.
fn render_pre_code<'a, W: std::io::Write>(
    traversal: &mut TraversalContext<'a>,
    content: ContentRef<'_>,
    attributes: Option<AttributesRef<'_>>,
    visitor: &mut HtmlVisitor<'a, '_, W>,
    subs: &[Substitution],
    source_indent: Option<u16>,
) -> Result<(), Error> {
    let explicit_language = attributes.and_then(acdc_converters_core::code::source_language);
    let (language, quoted_language) = if let Some(label) = explicit_language {
        (
            Some(label),
            Some(inlines::escape_attribute_preserving_references(label)),
        )
    } else if matches!(
        attributes.and_then(|attributes| attributes.get("style")),
        Some(AttributeValueRef::Text("source"))
    ) && let Some(value) = traversal.get("source-language")
        && let Some(label) = value.text()
    {
        let quoted = if document_supplied_setting(traversal, "source-language") {
            Cow::Owned(inlines::render_quoted_setting(value))
        } else {
            Cow::Borrowed(label)
        };
        (Some(label), Some(quoted))
    } else {
        (None, None)
    };
    source::with_source_inlines(
        content,
        attributes,
        callouts::font_icons(traversal),
        source_indent,
        |inlines| {
            // Code links resolve against the bound document's references.
            #[cfg(feature = "highlighting")]
            let highlight_references = visitor.converter.references.filter(|_| {
                source_highlighter(visitor.converter.document_attributes().into()).is_some()
            });
            let nowrap = matches!(attributes.and_then(|attributes| attributes.get("options")), Some(AttributeValueRef::Tokens(tokens)) if tokens.contains("nowrap"));
            let nowrap_class = if nowrap { " nowrap" } else { "" };

            #[cfg(feature = "highlighting")]
            if let Some(references) = highlight_references {
                let lang = language.unwrap_or("text");
                let converter = visitor.converter.clone();
                let &HighlightSettings {
                    ref themes,
                    compiled,
                    mode,
                    contrast,
                } = converter.highlight_settings(&mut visitor.diagnostics);
                syntax::write_pre_open(&mut visitor.writer, compiled, mode, nowrap_class)?;
                if let Some(language) = quoted_language {
                    write!(
                        visitor.writer,
                        "<code class=\"language-{language}\" data-lang=\"{language}\">"
                    )?;
                } else {
                    write!(visitor.writer, "<code>")?;
                }
                render_highlighted_code(
                    traversal,
                    inlines,
                    attributes,
                    visitor,
                    subs,
                    references,
                    syntax::HighlightOptions {
                        language: lang,
                        themes: highlighting::theme_refs(themes),
                        compiled,
                        mode,
                        contrast,
                        font_icons: callouts::font_icons(traversal),
                    },
                )?;
                writeln!(visitor.writer, "</code></pre>")?;
                return Ok(());
            }

            #[cfg(not(feature = "highlighting"))]
            let _ = (subs, language);
            if let Some(lang) = quoted_language {
                write!(
                    visitor.writer,
                    "<pre class=\"highlight{nowrap_class}\"><code class=\"language-{lang}\" data-lang=\"{lang}\">"
                )?;
                visitor.visit_source_inlines(traversal, inlines)?;
                writeln!(visitor.writer, "</code></pre>")?;
            } else {
                if nowrap {
                    write!(visitor.writer, "<pre class=\"nowrap\">")?;
                } else {
                    write!(visitor.writer, "<pre>")?;
                }
                visitor.visit_source_inlines(traversal, inlines)?;
                writeln!(visitor.writer, "</pre>")?;
            }

            Ok(())
        },
    )
}

fn attribute_content<'doc>(
    attributes: Option<AttributesRef<'doc>>,
    name: &str,
) -> Option<ContentRef<'doc>> {
    match attributes?.get(name) {
        Some(AttributeValueRef::Content(content)) => Some(content),
        _ => None,
    }
}

/// Write attribution div for quote/verse blocks if author or citation present
fn write_attribution<'a, W: Write>(
    traversal: &mut TraversalContext<'a>,
    visitor: &mut HtmlVisitor<'a, '_, W>,
    attributes: Option<AttributesRef<'_>>,
) -> Result<(), Error> {
    let attribution = attribute_content(attributes, "attribution");
    let citetitle = attribute_content(attributes, "citetitle");

    if attribution.is_some() || citetitle.is_some() {
        let w = visitor.writer_mut();
        writeln!(w, "<div class=\"attribution\">")?;
        if let (Some(attr), Some(cite)) = (attribution, citetitle) {
            write!(w, "&#8212; ")?;
            let _ = w;
            visitor.visit_content(traversal, attr)?;
            let w = visitor.writer_mut();
            writeln!(w, "<br>")?;
            write!(w, "<cite>")?;
            let _ = w;
            visitor.visit_content(traversal, cite)?;
            let w = visitor.writer_mut();
            writeln!(w, "</cite>")?;
        } else if let Some(attr) = attribution {
            write!(w, "&#8212; ")?;
            let _ = w;
            visitor.visit_content(traversal, attr)?;
            let w = visitor.writer_mut();
            writeln!(w)?;
        } else if let Some(cite) = citetitle {
            write!(w, "<cite>")?;
            let _ = w;
            visitor.visit_content(traversal, cite)?;
            let w = visitor.writer_mut();
            writeln!(w, "</cite>")?;
        }
        let w = visitor.writer_mut();
        writeln!(w, "</div>")?;
    }
    Ok(())
}

/// Write quote or verse attribution in a semantic `<footer>`.
fn write_semantic_attribution<'a, W: Write>(
    traversal: &mut TraversalContext<'a>,
    visitor: &mut HtmlVisitor<'a, '_, W>,
    attributes: Option<AttributesRef<'_>>,
) -> Result<(), Error> {
    let attribution = attribute_content(attributes, "attribution");
    let citetitle = attribute_content(attributes, "citetitle");

    if attribution.is_some() || citetitle.is_some() {
        let w = visitor.writer_mut();
        write!(w, "<footer>")?;
        if let (Some(attr), Some(cite)) = (attribution, citetitle) {
            write!(w, "&#8212; ")?;
            let _ = w;
            visitor.visit_content(traversal, attr)?;
            let w = visitor.writer_mut();
            write!(w, "<br><cite>")?;
            let _ = w;
            visitor.visit_content(traversal, cite)?;
            let w = visitor.writer_mut();
            write!(w, "</cite>")?;
        } else if let Some(attr) = attribution {
            write!(w, "&#8212; ")?;
            let _ = w;
            visitor.visit_content(traversal, attr)?;
        } else if let Some(cite) = citetitle {
            write!(w, "<cite>")?;
            let _ = w;
            visitor.visit_content(traversal, cite)?;
            let w = visitor.writer_mut();
            write!(w, "</cite>")?;
        }
        let w = visitor.writer_mut();
        writeln!(w, "</footer>")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use acdc_parser::parse;
    use std::error::Error as StdError;

    type TestResult = Result<(), Box<dyn StdError>>;

    #[test]
    fn new_defaults_to_standard() -> Result<(), Box<dyn StdError>> {
        let converter = Converter::new(Options::default(), ParserOptions::builder())?;
        assert_eq!(converter.variant(), HtmlVariant::Standard);
        assert_eq!(
            converter
                .document_attributes()
                .get("backend")
                .and_then(|value| value.text()),
            Some("html5")
        );
        assert!(
            converter
                .document_attributes()
                .contains_key("backend-html5")
        );
        Ok(())
    }

    #[test]
    fn with_variant_switches_to_semantic() -> Result<(), Box<dyn StdError>> {
        let converter = Converter::new(Options::default(), ParserOptions::builder())?
            .with_variant(HtmlVariant::Semantic)?;
        assert_eq!(converter.variant(), HtmlVariant::Semantic);
        assert_eq!(
            converter
                .document_attributes()
                .get("backend")
                .and_then(|value| value.text()),
            Some("html5s")
        );
        assert!(
            converter
                .document_attributes()
                .contains_key("backend-html5s")
        );
        assert!(
            !converter
                .document_attributes()
                .contains_key("backend-html5")
        );
        Ok(())
    }

    #[test]
    fn name_reflects_current_variant() -> Result<(), Box<dyn StdError>> {
        let standard = Converter::new(Options::default(), ParserOptions::builder())?;
        assert_eq!(standard.name(), "html");
        let semantic = standard.with_variant(HtmlVariant::Semantic)?;
        assert_eq!(semantic.name(), "html5s");
        Ok(())
    }

    #[test]
    fn media_targets_honor_imagesdir_and_encode_spaces() -> TestResult {
        let parsed = parse(
            ":imagesdir: media library\n\nimage::poster file.png[]\n\nimage::already%20encoded.png[]\n\nInline image:inline poster.png[].\n\naudio::clips/demo track.mp3[]\n\nvideo::clips/demo clip.mp4[poster=poster file.png]\n",
            &ParserOptions::default(),
        )?;

        for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
            let converter = Converter::new(
                Options::default(),
                ParserOptions::builder().with_attributes(
                    acdc_parser::DocumentAttributes::from(parsed.document().attributes())
                        .into_inputs(),
                ),
            )?
            .with_variant(variant)?;
            let html = converter.convert_to_string(
                parsed.document(),
                &RenderOptions {
                    embedded: true,
                    ..RenderOptions::default()
                },
            )?;

            for target in [
                "src=\"media%20library/poster%20file.png\"",
                "src=\"media%20library/already%20encoded.png\"",
                "src=\"media%20library/inline%20poster.png\"",
                "src=\"media%20library/clips/demo%20track.mp3\"",
                "src=\"media%20library/clips/demo%20clip.mp4\"",
                "poster=\"media%20library/poster%20file.png\"",
            ] {
                assert!(
                    html.contains(target),
                    "missing {target} in {variant:?}: {html}"
                );
            }
            assert!(!html.contains("%2520"), "double-encoded target: {html}");
        }
        Ok(())
    }

    #[test]
    fn canonical_body_attributes_apply_in_source_order() -> TestResult {
        let parsed = parse(
            include_str!("../../../acdc-parser/fixtures/tests/document_attributes_consumers.adoc"),
            &ParserOptions::default(),
        )?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?;
        let html = converter.convert_to_string(parsed.document(), &RenderOptions::default())?;

        assert!(html.contains("images/header/before.png"));
        assert!(html.contains("images/body/after.png"));
        assert!(html.contains("language-ruby"));
        assert!(html.contains("  puts 'source'"));
        assert!(html.contains("frame-ends grid-rows stripes-odd"));
        assert!(html.contains(MATHJAX_LOADER_URL));
        Ok(())
    }

    #[test]
    fn test_convert_to_string_embedded_no_document_frame() -> TestResult {
        let content = r"= My Title

This is a paragraph.

== Section One

* Item 1
* Item 2
";
        let parser_options = ParserOptions::default();
        let parsed = parse(content, &parser_options)?;
        let doc = parsed.document();

        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
            ),
        )?;
        let render_options = RenderOptions {
            embedded: true,
            ..RenderOptions::default()
        };
        let html = converter.convert_to_string(doc, &render_options)?;

        // Should NOT contain document frame elements
        assert!(!html.contains("<!DOCTYPE"), "should not contain DOCTYPE");
        assert!(!html.contains("<html"), "should not contain <html>");
        assert!(!html.contains("<head"), "should not contain <head>");
        assert!(!html.contains("<body"), "should not contain <body>");
        assert!(!html.contains("</html>"), "should not contain </html>");
        assert!(!html.contains("</body>"), "should not contain </body>");
        assert!(
            !html.contains("<div id=\"footer\">"),
            "should not contain footer"
        );

        // Should contain the title as h1
        assert!(
            !html.contains("<h1>My Title</h1>"),
            "should not contain title as h1"
        );

        // Should contain body content with wrapper divs
        assert!(
            html.contains("<div class=\"paragraph\">"),
            "should contain paragraph wrapper"
        );
        assert!(
            html.contains("<div class=\"ulist\">"),
            "should contain list wrapper"
        );
        assert!(
            html.contains("<div class=\"sect1\">"),
            "should contain section wrapper"
        );

        Ok(())
    }

    #[test]
    fn standard_image_block_preserves_cross_reference_target() -> TestResult {
        let html = convert(
            "[[diagram]]\n.Default State Transitions\nimage::states.svg[]\n\nSee <<diagram>>.\n",
            true,
        )?;

        assert!(
            html.contains(r#"<div id="diagram" class="imageblock">"#),
            "{html}"
        );
        assert!(
            html.contains(r##"<a href="#diagram">Default State Transitions</a>"##),
            "{html}"
        );
        Ok(())
    }

    #[test]
    fn test_section_numbering_disabled_by_default() -> TestResult {
        let content = r"= Title

== Section One

== Section Two
";
        let parser_options = ParserOptions::default();
        let parsed = parse(content, &parser_options)?;
        let doc = parsed.document();

        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
            ),
        )?;
        let html = converter.convert_to_string(doc, &RenderOptions::default())?;

        assert!(
            html.contains(">Section One</h2>"),
            "section title should appear without number"
        );
        Ok(())
    }

    #[test]
    fn test_section_numbering_enabled() -> TestResult {
        let content = r"= Title
:sectnums:

== Section One

== Section Two

== Section Three
";
        let parser_options = ParserOptions::default();
        let parsed = parse(content, &parser_options)?;
        let doc = parsed.document();

        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
            ),
        )?;
        let html = converter.convert_to_string(doc, &RenderOptions::default())?;

        assert!(
            html.contains(">1. Section One</h2>"),
            "first section should be numbered 1."
        );
        assert!(
            html.contains(">2. Section Two</h2>"),
            "second section should be numbered 2."
        );
        assert!(
            html.contains(">3. Section Three</h2>"),
            "third section should be numbered 3."
        );
        Ok(())
    }

    #[test]
    fn test_section_numbering_nested() -> TestResult {
        let content = r"= Title
:sectnums:

== Chapter One

=== Section 1.1

=== Section 1.2

== Chapter Two

=== Section 2.1
";
        let parser_options = ParserOptions::default();
        let parsed = parse(content, &parser_options)?;
        let doc = parsed.document();

        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
            ),
        )?;
        let html = converter.convert_to_string(doc, &RenderOptions::default())?;

        assert!(
            html.contains(">1. Chapter One</h2>"),
            "chapter 1 should be numbered"
        );
        assert!(
            html.contains(">1.1. Section 1.1</h3>"),
            "section 1.1 should have hierarchical numbering"
        );
        assert!(
            html.contains(">1.2. Section 1.2</h3>"),
            "section 1.2 should have hierarchical numbering"
        );
        assert!(
            html.contains(">2. Chapter Two</h2>"),
            "chapter 2 should be numbered"
        );
        assert!(
            html.contains(">2.1. Section 2.1</h3>"),
            "section 2.1 should reset subsection counter"
        );
        Ok(())
    }

    #[test]
    fn test_section_numbering_respects_sectnumlevels() -> TestResult {
        let content = r"= Title
:sectnums:
:sectnumlevels: 2

== Chapter One

=== Section 1.1

==== Subsection 1.1.1
";
        let parser_options = ParserOptions::default();
        let parsed = parse(content, &parser_options)?;
        let doc = parsed.document();

        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
            ),
        )?;
        let html = converter.convert_to_string(doc, &RenderOptions::default())?;

        assert!(
            html.contains(">1. Chapter One</h2>"),
            "level 1 should be numbered"
        );
        assert!(
            html.contains(">1.1. Section 1.1</h3>"),
            "level 2 should be numbered"
        );
        // Level 3 should NOT be numbered when sectnumlevels=2
        assert!(
            html.contains(">Subsection 1.1.1</h4>"),
            "level 3 should not be numbered when sectnumlevels=2"
        );
        Ok(())
    }

    #[test]
    fn test_unnumbered_section_styles() -> TestResult {
        let content = r"= Title
:sectnums:

== Introduction

[bibliography]
== Bibliography

== Conclusion
";
        let parser_options = ParserOptions::default();
        let parsed = parse(content, &parser_options)?;
        let doc = parsed.document();

        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
            ),
        )?;
        let html = converter.convert_to_string(doc, &RenderOptions::default())?;

        assert!(
            html.contains(">1. Introduction</h2>"),
            "introduction should be numbered"
        );
        // Bibliography should NOT be numbered (special section)
        assert!(
            html.contains(">Bibliography</h2>"),
            "bibliography should not be numbered"
        );
        // Counter should continue after unnumbered section
        assert!(
            html.contains(">2. Conclusion</h2>"),
            "conclusion should continue numbering after unnumbered section"
        );
        Ok(())
    }

    // ─────────────────────────────────────────────────────────────────────────
    // TOC numbering integration tests
    // ─────────────────────────────────────────────────────────────────────────

    #[test]
    fn test_toc_section_numbers_disabled() -> TestResult {
        let content = r"= Title
:toc:

== Section One

== Section Two
";
        let parser_options = ParserOptions::default();
        let parsed = parse(content, &parser_options)?;
        let doc = parsed.document();

        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
            ),
        )?;
        let html = converter.convert_to_string(doc, &RenderOptions::default())?;

        // TOC should exist
        assert!(html.contains("<div id=\"toc\""), "should have TOC");
        // Without :sectnums:, TOC entries should NOT have numbers
        assert!(
            !html.contains("<a href=\"#_section_one\">1."),
            "TOC entry should not have number without sectnums"
        );
        Ok(())
    }

    #[test]
    fn test_toc_section_numbers_enabled() -> TestResult {
        let content = r"= Title
:toc:
:sectnums:

== Section One

== Section Two

== Section Three
";
        let parser_options = ParserOptions::default();
        let parsed = parse(content, &parser_options)?;
        let doc = parsed.document();

        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
            ),
        )?;
        let html = converter.convert_to_string(doc, &RenderOptions::default())?;

        // TOC should have numbered entries
        assert!(
            html.contains("<a href=\"#_section_one\">1. Section One</a>"),
            "TOC entry 1 should be numbered"
        );
        assert!(
            html.contains("<a href=\"#_section_two\">2. Section Two</a>"),
            "TOC entry 2 should be numbered"
        );
        assert!(
            html.contains("<a href=\"#_section_three\">3. Section Three</a>"),
            "TOC entry 3 should be numbered"
        );
        Ok(())
    }

    #[test]
    fn test_toc_unnumbered_sections_skipped() -> TestResult {
        let content = r"= Title
:toc:
:sectnums:

== Introduction

[glossary]
== Glossary

== Conclusion
";
        let parser_options = ParserOptions::default();
        let parsed = parse(content, &parser_options)?;
        let doc = parsed.document();

        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
            ),
        )?;
        let html = converter.convert_to_string(doc, &RenderOptions::default())?;

        // TOC should have Introduction numbered as 1
        assert!(
            html.contains("<a href=\"#_introduction\">1. Introduction</a>"),
            "introduction should be numbered in TOC"
        );
        // Glossary should NOT be numbered in TOC
        assert!(
            html.contains("<a href=\"#_glossary\">Glossary</a>"),
            "glossary should not be numbered in TOC"
        );
        // Conclusion should continue numbering as 2
        assert!(
            html.contains("<a href=\"#_conclusion\">2. Conclusion</a>"),
            "conclusion should be numbered 2 in TOC (continuing after unnumbered)"
        );
        Ok(())
    }

    #[test]
    fn test_toc_nested_numbering() -> TestResult {
        let content = r"= Title
:toc:
:sectnums:

== Chapter One

=== Section 1.1

== Chapter Two
";
        let parser_options = ParserOptions::default();
        let parsed = parse(content, &parser_options)?;
        let doc = parsed.document();

        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
            ),
        )?;
        let html = converter.convert_to_string(doc, &RenderOptions::default())?;

        assert!(
            html.contains("<a href=\"#_chapter_one\">1. Chapter One</a>"),
            "chapter 1 should be numbered in TOC"
        );
        assert!(
            html.contains("<a href=\"#_section_1_1\">1.1. Section 1.1</a>"),
            "section 1.1 should have hierarchical numbering in TOC"
        );
        assert!(
            html.contains("<a href=\"#_chapter_two\">2. Chapter Two</a>"),
            "chapter 2 should be numbered in TOC"
        );
        Ok(())
    }

    // ─────────────────────────────────────────────────────────────────────────
    // Dark mode tests
    // ─────────────────────────────────────────────────────────────────────────

    #[test]
    fn test_dark_mode_includes_dark_css_and_meta() -> TestResult {
        let content = "= Title\n:dark-mode:\n\nHello world.\n";
        let parser_options = ParserOptions::default();
        let parsed = parse(content, &parser_options)?;
        let doc = parsed.document();

        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
            ),
        )?;
        let html = converter.convert_to_string(doc, &RenderOptions::default())?;

        assert!(
            html.contains(r#"<meta name="color-scheme" content="dark">"#),
            "should include color-scheme meta tag"
        );
        assert!(
            html.contains("color-scheme:dark"),
            "should include dark mode CSS"
        );
        assert!(
            html.contains(r#"class="article dark"#),
            "body should have dark class"
        );
        Ok(())
    }

    // ─────────────────────────────────────────────────────────────────────────
    // Content Security Policy (:csp:) tests
    // ─────────────────────────────────────────────────────────────────────────

    fn convert(content: &str, embedded: bool) -> Result<String, Box<dyn StdError>> {
        let parsed = parse(content, &ParserOptions::default())?;
        let doc = parsed.document();
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
            ),
        )?;
        let render_options = RenderOptions {
            embedded,
            ..RenderOptions::default()
        };
        Ok(converter.convert_to_string(doc, &render_options)?)
    }

    #[test]
    fn csp_attribute_emits_hardening_meta() -> TestResult {
        let html = convert("= T\n:csp:\n\nHi.\n", false)?;
        assert!(html.contains(r#"<meta http-equiv="Content-Security-Policy" content=""#));
        assert!(html.contains("default-src 'self'"));
        assert!(html.contains("script-src 'self'"));
        // Scripts are never allowed inline wholesale (the point of the hardening).
        assert!(!html.contains("script-src 'self' 'unsafe-inline'"));
        // Inline styles must stay allowed (acdc emits inline style attributes).
        assert!(html.contains("style-src 'self' 'unsafe-inline'"));
        Ok(())
    }

    #[cfg(feature = "terminal")]
    #[test]
    fn csp_does_not_allowlist_inactive_replay_player_hash() -> TestResult {
        let html = convert("= T\n:csp:\n\nHi.\n", false)?;
        assert!(!html.contains(REPLAY_PLAYER_SCRIPT_CSP_HASH));
        Ok(())
    }

    #[test]
    fn csp_with_stem_allowlists_mathjax() -> TestResult {
        let html = convert("= T\n:csp:\n:stem:\n\nstem:[x^2]\n", false)?;
        let csp = html
            .lines()
            .find(|line| line.contains("Content-Security-Policy"))
            .ok_or("missing CSP meta")?;
        assert!(csp.contains(MATHJAX_CONFIG_CSP_HASH));
        assert!(csp.contains("https://cdn.jsdelivr.net"));
        Ok(())
    }

    #[test]
    fn mathjax_config_hash_matches_embedded_script() -> TestResult {
        use base64::{Engine as _, engine::general_purpose::STANDARD};
        use sha2::{Digest, Sha256};

        // The build-time hash must cover exactly the code between the <script>
        // tags. Recomputing it here keeps build.rs and the runtime wrapping in
        // sync without any manual step.
        let inner = MATHJAX_CONFIG_SCRIPT
            .strip_prefix("<script>")
            .and_then(|script| script.strip_suffix("</script>"))
            .ok_or("MathJax config must be wrapped in <script> tags")?;
        let expected = format!(
            "sha256-{}",
            STANDARD.encode(Sha256::digest(inner.as_bytes()))
        );
        assert_eq!(MATHJAX_CONFIG_CSP_HASH, expected);
        Ok(())
    }

    #[test]
    fn no_csp_attribute_emits_no_meta() -> TestResult {
        let html = convert("= T\n\nHi.\n", false)?;
        assert!(!html.contains("Content-Security-Policy"));
        Ok(())
    }

    #[test]
    fn csp_is_standalone_only_not_embedded() -> TestResult {
        let html = convert("= T\n:csp:\n\nHi.\n", true)?;
        assert!(!html.contains("Content-Security-Policy"));
        Ok(())
    }

    #[test]
    fn test_light_mode_no_dark_css() -> TestResult {
        let content = "= Title\n:light-mode:\n\nHello world.\n";
        let parser_options = ParserOptions::default();
        let parsed = parse(content, &parser_options)?;
        let doc = parsed.document();

        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
            ),
        )?;
        let html = converter.convert_to_string(doc, &RenderOptions::default())?;

        assert!(
            !html.contains(r#"<meta name="color-scheme" content="dark">"#),
            "should not include dark color-scheme meta"
        );
        assert!(
            !html.contains("color-scheme:dark"),
            "should not include dark mode CSS"
        );
        assert!(
            !html.contains("class=\"article dark"),
            "body should not have dark class"
        );
        Ok(())
    }

    #[test]
    fn test_default_no_dark_css() -> TestResult {
        let content = "= Title\n\nHello world.\n";
        let parser_options = ParserOptions::default();
        let parsed = parse(content, &parser_options)?;
        let doc = parsed.document();

        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
            ),
        )?;
        let html = converter.convert_to_string(doc, &RenderOptions::default())?;

        assert!(
            !html.contains("color-scheme:dark"),
            "default should not include dark mode CSS"
        );
        assert!(
            !html.contains("class=\"article dark"),
            "default body should not have dark class"
        );
        Ok(())
    }

    #[test]
    fn test_dark_mode_unset_no_dark_css() -> TestResult {
        let content = "= Title\n:!dark-mode:\n\nHello world.\n";
        let parser_options = ParserOptions::default();
        let parsed = parse(content, &parser_options)?;
        let doc = parsed.document();

        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
            ),
        )?;
        let html = converter.convert_to_string(doc, &RenderOptions::default())?;

        assert!(
            !html.contains("color-scheme:dark"),
            "unset dark-mode should not include dark CSS"
        );
        Ok(())
    }

    #[test]
    fn test_book_doctype_body_class() -> TestResult {
        let content = "= Book Title\n:doctype: book\n\nSome content.\n";
        let parser_options = ParserOptions::default();
        let parsed = parse(content, &parser_options)?;
        let doc = parsed.document();

        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
            ),
        )?;
        let html = converter.convert_to_string(doc, &RenderOptions::default())?;

        assert!(
            html.contains("<body class=\"book\">"),
            "body class should be 'book' when :doctype: book is set"
        );
        Ok(())
    }

    #[test]
    fn test_book_with_parts() -> TestResult {
        let content = r"= Book Title
:doctype: book

= Part One

== Chapter One

Content.
";
        let parser_options = ParserOptions::default();
        let parsed = parse(content, &parser_options)?;
        let doc = parsed.document();

        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
            ),
        )?;
        let html = converter.convert_to_string(doc, &RenderOptions::default())?;

        assert!(
            html.contains("<h1 id=\"_part_one\" class=\"sect0\">Part One</h1>"),
            "level 0 section should render as standalone h1 with class=\"sect0\""
        );
        assert!(
            !html.contains("<div class=\"sect0\">"),
            "level 0 section should NOT have a wrapper div"
        );
        assert!(
            html.contains("<div class=\"sect1\">"),
            "chapter should render as sect1"
        );
        Ok(())
    }

    #[test]
    fn test_book_toc_includes_parts() -> TestResult {
        let content = r"= Book Title
:doctype: book
:toc:

= Part One

== Chapter One

Content.

= Part Two

== Chapter Two

Content.
";
        let parser_options = ParserOptions::default();
        let parsed = parse(content, &parser_options)?;
        let doc = parsed.document();

        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
            ),
        )?;
        let html = converter.convert_to_string(doc, &RenderOptions::default())?;

        assert!(
            html.contains("<ul class=\"sectlevel0\">"),
            "TOC should include level 0 entries"
        );
        assert!(
            html.contains("<a href=\"#_part_one\">Part One</a>"),
            "TOC should contain Part One link"
        );
        assert!(
            html.contains("<a href=\"#_part_two\">Part Two</a>"),
            "TOC should contain Part Two link"
        );
        Ok(())
    }

    #[test]
    fn test_book_chapter_signifier_labels_headings_and_toc_entries() -> TestResult {
        let content = r"= Book Title
:doctype: book
:toc:
:sectnums:
:chapter-signifier: Unit

== First Chapter

=== Detail
";
        let parser_options = ParserOptions::default();
        let parsed = parse(content, &parser_options)?;
        let doc = parsed.document();

        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
            ),
        )?;
        let html = converter.convert_to_string(doc, &RenderOptions::default())?;

        assert_eq!(html.matches("Unit 1. First Chapter").count(), 2, "{html}");
        assert_eq!(html.matches("1.1. Detail").count(), 2, "{html}");
        assert!(!html.contains("Unit 1.1. Detail"), "{html}");
        Ok(())
    }

    // ─────────────────────────────────────────────────────────────────────────
    // Appendix rendering tests
    // ─────────────────────────────────────────────────────────────────────────

    #[test]
    fn test_appendix_level0_demoted_to_sect1() -> TestResult {
        let content = r"= Book Title
:doctype: book

= Part One

== Chapter One

Content.

[appendix]
= First Appendix

Appendix content.

[appendix]
= Second Appendix

More appendix content.
";
        let parser_options = ParserOptions::default();
        let parsed = parse(content, &parser_options)?;
        let doc = parsed.document();

        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
            ),
        )?;
        let html = converter.convert_to_string(doc, &RenderOptions::default())?;

        // Appendix sections should be demoted to sect1 with h2
        assert!(
            html.contains(
                "<div class=\"sect1\">\n<h2 id=\"_first_appendix\">Appendix A: First Appendix</h2>"
            ),
            "first appendix should render as sect1 with 'Appendix A: ' prefix"
        );
        assert!(
            html.contains("<div class=\"sect1\">\n<h2 id=\"_second_appendix\">Appendix B: Second Appendix</h2>"),
            "second appendix should render as sect1 with 'Appendix B: ' prefix"
        );

        // Appendix sections should have sectionbody wrapper
        assert!(
            html.contains(
                "<div class=\"sectionbody\">\n<div class=\"paragraph\">\n<p>Appendix content.</p>"
            ),
            "appendix should have sectionbody wrapper"
        );

        // Part should still render as h1 sect0
        assert!(
            html.contains("<h1 id=\"_part_one\" class=\"sect0\">Part One</h1>"),
            "part should remain as h1 sect0"
        );

        Ok(())
    }

    #[test]
    fn test_appendix_toc_entries() -> TestResult {
        let content = r"= Book Title
:doctype: book
:toc:

= Part One

== Chapter One

Content.

[appendix]
= First Appendix

Content.

[appendix]
= Second Appendix

Content.
";
        let parser_options = ParserOptions::default();
        let parsed = parse(content, &parser_options)?;
        let doc = parsed.document();

        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
            ),
        )?;
        let html = converter.convert_to_string(doc, &RenderOptions::default())?;

        // TOC should have appendix entries with letter prefix
        assert!(
            html.contains("<a href=\"#_first_appendix\">Appendix A: First Appendix</a>"),
            "TOC should contain 'Appendix A: First Appendix'"
        );
        assert!(
            html.contains("<a href=\"#_second_appendix\">Appendix B: Second Appendix</a>"),
            "TOC should contain 'Appendix B: Second Appendix'"
        );

        Ok(())
    }

    #[test]
    fn test_appendix_subsection_numbering() -> TestResult {
        // With :sectnums:, appendix subsections number with the appendix letter
        // as the top component (A.1, A.1.1, A.2, then B.1), in both the body and
        // the TOC. Matches asciidoctor.
        let content = r"= Book Title
:doctype: book
:sectnums:
:toc:
:toclevels: 4

== Regular Chapter

=== Reg Sub

[appendix]
== First App

=== App Sub One

==== App Sub Sub

=== App Sub Two

[appendix]
== Second App

=== Second Sub
";
        let parser_options = ParserOptions::default();
        let parsed = parse(content, &parser_options)?;
        let doc = parsed.document();

        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
            ),
        )?;
        let html = converter.convert_to_string(doc, &RenderOptions::default())?;

        // Body headings.
        for expected in [
            ">1. Regular Chapter</h2>",
            ">1.1. Reg Sub</h3>",
            ">Appendix A: First App</h2>",
            ">A.1. App Sub One</h3>",
            ">A.1.1. App Sub Sub</h4>",
            ">A.2. App Sub Two</h3>",
            ">Appendix B: Second App</h2>",
            ">B.1. Second Sub</h3>",
        ] {
            assert!(html.contains(expected), "body should contain {expected:?}");
        }

        // TOC entries.
        for expected in [
            "\">A.1. App Sub One</a>",
            "\">A.1.1. App Sub Sub</a>",
            "\">A.2. App Sub Two</a>",
            "\">B.1. Second Sub</a>",
        ] {
            assert!(html.contains(expected), "TOC should contain {expected:?}");
        }

        // The broken literal `0.` component must not appear anywhere.
        assert!(
            !html.contains(">0."),
            "appendix subsections must not use a literal 0 component"
        );

        Ok(())
    }

    #[test]
    fn test_appendix_custom_caption() -> TestResult {
        let content = r"= Book Title
:doctype: book
:appendix-caption: Annexe

[appendix]
= First Appendix

Content.
";
        let parser_options = ParserOptions::default();
        let parsed = parse(content, &parser_options)?;
        let doc = parsed.document();

        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
            ),
        )?;
        let html = converter.convert_to_string(doc, &RenderOptions::default())?;

        assert!(
            html.contains(">Annexe A: First Appendix</h2>"),
            "should use custom appendix caption"
        );

        Ok(())
    }

    #[test]
    fn test_appendix_disabled_caption() -> TestResult {
        let content = r"= Book Title
:doctype: book
:!appendix-caption:

[appendix]
= First Appendix

Content.
";
        let parser_options = ParserOptions::default();
        let parsed = parse(content, &parser_options)?;
        let doc = parsed.document();

        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
            ),
        )?;
        let html = converter.convert_to_string(doc, &RenderOptions::default())?;

        // Demoted to sect1/h2; with the caption disabled the heading still shows
        // the bare letter numeral ("A. "), matching asciidoctor.
        assert!(
            html.contains(
                "<div class=\"sect1\">\n<h2 id=\"_first_appendix\">A. First Appendix</h2>"
            ),
            "appendix with disabled caption should show the bare letter numeral and stay demoted"
        );

        Ok(())
    }
}
