//! Build the read tables at the same boundaries as the recursive grammar.
//! Paragraphs and list items without semantic work can leave the mutable tree early.
//! A slot in each sibling sequence remembers where the remaining nodes go
//! after IDs, references, footnotes, numbering and warnings have settled.

use std::{cell::RefCell, mem, rc::Rc};

use super::{BlockRow, Counts, InlineRow, Item, Packed, Rows, Tree, index};
use crate::{Block, Document, Error, InlineNode, grammar::order_block_prefix_events};

/// The borrow lasts for one grammar action. No borrow spans a nested parse.
pub(crate) struct Direct<'a>(RefCell<Builder<'a>>);

struct Builder<'a> {
    packed: Packed<'a>,
    map: Rc<crate::grammar::LineMap>,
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
    pub(crate) fn new(
        source: &'a str,
        map: &Rc<crate::grammar::LineMap>,
        ranges: &[crate::model::SourceRange],
    ) -> Self {
        Self(RefCell::new(Builder {
            packed: Packed {
                source,
                lines: super::Lines::direct(map, ranges),
                ..Packed::default()
            },
            map: Rc::clone(map),
            current: Siblings::default(),
            prefix: Vec::new(),
            short: None,
            sections: 0,
            others: 0,
        }))
    }

    pub(crate) fn with_origins(&self, visit: impl FnOnce(&crate::grammar::Origins)) {
        visit(&self.0.borrow().packed.lines.origins);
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
        builder.prepare_spans();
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
                } else {
                    builder.accept_paragraph(p, warn_macros);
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
        // Avoid reallocating tiny row buffers solely to trim a few bytes.
        if packed.blocks.capacity() > 4 {
            packed.blocks.shrink_to_fit();
        }
        packed.lengths.shrink_to_fit();
        packed.tokens.shrink_to_fit();
        packed.sections.shrink_to_fit();
        packed.inlines.shrink_to_fit();
        packed.other_blocks.shrink_to_fit();
        packed.other_inlines.shrink_to_fit();
        packed.rich_inlines.shrink_to_fit();
        let mut tree = Tree::from(document);
        tree.install(packed);
        tree
    }
}

impl<'a> Builder<'a> {
    // Wait until an eligible block needs locations. A listing may never
    // need them, and dense documents already share their bitmap.
    fn prepare_spans(&mut self) {
        let lines = &mut self.packed.lines;
        if lines.starts.is_empty() && lines.dense.is_none() {
            lines.starts = self.map.compact_starts();
            lines.columns = super::Columns::new(self.packed.source);
        }
    }

