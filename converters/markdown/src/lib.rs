//! Markdown converter for `AsciiDoc` documents.
//!
//! This converter outputs Markdown format with support for both `CommonMark`
//! and GitHub Flavored Markdown (GFM) variants.
//!
//! # Example
//!
//! ```no_run
//! use std::path::Path;
//! use acdc_converters_markdown::{MarkdownVariant, Converter};
//! use acdc_converters_core::{Converter as _, Options};
//!
//! let options = Options::default();
//! let converter = Converter::new(options, acdc_parser::Options::builder())?
//!     .with_variant(MarkdownVariant::CommonMark);
//! let parsed = acdc_parser::parse("= Title\n\nHello.\n", converter.parser_options())?;
//! converter.convert(parsed.document(), Some(Path::new("doc.adoc")))?;
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # Markdown Variants
//!
//! ## `CommonMark`
//! - Standard Markdown specification (spec.commonmark.org)
//! - Basic features: headings, lists, links, images, code blocks, blockquotes
//! - No native tables, task-list, or strikethrough syntax
//!
//! ## GitHub Flavored Markdown (GFM)
//! - Extends `CommonMark` with GitHub-specific features
//! - Tables with alignment support
//! - Task lists (checkboxes)
//! - GitHub Alerts (admonitions using `> [!NOTE]` syntax)
//! - Footnotes with `[^1]` syntax
//! - Strikethrough (`~~text~~`)
//! - Autolinks for URLs and emails
//!
//! Both variants preserve section and block IDs, block and standalone inline
//! anchors, and IDs on formatted spans as portable HTML destinations for local
//! cross-references.
//! Parser-assigned section numbers are preserved, while `%notitle` hides only
//! the section heading. Tables of contents render as nested section links at
//! the configured automatic, preamble, or macro position.
//! Document headers retain subtitles, authors, revision details, and explicit
//! IDs. Block titles retain resolved caption labels and numbers, and quote and
//! verse credits remain visible.
//! Styled paragraphs use blockquotes or fenced code as appropriate. Raw
//! passthrough blocks remain available to HTML-capable Markdown renderers, and
//! source callouts retain readable `(n)` markers, bold numbered explanation
//! labels, and attached blocks.
//! Inline UI macros, passthroughs, STEM expressions, and roles retain readable
//! content through native Markdown, embedded HTML, or code fallbacks.
//! Link fallback text honors `hide-uri-scheme`, bracketed email autolinks stay
//! visible, and link destinations escape Markdown-sensitive characters.
//! Reversed ordered lists count up, with a warning, because Markdown has no
//! descending numbers. Ordered and unordered lists retain markerless
//! presentation. GFM uses native task-list syntax, while
//! `CommonMark` retains checklist state as visible text. Horizontal and Q&A
//! description lists have distinct layouts. Bibliography entries retain their
//! anchors and visible bracketed labels.
//! GFM tables retain column-level horizontal alignment and every source row.
//! Headerless tables use an empty header, footers become final body rows, and
//! unsupported spans, styles, widths, local alignment, and nested blocks use
//! content-preserving fallbacks with structured warnings.
//! Images retain alternative text, titles, dimensions, and links. Video
//! posters render as static images, and every audio or video source remains
//! available as a labeled link, with one playback warning per document.
//! With the `:acdc-index:` header attribute and an `[index]` section, terms produce an
//! alphabetized catalog with occurrence links, hierarchy, and `see` /
//! `see-also` relationships. This extension uses the same opt-in policy as the
//! HTML converter. The catalog follows authored index content and includes
//! occurrences collected so far, not terms in later body content.
//!
//! [`Converter::convert_subtree_to_string`] renders one section, or a range of
//! the document's top-level blocks, as it renders in the whole document, for
//! splitting a document into pages.
//!
//! # Limitations
//!
//! `AsciiDoc` features that cannot be fully represented in Markdown:
//! - **Admonitions** (NOTE, TIP, etc.) - Native GitHub Alerts in GFM, blockquotes in `CommonMark`
//! - **Footnotes** - Native GFM syntax `[^1]`, linked superscripts and a
//!   readable endnote list in `CommonMark`
//! - **Tables** - GFM preserves content through readable fallbacks;
//!   `CommonMark` skips tables with a warning
//! - **Task lists** - Native in GFM; `CommonMark` uses visible literal markers
//! - **Include directives** - not supported (Markdown is single-file oriented)
//! - **Substitutions** - no control over text substitutions
//! - **Source line presentation** - line numbers, selected-line highlighting,
//!   and PHP mixed-mode highlighting retain code and produce warnings
//! - **Video/audio embedding** - video posters render as images and every
//!   source as a labeled link, with one warning per document
//! - **Complex tables** - GFM cannot preserve spans, structural footers,
//!   widths, local alignment, or nested block structure exactly
//! - **STEM** - inline expressions use inline code and block expressions use
//!   fenced code, with one warning for each fallback
//! - **Inline roles and passthroughs** - use embedded HTML where Markdown has
//!   no equivalent, so rendering depends on HTML support and sanitization
//!
//! When unsupported features are encountered, the converter will:
//! - Collect a structured converter warning
//! - Provide a reasonable fallback (e.g., blockquote for admonitions)
//! - Preserve content as appropriate (e.g., raw text, URL/path)
//!
//! Document-wide fallback warnings are emitted once per capability. Any
//! warnings about individual resources remain distinct so each failed resource
//! can be identified.

