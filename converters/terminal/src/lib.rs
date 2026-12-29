use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    io::Write,
    path::{Path, PathBuf},
    rc::Rc,
};

use acdc_converters_core::{
    BackendProfile, Converter as _, Diagnostics, InlineTextTransform, Options, TraversalContext,
    section::contains_index_section, visitor::DocumentVisitor, xref::XrefGuard,
};
use acdc_parser::{
    CaptionKind, DocumentAttributes, Options as ParserOptions,
    ast::{AttributesRef, CaptionRef, ContentRef, DocumentRef, ReferencesRef},
};

pub(crate) use appearance::Appearance;

const FALLBACK_TERMINAL_WIDTH: usize = 80;
const MAX_TERMINAL_WIDTH: usize = 120;

const TERMINAL_BACKEND: BackendProfile =
    BackendProfile::new("terminal", "terminal", "terminal", ".terminal");

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct IndexTermLabel {
    plain: String,
    rendered: String,
}

#[derive(Clone, Debug)]
struct IndexTermEntry {
    primary: IndexTermLabel,
    secondary: Option<IndexTermLabel>,
    tertiary: Option<IndexTermLabel>,
    relationship: IndexCatalogRelationship,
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
    document: Option<DocumentRef<'a>>,
    /// The document's cross-reference targets; absent until a document is converted.
    references: Option<ReferencesRef<'a>>,
    /// Keeps a cross-reference inside a resolved target's text from recursing.
    xref_guard: XrefGuard,
    /// Fallback counter for example captions the parser did not number.
    example_counter: Rc<Cell<u32>>,
    /// Fallback counter for figure captions the parser did not number.
    figure_counter: Rc<Cell<u32>>,
    /// Fallback counter for listing and source captions the parser did not number.
    listing_counter: Rc<Cell<u32>>,
    /// Fallback counter for table captions the parser did not number.
    table_counter: Rc<Cell<u32>>,
    /// Terminal appearance (theme, capabilities, colors)
    appearance: Appearance,
    /// Terminal width (read once at start, capped at `MAX_TERMINAL_WIDTH`).
    /// Blocks indented inside a list item narrow it while they render.
    terminal_width: Cell<usize>,
    /// Collected index terms for rendering in the index catalog.
    index_entries: Rc<RefCell<Vec<IndexTermEntry>>>,
    /// Whether the section hierarchy contains an `[index]` section.
    has_valid_index_section: bool,
    /// Current list nesting indentation (shared across clones).
    list_indent: Rc<Cell<usize>>,
    /// Document-wide fallback warnings already emitted by this converter.
    warned_fallbacks: Rc<RefCell<HashSet<&'static str>>>,
    /// Kitty graphics state, shared across clones and the documents rendered.
    #[cfg(feature = "images")]
    graphics: Rc<RefCell<graphics::Graphics>>,
}

/// Build a `Converter` for tests with default document attributes.
#[cfg(test)]
fn create_test_converter() -> Converter<'static> {
    create_test_converter_with(DocumentAttributes::default())
}

