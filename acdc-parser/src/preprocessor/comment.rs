//! Comment context tracking for the preprocessor.
//!
//! Comment blocks bypass preprocessing on both paths. Verbatim and raw
//! blocks keep slash lines literal while still processing directives.
//! Asciidoctor mode extends this rule to explicitly styled verbatim paragraphs.
//! Tables are buffered before their cell styles are parsed, so their slash
//! lines do not start comment blocks during outer preprocessing.
//!
//! asciidoctor's reader removes `//` line comments. A comment sitting directly
//! against preceding block content (no blank line) would otherwise be absorbed
//! into that paragraph's text, so it is dropped to match. A comment that stands
//! alone (preceded by a blank line, a title, a `+` continuation marker, or
//! another comment) is preserved so the grammar can model it as a `Comment`
//! block. With Setext titles enabled, the underline beneath a two-line title is
//! a heading boundary too. Comments inside verbatim blocks are preserved
//! verbatim. Include tag selection runs before this scan.
//!
//! [`CommentScanner`] holds the open comment/verbatim block and the preceding
//! line context. It is shared by the two callers so the rule lives
//! in one place: [`super::Preprocessor::process_inner`] actually drops the
//! comments while rebuilding the text, and
//! [`super::Preprocessor::try_pass_through`] replays the same decision to detect
//! whether that rebuild would change anything (and so can be skipped).

use std::rc::Rc;

use super::{
    Preprocessor, PreprocessorState, attribute, normalized_lines, tag::extract_tag_directive,
};
use crate::{
    CompatibilityMode, DocumentAttributes, Error, Options,
    grammar::{
        attributes::indented_style, block_attribute_line, block_attribute_style,
        helpers::title_looks_like_description_list, style_overrides_block_form,
    },
};

/// A `//`-prefixed line comment, but not `///` (literal text) or `////` (a
/// block-comment delimiter). Un-trimmed on purpose: an indented `  //` is a
/// literal/indented line, not a comment.
fn is_line_comment(line: &str) -> bool {
    line.starts_with("//") && !line.starts_with("///")
}

/// A Setext underline: a uniform run of a single Setext underline character
/// (`=`, `-`, `~`, `^`, `+`). The char set comes from
/// [`crate::grammar::setext::char_to_level`].
fn is_setext_underline(line: &str) -> bool {
    let mut chars = line.chars();
    match chars.next() {
        Some(first) => {
            crate::grammar::setext::char_to_level(first).is_some() && chars.all(|c| c == first)
        }
        None => false,
    }
}

fn is_atx_title(line: &str) -> bool {
    let rest = line.trim_start_matches(['=', '#']);
    rest.len() < line.len() && rest.starts_with(' ')
}

/// Whether the previous emitted line is paragraph-ish content that a following
/// adjacent line comment would be absorbed into — the inverse of the boundary
/// set (blank line / line comment / lone `+` continuation marker / title).
fn is_attaching_content(line: &str) -> bool {
    // Every boundary starts with punctuation or whitespace, or is empty.
    if line
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphanumeric)
    {
        return true;
    }
    let trimmed = line.trim();
    !matches!(trimmed, "" | "+") && !is_line_comment(line) && !is_atx_title(line)
}

// Valid delimiters use one leading byte and a uniform remainder. Keeping their
// byte and length lets block context cross include buffers without borrowing them.
fn delimiter_key(line: &str) -> Option<(u8, usize)> {
    line.bytes().next().map(|byte| (byte, line.len()))
}

fn is_table_delimiter(line: &str) -> bool {
    let mut bytes = line.bytes();
    line.len() >= 4
        && matches!(bytes.next(), Some(b'|' | b'!' | b',' | b':'))
        && bytes.all(|byte| byte == b'=')
}

fn is_comment_delimiter(line: &str) -> bool {
    line.len() >= 4 && line.bytes().all(|byte| byte == b'/')
}

fn is_single_line_block(line: &str) -> bool {
    matches!(line, "'''" | "---" | "- - -" | "***" | "* * *")
        || line.starts_with("<<<") && line.bytes().all(|byte| byte == b'<')
        || line.ends_with(']')
            && line
                .split_once("::")
                .is_some_and(|(name, _)| matches!(name, "image" | "audio" | "video" | "toc"))
}

// After the author, only a revision can occupy another header text line.
fn is_revision(line: &str, attributes: &DocumentAttributes<'_>) -> bool {
    let text = attributes.substitute_attributes(line.trim());
    let text = text.strip_prefix('v').unwrap_or(&text);
    let (version, _) = text.split_once(": ").unwrap_or((text, ""));
    let number = version
        .split_once(", ")
        .map_or(version, |(number, _)| number);
    number
        .split('.')
        .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
}

