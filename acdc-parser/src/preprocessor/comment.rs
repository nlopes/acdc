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
    if line.contains('{') {
        state.document_attributes = Rc::new(attributes.clone());
    }
    state
}

/// A plus can attach another block to a list item, including after an
/// attached block or a blank separating a nested list from its parent.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Prose {
    #[default]
    None,
    Metadata {
        after_attachment: bool,
    },
    Paragraph,
    List,
    Description,
    AttachedParagraph,
    AfterItem,
    Continuation,
}

impl Prose {
    fn at_boundary(self) -> bool {
        matches!(
            self,
            Self::None | Self::Metadata { .. } | Self::AfterItem | Self::Continuation
        )
    }

    fn can_start_title(self, next: Self) -> bool {
        match self {
            // Description list detection precedes section dispatch only
            // when the term is the first line of the block.
            Self::None => next != Self::Description,
            Self::Metadata { .. } => true,
            Self::AfterItem => next == Self::Paragraph,
            Self::Continuation
            | Self::List
            | Self::Description
            | Self::AttachedParagraph
            | Self::Paragraph => false,
        }
    }

    fn can_continue(self) -> bool {
        matches!(
            self,
            Self::List | Self::Description | Self::AttachedParagraph | Self::AfterItem
        )
    }

    fn after_block(self) -> Self {
        if self.can_continue() || self == Self::Continuation {
            Self::AfterItem
        } else {
            Self::None
        }
    }

    fn record_content(
        &mut self,
        line: &str,
        attributes: &DocumentAttributes<'_>,
        mode: CompatibilityMode,
    ) {
        if !self.at_boundary() {
            return;
        }
        let next = Self::start(line, attributes, mode);
        *self = match (*self, next) {
            (Self::AfterItem, Self::Paragraph)
                if mode == CompatibilityMode::Asciidoctor && line.starts_with([' ', '\t']) =>
            {
                Self::List
            }
            (Self::Continuation, Self::Paragraph) => Self::AttachedParagraph,
            (Self::Continuation, Self::None) => Self::AfterItem,
            _ => next,
        };
    }

    fn start(line: &str, attributes: &DocumentAttributes<'_>, mode: CompatibilityMode) -> Self {
        if !matches!(
            line.trim_start().as_bytes().first(),
            Some(b'*' | b'.' | b'-' | b'<' | b'\'' | b'0'..=b'9')
        ) && !line.contains("::")
            && !line.contains(";;")
        {
            return Self::Paragraph;
        }
        let arena = Bump::new();
        let mut state = probe_state(line, attributes, mode, &arena);
        if document_parser::reader_block(line, &mut state).is_ok() {
            Self::None
        } else if document_parser::reader_list(line, &mut state).is_ok() {
            Self::List
        } else if document_parser::reader_description_list(line, &mut state).is_ok() {
            Self::Description
        } else {
            Self::Paragraph
        }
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
    pending_style: Option<String>,
    title_width: Option<usize>,
}

impl BlockContext {
    pub(super) fn allows_scope_entry(&self) -> bool {
        self.prose.at_boundary()
            && self.scope.is_none()
            && self.verbatim.is_none()
            && self.table.is_none()
            && self.paragraph != ParagraphContext::Active
            // A pending verbatim style in a continuation keeps the next
            // line literal, including after attached paragraph text.
            && !(self.paragraph == ParagraphContext::Pending
                && matches!(self.prose, Prose::Continuation | Prose::Metadata { after_attachment: true }))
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
                            || line == "--"
                                && self.blocks.pending_style.as_deref() == Some("comment"))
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

    /// Whether `line` is an adjacent line comment the reader drops. Pure
    /// (`&self`): the drop path must not mutate state, so a run of adjacent
    /// comments is dropped together.
    pub(super) fn drops(&self, line: &str) -> bool {
        if self.compatibility_mode == CompatibilityMode::Asciidoctor {
            return (self.blocks.table.is_some()
                || self
                    .blocks
                    .scope
                    .is_some_and(|scope| scope.body == Body::Table))
                && self.prev_attaches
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
        let Some(scope) = ReadScope::open(line, self.blocks.pending_style.as_deref()) else {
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
            prose: self.blocks.prose.after_block(),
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
        let continuation = line == "+" && self.blocks.prose.can_continue();
        let byline = matches!(self.blocks.header, Header::Byline { .. });
        if line.is_empty() {
            self.blocks.prose = self.blocks.prose.after_block();
        } else if continuation {
            self.blocks.prose = Prose::Continuation;
        } else if byline {
            self.blocks.prose = Prose::None;
        }
        if compound.is_some() && compound.as_ref() == self.blocks.compound.last() {
            self.blocks.compound.pop();
            self.blocks.pending_style = None;
            self.blocks.paragraph = ParagraphContext::None;
            self.blocks.prose = self.blocks.prose.after_block();
        } else if self.blocks.paragraph == ParagraphContext::Active {
            // Only a real paragraph or enclosing-block boundary ends code;
            // apparent metadata and delimiters within it remain literal.
            if line.is_empty() || line == "+" {
                self.blocks.paragraph = ParagraphContext::None;
            }
        } else if let Some(compound) = compound {
            self.blocks.compound.push(compound);
            self.blocks.pending_style = None;
            self.blocks.paragraph = ParagraphContext::None;
            self.blocks.prose = self.blocks.prose.after_block();
        } else if is_title_line(line, false) && self.blocks.prose != Prose::Continuation {
            if matches!(self.blocks.prose, Prose::Metadata { .. }) {
                self.blocks.prose = Prose::None;
            }
            self.blocks.pending_style = None;
            self.blocks.paragraph = ParagraphContext::None;
        } else if let Some(list) = block_attribute_line(line, attributes, self.compatibility_mode)
            && (!line.starts_with("[[") || self.valid_metadata(line, attributes))
        {
            self.record_metadata(list, attributes);
        } else if !line.is_empty()
            && !is_line_comment(line)
            && !super::attribute::is_declaration(line)
            && !line
                .strip_prefix('.')
                .is_some_and(|title| !title.is_empty() && !title.starts_with([' ', '\t', '.']))
        {
            if self.blocks.paragraph == ParagraphContext::Pending {
                self.blocks.paragraph = ParagraphContext::Active;
            }
            self.blocks.pending_style = None;
            if !continuation && !byline {
                let before = self.blocks.prose;
                self.blocks
                    .prose
                    .record_content(line, attributes, self.compatibility_mode);
                if self.setext
                    && before.can_start_title(self.blocks.prose)
                    && setext::is_title(line)
                {
                    self.blocks.title_width = Some(setext::title_width(line));
                }
            }
        }
    }

    fn record_metadata(&mut self, list: &str, attributes: &DocumentAttributes<'_>) {
        // Only an empty list of attributes interrupts a list principal.
        if matches!(
            self.blocks.prose,
            Prose::None | Prose::Paragraph | Prose::Description | Prose::AttachedParagraph
        ) || self.blocks.prose == Prose::List && list.is_empty()
        {
            self.blocks.prose = Prose::Metadata {
                after_attachment: self.blocks.prose == Prose::AttachedParagraph,
            };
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
