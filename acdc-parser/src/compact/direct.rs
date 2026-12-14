//! Build the read tables at the same boundaries as the recursive grammar.
//! Paragraphs and list items without semantic work can leave the mutable tree early.
//! A slot in each sibling sequence remembers where the remaining nodes go
//! after IDs, references, footnotes, numbering and warnings have settled.

use std::{cell::RefCell, mem};

use super::{BlockRow, Counts, Item, Packed, Rows, Tree, index};
use crate::{Block, Document, Error, InlineNode, grammar::order_block_prefix_events};

/// The borrow lasts for one grammar action. No borrow spans a nested parse.
pub(crate) struct Direct<'a>(RefCell<Builder<'a>>);

struct Builder<'a> {
    packed: Packed<'a>,
    current: Siblings<'a>,
    prefix: Vec<Block<'a>>,
    short: Option<(super::Span, Rows)>,
    sections: usize,
    others: usize,
}

#[derive(Default)]
pub(crate) struct Siblings<'a> {
    rows: Vec<BlockRow>,
    pending: Vec<Block<'a>>,
    error: Option<Error>,
}

impl<'a> Direct<'a> {
    pub(crate) fn new(source: &'a str, map: &crate::grammar::LineMap) -> Self {
        Self(RefCell::new(Builder {
            packed: Packed {
                source,
                lines: super::Lines::direct(map),
                ..Packed::default()
            },
            current: Siblings::default(),
            prefix: Vec::new(),
            short: None,
            sections: 0,
            others: 0,
        }))
    }

    pub(crate) fn prefix(&self, blocks: Vec<Block<'a>>) {
        self.0.borrow_mut().prefix = blocks;
    }

    pub(crate) fn enter(&self) -> Siblings<'a> {
        let mut builder = self.0.borrow_mut();
        let parent = mem::take(&mut builder.current);
        for block in mem::take(&mut builder.prefix) {
            builder.keep(block);
        }
        parent
    }

    // Called at the terminal action of a plain paragraph. The block action
    // consumes the range before the grammar can start another paragraph.
    pub(crate) fn short(&self, p: &crate::Paragraph<'_>, tokens: Vec<super::Token>) -> bool {
        let mut builder = self.0.borrow_mut();
        builder.packed.prepare_spans();
        let Some(span) = builder.packed.paragraph_span(p) else {
            return false;
        };
        let start = index(builder.packed.tokens.len());
        let len = index(tokens.len());
        if !tokens.is_empty() {
            if start == 0 {
                builder.packed.tokens = tokens;
            } else {
                builder.packed.tokens.extend(tokens);
            }
        }
        builder.short = Some((span, Rows { start, len }));
        true
    }

    pub(crate) fn accept(&self, result: Result<Block<'a>, Error>, warn_macros: bool) {
        let mut builder = self.0.borrow_mut();
        if builder.current.error.is_some() {
            return;
        }
        match result {
            Err(error) => builder.current.error = Some(error),
            Ok(Block::Paragraph(p)) => {
                if let Some((span, tokens)) = builder.short.take() {
                    if tokens.len == 0 {
                        builder.plain(span);
                    } else {
                        builder.current.rows.push(BlockRow::Short { span, tokens });
                    }
                } else if builder.can_store(&p, warn_macros) {
                    let row = builder.packed.paragraph(p);
                    builder.current.rows.push(row);
                } else {
                    builder.keep(Block::Paragraph(p));
                }
            }
            Ok(block) => builder.keep(block),
        }
    }

    pub(crate) fn leave(
        &self,
        parent: Siblings<'a>,
        trailing: Result<Option<Vec<Block<'a>>>, Error>,
    ) -> Result<Vec<Block<'a>>, Error> {
        let mut builder = self.0.borrow_mut();
        if let Ok(Some(blocks)) = trailing {
            for block in blocks {
                builder.keep(block);
            }
        } else if let Err(error) = trailing {
            builder.current.error.get_or_insert(error);
        }
        let siblings = mem::replace(&mut builder.current, parent);
        if let Some(error) = siblings.error {
            return Err(error);
        }
        // A section takes the last completed range immediately on acceptance.
        // The outermost sequence finishes last and becomes the document root.
        let packed = &mut builder.packed;
        packed.root = Rows {
            start: index(packed.blocks.len()),
            len: index(siblings.rows.len()),
        };
        if packed.blocks.is_empty() {
            packed.blocks = siblings.rows;
        } else {
            packed.blocks.extend(siblings.rows);
        }
        Ok(siblings.pending)
    }

    pub(crate) fn has_preamble(&self) -> bool {
        let builder = self.0.borrow();
        builder
            .packed
            .blocks(builder.packed.root)
            .iter()
            .take_while(|row| !matches!(row, BlockRow::Section { .. }))
            .any(|row| {
                matches!(
                    row,
                    BlockRow::Paragraph { .. } | BlockRow::Short { .. } | BlockRow::PlainRun { .. }
                )
            })
    }

    pub(crate) fn finish(self, mut document: Document<'a>) -> Tree<'a> {
        let Builder {
            mut packed,
            sections,
            others,
            ..
        } = self.0.into_inner();
        if packed.blocks.len() == others && packed.items.is_empty() {
            return document.into();
        }
        packed.sections.reserve_exact(sections);
        packed.other_blocks.reserve_exact(others);
        packed.resolve(packed.root, mem::take(&mut document.blocks));
        packed.items.shrink_to_fit();
        packed.blocks.shrink_to_fit();
        packed.lengths.shrink_to_fit();
        packed.tokens.shrink_to_fit();
        packed.sections.shrink_to_fit();
        packed.inlines.shrink_to_fit();
        packed.other_blocks.shrink_to_fit();
        packed.other_inlines.shrink_to_fit();
        let mut tree = Tree::from(document);
        tree.install(packed);
        tree
    }
}