/// Build a `Converter` for tests from the given document attributes.
///
/// Every test in the crate goes through here, so a new `Converter` field is
/// filled in once rather than in each test module.
#[cfg(test)]
fn create_test_converter_with(document_attributes: DocumentAttributes<'_>) -> Converter<'_> {
    let appearance = Appearance::detect();
    Converter {
        options: Options::default(),
        parser_options: ParserOptions::builder()
            .build_with_document_attributes(document_attributes),
        document: None,
        references: None,
        xref_guard: XrefGuard::default(),
        example_counter: Rc::new(Cell::new(0)),
        figure_counter: Rc::new(Cell::new(0)),
        listing_counter: Rc::new(Cell::new(0)),
        table_counter: Rc::new(Cell::new(0)),
        appearance,
        terminal_width: Cell::new(FALLBACK_TERMINAL_WIDTH),
        index_entries: Rc::new(RefCell::new(Vec::new())),
        has_valid_index_section: false,
        list_indent: Rc::new(Cell::new(0)),
        warned_fallbacks: Rc::new(RefCell::new(HashSet::new())),
        #[cfg(feature = "images")]
        graphics: Rc::new(RefCell::new(graphics::Graphics::new(None, None))),
    }
}

impl<'a> acdc_converters_core::Converter<'a> for Converter<'a> {
    type Error = Error;

    fn new(
        options: Options,
        parser_options: acdc_parser::OptionsBuilder,
    ) -> Result<Self, Self::Error> {
        let mut parser_options = parser_options;
        for (name, value) in Self::document_attributes_defaults() {
            if parser_options.attribute(name).is_none() {
                parser_options = parser_options.with_default_attribute(*name, value.clone());
            }
        }
        parser_options =
            TERMINAL_BACKEND.apply(parser_options, options.doctype(), options.embedded());
        let appearance = Appearance::detect();

        // On Unix, `size()` can launch `tput` when no terminal is available.
        // Query the terminal directly and use our fallback if that fails.
        #[cfg(unix)]
        let terminal_width = crossterm::terminal::window_size().map(|size| size.columns);
        // `window_size()` is not implemented for the Windows console API.
        #[cfg(not(unix))]
        let terminal_width = crossterm::terminal::size().map(|(columns, _)| columns);
        let terminal_width = terminal_width
            .map_or(FALLBACK_TERMINAL_WIDTH, usize::from)
            .min(MAX_TERMINAL_WIDTH);

        let parser_options = parser_options.build().map_err(acdc_parser::Error::from)?;
        Ok(Self {
            options,
            parser_options,
            document: None,
            references: None,
            xref_guard: XrefGuard::default(),
            example_counter: Rc::new(Cell::new(0)),
            figure_counter: Rc::new(Cell::new(0)),
            listing_counter: Rc::new(Cell::new(0)),
            table_counter: Rc::new(Cell::new(0)),
            appearance,
            terminal_width: Cell::new(terminal_width),
            index_entries: Rc::new(RefCell::new(Vec::new())),
            has_valid_index_section: false,
            list_indent: Rc::new(Cell::new(0)),
            warned_fallbacks: Rc::new(RefCell::new(HashSet::new())),
            #[cfg(feature = "images")]
            graphics: Rc::new(RefCell::new(graphics::Graphics::detect())),
        })
    }

    fn options(&self) -> &Options {
        &self.options
    }

    fn parser_options(&self) -> &ParserOptions {
        &self.parser_options
    }

    fn derive_output_path(
        &self,
        _input: &Path,
        _doc: DocumentRef<'_>,
    ) -> Result<Option<PathBuf>, Error> {
        // Terminal converter always outputs to stdout by default
        Ok(None)
    }

    fn write_to<W: Write>(
        &self,
        doc: DocumentRef<'_>,
        writer: W,
        source_file: Option<&Path>,
        output_path: Option<&Path>,
        diagnostics: &mut Diagnostics<'_>,
    ) -> Result<(), Self::Error> {
        // This converter borrows from `doc`; its lifetime is independent of `self`.
        let prepared = acdc_converters_core::display::prepare(doc)?;
        let document = prepared.document();
        let mut appearance = self.appearance.clone();
        // Images are commands for the terminal, so a file gets alternative text.
        if output_path.is_some() {
            appearance.capabilities.kitty_graphics = false;
        }
        let converter = Converter {
            parser_options: ParserOptions::builder()
                .build_with_document_attributes(document.attributes().into()),
            document: Some(document),
            references: Some(document.references()),
            xref_guard: XrefGuard::default(),
            options: self.options.clone(),
            example_counter: Rc::new(Cell::new(
                document.highest_caption_number(CaptionKind::Example),
            )),
            figure_counter: Rc::new(Cell::new(
                document.highest_caption_number(CaptionKind::Figure),
            )),
            listing_counter: Rc::new(Cell::new(
                document.highest_caption_number(CaptionKind::Listing),
            )),
            table_counter: Rc::new(Cell::new(
                document.highest_caption_number(CaptionKind::Table),
            )),
            appearance,
            terminal_width: self.terminal_width.clone(),
            index_entries: Rc::new(RefCell::new(Vec::new())),
            has_valid_index_section: contains_index_section(document.blocks()),
            list_indent: Rc::new(Cell::new(0)),
            warned_fallbacks: Rc::new(RefCell::new(HashSet::new())),
            #[cfg(feature = "images")]
            graphics: Rc::clone(&self.graphics),
        };
        let mut traversal = TraversalContext::new(document.attributes());
        #[cfg(feature = "images")]
        let writer = {
            converter
                .graphics
                .borrow_mut()
                .begin_document(graphics::image_base_dir(source_file, document));
            graphics::InterleavedWriter::new(writer, Rc::clone(&converter.graphics))
        };
        #[cfg(not(feature = "images"))]
        let _ = source_file;
        let mut visitor = TerminalVisitor::new(writer, &converter, diagnostics.reborrow());
        visitor.visit_document(&mut traversal, document)?;
        #[cfg(feature = "images")]
        {
            visitor.into_writer().finish()?;
            for warning in converter.graphics.borrow_mut().take_warnings() {
                diagnostics.warn_with_advice(warning, graphics::FAILURE_ADVICE);
            }
        }
        Ok(())
    }

    fn name(&self) -> &'static str {
        "terminal"
    }
}

