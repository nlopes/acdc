use std::{
    borrow::Cow,
    cell::{Cell, OnceCell, RefCell},
    collections::{HashMap, HashSet},
    num::NonZeroUsize,
    ops::Range,
    path::PathBuf,
    rc::{Rc, Weak},
    sync::Arc,
};

use bitflags::bitflags;
use bumpalo::Bump;

use crate::{
    CalloutMarker, CaptionKind, DocumentAttribute, DocumentAttributeValue, DocumentAttributes,
    Error, Footnote, FootnoteDefinition, FormattingForm, InlineNode, InlinePassthrough, Location,
    Options, Plain, Position, SourceLocation, Substitution, TocEntry, Warning, WarningKind,
    XrefCaptionLabel, XrefSignifier,
    document_attribute::{
        AttributeDeclaration, RawAttributeValue, is_header_only, lookup_name,
        normalize_toc_attributes,
    },
    grammar::{
        LineMap, ProcessedContent,
        document::lists::{CalloutListScope, DescriptionListScope, ListBoundary, ListItemScope},
        source::{self, LineOrigin, SourceView, WindowOrigin},
        utf8_utils::{self, RoundDirection},
    },
    model::{
        AttributeInlineSource, DocumentAttributeStatus, LeveloffsetRange, REFSIG_ATTRIBUTES,
        SourceRange,
        substitution::{SubstitutionPlan, substitute_entry_scalar},
    },
    warning::WarningCollection,
};

#[derive(Clone, Copy, Debug)]
struct XrefCaptionLabelSnapshot<'a> {
    example: XrefCaptionLabel<'a>,
    listing: XrefCaptionLabel<'a>,
    table: XrefCaptionLabel<'a>,
    signifiers: &'a [XrefSignifier<'a>; REFSIG_ATTRIBUTES.len()],
    document_reftext: Option<usize>,
}

#[derive(Debug, Default)]
struct XrefCaptionLabelSnapshots<'a> {
    entries: Vec<XrefCaptionLabelSnapshot<'a>>,
    // Attribute writes use `Rc::make_mut`, which invalidates this weak identity
    // without forcing an attribute-map clone when there is only one owner.
    last: Option<(Weak<DocumentAttributes<'a>>, NonZeroUsize)>,
}

/// In Asciidoctor mode, a document without a title reads the attribute entries
/// among the first block's anchors, attribute lists and block titles into its
/// header. The metadata still belongs to the first block, which applies these
/// entries in source order.
#[derive(Debug)]
pub(super) struct UntitledHeaderEntries<'a> {
    /// From the first entry's start to the last entry's end.
    pub(super) range: Range<usize>,
    /// Where the last entry starts. The header ends once it is applied.
    pub(super) last_start: usize,
    /// The header attributes, saved the first time the last entry is applied.
    pub(super) attributes: Option<Rc<DocumentAttributes<'a>>>,
}

/// Metadata left after an unused list continuation. A second comment
/// block takes the intervening attributes. Elsewhere, keep entries as
/// standalone assignments before the next heading or list.
#[derive(Debug, Default)]
pub(super) struct DetachedListMetadata {
    pub(super) range: Range<usize>,
    pub(super) between_comments: bool,
}

/// Restores the enclosing depth on success, early return, or PEG backtracking.
pub(super) struct BlockDepth<'a>(&'a Cell<usize>);

impl Drop for BlockDepth<'_> {
    fn drop(&mut self) {
        self.0.set(self.0.get() - 1);
    }
}

