//! Reader context shared by the pass-through check, input cursor and includes.
//!
//! In Asciidoctor mode a delimited body is one read. Only its closing fence
//! matters to the reader. The block grammar interprets the buffered lines.
//! Draft retains its nested delimiter and adjacent comment rules.

use std::{mem::take, rc::Rc, sync::LazyLock};

use bumpalo::Bump;

use super::{
    Preprocessor,
    attribute::{self, Header},
    has_attribute_continuation, normalized_lines,
};
use crate::{
    CompatibilityMode, DocumentAttributes, Error, Options,
    document_attribute::{append_wrapped_line, ruby_to_isize},
    grammar::{
        ParserState, block_attribute_line, block_attribute_style, document_parser,
        helpers::atx_marker_width, setext, style_overrides_block_form,
    },
};

/// A `//`-prefixed line comment, but not `///` (literal text) or `////` (a
/// block-comment delimiter). Un-trimmed on purpose: an indented `  //` is a
/// literal/indented line, not a comment.
pub(crate) fn is_line_comment(line: &str) -> bool {
    line.starts_with("//") && !line.starts_with("///")
}

/// Preserve adjacent comments after headings, including Setext underlines
/// when the compatibility mode accepts them.
fn is_title_line(line: &str, setext: bool) -> bool {
    atx_marker_width(line).is_some() || setext && setext::underline_level(line).is_some()
}

/// Whether the previous emitted line is paragraph-ish content that a following
/// adjacent line comment would be absorbed into — the inverse of the boundary
/// set (blank line / line comment / lone `+` continuation marker / title).
fn is_attaching_content(line: &str, setext: bool) -> bool {
    // Every boundary starts with punctuation or whitespace, or is empty.
    if line
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphanumeric)
    {
        return true;
    }
    let trimmed = line.trim();
    !matches!(trimmed, "" | "+") && !is_line_comment(line) && !is_title_line(line, setext)
}