use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    io::Write,
    path::{Path, PathBuf},
    rc::Rc,
};

use acdc_converters_core::{
    BackendProfile, Diagnostics, InlineTextTransform, Options, TraversalContext, WarningSource,
    section::contains_index_section, subtree::LocatedSubtree, visitor::DocumentVisitor,
    xref::XrefGuard,
};
use acdc_parser::{
    CaptionKind, Options as ParserOptions,
    ast::{AttributesRef, CaptionRef, DocumentAttributesRef, DocumentRef, ReferencesRef},
};

mod block_output;
mod error;
mod index;
mod markdown_visitor;

/// The part of a document [`Converter::convert_subtree_to_writer`] renders, and
/// why it isn't in its document.
pub use acdc_converters_core::subtree::{Subtree, SubtreeError};
pub use error::Error;
use markdown_visitor::MarkdownVisitor;

/// Markdown output flavor, owned by the markdown converter.
///
/// Pick a variant via [`Converter::with_variant`];
/// [`Converter::new`](acdc_converters_core::Converter::new)
/// defaults to [`MarkdownVariant::GitHubFlavored`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MarkdownVariant {
    /// `CommonMark` Markdown (basic features only; no native tables or task lists).
    CommonMark,
    /// GitHub Flavored Markdown (extends `CommonMark` with tables, task
    /// lists, alerts, footnotes, strikethrough, autolinks).
    #[default]
    GitHubFlavored,
}

impl std::str::FromStr for MarkdownVariant {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_ref() {
            "commonmark" | "cm" => Ok(Self::CommonMark),
            "gfm" | "github-flavored" | "github" => Ok(Self::GitHubFlavored),
            _ => Err(format!(
                "invalid markdown variant: '{s}', expected: commonmark, gfm"
            )),
        }
    }
}

impl MarkdownVariant {
    /// Lower-case static name for this variant (`"commonmark"` / `"gfm"`).
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CommonMark => "commonmark",
            Self::GitHubFlavored => "gfm",
        }
    }
}

const MARKDOWN_BACKEND: BackendProfile = BackendProfile::new("markdown", "markdown", "md", ".md");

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
    anchor_id: String,
    section_title: Option<String>,
}

#[derive(Clone, Debug)]
enum IndexCatalogRelationship {
    None,
    See(IndexTermLabel),
    SeeAlso(Vec<IndexTermLabel>),
}

impl std::fmt::Display for MarkdownVariant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A converter from `AsciiDoc` to Markdown output.
#[derive(Clone, Debug)]
pub struct Converter<'a> {
    options: Options,
    parser_options: ParserOptions,
    /// The document's cross-reference targets, so `<<id>>` resolves to its
    /// target's reference text; absent until a document is converted.
    references: Option<ReferencesRef<'a>>,
    /// Keeps a cross-reference inside a resolved target's text from recursing.
    xref_guard: XrefGuard,
    document: Option<DocumentRef<'a>>,
    example_counter: Rc<Cell<u32>>,
    figure_counter: Rc<Cell<u32>>,
    listing_counter: Rc<Cell<u32>>,
    table_counter: Rc<Cell<u32>>,
    index_term_counter: Rc<Cell<usize>>,
    index_catalog_counter: Rc<Cell<usize>>,
    index_entries: Rc<RefCell<Vec<IndexTermEntry>>>,
    generate_index: bool,
    warned_fallbacks: Rc<RefCell<HashSet<&'static str>>>,
    variant: MarkdownVariant,
}

impl<'a> Converter<'a> {
    /// Override the Markdown variant (`CommonMark` or GitHub Flavored).
    #[must_use]
    pub fn with_variant(mut self, variant: MarkdownVariant) -> Self {
        self.variant = variant;
        self
    }

    /// Get the current Markdown variant.
    #[must_use]
    pub fn variant(&self) -> MarkdownVariant {
        self.variant
    }