// Ordered and unordered items consume attribute lines as principal text.
// Description and callout items stop before those lines.
fn starts_list_item(line: &str) -> bool {
    let line = line.trim_start_matches([' ', '\t']);
    let rest = match line.as_bytes().first() {
        Some(b'*') => line.trim_start_matches('*'),
        Some(b'-') => &line[1..],
        Some(b'.' | b'0'..=b'9') => {
            let marker = line.trim_start_matches(|c: char| c.is_ascii_digit());
            if !marker.starts_with('.') {
                return false;
            }
            marker.trim_start_matches('.')
        }
        _ => return false,
    };
    rest.starts_with([' ', '\t'])
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum ParagraphContext {
    #[default]
    None,
    AfterTitle,
    AfterAuthor,
    Ordinary,
    ListItem,
    Pending,
    Active,
    Indented,
}

/// Block and paragraph boundaries shared across include buffers.
#[derive(Debug, Default, Clone)]
pub(super) struct BlockContext {
    /// The open verbatim/raw block delimiter, or `None` when outside one
    /// (so "inside a verbatim block" is `verbatim.is_some()`).
    verbatim: Option<(u8, usize)>,
    table: Option<(u8, usize)>,
    block_comment: Option<(u8, usize)>,
    compound: Vec<(u8, usize)>,
    paragraph: ParagraphContext,
    /// An include can start with a comment adjacent to the caller's text.
    prev_attaches: bool,
    style_attributes: Option<Rc<DocumentAttributes<'static>>>,
    pending_style: Option<String>,
    title_width: Option<usize>,
}

impl BlockContext {
    fn allows_attribute_entries(&self) -> bool {
        self.verbatim.is_none()
            && self.table.is_none()
            && !matches!(
                self.paragraph,
                ParagraphContext::Active | ParagraphContext::Indented
            )
    }

    pub(super) fn allows_scope_entry(&self) -> bool {
        self.allows_attribute_entries()
            && !matches!(
                self.paragraph,
                ParagraphContext::Ordinary | ParagraphContext::ListItem
            )
    }
}

/// Running block and line context for the comment rules in the module docs.
pub(super) struct CommentScanner {
    blocks: BlockContext,
    /// Whether Setext titles are active, so their underlines count as a heading
    /// boundary (see [`crate::grammar::setext::is_enabled`]).
    setext: bool,
    compatibility_mode: CompatibilityMode,
}

impl CommentScanner {
    /// Attribute declarations are inactive in raw blocks and styled verbatim
    /// paragraphs. Include and conditional directives still apply there.
    pub(super) fn allows_attribute_entries(&self) -> bool {
        self.blocks.allows_attribute_entries()
    }

    pub(super) fn allows_style_entry(&self) -> bool {
        self.blocks.allows_scope_entry()
    }

    pub(super) fn style_attributes_mut(&mut self) -> Option<&mut DocumentAttributes<'static>> {
        self.blocks.style_attributes.as_mut().map(Rc::make_mut)
    }

    /// Conditionals see reader assignments even in paragraph text. Only split
    /// the style view from the reader when their first assignments differ.
    pub(super) fn read_attribute(
        &mut self,
        options: &mut Options,
        line: &str,
    ) -> Result<(), Error> {
        let mode = self.compatibility_mode;
        let Some(declaration) = attribute::declaration(line, mode) else {
            return Ok(());
        };
        if !self.allows_style_entry() {
            self.blocks
                .style_attributes
                .get_or_insert_with(|| Rc::new(options.document_attributes.clone()));
        } else if let Some(styles) = self.style_attributes_mut() {
            attribute::apply_declaration(&declaration, styles, mode)?;
        }
        attribute::apply_declaration(&declaration, &mut options.document_attributes, mode)
    }

    pub(super) fn new(
        setext: bool,
        mut blocks: BlockContext,
        compatibility_mode: CompatibilityMode,
    ) -> Self {
        // Draft treats a leading comment in an include as a standalone line.
        if compatibility_mode == CompatibilityMode::Draft {
            blocks.prev_attaches = false;
        }
        Self {
            blocks,
            setext,
            compatibility_mode,
        }
    }

    /// Recognize delimiters that imply verbatim content on their own.
    /// The caller must still emit and [`record`](Self::record) the line.
    /// Open and quote blocks depend on their style, which `record` handles.
    pub(super) fn at_verbatim_delimiter(&mut self, line: &str) -> bool {
        if self.blocks.table.is_some()
            || self.blocks.paragraph == ParagraphContext::Active
            || self.at_setext_heading(line)
        {
            return false;
        }
        match Preprocessor::is_verbatim_delimiter(line).and_then(delimiter_key) {
            Some(delimiter) if self.blocks.verbatim == Some(delimiter) => {
                self.blocks.verbatim = None;
                true
            }
            Some(delimiter) if self.blocks.verbatim.is_none() => {
                self.blocks.verbatim = Some(delimiter);
                true
            }
            Some(_) => true,
            None => false,
        }
    }

    /// Track the outer table fence without interpreting its cell contents.
    /// `AsciiDoc` cell comments are handled when the buffered cells are parsed.
    pub(super) fn at_table_delimiter(&mut self, line: &str) -> bool {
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
        if is_table_delimiter(line) {
            self.blocks.table = delimiter_key(line);
            return true;
        }
        false
    }

    /// Comment contents bypass preprocessing, unlike listing and passthrough
    /// contents, where include and conditional directives still apply.
    pub(super) fn preserves_comment_line(&mut self, line: &str) -> bool {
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
            && (is_comment_delimiter(line)
                || line == "--"
                    && self.blocks.pending_style.as_deref() == Some("comment")
                    && self.blocks.compound.last() != Some(&(b'-', 2)))
        {
            self.blocks.block_comment = delimiter_key(line);
            if line == "--" {
                self.blocks.compound.push((b'-', 2));
            }
            return true;
        }
        false
    }

    pub(super) fn block_context(&self) -> BlockContext {
        self.blocks.clone()
    }

    pub(super) fn record_preprocessed(&mut self, blocks: BlockContext) {
        self.blocks = blocks;
    }

    /// Includes share block boundaries with their caller, even when a fence is
    /// opened or closed in a different source file.
    pub(super) fn record_expansion(&mut self, text: &str, attributes: &DocumentAttributes<'_>) {
        for line in normalized_lines(text) {
            if !self.preserves_comment_line(line) && !self.at_table_delimiter(line) {
                self.at_verbatim_delimiter(line);
            }
            self.record(line, attributes);
        }
    }

    pub(super) fn drops(&self, line: &str) -> bool {
        if self.blocks.verbatim.is_some()
            || !is_line_comment(line)
            || matches!(
                self.blocks.paragraph,
                ParagraphContext::Active | ParagraphContext::Indented
            )
        {
            return false;
        }
        self.blocks.prev_attaches
            || self.blocks.paragraph == ParagraphContext::Pending
            || matches!(
                self.blocks.paragraph,
                ParagraphContext::Ordinary | ParagraphContext::ListItem
            ) && extract_tag_directive(line).is_some()
    }

    // Keep consecutive comments attached to the same paragraph, but prevent
    // the next line from underlining the text before them.
    pub(super) fn drop_comment(&mut self, out: &mut PreprocessorState<'_>) {
        self.blocks.title_width = None;
        if self.setext && out.comment_breaks.last() != Some(&out.byte_offset) {
            out.comment_breaks.push(out.byte_offset);
        }
    }

    /// Record an emitted `line` so the next decision sees the correct context.
    pub(super) fn record(&mut self, line: &str, attributes: &DocumentAttributes<'_>) {
        let heading = self.at_setext_heading(line);
        let first_content = matches!(
            self.blocks.paragraph,
            ParagraphContext::None | ParagraphContext::Pending
        );
        self.blocks.title_width = (self.setext
            && first_content
            && crate::grammar::setext::is_title(line)
            && !line.starts_with(['[', ':', '.', '/', '=', '#'])
            && !title_looks_like_description_list(line))
        .then(|| line.trim().chars().count());
        self.blocks.prev_attaches = !heading && is_attaching_content(line);
        let compound = delimiter_key(line).filter(|&(byte, length)| {
            (matches!(byte, b'=' | b'*' | b'_' | b'~') && length >= 4
                || byte == b'-' && length == 2)
                && line.bytes().all(|character| character == byte)
        });
        // The grammar slices each compound block at its exact closing fence
        // before parsing the children. An unfinished child ends there too.
        let closing = compound.and_then(|delimiter| {
            self.blocks
                .compound
                .iter()
                .rposition(|&open| open == delimiter)
        });
        if self.blocks.verbatim.is_some() && closing.is_none()
            || self.blocks.table.is_some()
            || self.blocks.block_comment.is_some()
        {
            self.blocks.paragraph = ParagraphContext::None;
            self.blocks.pending_style = None;
            return;
        }

        if heading {
            self.blocks.pending_style = None;
            self.blocks.paragraph = if line.starts_with('=') {
                ParagraphContext::AfterTitle
            } else {
                ParagraphContext::None
            };
            self.blocks.title_width = None;
            return;
        }
        if let Some(index) = closing {
            self.blocks.compound.truncate(index);
            self.blocks.verbatim = None;
            self.blocks.pending_style = None;
            self.blocks.paragraph = ParagraphContext::None;
        } else if self.blocks.paragraph == ParagraphContext::Active {
            // Only a real paragraph or enclosing-block boundary ends code;
            // apparent metadata and delimiters within it remain literal.
            if line.is_empty() || line == "+" {
                self.blocks.paragraph = ParagraphContext::None;
            }
        } else if let Some(compound) = compound {
            self.blocks.compound.push(compound);
            let style = self.blocks.pending_style.as_deref();
            let verbatim = match compound.0 {
                b'-' | b'~' => matches!(
                    style,
                    Some("source" | "listing" | "literal" | "verse" | "pass")
                ),
                b'_' => style == Some("verse"),
                _ => false,
            };
            if verbatim {
                self.blocks.verbatim = Some(compound);
            }
            self.blocks.pending_style = None;
            self.blocks.paragraph = ParagraphContext::None;
        } else if Preprocessor::is_verbatim_delimiter(line).is_some()
            || is_table_delimiter(line)
            || is_comment_delimiter(line)
        {
            self.blocks.pending_style = None;
            self.blocks.paragraph = ParagraphContext::None;
        } else {
            self.record_paragraph(line, attributes);
        }
    }

    fn record_paragraph(&mut self, line: &str, attributes: &DocumentAttributes<'_>) {
        let attributes = self
            .blocks
            .style_attributes
            .as_deref()
            .unwrap_or(attributes);
        if self.blocks.paragraph == ParagraphContext::ListItem {
            if matches!(line, "" | "+" | "[]") {
                self.blocks.paragraph = ParagraphContext::None;
            }
        } else if is_atx_title(line)
            && !matches!(
                self.blocks.paragraph,
                ParagraphContext::Ordinary | ParagraphContext::Indented
            )
        {
            self.blocks.pending_style = None;
            self.blocks.paragraph = if line.starts_with("= ") || line.starts_with("# ") {
                ParagraphContext::AfterTitle
            } else {
                ParagraphContext::None
            };
        } else if let Some(list) = block_attribute_line(line, attributes, self.compatibility_mode) {
            if self.blocks.paragraph != ParagraphContext::Pending {
                self.blocks.paragraph = ParagraphContext::None;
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
        } else if !line.is_empty()
            && !is_line_comment(line)
            && !attribute::is_declaration(line, self.compatibility_mode)
            && !line
                .strip_prefix('.')
                .is_some_and(|title| !title.is_empty() && !title.starts_with([' ', '\t', '.']))
        {
            let style = self.blocks.pending_style.take();
            if self.blocks.paragraph == ParagraphContext::Pending {
                self.blocks.paragraph = ParagraphContext::Active;
            } else if self.blocks.paragraph == ParagraphContext::AfterTitle {
                self.blocks.paragraph = ParagraphContext::AfterAuthor;
            } else if line == "+"
                || self.blocks.paragraph == ParagraphContext::AfterAuthor
                    && is_revision(line, attributes)
            {
                self.blocks.paragraph = ParagraphContext::None;
            } else if !matches!(
                self.blocks.paragraph,
                ParagraphContext::Ordinary | ParagraphContext::Indented
            ) {
                self.blocks.paragraph = if is_single_line_block(line) {
                    ParagraphContext::None
                } else if starts_list_item(line) {
                    ParagraphContext::ListItem
                } else if line.starts_with([' ', '\t'])
                    && indented_style(self.compatibility_mode, style.as_deref()).is_none()
                    && !title_looks_like_description_list(line)
                {
                    ParagraphContext::Indented
                } else {
                    ParagraphContext::Ordinary
                };
            }
        } else if line.is_empty() && self.blocks.paragraph != ParagraphContext::Pending {
            self.blocks.paragraph = ParagraphContext::None;
        }
    }

    // A two-line heading precedes paragraph dispatch. Its underline must not
    // open a listing/example block or leave a preceding style active.
    fn at_setext_heading(&self, line: &str) -> bool {
        self.setext
            && self.blocks.verbatim.is_none()
            && self.blocks.table.is_none()
            && self.blocks.compound.is_empty()
            && (self.blocks.paragraph != ParagraphContext::Active || !line.starts_with('='))
            && is_setext_underline(line)
            && self
                .blocks
                .title_width
                .is_some_and(|width| crate::grammar::setext::width_ok(width, line.chars().count()))
    }
}