impl Converter<'_> {
    /// Columns available to the block being rendered.
    fn terminal_width(&self) -> usize {
        self.terminal_width.get()
    }

    /// Return the caption prefix for a titled block.
    fn caption_prefix(
        &self,
        attributes: AttributesRef<'_>,
        fallback: Option<CaptionKind>,
    ) -> Option<String> {
        let resolved = CaptionRef::resolve(
            attributes,
            self.parser_options.document_attributes().into(),
            fallback,
        )?;
        match resolved {
            CaptionRef::Numbered {
                label,
                number,
                kind,
            } => {
                let number = number
                    .map_or_else(|| self.next_caption_number(kind), std::num::NonZeroU32::get);
                Some(format!("{label} {number}. "))
            }
            CaptionRef::Custom(prefix) => Some(prefix.to_owned()),
            CaptionRef::CustomContent(content) => Some(
                InlineTextTransform::default()
                    .decode_char_refs(true)
                    .content_to_string(content),
            ),
            CaptionRef::Unnumbered | _ => None,
        }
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

    /// Override the detected terminal width.
    ///
    /// Useful for tests and fixture generation where a deterministic width is needed.
    #[must_use]
    pub fn with_terminal_width(self, width: usize) -> Self {
        self.terminal_width.set(width.min(MAX_TERMINAL_WIDTH));
        self
    }

    /// Override the detected terminal appearance from an explicit dark-mode value.
    #[must_use]
    pub fn with_dark_mode(mut self, dark_mode: bool) -> Self {
        self.appearance = Appearance::for_dark_mode(dark_mode);
        self
    }

    /// Sets terminal capabilities instead of using the detected values.
    #[must_use]
    pub fn with_terminal_capabilities(mut self, capabilities: Capabilities) -> Self {
        self.appearance.capabilities = capabilities;
        self
    }

    /// Returns the terminal capabilities.
    #[must_use]
    pub fn terminal_capabilities(&self) -> &Capabilities {
        &self.appearance.capabilities
    }

    /// Collect kitty graphics commands for the caller instead of writing them
    /// just before the text that displays the images.
    ///
    /// Use this when the text passes through a program that does not forward
    /// graphics commands, such as a pager. After rendering, write
    /// [`Self::take_graphics`] to the terminal before the text. Without the
    /// `images` feature this has no effect.
    #[must_use]
    pub fn with_deferred_graphics(self, deferred: bool) -> Self {
        #[cfg(feature = "images")]
        self.graphics.borrow_mut().set_deferred(deferred);
        #[cfg(not(feature = "images"))]
        let _ = deferred;
        self
    }

    /// Take the kitty graphics commands collected since the last call while
    /// [deferred](Self::with_deferred_graphics).
    ///
    /// Returns no bytes when nothing is deferred or no image was displayed.
    #[cfg(feature = "images")]
    #[must_use]
    pub fn take_graphics(&self) -> Vec<u8> {
        self.graphics.borrow_mut().take_deferred()
    }

    /// Take the kitty graphics commands collected since the last call while
    /// [deferred](Self::with_deferred_graphics).
    ///
    /// Returns no bytes when nothing is deferred or no image was displayed.
    #[cfg(not(feature = "images"))]
    #[must_use]
    pub fn take_graphics(&self) -> Vec<u8> {
        Vec::new()
    }

    /// Override the detected pixel size of a terminal cell, which decides how
    /// many cells an image covers.
    #[cfg(feature = "images")]
    #[must_use]
    pub fn with_terminal_cell_size(self, width: u32, height: u32) -> Self {
        self.graphics
            .borrow_mut()
            .set_cell_size(graphics::CellSize { width, height });
        self
    }

    /// Collect an index term entry for later rendering in the index catalog.
    fn add_index_entry(&self, entry: IndexTermEntry) {
        self.index_entries.borrow_mut().push(entry);
    }

    /// Check whether the document seeds an `[index]` section.
    #[must_use]
    fn has_valid_index_section(&self) -> bool {
        self.has_valid_index_section
    }

    /// Record a document-wide fallback and return whether its warning is new.
    fn mark_fallback(&self, key: &'static str) -> bool {
        self.warned_fallbacks.borrow_mut().insert(key)
    }
}