    /// Convert one part of a document to Markdown, writing to the provided
    /// writer.
    ///
    /// The part renders as it does in the whole document's output, so pages
    /// split from one document share its numbering and links:
    ///
    /// - Section, figure, table, example and listing numbers stay
    ///   document-wide.
    /// - Body attribute entries before the part apply first.
    /// - Footnotes keep their document-wide numbers and labels. The output
    ///   ends with the definitions of the footnotes the part references, and
    ///   no others.
    /// - Cross-references to targets outside the part link to `#id`, as in
    ///   the whole document.
    ///
    /// The output has no document header or table of contents. With
    /// `:acdc-index:`, index term anchors and an index section's catalog only
    /// cover the part.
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
        diagnostics: &mut Diagnostics<'_>,
    ) -> Result<(), Error> {
        LocatedSubtree::find(doc, subtree)?.with_prepared_displays(|subtree| {
            let doc = subtree.document();
            let converter = self.for_document(doc);
            let mut traversal = TraversalContext::new(doc.attributes());
            let mut visitor = MarkdownVisitor::new(writer, &converter, diagnostics.reborrow());
            visitor.visit_subtree(&mut traversal, subtree)
        })
    }

    /// Convert one part of a document to a Markdown string.
    ///
    /// See [`Self::convert_subtree_to_writer`] for what the part keeps from the
    /// whole document. Any warnings emitted during conversion are discarded.
    ///
    /// Split a book into one page per chapter:
    ///
    /// ```
    /// use acdc_converters_core::{Converter as _, Options};
    /// use acdc_converters_markdown::{Converter, Subtree};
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
    ///         pages.push(converter.convert_subtree_to_string(document, Subtree::Section(chapter))?);
    ///     }
    /// }
    /// assert_eq!(pages.len(), 2);
    /// // The second chapter keeps its number and its footnote's number, and
    /// // only defines its own footnote.
    /// assert!(pages[1].contains("## 2. Two\n"));
    /// assert!(pages[1].ends_with("\n[^2]: Another note.\n"));
    /// assert!(!pages[1].contains("[^1]"));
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
    ) -> Result<String, Error> {
        let mut output = Vec::new();
        let source = WarningSource::new("markdown").with_variant(self.variant.as_str());
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        self.convert_subtree_to_writer(doc, subtree, &mut output, &mut diagnostics)?;
        Ok(String::from_utf8(output)?)
    }

    /// The converter for one conversion of `doc`, with its attributes,
    /// reference targets, caption counters and index state.
    fn for_document<'doc>(&self, doc: DocumentRef<'doc>) -> Converter<'doc> {
        Converter {
            options: self.options.clone(),
            parser_options: ParserOptions::builder()
                .build_with_document_attributes(doc.attributes().into()),
            references: Some(doc.references()),
            xref_guard: XrefGuard::default(),
            document: Some(doc),
            example_counter: Rc::new(Cell::new(doc.highest_caption_number(CaptionKind::Example))),
            figure_counter: Rc::new(Cell::new(doc.highest_caption_number(CaptionKind::Figure))),
            listing_counter: Rc::new(Cell::new(doc.highest_caption_number(CaptionKind::Listing))),
            table_counter: Rc::new(Cell::new(doc.highest_caption_number(CaptionKind::Table))),
            index_term_counter: Rc::new(Cell::new(0)),
            index_catalog_counter: Rc::new(Cell::new(0)),
            index_entries: Rc::new(RefCell::new(Vec::new())),
            generate_index: index_generation_enabled(doc.attributes())
                && contains_index_section(doc.blocks()),
            warned_fallbacks: Rc::new(RefCell::new(HashSet::new())),
            variant: self.variant,
        }
    }

    #[must_use]
    fn generate_index(&self) -> bool {
        self.generate_index
    }

    #[must_use]
    fn index_entries(&self) -> &Rc<RefCell<Vec<IndexTermEntry>>> {
        &self.index_entries
    }

    #[must_use]
    fn add_index_entry(&self, mut entry: IndexTermEntry) -> String {
        let count = self.index_term_counter.get();
        self.index_term_counter.set(count + 1);
        let anchor_id = format!("_indexterm_{count}");
        entry.anchor_id.clone_from(&anchor_id);
        self.index_entries.borrow_mut().push(entry);
        anchor_id
    }

    fn mark_fallback(&self, key: &'static str) -> bool {
        self.warned_fallbacks.borrow_mut().insert(key)
    }

    /// Plain-text extraction that decodes character references and, once a
    /// document is being converted, resolves cross-references through its catalog.
    fn reference_text_transform(&self) -> InlineTextTransform<'static, 'a> {
        let transform = InlineTextTransform::default().decode_char_refs(true);
        self.references
            .map_or(transform, |references| transform.references(references))
    }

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
            CaptionRef::CustomContent(_) | CaptionRef::Unnumbered | _ => None,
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
}

