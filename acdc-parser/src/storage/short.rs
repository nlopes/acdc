//! Dense runs use one byte per token. A token records the exact width the
//! grammar consumed, so reads can walk either way without parsing delimiters.
//! Plain text covers 1..=128 bytes. The other half holds four formatting
//! kinds, two delimiter widths, and 1..=16 bytes of plain content.

use super::{BlockRow, RowStore, Rows, Span};
use crate::{FormatKind, FormattingForm, InlineNode};

#[derive(Clone, Copy, Debug)]
pub(crate) struct Token(u8);

impl Token {
    pub(crate) fn plain(width: usize) -> Option<Self> {
        let code = u8::try_from(width.checked_sub(1)?).ok()?;
        (code < 128).then_some(Self(code))
    }

    pub(crate) fn formatted(kind: FormatKind, double: bool, body_len: usize) -> Option<Self> {
        let kind = match kind {
            FormatKind::Bold => 0,
            FormatKind::Italic => 1,
            FormatKind::Monospace => 2,
            FormatKind::Highlight => 3,
            FormatKind::Subscript
            | FormatKind::Superscript
            | FormatKind::SingleQuoted
            | FormatKind::DoubleQuoted => return None,
        };
        let code = u8::try_from(body_len.checked_sub(1)?).ok()?;
        (code < 16).then_some(Self(128 | kind << 5 | u8::from(double) << 4 | code))
    }

    pub(crate) fn encode(node: &InlineNode<'_>, source: &str, start: usize) -> Option<Self> {
        let loc = node.location();
        if loc.absolute_start != start || loc.absolute_end.checked_add(1)? != start + source.len() {
            return None;
        }
        let plain = |node: &InlineNode<'_>, text: &str| matches!(node, InlineNode::Plain(p) if !p.escaped && p.content == text);
        if plain(node, source) {
            return Self::plain(source.len());
        }
        let InlineNode::Formatted(f) = node else {
            return None;
        };
        if f.id().is_some() || f.role().is_some() {
            return None;
        }
        let double = f.form == FormattingForm::Unconstrained;
        let width = 1 + usize::from(double);
        let body = source.get(width..source.len().checked_sub(width)?)?;
        let [child] = f.content.inlines() else {
            return None;
        };
        if !(1..=16).contains(&body.len())
            || !plain(child, body)
            || child.location().absolute_start != start + width
            || child.location().absolute_end + 1 != start + width + body.len()
        {
            return None;
        }
        Self::formatted(f.kind, double, body.len())
    }

    fn width(self) -> u32 {
        if self.0 < 128 {
            u32::from(self.0) + 1
        } else {
            u32::from(self.0 & 15) + 3 + 2 * u32::from((self.0 >> 4) & 1)
        }
    }

    pub(crate) fn format(self, span: Span) -> Option<(FormatKind, FormattingForm, Span)> {
        if self.0 < 128 {
            return None;
        }
        let kind = match (self.0 >> 5) & 3 {
            0 => FormatKind::Bold,
            1 => FormatKind::Italic,
            2 => FormatKind::Monospace,
            _ => FormatKind::Highlight,
        };
        let (form, width) = if self.0 & 16 == 0 {
            (FormattingForm::Constrained, 1)
        } else {
            (FormattingForm::Unconstrained, 2)
        };
        Some((
            kind,
            form,
            Span {
                start: span.start + width,
                end: span.end - width,
            },
        ))
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Tokens<'doc> {
    pub(crate) store: &'doc RowStore<'doc>,
    start: u32,
    end_exclusive: u32,
    rows: Rows,
}

impl<'doc> Tokens<'doc> {
    pub(crate) fn new(store: &'doc RowStore<'doc>, span: Span, rows: Rows) -> Self {
        Self {
            store,
            start: span.start,
            end_exclusive: span.end + 1,
            rows,
        }
    }

    pub(crate) fn plain(store: &'doc RowStore<'doc>, span: Span) -> Self {
        Self::new(store, span, Rows::default())
    }

    pub(crate) fn len(self) -> usize {
        if self.rows.len == 0 {
            usize::from(self.start < self.end_exclusive)
        } else {
            self.rows.len as usize
        }
    }

    // A single literal (including a span's child) needs no token storage.
    #[inline]
    pub(crate) fn pop(&mut self, back: bool) -> Option<(Span, Token)> {
        if self.start == self.end_exclusive {
            return None;
        }
        if self.rows.len == 0 {
            let span = Span {
                start: self.start,
                end: self.end_exclusive - 1,
            };
            self.start = self.end_exclusive;
            return Some((span, Token(0)));
        }
        self.rows.len -= 1;
        if back {
            let token = *self
                .store
                .tokens
                .get((self.rows.start + self.rows.len) as usize)?;
            let end = self.end_exclusive - 1;
            self.end_exclusive -= token.width();
            Some((
                Span {
                    start: self.end_exclusive,
                    end,
                },
                token,
            ))
        } else {
            let token = *self.store.tokens.get(self.rows.start as usize)?;
            self.rows.start += 1;
            let start = self.start;
            self.start += token.width();
            Some((
                Span {
                    start,
                    end: self.start - 1,
                },
                token,
            ))
        }
    }
}

/// A run shares its initial offset. Each remaining length accounts for one
/// paragraph followed by exactly two newlines, except the final paragraph.
#[derive(Debug)]
pub(crate) struct BlockRows<'doc> {
    rows: std::slice::Iter<'doc, BlockRow>,
    lengths: Rows,
    width: Option<std::num::NonZeroU8>,
    start: u32,
}

impl<'doc> BlockRows<'doc> {
    pub(crate) fn new(store: &'doc RowStore<'doc>, rows: Rows) -> Self {
        Self {
            rows: store.blocks(rows).iter(),
            lengths: Rows::default(),
            width: None,
            start: 0,
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.rows.len() == 0 && self.lengths.len == 0
    }

    pub(crate) fn lower_bound(&self) -> usize {
        self.rows.len() + self.lengths.len as usize
    }

    #[expect(
        clippy::indexing_slicing,
        reason = "paragraph lengths are assigned at insertion"
    )]
    #[inline]
    pub(crate) fn next(&mut self, store: &'doc RowStore<'doc>) -> Option<BlockRow> {
        if self.lengths.len == 0 {
            let row = *self.rows.next()?;
            let BlockRow::PlainRun {
                span,
                lengths,
                width,
            } = row
            else {
                return Some(row);
            };
            self.start = span.start;
            self.lengths = lengths;
            self.width = width;
        }
        let len = if let Some(width) = self.width {
            width.get()
        } else {
            let len = store.lengths[self.lengths.start as usize];
            self.lengths.start += 1;
            len
        };
        self.lengths.len -= 1;
        let span = Span {
            start: self.start,
            end: self.start + u32::from(len) - 1,
        };
        if self.lengths.len > 0 {
            self.start = span.end + 3;
        }
        // The returned row describes just one literal. Its length is in the span.
        Some(BlockRow::PlainRun {
            span,
            lengths: Rows::default(),
            width: None,
        })
    }
}