/// Render an `AsciiDoc` document to ANSI terminal bytes at a deterministic width.
///
/// This is intended for downstream converters that need terminal-rendered bytes
/// without depending on terminal implementation details such as color handling.
///
/// # Errors
///
/// Returns an error if terminal conversion or writing fails.
pub fn render_document_to_ansi(
    options: Options,
    doc: DocumentRef<'_>,
    width: usize,
    diagnostics: &mut Diagnostics<'_>,
) -> Result<Vec<u8>, Error> {
    let converter = Converter::new(
        options,
        ParserOptions::builder().with_attributes(
            DocumentAttributes::from(doc.attributes())
                .to_static()
                .into_inputs(),
        ),
    )?
    .with_terminal_width(width);
    // The bytes are for another converter, not for this terminal.
    let capabilities = Capabilities {
        kitty_graphics: false,
        ..converter.terminal_capabilities().clone()
    };
    let converter = converter.with_terminal_capabilities(capabilities);
    let mut output = Vec::new();
    let source = acdc_converters_core::WarningSource::new("terminal").with_variant("preview");
    let mut warnings = Vec::new();
    let mut terminal_diagnostics = Diagnostics::new(&source, &mut warnings);

    let color_guard = ColorOutputGuard::force_enabled();
    converter.write_to(doc, &mut output, None, None, &mut terminal_diagnostics)?;
    drop(color_guard);

    for warning in warnings {
        diagnostics.emit(warning);
    }

    Ok(output)
}

/// Render a single listing/source block to ANSI terminal bytes.
///
/// This keeps terminal syntax highlighting and ANSI generation inside the
/// terminal converter crate while allowing other converters to render the
/// resulting bytes through a terminal emulator.
///
/// Use [`render_listing_to_ansi_with_diagnostics`] to collect fallback warnings.
///
/// # Errors
///
/// Returns an error if syntax highlighting or writing fails.
#[cfg(feature = "emulator")]
#[expect(
    clippy::needless_pass_by_value,
    reason = "preserve the public helper signature"
)]
pub fn render_listing_to_ansi(
    _options: Options,
    document_attributes: DocumentAttributes<'_>,
    content: ContentRef<'_>,
    attributes: AttributesRef<'_>,
    _width: usize,
    dark_mode: bool,
) -> Result<Vec<u8>, Error> {
    render_listing_content_to_ansi(
        content,
        attributes,
        dark_mode,
        highlight_style(&document_attributes),
        None,
    )
}

/// Render a listing/source block to ANSI bytes and collect fallback warnings.
///
/// # Errors
///
/// Returns an error if syntax highlighting or writing fails.
#[cfg(feature = "emulator")]
#[expect(
    clippy::needless_pass_by_value,
    reason = "preserve the public helper signature"
)]
pub fn render_listing_to_ansi_with_diagnostics(
    _options: Options,
    document_attributes: DocumentAttributes<'_>,
    content: ContentRef<'_>,
    attributes: AttributesRef<'_>,
    _width: usize,
    dark_mode: bool,
    diagnostics: &mut Diagnostics<'_>,
) -> Result<Vec<u8>, Error> {
    render_listing_content_to_ansi(
        content,
        attributes,
        dark_mode,
        highlight_style(&document_attributes),
        Some(diagnostics),
    )
}

/// The document's `highlight-style`, which chooses the code theme.
#[cfg(feature = "emulator")]
fn highlight_style<'a>(document_attributes: &'a DocumentAttributes<'_>) -> Option<&'a str> {
    acdc_parser::ast::DocumentAttributesRef::from(document_attributes)
        .get("highlight-style")
        .and_then(|value| value.text())
}

/// Render listing content with an explicit background theme. The emulator
/// applies the viewport dimensions when it captures the resulting bytes.
/// `highlight_style` is the document's `highlight-style`, which chooses the
/// code theme; `None` uses the default for the background.
///
/// # Errors
/// Returns an error if syntax highlighting or writing fails.
#[cfg(feature = "emulator")]
pub fn render_listing_content_to_ansi(
    content: ContentRef<'_>,
    attributes: AttributesRef<'_>,
    dark_mode: bool,
    highlight_style: Option<&str>,
    diagnostics: Option<&mut Diagnostics<'_>>,
) -> Result<Vec<u8>, Error> {
    let appearance = Appearance::for_dark_mode(dark_mode);
    let color_guard = ColorOutputGuard::force_enabled();
    let language =
        acdc_converters_core::code::source_language(attributes).map(preview_highlight_language);
    let output = crate::delimited::render_preformatted_inlines(
        content.inlines(),
        language,
        &appearance,
        highlight_style,
        |source| acdc_converters_core::code::SourceLineOptions::from_attributes(attributes, source),
        diagnostics,
    )?
    .into_bytes();

    drop(color_guard);
    Ok(output)
}

