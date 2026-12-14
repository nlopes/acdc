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
    has_candidates: bool,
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
            has_candidates: false,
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

    pub(crate) fn set_headings(&self, headings: super::Headings<'a>) {
        self.0.borrow_mut().packed.headings = headings;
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
            has_candidates,
            ..
        } = self.0.into_inner();
        if packed.blocks.len() == others && packed.items.is_empty() && !has_candidates {
            return document.into();
        }
        packed.sections.reserve_exact(sections);
        packed.other_blocks.reserve_exact(others);
        packed.resolve(packed.root, mem::take(&mut document.blocks));
        if packed.blocks.len() == others
            && packed.items.is_empty()
            && packed.inlines.is_empty()
            && packed.sections.is_empty()
            && packed.nested.is_empty()
        {
            document.blocks = packed.other_blocks;
            return document.into();
        }
        packed.items.shrink_to_fit();
        // Avoid reallocating tiny row buffers solely to trim a few bytes.
        if packed.blocks.capacity() > 4 {
            packed.blocks.shrink_to_fit();
        }
        packed.lengths.shrink_to_fit();
        packed.tokens.shrink_to_fit();
        packed.sections.shrink_to_fit();
        packed.inlines.shrink_to_fit();
        packed.nested.shrink_to_fit();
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
        let body = if resolved_end(start, nodes).is_some() && !warn && self.packed.can_detach(nodes)
        {
            // A plain formatting span occupies one row including its child.
            // Reserve siblings only and grow for genuinely nested content.
            if start == 0 {
                self.packed.inlines.reserve_exact(nodes.len());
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
            if matches!(
                block,
                Block::DelimitedTable(_) | Block::UnorderedList(_) | Block::OrderedList(_)
            ) || matches!(block, crate::model::compound_block!(_))
                || (self.others > 1 && matches!(block, crate::model::inline_body_block!(_)))
            {
                self.prepare_spans();
                self.has_candidates = true;
            }
            // Verbatim text has no labels or links for the final passes to resolve.
            // A lone listing does not pay for a separate line index.
            if self.has_candidates
                && let crate::model::inline_body_block!(node) = &mut block
                && let Some(body) = self.packed.take_verbatim(&mut node.body)
            {
                self.current
                    .rows
                    .push(BlockRow::Delimited { block: 0, body });
                self.current.pending.push(block);
                return;
            }
            if let Block::DelimitedTable(table) = &mut block
                && let Some((cells, width)) = self.packed.table_cells(&mut table.0.body.rows, false)
            {
                self.current.rows.push(BlockRow::Table {
                    block: 0,
                    cells,
                    width,
                });
                self.current.pending.push(block);
                return;
            }
            let items = if let Block::OrderedList(list) = &mut block {
                self.packed.pack_items(&mut list.items, false)
            } else if let Block::UnorderedList(list) = &mut block {
                self.packed.pack_items(&mut list.items, false)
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
                self.push_format(span, f.kind, f.form, mem::take(&mut f.content))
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

    // Rectangular rows of ordinary paragraphs need no per-cell formatting,
    // scope or child vectors. Validate the entire grid before moving any cells.
    // Header, footer, nested scopes and spans keep their original representation.
    #[expect(
        clippy::indexing_slicing,
        reason = "one reserved row per validated cell"
    )]
    fn table_cells(
        &mut self,
        rows: &mut Vec<crate::TableRow<'a>>,
        settled: bool,
    ) -> Option<(Rows, u32)> {
        use crate::model::CellContent;
        let width = rows.first()?.columns.len();
        let count = width.checked_mul(rows.len())?;
        if count < 2 || !self.lines.origins.is_empty() {
            return None;
        }
        self.check_grid(rows, width, count, settled)?;
        // Each consumed row releases its column allocation. Grow inline
        // storage as those allocations go away, avoiding two full grids at peak.
        let cells = Rows::reserve(
            &mut self.nested,
            count,
            (super::Span { start: 0, end: 0 }, Rows::default()),
        );
        for (i, cell) in cells
            .range()
            .zip(mem::take(rows).into_iter().flat_map(|row| row.columns))
        {
            let (span, body) = match cell.content {
                CellContent::Inline(node) => {
                    let span = super::Span::validated(node.location());
                    let inline = match (node, span) {
                        (InlineNode::Plain(p), span) if self.text(span) == p.content => {
                            InlineRow::Plain {
                                span,
                                escaped: p.escaped,
                            }
                        }
                        (InlineNode::Formatted(f), span)
                            if f.id().is_none() && f.role().is_none() =>
                        {
                            self.push_format(span, f.kind, f.form, f.content)
                        }
                        (other, _) => self.keep_inline(other),
                    };
                    // A nested format can append its children before the parent.
                    let body = Rows {
                        start: index(self.inlines.len()),
                        len: 1,
                    };
                    self.inlines.push(inline);
                    (span, body)
                }
                CellContent::Paragraph { content, location } => (
                    super::Span::validated(&location),
                    self.push_inlines(content.into_inlines()),
                ),
                CellContent::Blocks(mut blocks) => {
                    #[expect(
                        clippy::unreachable,
                        reason = "check_grid validates every cell before any rows are consumed"
                    )]
                    let Some(Block::Paragraph(p)) = blocks.pop() else {
                        unreachable!("validated paragraph")
                    };
                    (
                        super::Span::validated(&p.location),
                        self.push_inlines(p.content.into_inlines()),
                    )
                }
            };
            self.nested[i] = (span, body);
        }
        Some((cells, index(width)))
    }

    fn check_grid(
        &self,
        rows: &[crate::TableRow<'a>],
        width: usize,
        count: usize,
        settled: bool,
    ) -> Option<()> {
        use crate::model::CellContent;
        let mut end = index(self.inlines.len());
        for row in rows {
            if row.columns.len() != width {
                return None;
            }
            for cell in &row.columns {
                if cell.scope.is_some()
                    || cell.colspan != 1
                    || cell.rowspan != 1
                    || cell.halign.is_some()
                    || cell.valign.is_some()
                    || cell.style.is_some()
                {
                    return None;
                }
                let (location, inlines) = match &cell.content {
                    CellContent::Inline(node) => (node.location(), std::slice::from_ref(node)),
                    CellContent::Paragraph { content, location } => (location, content.inlines()),
                    CellContent::Blocks(blocks) => {
                        if !settled {
                            return None;
                        }
                        let [Block::Paragraph(p)] = blocks.as_slice() else {
                            return None;
                        };
                        if !p.metadata.is_default()
                            || p.title.is_present()
                            || p.source_text.is_some()
                        {
                            return None;
                        }
                        (&p.location, p.content.inlines())
                    }
                };
                self.span(location)?;
                end = if settled {
                    let mut counts = Counts {
                        inlines: end,
                        ..Counts::default()
                    };
                    counts.inlines(inlines, self)?;
                    counts.inlines
                } else {
                    resolved_end(end, inlines)?
                };
            }
        }
        let additional = end as usize - self.inlines.len();
        u32::try_from(
            self.nested
                .len()
                .checked_add(count)?
                .checked_add(additional)?,
        )
        .ok()?;
        Some(())
    }

    fn take_verbatim(&mut self, body: &mut crate::Content<'a>) -> Option<Rows> {
        let [InlineNode::Verbatim(text)] = body.inlines() else {
            return None;
        };
        let span = self.text_span(&text.location, &text.content)?;
        let start = u32::try_from(self.inlines.len()).ok()?;
        start.checked_add(1)?;
        *body = crate::Content::default();
        self.inlines.push(InlineRow::Verbatim { span });
        Some(Rows { start, len: 1 })
    }

    // Titles, attributes and source text stay with the header. Move only
    // resolved bodies for which the shared rows replace an allocation.
    fn delimited_body(&mut self, block: &mut Block<'a>) -> Option<Rows> {
        if let crate::model::inline_body_block!(node) = block {
            if let Some(body) = self.take_verbatim(&mut node.body) {
                return Some(body);
            }
            let inlines = node.body.inlines();
            if inlines.is_empty()
                || !self.fits(inlines)
                || !inlines
                    .iter()
                    .any(|inline| self.inline_span(inline).is_some())
            {
                return None;
            }
            Some(self.push_inlines(mem::take(&mut node.body).into_inlines()))
        } else if let crate::model::compound_block!(node) = block {
            let mut counts = Counts {
                inlines: index(self.inlines.len()),
                ..Counts::default()
            };
            counts.blocks(&node.body, self)?;
            if counts.other_blocks == counts.blocks as usize {
                return None;
            }
            u32::try_from(self.blocks.len().checked_add(counts.blocks as usize)?).ok()?;
            u32::try_from(self.nested.len().checked_add(counts.nested)?).ok()?;
            Some(self.push_blocks(mem::take(&mut node.body)))
        } else {
            None
        }
    }

    // Retain the list header for title, metadata and bibliography processing.
    // Detach simple principals early. For continuations and references, wait
    // until the semantic walks have visited the entire item and its children.
    fn pack_items(&mut self, items: &mut Vec<crate::ListItem<'a>>, settled: bool) -> Option<Rows> {
        let mut counts = Counts {
            inlines: index(self.inlines.len()),
            ..Counts::default()
        };
        let mut blocks = self.other_blocks.len();
        for item in &*items {
            let span = self.span(&item.location)?;
            u16::try_from(item.marker.len()).ok()?;
            if !self.text(span).starts_with(item.marker.as_ref()) {
                return None;
            }
            if settled {
                counts.inlines(item.principal.inlines(), self)?;
                blocks = blocks.checked_add(item.blocks.len())?;
            } else {
                if !item.blocks.is_empty() || !self.can_detach(item.principal.inlines()) {
                    return None;
                }
                counts.inlines = resolved_end(counts.inlines, item.principal.inlines())?;
            }
        }
        u32::try_from(blocks).ok()?;
        u32::try_from(self.nested.len().checked_add(counts.nested)?).ok()?;
        let rows = Rows {
            start: index(self.items.len()),
            len: index(items.len()),
        };
        for item in mem::take(items) {
            let principal = self.push_inlines(item.principal.into_inlines());
            let attached = Rows {
                start: index(self.other_blocks.len()),
                len: index(item.blocks.len()),
            };
            self.other_blocks.extend(item.blocks);
            self.items.push(Item {
                span: super::Span::validated(&item.location),
                #[expect(
                    clippy::expect_used,
                    reason = "marker length was checked before moving any items"
                )]
                marker_len: u16::try_from(item.marker.len()).expect("validated marker length"),
                attached,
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
                    self.sections.push(section.record);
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
                (BlockRow::Delimited { body, .. }, header) => {
                    let block = index(self.other_blocks.len());
                    self.other_blocks.push(header);
                    BlockRow::Delimited { block, body }
                }
                (BlockRow::Table { cells, width, .. }, table) => {
                    let block = index(self.other_blocks.len());
                    self.other_blocks.push(table);
                    BlockRow::Table {
                        block,
                        cells,
                        width,
                    }
                }
                (_, Block::DelimitedTable(mut table)) => {
                    let block = index(self.other_blocks.len());
                    let packed = self.table_cells(&mut table.0.body.rows, true);
                    self.other_blocks.push(Block::DelimitedTable(table));
                    packed.map_or(BlockRow::Other(block), |(cells, width)| BlockRow::Table {
                        block,
                        cells,
                        width,
                    })
                }
                (_, mut block) => {
                    let items = if let Block::OrderedList(list) = &mut block {
                        self.pack_items(&mut list.items, true)
                    } else if let Block::UnorderedList(list) = &mut block {
                        self.pack_items(&mut list.items, true)
                    } else {
                        None
                    };
                    let body = self.delimited_body(&mut block);
                    let id = index(self.other_blocks.len());
                    self.other_blocks.push(block);
                    if let Some(items) = items {
                        BlockRow::List { block: id, items }
                    } else if let Some(body) = body {
                        BlockRow::Delimited { block: id, body }
                    } else {
                        BlockRow::Other(id)
                    }
                }
            };
        }
        debug_assert!(nodes.next().is_none());
    }
}