#[derive(Debug)]
pub(crate) struct ParserState<'a> {
    pub(super) attribute_sources: Rc<RefCell<Vec<super::attributes::ResolvedContentAttribute<'a>>>>,
    // Natural lookup matches expanded markup, which cannot be recovered from display nodes.
    // These inputs stay in parser state until the reference catalog is complete.
    pub(super) reference_text_sources:
        Rc<RefCell<Vec<super::reference_text::ReferenceTextSource<'a>>>>,
    // Nested inline labels must retain the authored passthrough syntax.
    pub(super) reference_text_context: Option<Rc<super::reference_text::ReferenceTextContext<'a>>>,
    pub(crate) document_attributes: Rc<DocumentAttributes<'a>>,
    pub(super) header_reftext_source: Option<usize>,
    pub(super) body_reftext_source: Option<usize>,
    pub(super) untitled_header_entries: Option<UntitledHeaderEntries<'a>>,
    /// Attributes inherited by the current nested document. Asciidoctor-style
    /// table cells may read these values, but attribute entries in the cell
    /// cannot replace or unset them.
    pub(super) nested_parent_attributes: Option<Rc<DocumentAttributes<'a>>>,
    /// Tracks document hard-break changes that apply only to following blocks.
    pub(crate) hardbreaks: bool,
    /// Processed-text offsets where an empty attribute reference was removed.
    pub(super) empty_attribute_offsets: Vec<usize>,
    /// Characters and boundaries that cannot form a link at the macro stage.
    pub(super) inactive_link_delimiters: Vec<usize>,
    /// Mailbox underscores preceded by an escaped attribute at the quote stage.
    pub(super) literal_mailbox_underscores: Vec<usize>,
    /// Positions just after an attribute's unescaped `>` at the macro stage.
    pub(super) raw_angle_ends: Vec<usize>,
    /// Attribute-produced spans used to preserve substitution order in nested parsing.
    pub(super) attribute_value_ranges: Vec<Range<usize>>,
    /// Original references for index labels and code boundaries checked before attributes.
    pub(super) late_attribute_sources: Vec<(Range<usize>, &'a str)>,
    pub(super) inline_candidates: Option<Box<super::inlines::extensions::Candidates<'a>>>,
    pub(super) retained_inline: Option<Rc<Cell<bool>>>,
    /// Boundary left by the last completed inline node in this parse.
    pub(super) last_url_boundary: Option<InlineUrlBoundary>,
    /// A separator after a complete address cannot join it to the next name.
    pub(super) last_autolink_end: Option<usize>,
    /// An automatic email link cannot start inside an accepted token.
    pub(super) mailbox_resume: usize,
    /// Only a completed italic span can turn its final underscore into punctuation.
    pub(super) last_italic: Option<(usize, FormattingForm)>,
    /// Escape recognition consumes each label for its own macro pass.
    /// Other substitutions still see the text between the brackets.
    pub(super) escaped_labels: EscapedLabels,
    pub(crate) line_map: Rc<LineMap>,
    /// Parse options, shared via `Rc` so the per-inline-parse
    /// `for_inline_parsing` sub-state is cheap to construct — the old
    /// `Options` deep-clone (including its ~80-entry `DocumentAttributes`
    /// default map) was a meaningful hot spot.
    pub(crate) options: Rc<Options>,
    /// The input being parsed. Borrowed from the caller's buffer so that
    /// model nodes can hold `Cow::Borrowed` references into it without
    /// allocating per-token strings.
    pub(crate) input: &'a str,
    pub(super) input_origin: Option<Rc<WindowOrigin<'a>>>,
    pub(super) source_scope_offset: usize,
    /// An enclosing section or document can end at the same byte as its
    /// last paragraph, including comments consumed after its visible text.
    pub(super) trailing_comments: Range<usize>,
    pub(super) detached_list_metadata: DetachedListMetadata,
    pub(super) line_origin: Option<Rc<LineOrigin<'a>>>,
    /// Bump arena for transient strings that downstream inline parsing must
    /// borrow from with lifetime `'a`. Used for substitution buffers, escape
    /// unwrapping, and other grammar sites that historically built local
    /// `String`s and then tried to hand them to the inline parser. Strings
    /// are pushed via `arena.alloc_str(...)`, yielding `&'a str`.
    pub(crate) arena: &'a Bump,
    /// Shared via `Rc<RefCell>` so the sub-state built by `for_inline_parsing`
    /// doesn't have to deep-clone the tracker on entry and on writeback. The
    /// tracker is push-only and participates in no rollback semantics, so
    /// sharing a single cell across the top-level state and every nested
    /// inline sub-parse is equivalent to the old clone/writeback pattern for
    /// all success paths and for every failure path the caller already fails
    /// through. This matters because macro-heavy fixtures (footnotes +
    /// bold/italic/mono/xref content) trigger hundreds of recursive
    /// `process_inlines` calls, and the prior pattern produced O(N×M) work
    /// where N is footnote count and M is the number of nested parses.
    pub(super) footnote_tracker: Rc<RefCell<FootnoteTracker<'a>>>,
    xref_caption_label_snapshots: Rc<RefCell<XrefCaptionLabelSnapshots<'a>>>,
    /// TOC entries collected during parsing, in document order. A section pushes its
    /// [`TocEntry`] here as soon as its title is parsed; `numbered` is `false` for
    /// special styles (`[bibliography]`, `[glossary]`, ...) that are not auto-numbered
    /// under `sectnums`.
    pub(crate) toc_entries: Vec<TocEntry<'a>>,
    pub(crate) block_context: BlockContext,
    block_depth: Option<&'a Cell<usize>>,
    // Retain the first error across PEG alternatives and local content recovery.
    pub(super) block_nesting_error: Option<Box<Error>>,
    /// The next line can introduce text-only content or a new attached block.
    pub(super) list_boundary: Option<ListBoundary>,
    /// Parent and input scope of the active callout list.
    /// Reparsed delimited-block content must not terminate that list.
    pub(super) callout_list_scope: Option<CalloutListScope>,
    // Ordinary items and callouts share continuation rules. A definition
    // within either can return a continuation to its enclosing item.
    pub(super) list_item_scope: Option<ListItemScope<'a>>,
    pub(super) description_list_scope: Option<DescriptionListScope<'a>>,
    pub(super) returned_description: Option<usize>,
    /// Verbatim callout references collected since the previous callout list.
    pub(super) pending_callouts: Vec<CalloutMarker>,
    /// The current file being parsed (`None` for inline/string parsing). Used as the
    /// fallback file for diagnostics (`create_error_source_location`) when an offset
    /// isn't covered by a recorded source range.
    ///
    /// Held as `Arc` for the **hot** clone: `for_inline_parsing` inherits it once per
    /// inline sub-parse (and macro-heavy docs spawn hundreds), where the refcount bump
    /// beats a `PathBuf` copy. The diagnostic sites instead deep-copy it into the public
    /// [`SourceLocation::file`](crate::SourceLocation) (`Option<PathBuf>`) API so it's
    /// left as a copy rather than widening the published API to `Option<Arc<PathBuf>>`.
    pub(crate) current_file: Option<Arc<PathBuf>>,
    /// Byte ranges where specific leveloffset values apply. Set by the preprocessor when
    /// processing includes with `leveloffset=` attributes. Used by the parser to adjust
    /// section levels.
    pub(crate) leveloffset_ranges: Vec<LeveloffsetRange>,
    /// Accepted generated scope entries, sorted by their nonoverlapping ranges.
    pub(crate) leveloffset_scopes: Vec<crate::preprocessor::LeveloffsetScope>,
    /// Byte ranges mapping preprocessed output back to source files. Set by the
    /// preprocessor when processing `include::` directives. Used to produce accurate
    /// file/line info in warnings.
    pub(crate) source_ranges: Vec<SourceRange>,
    /// Full include names used by document-level cross-reference resolution.
    pub(crate) included_files: HashSet<String>,
    /// Inline owners share this buffer, map their newly collected diagnostics,
    /// then reinsert them in their parent's coordinates.
    pub(crate) processor_timer: crate::timing::ProcessorTimer,
    pub(crate) warnings: Rc<RefCell<WarningCollection>>,
    /// Raw cooperative cells retain table escapes until syntax interpretation.
    pub(crate) raw_cell_separator: Option<char>,
    deferred_section_warnings: Vec<(usize, Warning)>,
    // Earlier warnings may use a different substring's coordinates.
    pub(super) warnings_start: usize,
    /// When true, inline parsing uses a reduced rule set that only matches formatting
    /// markup (bold, italic, monospace, highlight, superscript, subscript, curved quotes)
    /// and plain text. Used by `parse_inline_formatting` to apply "quotes" substitution
    /// without matching macros, xrefs, etc.
    pub(super) quotes_only: bool,
    /// Profiled attribute placeholders available to this inline grammar. Consume
    /// them in source order so their notes precede later literal references.
    pub(super) attribute_passthroughs: Rc<[InlinePassthrough<'a>]>,
    // Nested spans and labels share the declaration's scalar targets and marker indices.
    pub(super) attribute_replay: Option<Rc<ProcessedContent<'a>>>,
    // Frozen references belong to the declaration. Replaying a fragment
    // must not copy all the document attributes into the child parser.
    pub(super) attribute_source: Option<Arc<AttributeInlineSource>>,
    // Resolved references cannot contribute syntax to a later stage.
    pub(super) resolved_reference_ranges: Vec<ResolvedReference>,
    /// When parsing content extracted from a constrained formatting rule, holds
    /// the delimiter byte of the outer formatting (e.g., `b'_'` for italic).
    /// Used to correctly fail boundary checks when the outer delimiter is a
    /// word character (only `_` among the formatting delimiters).
    pub(super) outer_constrained_delimiter: Option<u8>,
    /// Both single and doubled markers are still text when macros precede quotes.
    pub(super) pending_quote: Option<u8>,
    /// Whether this state parses document content or a nested inline segment.
    pub(crate) scope: ParserScope,
    /// Context set before entering the PEG inline parser. These fields are
    /// constant within a single `inlines()` call, allowing rules to be
    /// argument-free and thus cacheable by the PEG packrat memoizer.
    pub(crate) inline_ctx: InlineContext,
    pub(super) inline_depth: usize,
    /// Last possible italic closer when a mailbox starts with an underscore.
    pub(super) italic_limit: OnceCell<usize>,
    pub(super) labels: LabelSearch,
    /// Target positions that share an absent or incomplete link label.
    pub(super) failed_link_target_range: Cell<Option<(usize, usize)>>,
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct EscapedLabels {
    pub(super) url: usize,
    /// Brackets after a formatted reference can outlast the URL escape.
    /// Their angles still follow the surrounding substitution order.
    pub(super) url_label: usize,
    pub(super) link: usize,
    pub(super) media: usize,
}

impl EscapedLabels {
    pub(super) fn relative_to(self, start: usize) -> Self {
        Self {
            url: self.url.saturating_sub(start),
            url_label: self.url_label.saturating_sub(start),
            link: self.link.saturating_sub(start),
            media: self.media.saturating_sub(start),
        }
    }

    pub(super) fn contains(self, position: usize) -> bool {
        position < self.url_label.max(self.link).max(self.media)
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) enum LabelKind {
    Link,
    Media,
    Mailto,
    Anchor,
    Bracket { escaped: bool },
    Xref,
    Quote(char),
}

/// Openers in each range share the same next delimiter.
#[derive(Debug, Default)]
pub(super) struct LabelSearch {
    pub(super) target_open: Cell<Option<(usize, usize)>>,
    pub(super) target_ends_in_space: Cell<bool>,
    pub(super) target_profile: Cell<Option<(usize, usize)>>,
    pub(super) escaped_path: Cell<Option<(usize, usize)>>,
    pub(super) media_target: Cell<Option<(usize, usize)>>,
    pub(super) quotes: Cell<Option<(usize, usize)>>,
    pub(super) attribute_close: Cell<Option<(usize, usize)>>,
    pub(super) macros: Cell<Option<(usize, usize)>>,
    pub(super) anchor: Cell<Option<(usize, usize)>>,
    pub(super) failed_mailto: Cell<Option<(usize, usize)>>,
    pub(super) first_field: Cell<Option<(usize, usize)>>,
    pub(super) incomplete: HashSet<(LabelKind, usize)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ResolvedKind {
    /// An escaped delimiter or character reference cannot open a new token.
    Literal,
    /// An outer span must also skip delimiters inside a formatted value.
    Formatted,
    /// A literal quote marker can still be part of a URL, ID, or mailbox.
    QuoteMarker,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct ResolvedReference {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) kind: ResolvedKind,
}

#[derive(Debug, Clone, Copy)]
pub(super) enum InlineUrlBoundary {
    Formatted(usize),
    UrlMacro(usize),
    Protected(usize),
    EncodedLessThan(usize),
    Text(usize, Option<char>),
}

impl InlineUrlBoundary {
    // At the macro stage, an escaped greater-than sign ends in the
    // semicolon of &gt;. A raw one can still block a bare email link.
    pub(super) fn text(end: usize, previous: Option<char>, escaped: bool) -> Self {
        Self::Text(
            end,
            if escaped && previous == Some('>') {
                Some(';')
            } else {
                previous
            },
        )
    }
}

/// Inline parsing context — constant within a single `inlines()` call.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct InlineContext {
    /// Byte offset for location calculation in inline rules.
    pub(crate) offset: usize,
    /// Enabled substitutions and their source order.
    pub(crate) substitutions: SubstitutionPlan,
    /// Independent grammar capabilities for this parse.
    pub(crate) rules: InlineRules,
}

bitflags! {
    /// Independent grammar capabilities for one inline parse.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(crate) struct InlineRules: u16 {
        /// Match bare URLs and email addresses.
        const AUTOLINKS = 1 << 0;
        /// Match index-term macros.
        const INDEX_TERMS = 1 << 1;
        /// Apply the document or block hard-break option.
        const HARD_BREAKS = 1 << 2;
        /// Permit a trailing ` +` to end at end of input.
        const EOI_HARD_BREAK = 1 << 3;
        /// Restrict label parsing to substitutions that precede index registration.
        const INDEX_CATALOG = 1 << 4;
        /// Remove one closing-bracket escape inside a link, xref, or footnote label.
        const BRACKET_LABEL = 1 << 5;
        /// Remove escaped double quotes from a double-quoted link label.
        const DOUBLE_QUOTED_LINK = 1 << 6;
        /// Remove escaped single quotes from a single-quoted link label.
        const SINGLE_QUOTED_LINK = 1 << 7;
        /// Quote unescaping that applies to display text after macro registration.
        const QUOTED_LINK = Self::DOUBLE_QUOTED_LINK.bits() | Self::SINGLE_QUOTED_LINK.bits();
        /// Preserve square-bracket escapes that do not delimit this index label.
        const INDEX_LABEL = 1 << 8;
        /// Consume one closing-bracket escape for a named index macro's delimiter.
        const NAMED_INDEX_LABEL = 1 << 9;
        /// Keep empty verse lines inside the same inline content.
        const PRESERVE_BLANK_LINES = 1 << 10;
        /// Treat the outer text edges as boundaries for replacement characters.
        const ISOLATED_TEXT = 1 << 11;
        /// Run the remaining stages on text inserted by an attribute.
        const ATTRIBUTE_TEXT = 1 << 12;
        /// Raw angle brackets in a passthrough cannot start a shorthand xref.
        const LITERAL_ANGLES = 1 << 13;
        /// Register notes once the macro stage has selected its label nodes.
        const DEFER_FOOTNOTES = 1 << 14;
        /// A formatted declaration applies attributes after quotes or macros.
        const LATE_SCALAR_ATTRIBUTES = 1 << 15;
    }
}

impl Default for InlineRules {
    fn default() -> Self {
        Self::AUTOLINKS | Self::INDEX_TERMS
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ParserScope {
    Document,
    Inline,
}

/// Compound bodies admit discrete headings, while documents also admit sections.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BlockContext {
    Document,
    Compound,
}

#[derive(Debug, Clone)]
struct NamedFootnote<'a> {
    number: u32,
    definition: Option<(&'a str, SourceLocation)>,
}

#[derive(Debug, Clone)]
pub(super) struct FootnoteTracker<'a> {
    /// All registered footnotes in the order they were encountered.
    pub(crate) footnotes: Vec<FootnoteDefinition<'a>>,
    next_number: u32,
    // Ordinary documents need no shared counter allocation.
    shared_next_number: Option<Rc<Cell<u32>>>,
    named_footnotes: HashMap<Cow<'a, str>, NamedFootnote<'a>>,
    // Catalog names available to a host-owned inline edit. Authored definitions
    // in that edit still parse normally and can replace a removed definition.
    retained_names: Option<Rc<HashMap<Cow<'a, str>, u32>>>,
    /// Footnote numbers whose stored entry has already had its location/content
    /// finalized to document-absolute coordinates (see [`Self::finalize`]). The first
    /// occurrence of a number wins, so a later bare reference of a named footnote does
    /// not overwrite the defining occurrence.
    location_finalized: HashSet<u32>,
}

impl<'a> FootnoteTracker<'a> {
    pub(crate) fn new() -> Self {
        Self {
            footnotes: Vec::new(),
            next_number: 1,
            shared_next_number: None,
            named_footnotes: HashMap::new(),
            retained_names: None,
            location_finalized: HashSet::new(),
        }
    }

    pub(super) fn next_number(&self) -> u32 {
        self.shared_next_number
            .as_ref()
            .map_or(self.next_number, |counter| counter.get())
    }

    pub(super) fn set_next_number(&mut self, number: u32) {
        if let Some(counter) = &self.shared_next_number {
            counter.set(number);
        } else {
            self.next_number = number;
        }
    }

    pub(super) fn nested(&mut self) -> Self {
        let counter = self
            .shared_next_number
            .get_or_insert_with(|| Rc::new(Cell::new(self.next_number)));
        Self {
            shared_next_number: Some(Rc::clone(counter)),
            ..Self::new()
        }
    }

    pub(super) fn discard_definitions(&mut self) {
        self.footnotes.clear();
        self.named_footnotes.clear();
        self.retained_names = None;
        self.location_finalized.clear();
    }

    /// Start a host-owned inline edit with retained definitions from its owner.
    pub(super) fn seed(&mut self, definitions: &[FootnoteDefinition<'a>], next_number: u32) {
        self.next_number = next_number;
        let names: HashMap<_, _> = definitions
            .iter()
            .filter_map(|note| Some((note.id.clone()?, note.number)))
            .collect();
        self.retained_names = (!names.is_empty()).then(|| Rc::new(names));
    }

    /// Update the first definition after its locations become document-absolute.
    /// Later occurrences keep that body and location. Return the first location
    /// when a repeated definition has different captured text.
    fn finalize(
        &mut self,
        footnote: &mut Footnote<'a>,
        state: &ParserState<'a>,
    ) -> Option<SourceLocation> {
        let conflict = footnote.definition_source.take().and_then(|body| {
            let entry = self.named_footnotes.get_mut(footnote.id.as_deref()?)?;
            if let Some((original, location)) = &entry.definition {
                (body != *original).then(|| location.clone())
            } else {
                entry.definition = Some((
                    body,
                    state.create_error_source_location(footnote.location.clone()),
                ));
                None
            }
        });
        if self.location_finalized.insert(footnote.number)
            && let Ok(index) = self
                .footnotes
                .binary_search_by_key(&footnote.number, |entry| entry.number)
            && let Some(entry) = self.footnotes.get_mut(index)
        {
            entry.location = footnote.location.clone();
            if let Some(content) = &footnote.content {
                entry.content.clone_from(content);
            }
        }
        conflict
    }

    pub(crate) fn contains(&self, id: &str) -> bool {
        self.named_footnotes.contains_key(id)
    }

    /// Assign a number, reusing named definitions. Return false for an undefined reference.
    #[tracing::instrument(skip_all, fields(node_count = footnote.content.as_deref().map_or(0, crate::Content::len), named = footnote.id.is_some()))]
    pub(crate) fn push(&mut self, footnote: &mut Footnote<'a>) -> bool {
        if let Some(id) = footnote.id.as_deref()
            && let Some(existing) = self.named_footnotes.get(id)
        {
            footnote.number = existing.number;
            footnote.content = None;
            return true;
        }
        let Some(content) = &footnote.content else {
            return false;
        };
        if content.is_empty() {
            if let Some(number) = footnote
                .id
                .as_deref()
                .and_then(|id| self.retained_names.as_ref()?.get(id))
            {
                footnote.number = *number;
                footnote.content = None;
                return true;
            }
            return false;
        }
        footnote.number = self.next_number();
        if let Some(id) = &footnote.id {
            self.named_footnotes.insert(
                id.clone(),
                NamedFootnote {
                    number: footnote.number,
                    definition: None,
                },
            );
        }
        self.footnotes.push(FootnoteDefinition {
            registration_substitutions: footnote.registration_substitutions,
            id: footnote.id.clone(),
            content: content.clone(),
            number: footnote.number,
            location: footnote.location.clone(),
        });
        self.set_next_number(footnote.number + 1);
        true
    }
}

impl<'a> ParserState<'a> {
    pub(super) fn inline_attribute(&self, name: &str) -> Option<&DocumentAttributeValue<'_>> {
        if let Some(source) = &self.attribute_source
            && let Some(index) = source.reference_index(&lookup_name(name))
        {
            return source.references.get(index)?.1.as_ref();
        }
        self.document_attributes.get(name)
    }

    // Expand targets and presentation controls only after their boundaries
    // are known. A comma in an inserted value cannot open another slot.
    pub(super) fn expand_inline_scalar<'s>(&self, value: &'s str) -> Cow<'s, str> {
        if self
            .inline_ctx
            .rules
            .contains(InlineRules::LATE_SCALAR_ATTRIBUTES)
        {
            substitute_entry_scalar(value, |name| self.inline_attribute(name))
        } else {
            Cow::Borrowed(value)
        }
    }

    pub(super) fn defer_section_warning(&mut self, start: usize, warning: Warning) {
        self.deferred_section_warnings.push((start, warning));
    }

    pub(super) fn finish_section_warnings(&mut self, start: usize) {
        while let Some(index) = self
            .deferred_section_warnings
            .iter()
            .position(|(heading, _)| *heading == start)
        {
            let (_, warning) = self.deferred_section_warnings.swap_remove(index);
            self.add_warning(warning);
        }
    }

    pub(super) fn register_footnote(&self, inline: &mut InlineNode<'a>) {
        let InlineNode::Footnote(note) = inline else {
            return;
        };
        if note.number != 0
            || self.inline_ctx.rules.contains(InlineRules::DEFER_FOOTNOTES)
            || self.footnote_tracker.borrow_mut().push(note)
        {
            return;
        }
        let id = note.id.as_deref().unwrap_or_default();
        self.add_warning(Warning::new(
            WarningKind::ContentRecovery {
                message: format!("invalid footnote reference: {id}").into(),
            },
            Some(self.create_error_source_location(note.location.clone())),
        ));
        *inline = InlineNode::Plain(Plain {
            content: self.intern_fmt(format_args!("[{id}]")).into(),
            location: note.location.clone(),
            escaped: false,
        });
    }

    /// Finalize a footnote only after its locations are document-absolute.
    pub(crate) fn finalize_footnote(&self, footnote: &mut Footnote<'a>) {
        if self.scope == ParserScope::Document
            && footnote.number != 0
            && let Some(first) = self.footnote_tracker.borrow_mut().finalize(footnote, self)
            && let Some(id) = &footnote.id
        {
            self.add_warning(Warning::new(
                WarningKind::ConflictingFootnote {
                    id: id.to_string(),
                    first: Box::new(first),
                },
                Some(self.create_error_source_location(footnote.location.clone())),
            ));
        }
    }

    /// Allocate `s` into the arena, returning a `&'a str` that lives for the
    /// parse. Used by grammar rules that build a transient owned `String`
    /// (attribute substitution, escape unwrapping, …) and need to hand the
    /// result to the inline parser with the outer `'a` lifetime so that the
    /// resulting `InlineNode`s can be returned.
    pub(crate) fn intern_str(&self, s: &str) -> &'a str {
        self.arena.alloc_str(s)
    }

    /// Read owned-tree text with the arena lifetime.
    ///
    /// Parsed nodes hold borrowed text, which passes through without a copy.
    /// Caller-supplied owned text is interned into the arena.
    pub(crate) fn intern_text(&self, text: &Cow<'a, str>) -> &'a str {
        match text {
            Cow::Borrowed(text) => text,
            Cow::Owned(text) => self.arena.alloc_str(text),
        }
    }

    /// Promote a `Cow<'b, str>` to `&'a str`. `Owned` variants are interned
    /// into the arena; `Borrowed` values pass through unchanged (no copy)
    /// when their lifetime already outlives `'a`, which is the common case
    /// for substitution results that borrowed from the grammar input.
    pub(crate) fn intern_cow<'b>(&self, cow: Cow<'b, str>) -> &'a str
    where
        'b: 'a,
    {
        match cow {
            Cow::Borrowed(s) => s,
            Cow::Owned(s) => self.arena.alloc_str(&s),
        }
    }

    /// Format `args` directly into the arena, returning `&'a str`. Avoids the
    /// heap-`String` + `alloc_str`-copy pair that `intern_str(&format!(...))`
    /// forces: a single write into `bumpalo::collections::String`.
    pub(super) fn intern_fmt(&self, args: std::fmt::Arguments<'_>) -> &'a str {
        use std::fmt::Write as _;
        let mut s = bumpalo::collections::String::new_in(self.arena);
        // `BumpString::write_fmt` is infallible; the `Err` arm is unreachable.
        let _ = s.write_fmt(args);
        s.into_bump_str()
    }

    /// Concatenate `parts` into the arena separated by `sep`, returning
    /// `&'a str`. Avoids the heap-`String` `.join(...)` followed by an
    /// `alloc_str` copy.
    pub(super) fn intern_join<I, S>(&self, parts: I, sep: &str) -> &'a str
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut s = bumpalo::collections::String::new_in(self.arena);
        let mut first = true;
        for p in parts {
            if !first {
                s.push_str(sep);
            }
            first = false;
            s.push_str(p.as_ref());
        }
        s.into_bump_str()
    }

    pub(super) fn has_xref_snapshots(&self) -> bool {
        !self
            .xref_caption_label_snapshots
            .borrow()
            .entries
            .is_empty()
    }

    pub(super) fn capture_xref_caption_labels(&self) -> NonZeroUsize {
        let mut snapshots = self.xref_caption_label_snapshots.borrow_mut();
        if let Some((attributes, snapshot)) = &snapshots.last
            && attributes.ptr_eq(&Rc::downgrade(&self.document_attributes))
        {
            return *snapshot;
        }
        let label = |name| match self.document_attributes.get(name) {
            Some(resolved) => match resolved.as_str() {
                Some(value) => {
                    let value = self.intern_str(value);
                    if value.is_empty() {
                        XrefCaptionLabel::NumberOnly
                    } else {
                        XrefCaptionLabel::AtReference(value)
                    }
                }
                None if resolved.is_presence() => XrefCaptionLabel::NumberOnly,
                None => {
                    let mut value = String::new();
                    let _ = resolved.write_text(&mut value);
                    if value.is_empty() {
                        XrefCaptionLabel::NumberOnly
                    } else {
                        XrefCaptionLabel::AtReference(self.intern_str(&value))
                    }
                }
            },
            None => XrefCaptionLabel::AtTarget,
        };
        // `status` rather than `get`: an explicitly unset refsig drops the word
        // entirely, whereas `get` would hand back the attribute's default.
        let signifier = |(_, key)| match self.document_attributes.status(key) {
            DocumentAttributeStatus::Set(value) => {
                let mut word = String::new();
                let _ = value.write_text(&mut word);
                XrefSignifier::AtReference(self.intern_str(&word))
            }
            DocumentAttributeStatus::Unset => XrefSignifier::Omitted,
            DocumentAttributeStatus::Absent => XrefSignifier::Standard,
        };
        let signifiers = self.arena.alloc(REFSIG_ATTRIBUTES.map(signifier));
        let snapshot = NonZeroUsize::MIN.saturating_add(snapshots.entries.len());
        snapshots.entries.push(XrefCaptionLabelSnapshot {
            example: label("example-caption"),
            listing: label("listing-caption"),
            table: label("table-caption"),
            signifiers,
            document_reftext: self.body_reftext_source,
        });
        snapshots.last = Some((Rc::downgrade(&self.document_attributes), snapshot));
        snapshot
    }

    pub(super) fn xref_document_reftext(&self, snapshot: NonZeroUsize) -> Option<usize> {
        self.xref_caption_label_snapshots
            .borrow()
            .entries
            .get(snapshot.get() - 1)
            .and_then(|labels| labels.document_reftext)
    }

    pub(super) fn xref_signifiers(
        &self,
        snapshot: NonZeroUsize,
    ) -> Option<&'a [XrefSignifier<'a>; REFSIG_ATTRIBUTES.len()]> {
        self.xref_caption_label_snapshots
            .borrow()
            .entries
            .get(snapshot.get() - 1)
            .map(|labels| labels.signifiers)
    }

    pub(super) fn xref_caption_label(
        &self,
        snapshot: NonZeroUsize,
        kind: CaptionKind,
    ) -> XrefCaptionLabel<'a> {
        let labels = self
            .xref_caption_label_snapshots
            .borrow()
            .entries
            .get(snapshot.get() - 1)
            .copied();
        labels.map_or(XrefCaptionLabel::AtTarget, |labels| match kind {
            CaptionKind::Example => labels.example,
            CaptionKind::Listing => labels.listing,
            CaptionKind::Table => labels.table,
            CaptionKind::Figure => XrefCaptionLabel::AtTarget,
        })
    }

    /// Warn about the text after an unset entry's separator, which it ignores.
    fn warn_ignored_unset_value(
        &self,
        declaration: &AttributeDeclaration<'a>,
        location: &Location,
    ) {
        if let Some(ignored) = &declaration.ignored_value {
            self.add_warning(Warning::new(
                WarningKind::UnsetAttributeValue {
                    name: declaration.name.to_owned(),
                    value: ignored.to_string(),
                },
                Some(self.create_error_source_location(location.clone())),
            ));
        }
    }

    fn document_attribute_name(
        &self,
        declaration: &AttributeDeclaration<'a>,
        location: &Location,
    ) -> Cow<'a, str> {
        let key = declaration.attribute_name();
        if let Cow::Owned(normalized) = &key {
            self.add_warning(Warning::new(
                WarningKind::AttributeNameNotNormalized {
                    name: declaration.name.to_owned(),
                    normalized: Some(normalized.clone()),
                    applied: true,
                },
                Some(self.create_error_source_location(location.clone())),
            ));
        }
        key
    }

    /// Warn when an accepted body entry sets an attribute that only takes
    /// effect in the document header.
    fn warn_header_only_in_body(&self, name: &str, location: &Location) {
        if is_header_only(name) {
            self.add_warning(Warning::new(
                WarningKind::HeaderOnlyAttribute {
                    name: name.to_owned(),
                },
                Some(self.create_error_source_location(location.clone())),
            ));
        }
    }

    /// Whether the attribute entry starting at `offset` belongs to the header
    /// of a document without a title. See [`UntitledHeaderEntries`].
    pub(super) fn is_untitled_header_entry(&self, offset: usize) -> bool {
        self.untitled_header_entries
            .as_ref()
            .is_some_and(|entries| entries.range.contains(&self.document_offset(offset)))
    }

    /// Apply an entry among the first block's metadata as a header attribute,
    /// and save the header attributes after the last one.
    pub(super) fn apply_untitled_header_entry(
        &mut self,
        declaration: &AttributeDeclaration<'a>,
        location: Location,
    ) {
        let start = self.document_offset(location.absolute_start);
        self.apply_document_attribute(declaration, true, location);
        if let Some(entries) = self.untitled_header_entries.as_mut()
            && entries.last_start == start
            && entries.attributes.is_none()
        {
            normalize_toc_attributes(Rc::make_mut(&mut self.document_attributes));
            entries.attributes = Some(Rc::clone(&self.document_attributes));
        }
    }

    /// The header attributes of a document whose header reads entries among
    /// the first block's metadata. If the body never applied the last entry,
    /// this falls back to the current attributes.
    pub(super) fn take_untitled_header_attributes(&mut self) -> DocumentAttributes<'a> {
        if let Some(attributes) = self
            .untitled_header_entries
            .as_mut()
            .and_then(|entries| entries.attributes.take())
        {
            return Rc::unwrap_or_clone(attributes);
        }
        normalize_toc_attributes(Rc::make_mut(&mut self.document_attributes));
        DocumentAttributes::clone(&self.document_attributes)
    }

    /// Apply an attribute entry declared by document content: expand `{attr}`
    /// references at definition time (matching `asciidoctor`), retain the result
    /// for the parse, and store it unless the built-in policy, parser options, or
    /// a nested parent lock the name against document changes.
    ///
    /// Returns an AST event when the assignment was accepted.
    pub(super) fn apply_document_attribute(
        &mut self,
        declaration: &AttributeDeclaration<'a>,
        in_header: bool,
        location: Location,
    ) -> Option<DocumentAttribute<'a>> {
        let AttributeDeclaration { value, .. } = declaration;
        // The text is ignored whether or not policy accepts the unset.
        self.warn_ignored_unset_value(declaration, &location);
        let key = self.document_attribute_name(declaration, &location);
        if key == "leveloffset"
            && let offset = self.document_offset(location.absolute_start)
            && let Some(scope) = self
                .leveloffset_scopes
                .partition_point(|scope| scope.range.start <= offset)
                .checked_sub(1)
                .and_then(|index| self.leveloffset_scopes.get(index))
            && scope.range.contains(&offset)
        {
            Rc::make_mut(&mut self.document_attributes)
                .normalize_assignment("leveloffset".into(), scope.assignment.clone());
            return None;
        }
        let set = !matches!(value, RawAttributeValue::Unset);
        let previous_attributes = (key == "reftext").then(|| Rc::clone(&self.document_attributes));
        let (value, profile_warning) = declaration.resolve_value(
            &key,
            &self.document_attributes,
            self.options.compatibility_mode,
        );
        let force_locked = self
            .nested_parent_attributes
            .as_ref()
            .is_some_and(|attributes| attributes.locks_nested_attribute(key.as_ref()));
        let updates_hardbreaks = matches!(key.as_ref(), "hardbreaks" | "hardbreaks-option");
        let result = Rc::make_mut(&mut self.document_attributes).assign_document_value(
            key.clone(),
            value,
            in_header,
            force_locked,
            None,
        );
        let applied = match result {
            Ok(Some(applied)) => applied,
            Ok(None) => return None,
            Err(Error(crate::error::Detail::InvalidDocumentAttribute {
                name,
                value: invalid_value,
                expected,
                location: _,
            })) => {
                let source_location = self.create_error_source_location(location.clone());
                self.add_warning(Warning::new(
                    WarningKind::InvalidDocumentAttribute {
                        name,
                        value: invalid_value,
                        expected,
                    },
                    Some(source_location),
                ));
                return None;
            }
            Err(error) => {
                self.add_generic_warning(crate::error_message(&error));
                return None;
            }
        };
        // Only an accepted body entry warns: a rejected one wouldn't work in
        // the header either.
        if !in_header {
            self.warn_header_only_in_body(&key, &location);
        }
        if let Some(attributes) = previous_attributes {
            let source =
                super::reference_text::capture_document_attribute(self, &location, attributes);
            if in_header {
                self.header_reftext_source = Some(source);
            } else {
                self.body_reftext_source = Some(source);
            }
        }
        if key == "toc2" && set {
            self.add_warning(Warning::new(
                WarningKind::DeprecatedToc2Attribute,
                Some(self.create_error_source_location(location.clone())),
            ));
        }
        // A locked or invalid assignment must not warn about a value that was ignored.
        if let Some(message) = profile_warning {
            self.add_warning(Warning::new(
                WarningKind::ContentRecovery {
                    message: message.into(),
                },
                Some(self.create_error_source_location(location.clone())),
            ));
        }
        if key == "compat-mode" && set {
            self.warn_unsupported_compat_mode(Some(location.clone()));
        }
        if updates_hardbreaks {
            self.hardbreaks = set;
        }
        Some(DocumentAttribute::accepted(key, applied, location))
    }

    pub(crate) fn warn_unsupported_compat_mode(&self, location: Option<Location>) {
        if self.options.compatibility_mode == crate::CompatibilityMode::Draft
            && self.document_attributes.contains_key("compat-mode")
        {
            self.add_warning(Warning::new(
                WarningKind::UnsupportedCompatMode,
                location.map(|location| self.create_error_source_location(location)),
            ));
        }
    }

    /// Initialize hard-break state from attributes supplied by the parser API.
    fn initialize_hardbreaks(&mut self) {
        let hardbreaks = match self.document_attributes.status("hardbreaks-option") {
            DocumentAttributeStatus::Absent => self.document_attributes.status("hardbreaks"),
            status @ (DocumentAttributeStatus::Set(_) | DocumentAttributeStatus::Unset) => status,
        };
        self.hardbreaks = matches!(hardbreaks, DocumentAttributeStatus::Set(_));
    }

    /// Testing helper: constructs a `ParserState` backed by a leaked `Bump`.
    /// One leak per call, bounded by the number of test cases executed —
    /// acceptable because `cargo test` tears down the process afterwards.
    /// Do **not** use from production code paths (use `new` with an explicit
    /// arena owned by the caller instead).
    #[cfg(test)]
    pub(crate) fn new_for_test(input: &'a str) -> Self {
        let arena: &'a Bump = Box::leak(Box::new(Bump::new()));
        Self::new(input, arena, Rc::new(Options::default()))
    }

    pub(crate) fn new(input: &'a str, arena: &'a Bump, options: Rc<Options>) -> Self {
        let lines = LineMap::for_document(input);
        Self::with_input(input, Rc::new(lines), None, arena, options)
    }

    #[cfg(test)]
    pub(super) fn new_with_source(
        view: SourceView<'a>,
        arena: &'a Bump,
        options: Rc<Options>,
    ) -> Self {
        Self::with_input(view.input, view.line_map, view.origin, arena, options)
    }

    fn with_input(
        input: &'a str,
        line_map: Rc<LineMap>,
        input_origin: Option<Rc<WindowOrigin<'a>>>,
        arena: &'a Bump,
        options: Rc<Options>,
    ) -> Self {
        let substitutions = SubstitutionPlan::for_mode(options.compatibility_mode);
        let mut state = Self {
            attribute_sources: Rc::default(),
            reference_text_sources: Rc::default(),
            reference_text_context: None,
            header_reftext_source: None,
            body_reftext_source: None,
            untitled_header_entries: None,
            document_attributes: Rc::new(options.document_attributes.clone()),
            retained_inline: options
                .extensions
                .as_ref()
                .filter(|r| !r.inline_macros().is_empty())
                .map(|_| Rc::default()),
            options,
            nested_parent_attributes: None,
            hardbreaks: false,
            empty_attribute_offsets: Vec::new(),
            inactive_link_delimiters: Vec::new(),
            literal_mailbox_underscores: Vec::new(),
            raw_angle_ends: Vec::new(),
            attribute_value_ranges: Vec::new(),
            late_attribute_sources: Vec::new(),
            inline_candidates: None,
            last_url_boundary: None,
            last_autolink_end: None,
            mailbox_resume: 0,
            last_italic: None,
            escaped_labels: EscapedLabels::default(),
            line_map,
            input,
            input_origin,
            source_scope_offset: 0,
            trailing_comments: 0..0,
            detached_list_metadata: DetachedListMetadata::default(),
            line_origin: None,
            arena,
            footnote_tracker: Rc::new(RefCell::new(FootnoteTracker::new())),
            xref_caption_label_snapshots: Rc::default(),
            toc_entries: Vec::new(),
            block_context: BlockContext::Document,
            block_depth: None,
            block_nesting_error: None,
            list_boundary: None,
            callout_list_scope: None,
            list_item_scope: None,
            description_list_scope: None,
            returned_description: None,
            pending_callouts: Vec::new(),
            current_file: None,
            leveloffset_ranges: Vec::new(),
            leveloffset_scopes: Vec::new(),
            source_ranges: Vec::new(),
            included_files: HashSet::new(),
            processor_timer: crate::timing::ProcessorTimer::default(),
            warnings: Rc::default(),
            raw_cell_separator: None,
            deferred_section_warnings: Vec::new(),
            warnings_start: 0,
            quotes_only: false,
            attribute_passthroughs: Rc::default(),
            attribute_replay: None,
            attribute_source: None,
            resolved_reference_ranges: Vec::new(),
            outer_constrained_delimiter: None,
            pending_quote: None,
            scope: ParserScope::Document,
            inline_depth: 0,
            inline_ctx: InlineContext {
                substitutions,
                ..InlineContext::default()
            },
            italic_limit: OnceCell::new(),
            labels: LabelSearch::default(),
            failed_link_target_range: Cell::new(None),
        };
        state.initialize_hardbreaks();
        state
    }

    /// Minimal constructor for quotes-only parsing where document attributes aren't needed.
    pub(super) fn new_quotes_only(
        input: &'a str,
        arena: &'a Bump,
        limits: crate::NestingLimits,
    ) -> Self {
        use std::sync::LazyLock;
        // Cache empty options to avoid creating default DocumentAttributes (~80 HashMap
        // entries) on every call. Quotes-only parsing doesn't use document attributes.
        static EMPTY_OPTIONS: LazyLock<Options> = LazyLock::new(|| Options {
            document_attributes: DocumentAttributes::empty(),
            ..Options::default()
        });
        Self::isolated_inline(
            input,
            arena,
            Rc::new(Options {
                nesting_limits: limits,
                ..EMPTY_OPTIONS.clone()
            }),
            Rc::new(DocumentAttributes::empty()),
            Substitution::Quotes,
        )
    }

    // Lookahead must not register notes, anchors or warnings. The fragment
    // also has its own byte offsets and cannot use the parent's placeholders.
    pub(super) fn isolated_inline(
        input: &'a str,
        arena: &'a Bump,
        options: Rc<Options>,
        document_attributes: Rc<DocumentAttributes<'a>>,
        stage: Substitution,
    ) -> Self {
        Self {
            retained_inline: None,
            options,
            attribute_sources: Rc::default(),
            reference_text_sources: Rc::default(),
            reference_text_context: None,
            header_reftext_source: None,
            body_reftext_source: None,
            untitled_header_entries: None,
            document_attributes,
            nested_parent_attributes: None,
            hardbreaks: false,
            empty_attribute_offsets: Vec::new(),
            inactive_link_delimiters: Vec::new(),
            literal_mailbox_underscores: Vec::new(),
            raw_angle_ends: Vec::new(),
            attribute_value_ranges: Vec::new(),
            late_attribute_sources: Vec::new(),
            inline_candidates: None,
            last_url_boundary: None,
            last_autolink_end: None,
            mailbox_resume: 0,
            last_italic: None,
            escaped_labels: EscapedLabels::default(),
            line_map: Rc::new(LineMap::new(input)),
            input,
            input_origin: None,
            source_scope_offset: 0,
            trailing_comments: 0..0,
            detached_list_metadata: DetachedListMetadata::default(),
            line_origin: None,
            arena,
            footnote_tracker: Rc::new(RefCell::new(FootnoteTracker::new())),
            xref_caption_label_snapshots: Rc::default(),
            toc_entries: Vec::new(),
            block_context: BlockContext::Document,
            block_depth: None,
            block_nesting_error: None,
            list_boundary: None,
            callout_list_scope: None,
            list_item_scope: None,
            description_list_scope: None,
            returned_description: None,
            pending_callouts: Vec::new(),
            current_file: None,
            leveloffset_ranges: Vec::new(),
            leveloffset_scopes: Vec::new(),
            source_ranges: Vec::new(),
            included_files: HashSet::new(),
            processor_timer: crate::timing::ProcessorTimer::default(),
            warnings: Rc::default(),
            raw_cell_separator: None,
            deferred_section_warnings: Vec::new(),
            warnings_start: 0,
            quotes_only: stage == Substitution::Quotes,
            attribute_passthroughs: Rc::default(),
            attribute_replay: None,
            attribute_source: None,
            resolved_reference_ranges: Vec::new(),
            outer_constrained_delimiter: None,
            pending_quote: None,
            scope: ParserScope::Document,
            inline_depth: 0,
            inline_ctx: InlineContext {
                substitutions: SubstitutionPlan::only(stage),
                ..InlineContext::default()
            },
            italic_limit: OnceCell::new(),
            labels: LabelSearch::default(),
            failed_link_target_range: Cell::new(None),
        }
    }

    pub(super) fn enter_block(&mut self, offset: usize) -> Result<BlockDepth<'a>, Error> {
        let limit = self.options.nesting_limits.block;
        let depth = *self
            .block_depth
            .get_or_insert_with(|| self.arena.alloc(Cell::new(0)));
        if depth.get() >= limit {
            return Err(Error(crate::error::Detail::ResourceLimit(
                Box::new(self.create_error_source_location(self.create_location(offset, offset))),
                format!("block nesting exceeds the limit of {limit}"),
            )));
        }
        depth.set(depth.get() + 1);
        Ok(BlockDepth(depth))
    }

    // An empty profile and a nested replacement both inherit the
    // boundary before the reference, at a new position in the input.
    pub(super) fn move_url_boundary(&self, from: usize, to: usize) -> InlineUrlBoundary {
        match self.last_url_boundary {
            Some(InlineUrlBoundary::Formatted(end)) if end == from => {
                InlineUrlBoundary::Formatted(to)
            }
            Some(InlineUrlBoundary::UrlMacro(end)) if end == from => {
                InlineUrlBoundary::UrlMacro(to)
            }
            Some(InlineUrlBoundary::Protected(end)) if end == from => {
                InlineUrlBoundary::Protected(to)
            }
            Some(InlineUrlBoundary::EncodedLessThan(end)) if end == from => {
                InlineUrlBoundary::EncodedLessThan(to)
            }
            Some(InlineUrlBoundary::Text(end, previous)) if end == from => {
                InlineUrlBoundary::Text(to, previous)
            }
            _ if self.raw_angle_ends.binary_search(&from).is_ok() => {
                InlineUrlBoundary::Text(to, Some('>'))
            }
            _ => {
                let previous = self.input.get(..from).and_then(|s| s.chars().next_back());
                let escaped = previous == Some('>')
                    && (self
                        .inline_ctx
                        .substitutions
                        .precedes(Substitution::SpecialChars, Substitution::Macros)
                        || {
                            let ranges = &self.attribute_value_ranges;
                            let index = ranges.partition_point(|range| range.end < from);
                            ranges.get(index).is_some_and(|range| range.start < from)
                        });
                InlineUrlBoundary::text(to, previous, escaped)
            }
        }
    }

    pub(super) fn resolved_references_in(
        &self,
        span: Range<usize>,
    ) -> impl Iterator<Item = &ResolvedReference> {
        let ranges = &self.resolved_reference_ranges;
        let first = ranges.partition_point(|range| range.end <= span.start);
        ranges
            .iter()
            .skip(first)
            .take_while(move |range| range.start < span.end)
    }

    /// Lightweight constructor for inline parsing that reuses parent state fields
    /// instead of creating expensive defaults that get immediately overwritten.
    pub(super) fn for_inline_parsing(
        input: &'a str,
        parent: &ParserState<'a>,
        inline_ctx: InlineContext,
    ) -> Self {
        Self {
            retained_inline: parent.retained_inline.clone(),
            options: parent.options.clone(),
            attribute_sources: Rc::clone(&parent.attribute_sources),
            reference_text_sources: Rc::clone(&parent.reference_text_sources),
            reference_text_context: parent.reference_text_context.clone(),
            header_reftext_source: parent.header_reftext_source,
            body_reftext_source: parent.body_reftext_source,
            untitled_header_entries: None,
            document_attributes: Rc::clone(&parent.document_attributes),
            nested_parent_attributes: parent.nested_parent_attributes.clone(),
            hardbreaks: parent.hardbreaks,
            empty_attribute_offsets: Vec::new(),
            inactive_link_delimiters: Vec::new(),
            literal_mailbox_underscores: Vec::new(),
            raw_angle_ends: Vec::new(),
            attribute_value_ranges: Vec::new(),
            late_attribute_sources: Vec::new(),
            inline_candidates: None,
            last_url_boundary: None,
            last_autolink_end: None,
            mailbox_resume: 0,
            last_italic: None,
            escaped_labels: EscapedLabels::default(),
            line_map: if std::ptr::eq(input, parent.input) {
                Rc::clone(&parent.line_map)
            } else {
                LineMap::for_inline(input)
            },
            input,
            input_origin: None,
            source_scope_offset: 0,
            trailing_comments: 0..0,
            detached_list_metadata: DetachedListMetadata::default(),
            arena: parent.arena,
            line_origin: None,
            footnote_tracker: Rc::clone(&parent.footnote_tracker),
            xref_caption_label_snapshots: Rc::clone(&parent.xref_caption_label_snapshots),
            toc_entries: Vec::new(),
            block_context: BlockContext::Document,
            block_depth: None,
            block_nesting_error: None,
            list_boundary: None,
            callout_list_scope: None,
            list_item_scope: None,
            description_list_scope: None,
            returned_description: None,
            pending_callouts: Vec::new(),
            // Inherit the file so inline sub-parse nodes are stamped with the correct
            // origin file by `create_location` (cheap `Arc` clone).
            current_file: parent.current_file.clone(),
            leveloffset_ranges: Vec::new(),
            leveloffset_scopes: Vec::new(),
            source_ranges: Vec::new(),
            included_files: HashSet::new(),
            // Each inline owner maps only the diagnostics appended in its scope.
            processor_timer: parent.processor_timer.clone(),
            warnings: Rc::clone(&parent.warnings),
            raw_cell_separator: None,
            deferred_section_warnings: Vec::new(),
            warnings_start: parent.warnings.borrow().len(),
            quotes_only: parent.quotes_only,
            attribute_passthroughs: Rc::clone(&parent.attribute_passthroughs),
            attribute_replay: parent.attribute_replay.clone(),
            attribute_source: parent.attribute_source.clone(),
            resolved_reference_ranges: (input.as_ptr() as usize)
                .checked_sub(parent.input.as_ptr() as usize)
                .filter(|start| {
                    *start <= parent.input.len() && input.len() <= parent.input.len() - *start
                })
                .map_or_else(Vec::new, |start| {
                    parent
                        .resolved_references_in(start..start + input.len())
                        .filter_map(|range| {
                            let left = range.start.max(start);
                            let right = range.end.min(start + input.len());
                            (left < right).then(|| ResolvedReference {
                                start: left - start,
                                end: right - start,
                                ..*range
                            })
                        })
                        .collect()
                }),
            outer_constrained_delimiter: parent.outer_constrained_delimiter,
            pending_quote: None,
            scope: ParserScope::Inline,
            inline_ctx,
            inline_depth: parent.inline_depth,
            italic_limit: OnceCell::new(),
            labels: LabelSearch::default(),
            failed_link_target_range: Cell::new(None),
        }
    }

    /// Collect an ad-hoc string warning with no source location. Prefer
    /// [`Self::add_generic_warning_at`] whenever the call site has a
    /// `Location`; untethered warnings are still useful (e.g. document-
    /// wide conditions) but callers that can place the warning should.
    fn add_generic_warning(&self, message: String) {
        self.add_warning(Warning::new(WarningKind::Other(Cow::Owned(message)), None));
    }

    /// Collect an ad-hoc string warning anchored to a grammar `Location`.
    /// Converts through `create_error_source_location` so the resulting
    /// `SourceLocation` carries the correct file, including the mapping
    /// through `source_ranges` for included content.
    pub(super) fn add_generic_warning_at(&self, message: String, location: Location) {
        let source_location = self.create_error_source_location(location);
        self.add_warning(Warning::new(
            WarningKind::Other(Cow::Owned(message)),
            Some(source_location),
        ));
    }

    /// Collect a typed warning. Identical warnings are deduplicated because PEG
    /// backtracking can repeat them. Report deprecated `toc2` once per parse.
    pub(crate) fn add_warning(&self, warning: Warning) {
        let mut warnings = self.warnings.borrow_mut();
        if matches!(warning.kind, WarningKind::DeprecatedToc2Attribute)
            && warnings.contains_deprecated_toc2()
        {
            return;
        }
        warnings.push_unique_from(warning, self.warnings_start);
    }

    /// Remove this inline parse's diagnostics before mapping them into its parent.
    pub(super) fn take_inline_warnings(&self) -> Vec<Warning> {
        self.warnings.borrow_mut().split_off(self.warnings_start)
    }

    /// Collect a warning raised by the inline preprocessor, first resolving its
    /// preprocessed location to the originating file + source line (the same
    /// mapping the error path uses). The inline preprocessor builds locations with
    /// `file: None` and post-splice line numbers; this brings warnings from
    /// `include::`d content and after preprocessor edits in line with the resolved
    /// AST node locations and the PEG-error path.
    pub(super) fn add_inline_preprocessor_warning(&self, mut warning: Warning) {
        if let Some(mut source) = warning.location.take() {
            if matches!(warning.kind, WarningKind::MissingAttribute { .. })
                && let Some(range) = SourceRange::find_containing(
                    &self.source_ranges,
                    self.document_offset(source.location.absolute_start),
                )
                && !Self::attach_reference_source(&mut source.location, range)
            {
                return;
            }
            warning.location = Some(self.create_error_source_location(source.location));
        }
        self.add_warning(warning);
    }

    /// All references on a single emitted line share one source range. Look it
    /// up only on the first warning, even if the rest of the document has
    /// thousands of includes or single-line conditionals.
    pub(super) fn missing_attribute_warnings_on_line(&self) -> impl FnMut(&str, usize) + '_ {
        let mut origin = None;
        move |name, at| {
            let origin = origin.get_or_insert_with(|| {
                let range = SourceRange::find_containing(&self.source_ranges, at)?;
                Some((range, self.source_line(range, at)))
            });
            let mut location = self.create_block_location(at, at + name.len() + 2, 0);
            let file = if let Some((range, line)) = *origin {
                if !Self::attach_reference_source(&mut location, range) {
                    return;
                }
                let start = range.source_offset(location.absolute_start);
                let end = range.source_offset(location.absolute_end);
                super::source_remap::remap_endpoints(
                    &mut location,
                    (start, line, range),
                    (end, line, range),
                );
                range.file.clone()
            } else {
                self.current_file.as_deref().cloned()
            };
            self.add_warning(Warning::new(
                WarningKind::MissingAttribute { name: name.into() },
                Some(SourceLocation::at_location(file, location)),
            ));
        }
    }

    fn attach_reference_source(location: &mut Location, range: &SourceRange) -> bool {
        // Recovery text repeats a directive the preprocessor already diagnosed.
        if range.include_fallback.is_some() {
            return false;
        }
        // A reference cannot span multiple include targets.
        if !range.file_chain.is_empty() {
            let chain = Arc::new(range.file_chain.clone());
            location.start.file = Some(Arc::clone(&chain));
            location.end.file = Some(chain);
        }
        true
    }

    /// Trace warning categories and positions after parsing.
    /// Full diagnostics remain in `ParseResult::warnings()`.
    pub(crate) fn emit_warnings(&self) {
        for warning in self.warnings.borrow().iter() {
            warning.emit_trace();
        }
    }

    pub(super) fn set_source_view(&mut self, view: SourceView<'a>) {
        self.input = view.input;
        self.line_map = view.line_map;
        self.input_origin = view.origin;
    }

    #[inline]
    pub(super) fn source_view(&self) -> SourceView<'a> {
        SourceView {
            input: self.input,
            line_map: Rc::clone(&self.line_map),
            origin: self.input_origin.clone(),
        }
    }

    #[inline]
    pub(super) fn list_scope_offset(&self, offset: usize) -> usize {
        self.input_origin
            .as_deref()
            .map_or(offset, |_| self.source_scope_offset)
    }

    #[inline]
    pub(crate) fn input_offset(&self, offset: usize) -> usize {
        self.input_origin
            .as_ref()
            .map_or(offset, |origin| origin.base + offset)
    }

    #[inline]
    pub(crate) fn source_len(&self) -> usize {
        source::len(self.input, self.input_origin.as_deref())
    }

    #[inline]
    pub(super) fn source_slice(&self, range: Range<usize>) -> Option<&'a str> {
        source::slice(self.input, self.input_origin.as_deref(), range)
    }

    #[inline]
    pub(super) fn source_tail(&self, offset: usize) -> Option<&'a str> {
        source::tail(self.input, self.input_origin.as_deref(), offset)
    }

    #[inline]
    pub(super) fn source_byte(&self, offset: usize) -> Option<u8> {
        source::byte(self.input, self.input_origin.as_deref(), offset)
    }

    #[inline]
    pub(crate) fn source_position(&self, offset: usize) -> Position {
        source::position(
            self.input,
            &self.line_map,
            self.input_origin.as_deref(),
            offset,
        )
    }

    #[inline]
    pub(super) fn source_snap(&self, offset: usize, direction: RoundDirection) -> usize {
        source::snap(self.input, self.input_origin.as_deref(), offset, direction)
    }

    #[inline]
    pub(super) fn source_step(&self, offset: usize, direction: RoundDirection) -> usize {
        source::step(self.input, self.input_origin.as_deref(), offset, direction)
    }

    #[inline]
    pub(crate) fn source_line(&self, range: &SourceRange, offset: usize) -> u32 {
        source::source_line(
            self.input,
            &self.line_map,
            self.input_origin.as_deref(),
            range,
            offset,
        )
    }

    /// Map a diagnostic's endpoints to their original source coordinates.
    pub(crate) fn create_error_source_location(&self, mut location: Location) -> SourceLocation {
        let original = self
            .line_origin
            .as_ref()
            .map(|origin| origin.document_location(&mut location));
        self.error_source_location(location, original)
    }

    pub(super) fn document_offset(&self, offset: usize) -> usize {
        self.line_origin
            .as_ref()
            .map_or(offset, |origin| origin.document_offset(offset))
    }

    fn error_source_location(
        &self,
        mut location: Location,
        original: Option<&SourceView<'_>>,
    ) -> SourceLocation {
        let Some(start_range) =
            SourceRange::find_containing(&self.source_ranges, location.absolute_start)
        else {
            return SourceLocation {
                file: self.current_file.as_deref().cloned(),
                location,
            };
        };
        let source_len = original.map_or_else(|| self.source_len(), SourceView::len);
        let source_line = |range: &SourceRange, offset| {
            original.map_or_else(
                || self.source_line(range, offset),
                |source| source.source_line(range, offset),
            )
        };
        let end_probe = location
            .absolute_end
            .min(source_len.saturating_sub(1))
            .max(location.absolute_start);
        let end_range =
            SourceRange::find_containing(&self.source_ranges, end_probe).unwrap_or(start_range);
        let start = (
            start_range.source_offset(location.absolute_start),
            source_line(start_range, location.absolute_start),
            start_range,
        );
        let end = (
            end_range.source_offset(location.absolute_end),
            source_line(end_range, location.absolute_end.min(source_len)),
            end_range,
        );
        super::source_remap::remap_endpoints(&mut location, start, end);
        if start_range.file_chain != end_range.file_chain {
            location.start.file = (!start_range.file_chain.is_empty())
                .then(|| Arc::new(start_range.file_chain.clone()));
            location.end.file =
                (!end_range.file_chain.is_empty()).then(|| Arc::new(end_range.file_chain.clone()));
        }
        SourceLocation {
            file: start_range.file.clone(),
            location,
        }
    }

    /// Create a Location from raw byte offsets.
    ///
    /// This method enforces UTF-8 character boundaries:
    /// - Clamps offsets to input bounds
    /// - Rounds both start and end backward to nearest char boundary
    /// - Ensures start <= end
    ///
    /// We round end backward (not forward) because `absolute_end` has inclusive
    /// semantics - it represents the last byte of the range, not one past it.
    /// When a byte lands mid-character, rounding backward includes that character.
    pub(crate) fn create_location(&self, start: usize, end: usize) -> Location {
        let (safe_start, safe_end, start_pos, end_pos) = if self.input_origin.is_none() {
            // Complete inputs use the local map directly. Only resumable input
            // needs document-wide coordinate lookup across retained windows.
            let safe_start =
                utf8_utils::snap_to_boundary(self.input, start, RoundDirection::Backward);
            let safe_end = utf8_utils::snap_to_boundary(self.input, end, RoundDirection::Backward)
                .max(safe_start);
            (
                safe_start,
                safe_end,
                self.line_map.offset_to_position(safe_start, self.input),
                self.line_map.offset_to_position(safe_end, self.input),
            )
        } else {
            let safe_start =
                self.source_snap(start.min(self.source_len()), RoundDirection::Backward);
            let safe_end = self
                .source_snap(end.min(self.source_len()), RoundDirection::Backward)
                .max(safe_start);
            (
                safe_start,
                safe_end,
                self.source_position(safe_start),
                self.source_position(safe_end),
            )
        };

        // Positions carry no `file` at construction (the ASG omits the primary file).
        // The post-parse remap pass stamps the originating file on `include::`d nodes;
        // it only runs when the preprocessor recorded source ranges, which never happens
        // without an include/edit, so leaving `file` `None` is correct for the common
        // single-file document.
        Location {
            absolute_start: safe_start,
            absolute_end: safe_end,
            start: start_pos,
            end: end_pos,
        }
    }

    pub(super) fn visible_end(&self, end: usize) -> usize {
        if self.trailing_comments.end == end {
            self.trailing_comments.start
        } else {
            end
        }
    }

    /// Helper to create block location with standard offset calculation.
    ///
    /// Adds `offset` to both start and end, then decrements end by one character
    /// (to exclude trailing delimiter/newline). UTF-8 safety is handled by `create_location`.
    pub(super) fn create_block_location(
        &self,
        start: usize,
        end: usize,
        offset: usize,
    ) -> Location {
        let adjusted_start = start + offset;
        let adjusted_end = end + offset;

        // Decrement end by one character (safely handling UTF-8)
        let final_end = if adjusted_end == 0 {
            0
        } else {
            self.source_step(adjusted_end, RoundDirection::Backward)
        };

        // create_location handles all UTF-8 boundary enforcement
        self.create_location(adjusted_start, final_end)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[allow(clippy::indexing_slicing)]
#[allow(clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn nested_inline_states_share_options_and_isolate_attribute_changes() -> Result<(), crate::Error>
    {
        let arena = Bump::new();
        for mode in [
            crate::CompatibilityMode::Draft,
            crate::CompatibilityMode::Asciidoctor,
        ] {
            let options = Rc::new(
                Options::builder()
                    .with_compatibility_mode(mode)
                    .with_attribute("hardbreaks", true)
                    .build()?,
            );
            let parent = ParserState::new("", &arena, Rc::clone(&options));
            let mut child = ParserState::for_inline_parsing("", &parent, parent.inline_ctx);
            assert!(Rc::ptr_eq(&parent.options, &options));
            assert!(Rc::ptr_eq(&child.options, &parent.options));
            assert!(Rc::ptr_eq(
                &child.document_attributes,
                &parent.document_attributes
            ));
            assert_eq!(child.options.compatibility_mode, mode);
            assert!(child.hardbreaks);
            assert!(
                child
                    .apply_document_attribute(
                        &AttributeDeclaration {
                            name: "local",
                            value: RawAttributeValue::Text(Cow::Borrowed("child")),
                            ignored_value: None,
                        },
                        false,
                        child.create_location(0, 0),
                    )
                    .is_some()
            );
            assert_eq!(child.document_attributes.text("local"), Some("child"));
            assert!(!parent.document_attributes.contains_key("local"));
            assert!(!options.document_attributes.contains_key("local"));
            let grandchild = ParserState::for_inline_parsing("", &child, child.inline_ctx);
            assert!(Rc::ptr_eq(&grandchild.options, &options));
            assert_eq!(grandchild.document_attributes.text("local"), Some("child"));
        }
        Ok(())
    }

    #[test]
    fn xref_snapshots_share_unchanged_attributes() {
        let arena = Bump::new();
        let parent = ParserState::new("", &arena, Rc::new(Options::default()));
        let snapshot = parent.capture_xref_caption_labels();
        let child = ParserState::for_inline_parsing("", &parent, parent.inline_ctx);

        assert_eq!(child.capture_xref_caption_labels(), snapshot);
        assert_eq!(parent.capture_xref_caption_labels(), snapshot);
        assert!(std::ptr::eq(
            parent.xref_signifiers(snapshot).unwrap(),
            child.xref_signifiers(snapshot).unwrap(),
        ));
        assert_eq!(
            parent.xref_caption_label_snapshots.borrow().entries.len(),
            1
        );
        assert_eq!(Rc::strong_count(&parent.document_attributes), 2);
    }

    #[test]
    fn xref_snapshots_survive_attribute_mutations_and_scope_restoration() {
        let arena = Bump::new();
        let mut state = ParserState::new("", &arena, Rc::new(Options::default()));
        let initial = state.capture_xref_caption_labels();
        assert_eq!(Rc::strong_count(&state.document_attributes), 1);

        let set_caption = |state: &mut ParserState<'_>, value| {
            state
                .apply_document_attribute(
                    &AttributeDeclaration {
                        name: "example-caption",
                        value: RawAttributeValue::Text(Cow::Borrowed(value)),
                        ignored_value: None,
                    },
                    false,
                    state.create_location(0, 0),
                )
                .unwrap();
        };

        // Exercise both mutation paths: one owner, then a saved outer scope.
        set_caption(&mut state, "Outer");
        let outer = state.capture_xref_caption_labels();
        assert_ne!(initial, outer);
        assert_eq!(state.capture_xref_caption_labels(), outer);
        let outer_attributes = Rc::clone(&state.document_attributes);
        set_caption(&mut state, "Inner");
        let inner = state.capture_xref_caption_labels();
        assert_ne!(outer, inner);

        state.document_attributes = outer_attributes;
        let restored = state.capture_xref_caption_labels();
        assert_eq!(state.capture_xref_caption_labels(), restored);
        for (snapshot, word) in [
            (initial, "Example"),
            (outer, "Outer"),
            (inner, "Inner"),
            (restored, "Outer"),
        ] {
            assert_eq!(
                state.xref_caption_label(snapshot, CaptionKind::Example),
                XrefCaptionLabel::AtReference(word),
            );
        }
    }

    fn warning_kinds(state: &ParserState<'_>) -> Vec<WarningKind> {
        state
            .warnings
            .borrow()
            .iter()
            .map(|w| w.kind.clone())
            .collect()
    }

    fn other_kind(msg: &'static str) -> WarningKind {
        WarningKind::Other(Cow::Borrowed(msg))
    }

    #[test]
    fn add_warning_deduplicates_identical_messages() {
        let state = ParserState::new_for_test("test");
        state.add_generic_warning("duplicate warning".to_string());
        state.add_generic_warning("duplicate warning".to_string());
        state.add_generic_warning("duplicate warning".to_string());
        let warnings = state.warnings.borrow();
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0].kind, other_kind("duplicate warning"));
    }

    #[test]
    fn add_warning_preserves_distinct_messages() {
        let state = ParserState::new_for_test("test");
        state.add_generic_warning("first".to_string());
        state.add_generic_warning("second".to_string());
        state.add_generic_warning("third".to_string());
        assert_eq!(state.warnings.borrow().len(), 3);
    }

    #[test]
    fn add_warning_preserves_insertion_order() {
        let state = ParserState::new_for_test("test");
        state.add_generic_warning("beta".to_string());
        state.add_generic_warning("alpha".to_string());
        state.add_generic_warning("beta".to_string());
        state.add_generic_warning("gamma".to_string());
        assert_eq!(
            warning_kinds(&state),
            vec![other_kind("beta"), other_kind("alpha"), other_kind("gamma"),],
        );
    }

    #[test]
    fn add_warning_is_shared_across_inline_subparses() {
        // `for_inline_parsing` must share the parent's warnings store so
        // a warning raised inside a substituted author/revision/inline
        // sub-parse reaches the outer `ParseResult`.
        let parent = ParserState::new_for_test("parent input");
        parent.add_generic_warning("from parent".to_string());
        {
            let child = ParserState::for_inline_parsing("child input", &parent, parent.inline_ctx);
            child.add_generic_warning("from child".to_string());
        }
        let kinds = warning_kinds(&parent);
        assert_eq!(kinds.len(), 2);
        assert!(kinds.contains(&other_kind("from parent")));
        assert!(kinds.contains(&other_kind("from child")));
    }

    #[test]
    #[tracing_test::traced_test]
    fn emit_warnings_outputs_via_tracing() {
        let state = ParserState::new_for_test("test");
        state.add_generic_warning("warning one".to_string());
        state.add_generic_warning("warning two".to_string());
        state.emit_warnings();
        assert!(logs_contain("parser warning; see returned diagnostics"));
        assert!(!logs_contain("warning one"));
        assert!(!logs_contain("warning two"));
        assert_eq!(state.warnings.borrow().len(), 2);
    }

    #[test]
    fn create_error_source_location_resolves_included_file() {
        use crate::model::SourceRange;

        // Simulate: main file "line1\n", included file "inc_line1\ninc_line2\n"
        let input = "line1\ninc_line1\ninc_line2\n";
        let mut state = ParserState::new_for_test(input);
        state.current_file = Some(PathBuf::from("main.adoc").into());
        state.source_ranges.push(SourceRange {
            include_fallback: None,
            start_offset: 6, // "inc_line1\n..." starts at byte 6
            end_offset: 25,
            file: Some(PathBuf::from("/tmp/included.adoc")),
            file_chain: vec!["included.adoc".to_string()],
            start_line: 1,
            source_start_offset: 0,
            prefix_columns: 0,
            column_shift: 0,
        });

        // Location inside the included range (second line of include: "inc_line2")
        let loc = state.create_location(16, 24); // "inc_line2"
        let src_loc = state.create_error_source_location(loc);

        assert_eq!(src_loc.file, Some(PathBuf::from("/tmp/included.adoc")));
        // From start_offset=6 to absolute_start=16, there's 1 newline ("inc_line1\n")
        // So start_line = 1 + 1 = 2
        assert_eq!(src_loc.location.start.line, 2);
    }

    #[test]
    fn create_error_source_location_falls_back_to_current_file() {
        let input = "main content\n";
        let mut state = ParserState::new_for_test(input);
        state.current_file = Some(PathBuf::from("main.adoc").into());
        // No source ranges

        let loc = state.create_location(0, 11);
        let src_loc = state.create_error_source_location(loc.clone());

        assert_eq!(src_loc.file, Some(PathBuf::from("main.adoc")));
        assert_eq!(src_loc.location.start.line, loc.start.line);
        assert_eq!(src_loc.location.end.line, loc.end.line);
    }

    #[test]
    fn diagnostic_columns_undo_include_indentation() -> Result<(), Box<dyn std::error::Error>> {
        for (input, shift, expected) in [
            ("π 😀 <<missing>>\n", -4, 9),
            ("  π 😀 <<missing>>\n", 2, 5),
        ] {
            let mut state = ParserState::new_for_test(input);
            state.source_ranges.push(SourceRange {
                include_fallback: None,
                start_offset: 0,
                end_offset: input.len(),
                file: Some(PathBuf::from("inner.adoc")),
                file_chain: vec!["outer.adoc".to_string(), "inner.adoc".to_string()],
                start_line: 4,
                source_start_offset: 0,
                prefix_columns: 0,
                column_shift: shift,
            });
            let start = input.find("<<").ok_or("missing reference")?;
            let location = state.create_location(start, input.len() - 2);
            let warning = state.create_error_source_location(location);
            assert_eq!(warning.file, Some(PathBuf::from("inner.adoc")));
            assert_eq!(warning.location.start.line, 4);
            assert_eq!(warning.location.start.column, expected);
        }
        Ok(())
    }
    #[rstest::rstest]
    #[case(Some("a.adoc"), vec!["a.adoc".to_owned()])]
    #[case(None, Vec::new())]
    #[case(Some("main.adoc"), Vec::new())]
    fn diagnostic_endpoints_keep_distinct_source_contexts(
        #[case] file: Option<&str>,
        #[case] chain: Vec<String>,
    ) {
        let input = "one\ntwo\n";
        let mut state = ParserState::new_for_test(input);
        state.source_ranges = vec![
            SourceRange {
                include_fallback: None,
                start_offset: 0,
                end_offset: 4,
                file: file.map(PathBuf::from),
                file_chain: chain,
                start_line: 4,
                source_start_offset: 100,
                prefix_columns: 0,
                column_shift: 0,
            },
            SourceRange {
                include_fallback: None,
                start_offset: 4,
                end_offset: 8,
                file: Some(PathBuf::from("b.adoc")),
                file_chain: vec!["b.adoc".to_owned()],
                start_line: 2,
                source_start_offset: 0,
                prefix_columns: 0,
                column_shift: 0,
            },
        ];
        let source = state.create_error_source_location(state.create_location(0, 6));
        assert_eq!(source.file, file.map(PathBuf::from));
        assert_eq!(
            (source.location.start.line, source.location.start.column),
            (4, 1)
        );
        assert_eq!(
            (source.location.end.line, source.location.end.column),
            (2, 3)
        );
        assert_eq!(source.location.absolute_start, 100);
        assert_eq!(source.location.absolute_end, 100);
        assert_eq!(source.location.byte_len(), None);
        assert_eq!(
            source.location.end.file.as_deref().map(Vec::as_slice),
            Some(["b.adoc".to_owned()].as_slice())
        );
    }
}