#[cfg(test)]
mod backend_tests {
    use super::*;
    use std::error::Error as StdError;

    #[test]
    fn constructor_applies_terminal_backend_profile() -> Result<(), Box<dyn StdError>> {
        let converter = Converter::new(Options::default(), ParserOptions::builder())?;

        assert_eq!(
            converter
                .document_attributes()
                .get("backend")
                .and_then(|value| value.text()),
            Some("terminal")
        );
        assert_eq!(
            converter
                .document_attributes()
                .get("filetype")
                .and_then(|value| value.text()),
            Some("terminal")
        );
        Ok(())
    }

    #[test]
    fn canonical_body_attributes_apply_in_source_order() -> Result<(), Box<dyn StdError>> {
        let parsed = acdc_parser::parse(
            include_str!("../../../acdc-parser/fixtures/tests/document_attributes_consumers.adoc"),
            &ParserOptions::default(),
        )?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?
        .with_terminal_width(120);
        let source = converter.warning_source();
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        let mut output = Vec::new();

        converter.write_to(parsed.document(), &mut output, None, None, &mut diagnostics)?;

        let terminal = String::from_utf8(output)?;
        assert!(terminal.contains("images/header/before.png"));
        assert!(terminal.contains("images/body/after.png"));
        Ok(())
    }

    #[test]
    fn body_experimental_applies_inside_buffered_inline_content() -> Result<(), Box<dyn StdError>> {
        let parsed = acdc_parser::parse(
            "= T\n:experimental!:\n\n:experimental:\nhttps://example.com[btn:[Run]]\n",
            &ParserOptions::default(),
        )?;
        let converter = Converter::new(
            Options::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
            ),
        )?;
        let source = converter.warning_source();
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        let mut output = Vec::new();

        converter.write_to(parsed.document(), &mut output, None, None, &mut diagnostics)?;

        let terminal = String::from_utf8(output)?;
        assert!(terminal.contains("[Run]"), "{terminal:?}");
        assert!(!terminal.contains("btn:[Run]"), "{terminal:?}");
        Ok(())
    }
}

#[cfg(feature = "emulator")]
fn preview_highlight_language(language: &str) -> &str {
    match language {
        "shell" => "bash",
        other => other,
    }
}

struct ColorOutputGuard {
    previous_disabled: bool,
}

impl ColorOutputGuard {
    fn force_enabled() -> Self {
        let previous_disabled = crossterm::style::Colored::ansi_color_disabled_memoized();
        crossterm::style::force_color_output(true);
        Self { previous_disabled }
    }
}

impl Drop for ColorOutputGuard {
    fn drop(&mut self) {
        crossterm::style::Colored::set_ansi_color_disabled(self.previous_disabled);
    }
}

fn extract_heading_content(
    nodes: Option<ContentRef<'_>>,
    references: Option<ReferencesRef<'_>>,
) -> String {
    let mut title = String::new();
    append_heading_content(&mut title, nodes, references);
    title
}

fn append_heading_content(
    title: &mut String,
    nodes: Option<ContentRef<'_>>,
    references: Option<ReferencesRef<'_>>,
) {
    if let Some(content) = nodes {
        let transform = InlineTextTransform::default().decode_char_refs(true);
        let transform = references.map_or(transform, |references| transform.references(references));
        // Writing to a String is infallible.
        let _ = transform.write_content(title, content);
    }
}

mod admonition;
mod appearance;
#[cfg(feature = "emulator")]
pub mod asciicast;
mod audio;
#[cfg(feature = "emulator")]
pub mod cell_grid;
mod delimited;
mod document;
mod error;
#[cfg(feature = "images")]
mod graphics;
mod image;
mod index;
mod inlines;
mod list;
mod paragraph;
#[cfg(feature = "emulator")]
pub mod replay;
mod section;
mod syntax;
mod table;
mod terminal_visitor;
mod toc;
mod video;
mod wrap;

pub use appearance::Capabilities;
pub use error::Error;
use terminal_visitor::TerminalVisitor;
// `network` only adds remote images; without `images` the fetcher isn't built.
#[cfg(all(feature = "network", not(feature = "images")))]
use ureq as _;