impl<'a> Builder<'a> {
    fn can_store(&mut self, p: &crate::Paragraph<'_>, warn_macros: bool) -> bool {
        self.packed.prepare_spans();
        self.packed.paragraph_span(p).is_some()
            && !(warn_macros && p.source_text.is_some_and(|s| s.contains("::")))
            && resolved_end(index(self.packed.inlines.len()), p.content.inlines()).is_some()
    }

    fn plain(&mut self, span: super::Span) {
        let Ok(len) = u8::try_from(span.end - span.start + 1) else {
            self.current.rows.push(BlockRow::Short {
                span,
                tokens: Rows::default(),
            });
            return;
        };
        let start = index(self.packed.lengths.len());
        self.packed.lengths.push(len);
        if let Some(BlockRow::PlainRun {
            span: prev,
            lengths,
        }) = self.current.rows.last_mut()
            && prev.end.checked_add(3) == Some(span.start)
            && self
                .packed
                .source
                .get(prev.end as usize + 1..span.start as usize)
                == Some("\n\n")
        {
            prev.end = span.end;
            lengths.len += 1;
        } else {
            self.current.rows.push(BlockRow::PlainRun {
                span,
                lengths: Rows { start, len: 1 },
            });
        }
    }

    fn keep(&mut self, block: Block<'a>) {
        if matches!(&block, Block::Comment(c) if c.prefix_events.is_some())
            || matches!(&block,Block::DocumentAttribute(a) if !a.is_accepted())
            || block
                .metadata()
                .is_some_and(crate::BlockMetadata::has_prefix_events)
        {
            for ordered in order_block_prefix_events(vec![block]) {
                self.slot(ordered);
            }
        } else {
            self.slot(block);
        }
    }

    fn slot(&mut self, mut block: Block<'a>) {
        let row = if matches!(block, Block::Section(_)) {
            self.sections += 1;
            BlockRow::Section {
                section: 0,
                children: self.packed.root,
            }
        } else {
            self.others += 1;
            let items = if let Block::OrderedList(list) = &mut block {
                self.packed.simple_items(&mut list.items)
            } else if let Block::UnorderedList(list) = &mut block {
                self.packed.simple_items(&mut list.items)
            } else {
                None
            };
            items.map_or(BlockRow::Other(0), |items| BlockRow::List {
                block: 0,
                items,
            })
        };
        self.current.rows.push(row);
        self.current.pending.push(block);
    }
}