    fn accept_paragraph(&mut self, mut p: crate::Paragraph<'a>, warn_macros: bool) {
        self.prepare_spans();
        let Some(span) = self.packed.paragraph_span(&p) else {
            return self.keep(Block::Paragraph(p));
        };
        let nodes = p.content.inlines();
        let start = index(self.packed.inlines.len());
        let warn = warn_macros && p.source_text.is_some_and(|s| s.contains("::"));
        let body = if let Some(end) = resolved_end(start, nodes)
            && !warn
            && self.packed.can_detach(nodes)
        {
            // Reserve children as well as siblings for a long formatted paragraph.
            if start == 0 {
                self.packed.inlines.reserve_exact(end as usize);
            }
            self.packed.push_inlines(p.content.into_inlines())
        } else {
            if !self.packed.fits(nodes) {
                return self.keep(Block::Paragraph(p));
            }
            let body = self.packed.stage(p.content.inlines_mut());
            if !p.content.is_empty() || warn {
                self.current.pending.push(Block::Paragraph(p));
                self.current.rows.push(BlockRow::Paragraph {
                    span,
                    body,
                    pending: true,
                });
                return;
            }
            body
        };
        self.current.rows.push(BlockRow::Paragraph {
            span,
            body,
            pending: false,
        });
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
        if let Some(BlockRow::PlainRun {
            span: prev,
            lengths,
            width,
        }) = self.current.rows.last_mut()
            && prev.end.checked_add(3) == Some(span.start)
            && self
                .packed
                .source
                .get(prev.end as usize + 1..span.start as usize)
                == Some("\n\n")
        {
            // Equal-width paragraphs need only a count. Materialize
            // individual widths once, on the first change in the run.
            if let Some(first) = *width
                && len != first.get()
            {
                self.packed
                    .lengths
                    .resize(start as usize + lengths.len as usize, first.get());
                *width = None;
            }
            if width.is_none() {
                self.packed.lengths.push(len);
            }
            prev.end = span.end;
            lengths.len += 1;
        } else {
            self.current.rows.push(BlockRow::PlainRun {
                span,
                lengths: Rows { start, len: 1 },
                width: std::num::NonZeroU8::new(len),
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
                self.prepare_spans();
                self.packed.simple_items(&mut list.items)
            } else if let Block::UnorderedList(list) = &mut block {
                self.prepare_spans();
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
        } else if !matches!(node, InlineNode::Plain(_) | InlineNode::Symbol(_))
            && !resolved_leaf(node)
        {
            return None;
        }
    }
    Some(end)
}

// These leaves have neither an ID to register nor label content to
// resolve. Source remapping still requires can_detach() to succeed.
fn resolved_leaf(node: &InlineNode<'_>) -> bool {
    matches!(
        node,
        InlineNode::Autolink(_)
            | InlineNode::Passthrough(_)
            | InlineNode::LineBreak(_)
            | InlineNode::CharacterReference(_)
            | InlineNode::StandaloneCurvedApostrophe(_)
    ) || matches!(node, InlineNode::UrlMacro(url) if url.metadata.id.is_none() && url.text.is_empty() && url.tooltip.is_none())
        || matches!(node, InlineNode::Mailto(mail) if mail.metadata.id.is_none() && mail.text.is_empty() && mail.tooltip.is_none())
        || matches!(node, InlineNode::Raw(raw) if raw.metadata.is_none())
}

impl<'a> Packed<'a> {
    // A fallback inline needs the ordinary location walk. Only detach
    // an entire remapped subtree if every descendant can use the index.
    fn can_detach(&self, nodes: &[InlineNode<'_>]) -> bool {
        self.lines.origins.is_empty() || nodes.iter().all(|node| {
            self.inline_span(node).is_some()
                && !matches!(node,InlineNode::Formatted(f) if !self.can_detach(f.content.inlines()))
        })
    }

    fn fits(&self, nodes: &[InlineNode<'_>]) -> bool {
        Counts {
            inlines: index(self.inlines.len()),
            ..Counts::default()
        }
        .inlines(nodes, self)
        .is_some()
    }

    // Reserve the final sibling range now. Ordinary text and formatting
    // enter it immediately, even next to an anchor, xref or footnote. The
    // semantic passes see just the remaining nodes, in their original order.
    #[expect(
        clippy::indexing_slicing,
        reason = "one reserved row for each original sibling"
    )]
    fn stage(&mut self, nodes: &mut Vec<InlineNode<'a>>) -> Rows {
        let body = Rows::reserve(&mut self.inlines, nodes.len(), InlineRow::Other(0));
        let mut i = body.start as usize;
        nodes.retain_mut(|node| {
            let at = i;
            i += 1;
            let Some(span) = self.inline_span(node) else {
                return true;
            };
            self.inlines[at] = if let InlineNode::Plain(p) = node {
                InlineRow::Plain {
                    span,
                    escaped: p.escaped,
                }
            } else if let InlineNode::Symbol(s) = node {
                InlineRow::Symbol { span, kind: s.kind }
            } else if let InlineNode::Formatted(f) = node
                && resolved_end(0, f.content.inlines()).is_some()
                && self.can_detach(f.content.inlines())
            {
                InlineRow::Formatted {
                    span,
                    kind: f.kind,
                    form: f.form,
                    body: self.push_inlines(mem::take(&mut f.content).into_inlines()),
                }
            } else {
                return true;
            };
            false
        });
        nodes.shrink_to_fit();
        body
    }

    // Only the top-level slots left open by stage() need patching. The
    // finalization passes change node values but preserve sibling order.
    #[expect(clippy::indexing_slicing, reason = "body is a reserved sibling range")]
    fn resolve_inlines(&mut self, body: Rows, nodes: Vec<InlineNode<'a>>) {
        let mut pending = nodes.into_iter();
        for i in body.range() {
            if matches!(self.inlines[i], InlineRow::Other(_)) {
                #[expect(clippy::expect_used, reason = "each open slot retained one node")]
                let node = pending.next().expect("unresolved inline");
                self.inlines[i] = self.keep_inline(node);
            }
        }
        debug_assert!(pending.next().is_none());
    }

    // Retain the list header for title, metadata and bibliography processing.
    // Nested blocks, anchors and other semantic content need the complete list.
    fn simple_items(&mut self, items: &mut Vec<crate::ListItem<'a>>) -> Option<Rows> {
        let mut end = index(self.inlines.len());
        for item in &*items {
            if !item.blocks.is_empty() || !self.can_detach(item.principal.inlines()) {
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
                BlockRow::Paragraph { pending: false, .. }
                    | BlockRow::Short { .. }
                    | BlockRow::PlainRun { .. }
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
                (BlockRow::Paragraph { span, body, .. }, Block::Paragraph(p)) => {
                    self.resolve_inlines(body, p.content.into_inlines());
                    BlockRow::Paragraph {
                        span,
                        body,
                        pending: false,
                    }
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
}