// Valid delimiters use one leading byte and a uniform remainder. Keeping their
// byte and length lets block context cross include buffers without borrowing them.
fn delimiter_key(line: &str) -> Option<(u8, usize)> {
    line.bytes().next().map(|byte| (byte, line.len()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Body {
    Comment,
    Table,
    Raw,
    Compound,
}

/// The fence can start in one file and end in another.
#[derive(Debug, Clone, Copy)]
struct ReadScope {
    fence: (u8, usize),
    body: Body,
}

impl ReadScope {
    fn open(line: &str, style: Option<&str>) -> Option<Self> {
        let (byte, mut len) = delimiter_key(line)?;
        let body = if line == "--" {
            if style == Some("comment") {
                Body::Comment
            } else {
                Body::Compound
            }
        } else if line.starts_with("```") {
            len = line.bytes().take_while(|&b| b == byte).count();
            if !line
                .bytes()
                .skip(len)
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'+' | b'-'))
            {
                return None;
            }
            Body::Raw
        } else if len < 4 {
            return None;
        } else if matches!(byte, b'|' | b'!' | b',' | b':')
            && line.bytes().skip(1).all(|b| b == b'=')
        {
            Body::Table
        } else if !line.bytes().all(|b| b == byte) {
            return None;
        } else {
            match byte {
                b'/' => Body::Comment,
                b'-' | b'.' | b'+' => Body::Raw,
                b'=' | b'_' | b'*' | b'~' => Body::Compound,
                _ => return None,
            }
        };
        Some(Self {
            fence: (byte, len),
            body,
        })
    }

    fn closes(self, line: &str) -> bool {
        let fill = if self.body == Body::Table {
            b'='
        } else {
            self.fence.0
        };
        delimiter_key(line) == Some(self.fence) && line.bytes().skip(1).all(|b| b == fill)
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum ParagraphContext {
    #[default]
    None,
    Pending,
    // A child's style crosses a blank only for an indented paragraph.
    PendingIndent,
    Active,
}

// These probes only need document attributes for references in macro and
// anchor arguments. Avoid copying all the current values for each list.
fn probe_state<'a>(
    line: &'a str,
    attributes: &DocumentAttributes<'a>,
    mode: CompatibilityMode,
    arena: &'a Bump,
) -> ParserState<'a> {
    static EMPTY: LazyLock<Options> = LazyLock::new(|| Options {
        document_attributes: DocumentAttributes::empty(),
        ..Options::default()
    });
    let options = Options {
        compatibility_mode: mode,
        ..EMPTY.clone()
    };
    let mut state = ParserState::new(line, arena, Rc::new(options));
    if line.contains('{')
        && (line.starts_with("[[")
            || mode == CompatibilityMode::Draft
                && ["image::", "audio::", "video::", "toc::"]
                    .iter()
                    .any(|prefix| line.starts_with(prefix)))
    {
        state.document_attributes = Rc::new(attributes.clone());
    }
    state
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Item {
    Root,
    Nested,
    Parent,
    Embedded,
    Repeated,
    Description,
    PendingTerm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ListOwner {
    root: (u8, usize),
    current: (u8, usize),
    item: Item,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Attachment {
    Pending,
    AfterBlank,
    Description,
    Returned,
    Detached,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MetadataOrigin {
    Detached,
    Definition,
    Attached,
}

/// A plus can attach another block to a list item, including after an
/// attached block or a blank separating a nested list from its parent.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Prose {
    #[default]
    None,
    Metadata(MetadataOrigin),
    Paragraph,
    List,
    Description,
    AttachedParagraph,
    Indented,
    AfterItem,
    Continuation(Attachment),
}

impl Prose {
    fn at_boundary(self) -> bool {
        matches!(
            self,
            Self::None | Self::Metadata(_) | Self::AfterItem | Self::Continuation(_)
        )
    }

    fn can_start_title(self, next: Self) -> bool {
        match self {
            // Description list detection precedes section dispatch only
            // when the term is the first line of the block.
            Self::None => next != Self::Description,
            Self::Metadata(_) => true,
            Self::AfterItem => next == Self::Paragraph,
            Self::Continuation(_)
            | Self::List
            | Self::Description
            | Self::AttachedParagraph
            | Self::Indented
            | Self::Paragraph => false,
        }
    }

    fn can_continue(self) -> bool {
        matches!(
            self,
            Self::List
                | Self::Description
                | Self::AttachedParagraph
                | Self::Indented
                | Self::AfterItem
                | Self::Metadata(MetadataOrigin::Attached)
        )
    }

    fn after_block(self) -> Self {
        if self.can_continue() || matches!(self, Self::Continuation(_)) {
            Self::AfterItem
        } else {
            Self::None
        }
    }

    fn accepts_plus(self) -> bool {
        self.can_continue()
            || matches!(
                self,
                Self::Continuation(
                    Attachment::Pending | Attachment::AfterBlank | Attachment::Description
                )
            )
    }
}

/// Block and paragraph boundaries shared across include buffers.
#[derive(Debug, Default, Clone)]
pub(super) struct BlockContext {
    header: Header,
    pending_entry: Option<String>,
    scope: Option<ReadScope>,
    // Draft tracks nested delimiters while reading the source.
    verbatim: Option<(u8, usize)>,
    table: Option<(u8, usize)>,
    block_comment: Option<(u8, usize)>,
    compound: Vec<(u8, usize)>,
    paragraph: ParagraphContext,
    prose: Prose,
    // Attachments change the current block form without closing the list.
    owner: Option<ListOwner>,
    // A definition takes its last detached continuation back from an
    // ordinary list. A callout releases the continuation immediately.
    definition_child: bool,
    // Metadata before a plus lets indented text fold. Metadata within
    // a literal paragraph ends that paragraph. Both allow a child list.
    list_attributes: bool,
    consecutive_pluses: u8,
    pending_style: Option<String>,
    title_width: Option<usize>,
}

impl BlockContext {
    fn record_content(
        &mut self,
        line: &str,
        attributes: &DocumentAttributes<'_>,
        mode: CompatibilityMode,
    ) {
        let before = self.prose;
        if !(before.at_boundary()
            || matches!(
                before,
                Prose::List | Prose::Description | Prose::AttachedParagraph
            )
            || before == Prose::Indented && self.list_attributes)
        {
            return;
        }
        if !before.can_continue() && !matches!(before, Prose::Continuation(_) | Prose::Metadata(_))
        {
            self.owner = None;
        }
        let next = self.start(line, attributes, mode);
        self.prose = match (before, next) {
            (Prose::Description, _) => Prose::Description,
            (Prose::List, _)
            | (Prose::AttachedParagraph | Prose::Indented, Prose::List)
            | (Prose::Indented, Prose::Description) => Prose::List,
            (Prose::Indented, _) => Prose::Indented,
            (
                Prose::Continuation(
                    Attachment::Pending
                    | Attachment::AfterBlank
                    | Attachment::Description
                    | Attachment::Returned,
                ),
                Prose::Paragraph,
            ) if line.starts_with([' ', '\t']) => Prose::Indented,
            (Prose::AttachedParagraph, _)
            | (
                Prose::Metadata(MetadataOrigin::Attached) | Prose::Continuation(_),
                Prose::Paragraph,
            ) => Prose::AttachedParagraph,
            (Prose::AfterItem, Prose::Paragraph)
                if mode == CompatibilityMode::Asciidoctor && line.starts_with([' ', '\t']) =>
            {
                Prose::Indented
            }
            (Prose::Continuation(_), Prose::None) => Prose::Metadata(MetadataOrigin::Attached),
            (_, other) => other,
        };
        if self.prose != Prose::Indented {
            self.list_attributes = false;
        }
        if !self.prose.can_continue() {
            self.owner = None;
        }
    }

    fn start(
        &mut self,
        line: &str,
        attributes: &DocumentAttributes<'_>,
        mode: CompatibilityMode,
    ) -> Prose {
        if !matches!(
            line.trim_start().as_bytes().first(),
            Some(b'*' | b'.' | b'-' | b'<' | b'\'' | b'0'..=b'9')
        ) && !line.contains("::")
            && !line.contains(";;")
        {
            return Prose::Paragraph;
        }
        let arena = Bump::new();
        let mut state = probe_state(line, attributes, mode, &arena);
        if document_parser::reader_block(line, &mut state).is_ok() {
            Prose::None
        } else if let Ok(marker) = document_parser::reader_list(line, &mut state) {
            // A blank releases the next callout from the enclosing list.
            // An ordinary child still returns attributes to the definition.
            if self.prose == Prose::AfterItem && marker.0 == b'<' {
                self.owner = None;
            } else if self.owner.is_none()
                && (self.prose.can_continue()
                    || matches!(self.prose, Prose::Continuation(_))
                    || self.paragraph == ParagraphContext::Active
                        && self.prose == Prose::Metadata(MetadataOrigin::Definition))
            {
                self.definition_child =
                    marker.0 != b'<' && self.paragraph != ParagraphContext::Active;
                return Prose::Description;
            }
            let owner = self.owner.get_or_insert(ListOwner {
                root: marker,
                current: marker,
                item: Item::Root,
            });
            if matches!(owner.item, Item::Description | Item::Repeated) && marker != owner.root {
                return Prose::List;
            }
            if self.prose == Prose::AttachedParagraph {
                if marker != owner.current && marker != owner.root {
                    owner.item = Item::Embedded;
                    return Prose::AttachedParagraph;
                }
                if mode == CompatibilityMode::Draft {
                    return Prose::AttachedParagraph;
                }
            }
            owner.current = marker;
            owner.item = if owner.root == marker {
                Item::Root
            } else {
                Item::Nested
            };
            Prose::List
        } else if let Ok(empty) = document_parser::reader_description_list(line, &mut state) {
            if self.paragraph == ParagraphContext::Active
                && matches!(self.prose, Prose::None | Prose::Metadata(_))
            {
                return Prose::Paragraph;
            }
            if self.prose == Prose::Indented {
                return Prose::Indented;
            }
            if let Some(owner) = &mut self.owner {
                if owner.item == Item::Repeated {
                    return Prose::List;
                }
                owner.item = if empty {
                    Item::PendingTerm
                } else {
                    Item::Description
                };
                Prose::List
            } else {
                self.definition_child = false;
                Prose::Description
            }
        } else {
            Prose::Paragraph
        }
    }

    // An ordinary item can carry attributes across a blank line to a later
    // continuation. Until then they cannot turn a separate fence into a
    // comment block. A line comment consumes the continuation itself.
    fn open_style(&self) -> Option<&str> {
        if matches!(
            self.prose,
            Prose::List
                | Prose::AfterItem
                | Prose::Metadata(MetadataOrigin::Attached)
                | Prose::Continuation(Attachment::Detached)
        ) {
            None
        } else {
            self.pending_style.as_deref()
        }
    }

    // A second consecutive plus is paragraph text. Later ones cannot
    // reactivate a continuation and apply a style to the next fence.
    fn skips_extra_plus(&mut self, line: &str) -> bool {
        if line != "+" {
            self.consecutive_pluses = 0;
        } else if self.consecutive_pluses == 2 {
            return true;
        } else if self.prose.accepts_plus() || self.consecutive_pluses == 1 {
            self.consecutive_pluses += 1;
            if self.consecutive_pluses == 2
                && let Some(owner) = &mut self.owner
            {
                owner.item = Item::Repeated;
            }
        }
        false
    }

    fn record_list_boundary(&mut self, line: &str, byline: bool) -> bool {
        if self.paragraph == ParagraphContext::PendingIndent && !line.is_empty() {
            self.paragraph = if line.starts_with([' ', '\t']) {
                ParagraphContext::Pending
            } else {
                ParagraphContext::None
            };
        }
        // A blank line returns an ordinary child to its parent. A nested
        // definition hands back an immediate plus after its metadata.
        let continuation = line == "+" && self.consecutive_pluses == 1;
        if self.prose == Prose::Description && is_line_comment(line) {
            self.list_attributes = true;
        } else if self.prose == Prose::Metadata(MetadataOrigin::Definition) && is_line_comment(line)
        {
            self.prose = Prose::Metadata(MetadataOrigin::Detached);
        }
        if (self.prose.can_continue()
            || continuation
            || self.prose == Prose::Continuation(Attachment::Detached) && line.is_empty())
            && let Some(owner) = &mut self.owner
        {
            if owner.item == Item::PendingTerm {
                if line.is_empty() {
                    return false;
                }
                owner.item = Item::Description;
            }
            if owner.item == Item::Description && is_line_comment(line) {
                self.list_attributes = true;
            }
            let gap = self.prose == Prose::AfterItem;
            let discard = match (owner.item, line) {
                (Item::Nested, "") | (Item::Parent, "+") => true,
                (Item::Description, "") if owner.current != owner.root => true,
                (Item::Description | Item::Embedded | Item::Repeated, "+") => !gap,
                (Item::Nested, "+") if gap => {
                    owner.item = if owner.current.0 == b'<' {
                        Item::Root
                    } else {
                        Item::Parent
                    };
                    owner.current = owner.root;
                    false
                }
                _ => false,
            };
            if discard {
                self.pending_style = None;
                // A returned plus starts the parent's verbatim paragraph.
                // Its next attribute-looking line is literal content.
                self.paragraph = match (line, owner.item, self.paragraph) {
                    (
                        "+",
                        Item::Description | Item::Embedded | Item::Parent,
                        ParagraphContext::Pending,
                    ) => ParagraphContext::Active,
                    (
                        "",
                        Item::Nested,
                        ParagraphContext::Pending | ParagraphContext::PendingIndent,
                    ) => ParagraphContext::PendingIndent,
                    _ => ParagraphContext::None,
                };
            }
        }
        if continuation {
            self.prose = Prose::Continuation(
                if self.owner.is_some_and(|owner| owner.item == Item::Repeated) {
                    Attachment::Detached
                } else if self.prose == Prose::Description {
                    Attachment::Description
                } else if self.prose == Prose::AfterItem
                    && self.owner.is_none()
                    && self.definition_child
                {
                    Attachment::Returned
                } else {
                    Attachment::Pending
                },
            );
            return true;
        }
        if line.is_empty() {
            self.record_list_gap();
        } else if self.prose == Prose::AfterItem && is_line_comment(line) {
            self.discard_list_metadata();
        } else if let Prose::Continuation(attachment) = self.prose
            && is_line_comment(line)
        {
            // A standalone description releases the remaining metadata
            // to the next block when the comment precedes the style.
            self.prose = if matches!(attachment, Attachment::Description | Attachment::AfterBlank)
                && self.owner.is_none()
                && self.pending_style.is_none()
            {
                Prose::None
            } else {
                Prose::Continuation(Attachment::Detached)
            };
        } else if byline {
            self.prose = Prose::None;
        }
        false
    }

    fn record_list_gap(&mut self) {
        if matches!(
            self.prose,
            Prose::Metadata(MetadataOrigin::Definition) | Prose::Continuation(Attachment::Returned)
        ) && self.paragraph == ParagraphContext::Pending
        {
            return;
        }
        let after_marker = matches!(
            self.prose,
            Prose::Continuation(Attachment::Pending | Attachment::Description)
        );
        // A nested callout gives the next block back to its parent after
        // the first blank. Elsewhere a second blank ends the attachment.
        if self.prose == Prose::Continuation(Attachment::AfterBlank)
            || after_marker
                && self
                    .owner
                    .is_some_and(|owner| owner.item == Item::Nested && owner.current.0 == b'<')
        {
            self.pending_style = None;
            self.paragraph = ParagraphContext::None;
        }
        self.prose = if after_marker {
            Prose::Continuation(Attachment::AfterBlank)
        } else {
            self.prose.after_block()
        };
    }

    fn discard_list_metadata(&mut self) {
        self.owner = None;
        self.list_attributes = false;
        self.prose = Prose::None;
        self.pending_style = None;
        self.paragraph = ParagraphContext::None;
    }

    pub(super) fn allows_scope_entry(&self) -> bool {
        self.prose.at_boundary()
            && self.scope.is_none()
            && self.verbatim.is_none()
            && self.table.is_none()
            && self.paragraph != ParagraphContext::Active
            // A pending verbatim style in a continuation keeps the next
            // line literal, including after attached paragraph text.
            && !(self.paragraph == ParagraphContext::Pending
                && matches!(self.prose, Prose::Continuation(_) | Prose::Metadata(MetadataOrigin::Attached)))
    }
}

/// Running block and line context for the comment rules in the module docs.
pub(super) struct CommentScanner {
    blocks: BlockContext,
    /// Whether the previous emitted line is content a comment would merge into.
    prev_attaches: bool,
    /// Whether Setext titles are active, so their underlines count as a heading
    /// boundary (see [`crate::grammar::setext::is_enabled`]).
    setext: bool,
    compatibility_mode: CompatibilityMode,
}

impl CommentScanner {
    /// Attribute entries require a block boundary in the emitted source.
    /// A conditional directive alone does not end a paragraph.
    pub(super) fn allows_attribute_entries(&self) -> bool {
        self.blocks.allows_scope_entry()
    }

    /// Start as if at a blank boundary so a leading comment is preserved.
    pub(super) fn new(
        setext: bool,
        blocks: BlockContext,
        compatibility_mode: CompatibilityMode,
    ) -> Self {
        Self {
            blocks,
            prev_attaches: false,
            setext,
            compatibility_mode,
        }
    }

    pub(super) fn at_draft_delimiter(&mut self, line: &str) -> bool {
        self.compatibility_mode == CompatibilityMode::Draft
            && (self.at_table_delimiter(line) || self.at_verbatim_delimiter(line))
    }

    /// Outside table buffers, whether `line` is a verbatim/raw block delimiter.
    /// The caller must then push and [`record`](Self::record) it. A non-matching
    /// delimiter inside a block leaves it open but is still reported as a
    /// delimiter line.
    fn at_verbatim_delimiter(&mut self, line: &str) -> bool {
        if self.blocks.table.is_some() || self.blocks.paragraph == ParagraphContext::Active {
            return false;
        }
        let open = (b'-', 2);
        let delimiter = if line == "--"
            && (self.blocks.verbatim == Some(open)
                || self.blocks.verbatim.is_none()
                    && self.blocks.compound.last() != Some(&open)
                    && matches!(
                        self.blocks.pending_style.as_deref(),
                        Some("source" | "listing" | "literal" | "verse" | "pass")
                    )) {
            Some(open)
        } else {
            Preprocessor::is_verbatim_delimiter(line).and_then(delimiter_key)
        };
        match delimiter {
            Some(delimiter) if self.blocks.verbatim == Some(delimiter) => {
                self.blocks.verbatim = None;
                true
            }
            Some(delimiter) if self.blocks.verbatim.is_none() => {
                if delimiter == open {
                    self.blocks.compound.push(delimiter);
                }
                self.blocks.verbatim = Some(delimiter);
                true
            }
            Some(_) => true,
            None => false,
        }
    }

    /// Track the outer table fence without interpreting its cell contents.
    /// `AsciiDoc` cell comments are handled when the buffered cells are parsed.
    fn at_table_delimiter(&mut self, line: &str) -> bool {
        if let Some(delimiter) = self.blocks.table {
            if delimiter_key(line) == Some(delimiter)
                && line.bytes().skip(1).all(|byte| byte == b'=')
            {
                self.blocks.table = None;
                return true;
            }
            return false;
        }
        if self.blocks.verbatim.is_some() || self.blocks.paragraph == ParagraphContext::Active {
            return false;
        }
        let mut bytes = line.bytes();
        if line.len() >= 4
            && matches!(bytes.next(), Some(b'|' | b'!' | b',' | b':'))
            && bytes.all(|byte| byte == b'=')
        {
            self.blocks.table = delimiter_key(line);
            return true;
        }
        false
    }

    /// Comment contents bypass preprocessing, unlike listing and passthrough
    /// contents, where include and conditional directives still apply.
    pub(super) fn preserves_comment_line(&mut self, line: &str) -> bool {
        if self.compatibility_mode == CompatibilityMode::Asciidoctor {
            return self.blocks.scope.map_or_else(
                || {
                    self.blocks.paragraph != ParagraphContext::Active
                        && (line.starts_with("////") && line.bytes().all(|b| b == b'/')
                            || line == "--" && self.blocks.open_style() == Some("comment"))
                },
                |scope| scope.body == Body::Comment,
            );
        }
        if let Some(delimiter) = self.blocks.block_comment {
            if delimiter_key(line) == Some(delimiter)
                && line.bytes().all(|byte| byte == delimiter.0)
            {
                self.blocks.block_comment = None;
            }
            return true;
        }
        if self.blocks.verbatim.is_none()
            && self.blocks.table.is_none()
            && self.blocks.paragraph != ParagraphContext::Active
            && (line.len() >= 4 && line.bytes().all(|byte| byte == b'/')
                || line == "--"
                    && self.blocks.pending_style.as_deref() == Some("comment")
                    && self.blocks.compound.last() != Some(&(b'-', 2)))
        {
            self.blocks.block_comment = delimiter_key(line);
            if line == "--" {
                self.blocks.header = Header::Body;
                self.blocks.compound.push((b'-', 2));
            }
            return true;
        }
        false
    }

    /// A table opener inside a buffered body might be literal verse text.
    /// Wait for the driver to confirm the table before filtering its lines.
    pub(super) fn needs_body_parse(&self, line: &str) -> bool {
        self.blocks
            .scope
            .is_some_and(|scope| scope.body == Body::Compound)
            && (line.starts_with(':')
                || ReadScope::open(line, None).is_some_and(|scope| scope.body == Body::Table)
                || super::has_conditional_prefix(line)
                    && (line.contains("[:") || line.contains("===")))
    }

    pub(super) fn begin_table(&mut self, delimiter: &str) {
        if self
            .blocks
            .scope
            .is_some_and(|scope| scope.body == Body::Compound)
        {
            self.blocks.table = delimiter_key(delimiter);
        }
    }

    pub(super) fn block_context(&self) -> BlockContext {
        self.blocks.clone()
    }

    pub(super) fn skip_header_line(&mut self, line: &str, options: &Options, root: bool) -> bool {
        let header = &mut self.blocks.header;
        if header.skip_line(line, options) {
            return true;
        }
        // Includes must publish byline values to their caller. At the root we
        // only need to keep the byline out of paragraph and block detection.
        if !root {
            return false;
        }
        if line.is_empty() || matches!(header, Header::Byline { revision: true, .. }) {
            *header = Header::Body;
        } else if line.starts_with(['[', ':']) || ReadScope::open(line, None).is_some() {
            return false;
        } else if let Header::Byline { revision, .. } = header {
            *revision = true;
        } else {
            *header = Header::Byline {
                first: String::new(),
                revision: false,
            };
        }
        true
    }

    pub(super) fn observe_header(&mut self, line: &str, options: &mut Options) {
        self.blocks.header.observe(line, options);
    }

    pub(super) fn record_preprocessed(&mut self, text: &str, blocks: BlockContext) {
        self.blocks = blocks;
        if let Some(line) = normalized_lines(text).next_back() {
            self.prev_attaches = is_attaching_content(line, self.setext);
        }
    }

    pub(super) fn has_pending_entry(&self) -> bool {
        self.blocks.pending_entry.is_some()
    }

    pub(super) fn finish_entry(&mut self, options: &mut Options) -> Result<(), Error> {
        if let Some(entry) = self.blocks.pending_entry.take() {
            attribute::parse_line(options, &entry)?;
        }
        Ok(())
    }

    /// A continuation consumes the next emitted nonblank line, even when it
    /// resembles a declaration, byline or block delimiter.
    pub(super) fn continue_entry(
        &mut self,
        line: &str,
        options: &mut Options,
    ) -> Result<bool, Error> {
        let Some(entry) = self.blocks.pending_entry.as_mut() else {
            return Ok(false);
        };
        let line = line.trim();
        if !line.is_empty() {
            append_wrapped_line(entry, line);
        }
        if !line.ends_with(" \\") {
            self.finish_entry(options)?;
        }
        Ok(!line.is_empty())
    }

    pub(super) fn start_entry(&mut self, line: &str, options: &mut Options) -> Result<(), Error> {
        let Some(declaration) = attribute::declaration(line.trim_end()) else {
            return Ok(());
        };
        if has_attribute_continuation(line) {
            let mut entry = String::new();
            append_wrapped_line(&mut entry, line);
            self.blocks.pending_entry = Some(entry);
            Ok(())
        } else {
            attribute::apply_declaration(
                &declaration,
                &mut options.document_attributes,
                options.compatibility_mode,
            )
        }
    }

    /// Record the emitted lines and report whether the block grammar must
    /// interpret a compound body before the reader evaluates more directives.
    pub(super) fn record_expansion(
        &mut self,
        text: &str,
        options: &mut Options,
        mut emit: impl FnMut(&str, &Options),
    ) -> Result<bool, Error> {
        let mut needs_body_parse = false;
        for line in normalized_lines(text) {
            needs_body_parse |= self.needs_body_parse(line);
            if !self.continue_entry(line, options)? {
                if !self.preserves_comment_line(line) {
                    self.observe_header(line, options);
                    if line.starts_with(':') && self.allows_attribute_entries() {
                        self.start_entry(line, options)?;
                    }
                    self.at_draft_delimiter(line);
                }
                let emitted = if super::trim_line_end(line, self.compatibility_mode).is_empty() {
                    ""
                } else {
                    line
                };
                self.record(emitted, &options.document_attributes);
            }
            emit(line, options);
        }
        Ok(needs_body_parse)
    }

    /// Asciidoctor removes line comments while buffering the table, before
    /// a cell can interpret a standalone comment as a list separator.
    pub(super) fn drops(&self, line: &str) -> bool {
        if self.compatibility_mode == CompatibilityMode::Asciidoctor {
            return (self.blocks.table.is_some()
                || self
                    .blocks
                    .scope
                    .is_some_and(|scope| scope.body == Body::Table))
                && is_line_comment(line);
        }
        self.blocks.verbatim.is_none()
            && self.blocks.paragraph != ParagraphContext::Active
            && is_line_comment(line)
            && !super::tag::is_tag_directive_line(line)
            && (self.prev_attaches || self.blocks.paragraph == ParagraphContext::Pending)
    }

    fn record_scope(&mut self, line: &str, heading: bool) -> bool {
        if let Some(scope) = self.blocks.scope {
            if scope.closes(line) {
                self.blocks.scope = None;
                self.blocks.table = None;
                if self.blocks.prose == Prose::AfterItem {
                    self.blocks.prose = Prose::Metadata(MetadataOrigin::Attached);
                }
            } else if let Some(fence) = self.blocks.table
                && (ReadScope {
                    fence,
                    body: Body::Table,
                })
                .closes(line)
            {
                self.blocks.table = None;
            }
            self.prev_attaches = is_attaching_content(line, self.setext);
            return true;
        }
        // A consumed author or revision cannot also style or open a body
        // block. Delimited comments can still interrupt the byline.
        if matches!(
            self.blocks.header,
            Header::Byline { .. } | Header::BylineBlank
        ) && !line.starts_with("////")
        {
            self.blocks.prose = Prose::None;
            return true;
        }
        if heading || self.blocks.paragraph == ParagraphContext::Active {
            return false;
        }
        let Some(scope) = ReadScope::open(line, self.blocks.open_style()) else {
            return false;
        };
        self.blocks = BlockContext {
            // A slash comment can interrupt the header. Every other block,
            // including an open block styled as a comment, starts the body.
            header: if scope.fence.0 == b'/' {
                take(&mut self.blocks.header)
            } else {
                Header::Body
            },
            scope: Some(scope),
            owner: self.blocks.owner,
            definition_child: self.blocks.definition_child,
            prose: if self.blocks.prose == Prose::Indented {
                Prose::Indented
            } else {
                self.blocks.prose.after_block()
            },
            ..BlockContext::default()
        };
        self.prev_attaches = true;
        true
    }

    /// Record an emitted line so the next decision sees the correct context.
    pub(super) fn record(&mut self, line: &str, attributes: &DocumentAttributes<'_>) {
        let title = matches!(self.blocks.header, Header::Title(_));
        let shifted = self.compatibility_mode == CompatibilityMode::Asciidoctor
            && (title || line.starts_with('='))
            && attributes.text("leveloffset").map_or(0, ruby_to_isize) != 0;
        let heading = self.at_setext_heading(line, title || shifted);
        if self.compatibility_mode == CompatibilityMode::Asciidoctor
            && self.record_scope(line, heading)
        {
            return;
        }
        // Wait until the scanner has recognized a Setext underline so a
        // shifted title cannot open an example block or start a byline.
        if let Header::Title(style) = self.blocks.header
            && (style.starts_body() || shifted && (heading || atx_marker_width(line) == Some(1)))
        {
            self.blocks.header = Header::Body;
        }
        self.blocks.title_width = if let Header::Underline(width, _) = self.blocks.header {
            Some(width)
        } else {
            None
        };
        self.prev_attaches = is_attaching_content(line, self.setext);
        if self.blocks.verbatim.is_some()
            || self.blocks.table.is_some()
            || self.blocks.block_comment.is_some()
            || self.compatibility_mode == CompatibilityMode::Draft
                && self.blocks.paragraph != ParagraphContext::Active
                && ReadScope::open(line, None).is_some_and(|scope| {
                    matches!(scope.body, Body::Table | Body::Comment | Body::Raw)
                })
        {
            self.blocks.paragraph = ParagraphContext::None;
            self.blocks.prose = self.blocks.prose.after_block();
            self.blocks.pending_style = None;
            self.blocks.consecutive_pluses = 0;
            return;
        }
        if self.blocks.skips_extra_plus(line) {
            return;
        }

        if heading {
            self.blocks.pending_style = None;
            self.blocks.paragraph = ParagraphContext::None;
            self.blocks.title_width = None;
            self.blocks.prose = Prose::None;
            return;
        }
        self.record_prose(line, attributes);
    }

    fn record_prose(&mut self, line: &str, attributes: &DocumentAttributes<'_>) {
        let compound = delimiter_key(line).filter(|&(byte, length)| {
            self.compatibility_mode == CompatibilityMode::Draft
                && (matches!(byte, b'=' | b'*' | b'_') && length >= 4
                    || byte == b'-' && length == 2)
                && line.bytes().all(|character| character == byte)
        });
        let byline = matches!(self.blocks.header, Header::Byline { .. });
        let active =
            (self.blocks.paragraph == ParagraphContext::Active).then_some(self.blocks.prose);
        let continuation = self.blocks.record_list_boundary(line, byline);
        if compound.is_some() && compound.as_ref() == self.blocks.compound.last() {
            self.blocks.compound.pop();
            self.blocks.pending_style = None;
            self.blocks.paragraph = ParagraphContext::None;
            self.blocks.prose = self.blocks.prose.after_block();
        } else if self.blocks.paragraph == ParagraphContext::Active {
            self.record_verbatim_paragraph(line, attributes, active);
        } else if let Some(compound) = compound {
            self.blocks.compound.push(compound);
            self.blocks.pending_style = None;
            self.blocks.paragraph = ParagraphContext::None;
            self.blocks.prose = self.blocks.prose.after_block();
        } else if is_title_line(line, false) && !matches!(self.blocks.prose, Prose::Continuation(_))
        {
            if matches!(self.blocks.prose, Prose::Metadata(_)) {
                self.blocks.prose = Prose::None;
            }
            self.blocks.pending_style = None;
            self.blocks.paragraph = ParagraphContext::None;
        } else if let Some(list) = block_attribute_line(line, attributes, self.compatibility_mode)
            && (!line.starts_with("[[") || self.valid_metadata(line, attributes))
        {
            self.record_metadata(list, attributes);
        } else if line
            .strip_prefix('.')
            .is_some_and(|title| !title.is_empty() && !title.starts_with([' ', '\t', '.']))
        {
            if self.blocks.prose == Prose::Metadata(MetadataOrigin::Definition) {
                self.blocks.prose = Prose::Metadata(MetadataOrigin::Detached);
            } else if self.blocks.list_attributes
                && self.blocks.paragraph == ParagraphContext::Pending
                && self.blocks.prose == Prose::Continuation(Attachment::Pending)
            {
                self.record_paragraph(line, attributes, byline);
            } else if self.blocks.prose == Prose::List
                && !self
                    .blocks
                    .owner
                    .is_some_and(|owner| owner.item == Item::Description)
            {
                self.blocks.pending_style = None;
                self.blocks.paragraph = ParagraphContext::None;
            }
        } else if !line.is_empty()
            && !continuation
            && !is_line_comment(line)
            && !super::attribute::is_declaration(line)
        {
            self.record_paragraph(line, attributes, byline);
        }
    }

    fn record_verbatim_paragraph(
        &mut self,
        line: &str,
        attributes: &DocumentAttributes<'_>,
        previous: Option<Prose>,
    ) {
        // A definition can release metadata to a following comment block.
        // In ordinary list items the same attributes are literal text.
        if self.blocks.owner.is_none()
            && matches!(
                self.blocks.prose,
                Prose::Description | Prose::AttachedParagraph
            )
            && let Some(list) = block_attribute_line(line, attributes, self.compatibility_mode)
        {
            self.blocks.paragraph = ParagraphContext::None;
            self.record_metadata(list, attributes);
        } else if line.is_empty() || line == "+" && previous.is_some() {
            self.blocks.paragraph = ParagraphContext::None;
            if line == "+" && matches!(previous, Some(Prose::Continuation(_))) {
                self.blocks.prose = Prose::List;
            }
        }
    }

    fn record_paragraph(&mut self, line: &str, attributes: &DocumentAttributes<'_>, byline: bool) {
        if self.blocks.paragraph == ParagraphContext::Pending {
            self.blocks.paragraph = ParagraphContext::Active;
            if line == "+" && self.blocks.prose == Prose::Continuation(Attachment::Returned) {
                self.blocks.prose = Prose::Paragraph;
            }
        }
        self.blocks.pending_style = None;
        if !byline {
            let before = self.blocks.prose;
            self.blocks
                .record_content(line, attributes, self.compatibility_mode);
            if self.setext && before.can_start_title(self.blocks.prose) && setext::is_title(line) {
                self.blocks.title_width = Some(setext::title_width(line));
            }
        }
    }

    fn record_metadata(&mut self, list: &str, attributes: &DocumentAttributes<'_>) {
        let definition = self.blocks.owner.is_none() && self.blocks.prose.can_continue();
        if matches!(self.blocks.prose, Prose::List | Prose::Indented) && !list.is_empty() {
            self.blocks.list_attributes = true;
        }
        if self.blocks.prose == Prose::AfterItem
            || self.blocks.owner.is_none()
                && matches!(
                    self.blocks.prose,
                    Prose::AttachedParagraph | Prose::Metadata(MetadataOrigin::Attached)
                )
        {
            self.blocks.discard_list_metadata();
        }
        // Only an empty list of attributes interrupts a list principal.
        if matches!(
            self.blocks.prose,
            Prose::None | Prose::Paragraph | Prose::Description | Prose::AttachedParagraph
        ) || matches!(self.blocks.prose, Prose::List) && list.is_empty()
        {
            self.blocks.prose = Prose::Metadata(if definition && !list.is_empty() {
                MetadataOrigin::Definition
            } else if self.blocks.prose == Prose::AttachedParagraph {
                MetadataOrigin::Attached
            } else {
                MetadataOrigin::Detached
            });
        }
        if let Some(style) = block_attribute_style(list, attributes, self.compatibility_mode) {
            self.blocks.paragraph =
                if style_overrides_block_form(self.compatibility_mode, Some(&style)) {
                    ParagraphContext::Pending
                } else {
                    ParagraphContext::None
                };
            self.blocks.pending_style = Some(style);
        }
    }

    fn valid_metadata(&self, line: &str, attributes: &DocumentAttributes<'_>) -> bool {
        let arena = Bump::new();
        let mut state = probe_state(line, attributes, self.compatibility_mode, &arena);
        document_parser::header_metadata_line_match(line, &mut state).is_ok()
    }

    // A two-line heading precedes paragraph dispatch. Its underline must not
    // open a listing/example block or leave a preceding style active.
    fn at_setext_heading(&self, line: &str, allow_equals: bool) -> bool {
        self.setext
            && self.blocks.verbatim.is_none()
            && self.blocks.table.is_none()
            && self.blocks.compound.is_empty()
            && (allow_equals || !line.starts_with('='))
            && setext::underline_level(line).is_some()
            && self
                .blocks
                .title_width
                .is_some_and(|width| setext::width_ok(width, line.len()))
    }
}