impl<'a> acdc_converters_core::Converter<'a> for Converter<'a> {
    type Error = Error;

    fn new(
        options: Options,
        parser_options: acdc_parser::OptionsBuilder,
    ) -> Result<Self, Self::Error> {
        let mut parser_options = parser_options;
        parser_options =
            MARKDOWN_BACKEND.apply(parser_options, options.doctype(), options.embedded());
        let parser_options = parser_options.build().map_err(acdc_parser::Error::from)?;
        Ok(Self {
            options,
            parser_options,
            references: None,
            xref_guard: XrefGuard::default(),
            document: None,
            example_counter: Rc::new(Cell::new(0)),
            figure_counter: Rc::new(Cell::new(0)),
            listing_counter: Rc::new(Cell::new(0)),
            table_counter: Rc::new(Cell::new(0)),
            index_term_counter: Rc::new(Cell::new(0)),
            index_catalog_counter: Rc::new(Cell::new(0)),
            index_entries: Rc::new(RefCell::new(Vec::new())),
            generate_index: false,
            warned_fallbacks: Rc::new(RefCell::new(HashSet::new())),
            variant: MarkdownVariant::default(),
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
        input: &Path,
        _doc: DocumentRef<'_>,
    ) -> Result<Option<PathBuf>, Error> {
        let md_path = input.with_extension("md");
        // Avoid overwriting the input file
        if md_path == input {
            return Err(Error::OutputPathSameAsInput(input.to_path_buf()));
        }
        Ok(Some(md_path))
    }

    fn write_to<W: Write>(
        &self,
        doc: DocumentRef<'_>,
        writer: W,
        _source_file: Option<&Path>,
        _output_path: Option<&Path>,
        diagnostics: &mut Diagnostics<'_>,
    ) -> Result<(), Self::Error> {
        let prepared = acdc_converters_core::display::prepare(doc)?;
        let doc = prepared.document();
        // This converter borrows from `doc`; its lifetime is independent of `self`.
        let converter = self.for_document(doc);
        let mut traversal = TraversalContext::new(doc.attributes());
        let mut visitor = MarkdownVisitor::new(writer, &converter, diagnostics.reborrow());
        visitor.visit_document(&mut traversal, doc)
    }

    fn name(&self) -> &'static str {
        "markdown"
    }

    fn warning_source(&self) -> WarningSource {
        WarningSource::new("markdown").with_variant(self.variant.as_str())
    }
}

fn index_generation_enabled(attributes: DocumentAttributesRef<'_>) -> bool {
    attributes.get("acdc-index").is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use acdc_converters_core::Converter as _;
    use std::error::Error as StdError;

    #[test]
    fn new_defaults_to_gfm() -> Result<(), Box<dyn StdError>> {
        let converter = Converter::new(Options::default(), ParserOptions::builder())?;
        assert_eq!(converter.variant(), MarkdownVariant::GitHubFlavored);
        assert_eq!(
            converter
                .document_attributes()
                .get("backend")
                .and_then(|value| value.text()),
            Some("markdown")
        );
        assert_eq!(
            converter
                .document_attributes()
                .get("filetype")
                .and_then(|value| value.text()),
            Some("md")
        );
        Ok(())
    }

    #[test]
    fn with_variant_switches_to_commonmark() -> Result<(), Box<dyn StdError>> {
        let converter = Converter::new(Options::default(), ParserOptions::builder())?
            .with_variant(MarkdownVariant::CommonMark);
        assert_eq!(converter.variant(), MarkdownVariant::CommonMark);
        Ok(())
    }

    #[test]
    fn media_targets_honor_imagesdir_and_escape_destinations() -> Result<(), Box<dyn StdError>> {
        let parsed = acdc_parser::parse(
            ":imagesdir: media (library)\n\nimage::poster file.png[]\n\nimage::already%20encoded.png[]\n\nInline image:inline poster.png[].\n\naudio::clips/demo track.mp3[]\n\nvideo::clips/demo clip.mp4[]\n",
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

        let markdown = String::from_utf8(output)?;
        for target in [
            "](media%20\\(library\\)/poster%20file.png)",
            "](media%20\\(library\\)/already%20encoded.png)",
            "](media%20\\(library\\)/inline%20poster.png)",
            "[Audio: demo track.mp3](media%20\\(library\\)/clips/demo%20track.mp3)",
            "[Video: demo clip.mp4](media%20\\(library\\)/clips/demo%20clip.mp4)",
        ] {
            assert!(markdown.contains(target), "missing {target}: {markdown}");
        }
        assert!(
            !markdown.contains("%2520"),
            "double-encoded target: {markdown}"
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
        )?;
        let source = converter.warning_source();
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        let mut output = Vec::new();

        converter.write_to(parsed.document(), &mut output, None, None, &mut diagnostics)?;

        let markdown = String::from_utf8(output)?;
        assert!(markdown.contains("](images/header/before.png)"));
        assert!(markdown.contains("](images/body/after.png)"));
        Ok(())
    }
}