// These nodes neither define nor consume document-level references. Count
// them during the eligibility check so expanded substitutions fit the table
// even when their node count exceeds the number of input bytes.
pub(super) fn resolved_end(start: u32, nodes: &[InlineNode<'_>]) -> Option<u32> {
    let mut end = start.checked_add(u32::try_from(nodes.len()).ok()?)?;
    for node in nodes {
        if let InlineNode::Formatted(span) = node {
            if span.id().is_some() || span.role().is_some() {
                return None;
            }
            end = resolved_end(end, span.content.inlines())?;
        } else if !matches!(node, InlineNode::Plain(_) | InlineNode::Symbol(_)) {
            return None;
        }
    }
    Some(end)
}

impl<'a> Packed<'a> {
    fn prepare_spans(&mut self) {
        self.lines.prepare(self.source);
    }

    fn fits(&self, nodes: &[InlineNode<'_>]) -> bool {
        Counts {
            inlines: index(self.inlines.len()),
            ..Counts::default()
        }
        .inlines(nodes, self)
        .is_some()
    }

    // Retain the list header for title, metadata and bibliography processing.
    // Nested blocks, anchors and other semantic content need the complete list.
    fn simple_items(&mut self, items: &mut Vec<crate::ListItem<'a>>) -> Option<Rows> {
        self.prepare_spans();
        let mut end = index(self.inlines.len());
        for item in &*items {
            if !item.blocks.is_empty() {
                return None;
            }
            self.span(&item.location)?;
            end = resolved_end(end, item.principal.inlines())?;
        }
        let rows = Rows {
            start: index(self.items.len()),
            len: index(items.len()),
        };
        for item in mem::take(items) {
            let principal = self.push_inlines(item.principal.into_inlines());
            self.items.push(Item {
                span: super::Span {
                    start: index(item.location.absolute_start),
                    end: index(item.location.absolute_end),
                },
                marker: item.marker,
                level: item.level,
                checked: item.checked,
                principal,
            });
        }
        Some(rows)
    }

    #[expect(
        clippy::indexing_slicing,
        reason = "each range belongs to this builder and is immutable in length"
    )]
    fn resolve(&mut self, rows: Rows, pending: Vec<Block<'a>>) {
        let mut nodes = pending.into_iter();
        for i in rows.range() {
            let slot = self.blocks[i];
            if matches!(
                slot,
                BlockRow::Paragraph { .. } | BlockRow::Short { .. } | BlockRow::PlainRun { .. }
            ) {
                continue;
            }
            #[expect(
                clippy::expect_used,
                reason = "slot and block are appended together, finalization preserves block order"
            )]
            let block = nodes.next().expect("one semantic block per slot");
            self.blocks[i] = match (slot, block) {
                (BlockRow::Section { children, .. }, Block::Section(mut section)) => {
                    self.resolve(children, mem::take(&mut section.content));
                    let id = index(self.sections.len());
                    self.sections.push(*section);
                    BlockRow::Section {
                        section: id,
                        children,
                    }
                }
                (_, Block::Paragraph(p))
                    if self.paragraph_span(&p).is_some() && self.fits(p.content.inlines()) =>
                {
                    self.paragraph(p)
                }
                (BlockRow::List { items, .. }, block) => {
                    let id = index(self.other_blocks.len());
                    self.other_blocks.push(block);
                    BlockRow::List { block: id, items }
                }
                (_, block) => {
                    let id = index(self.other_blocks.len());
                    self.other_blocks.push(block);
                    BlockRow::Other(id)
                }
            };
        }
        debug_assert!(nodes.next().is_none());
    }
    fn paragraph(&mut self, p: crate::Paragraph<'a>) -> BlockRow {
        BlockRow::Paragraph {
            span: super::Span {
                start: index(p.location.absolute_start),
                end: index(p.location.absolute_end),
            },
            body: self.push_inlines(p.content.into_inlines()),
        }
    }
}
