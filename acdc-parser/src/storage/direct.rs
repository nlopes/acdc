//! Build the read tables at the same boundaries as the recursive grammar.
//! Paragraphs and list items without semantic work can leave the mutable tree early.
//! A slot in each sibling sequence remembers where the remaining nodes go
//! after IDs, references, footnotes, numbering and warnings have settled.

use std::{cell::RefCell, mem, rc::Rc};

use super::{
    BlockRow, Counts, Grid, InlineRow, Item, ItemBody, ItemDetails, Packed, Rows, TextBlock, Tree,
    index,
};
use crate::{Block, Document, Error, InlineNode, grammar::order_block_prefix_events};

/// The borrow lasts for one grammar action. No borrow spans a nested parse.
pub(crate) struct Direct<'a>(RefCell<Builder<'a>>);

struct Builder<'a> {
    packed: Packed<'a>,
    map: Rc<crate::grammar::LineMap>,
    current: Siblings<'a>,
    prefix: Vec<Block<'a>>,
    short: Option<(super::Span, Rows)>,
    grid: Option<Grid>,
    list: Option<Rows>,
    sections: usize,
    others: usize,
    text_blocks: usize,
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
            grid: None,
            list: None,
            sections: 0,
            others: 0,
            text_blocks: 0,
            has_candidates: false,
        }))
    }

    pub(crate) fn with_origins(&self, visit: impl FnOnce(&crate::grammar::Origins)) {
        if let Some(origins) = &self.0.borrow().packed.lines.origins {
            visit(origins);
        }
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

    // A row of source-backed cells can release its allocations immediately.
    // If a later row needs the full table, restore the prefix before any
    // semantic walks. Cells with document-level effects never enter this path.
    pub(crate) fn table_row(
        &self,
        rows: &mut Vec<crate::TableRow<'a>>,
        columns: &[crate::TableCell<'a>],
    ) -> bool {
        let builder = &mut *self.0.borrow_mut();
        builder.prepare_spans();
        let packed = &mut builder.packed;
        let start = packed.inlines.len();
        if let Ok(width) = u16::try_from(columns.len())
            && width > 1
            && builder.grid.is_none_or(|grid| grid.width == width)
            && packed.lines.origins.is_none()
            && start
                .checked_add(columns.len())
                .is_some_and(|end| u32::try_from(end).is_ok())
            && columns.iter().all(|cell| {
                if let Some(inline) = packed.single_cell(cell) {
                    packed.inlines.push(inline);
                    true
                } else {
                    false
                }
            })
        {
            let grid = builder.grid.get_or_insert(Grid {
                cells: Rows {
                    start: index(start),
                    len: 0,
                },
                width,
                single: true,
            });
            grid.cells.len += u32::from(width);
            return true;
        }
        packed.inlines.truncate(start);
        if let Some(grid) = builder.grid.take() {
            for row in packed
                .inlines(grid.cells)
                .chunks_exact(usize::from(grid.width))
            {
                let columns = row
                    .iter()
                    .map(|inline| packed.restore_cell(*inline))
                    .collect();
                rows.push(crate::TableRow { columns });
            }
            packed.inlines.truncate(grid.cells.start as usize);
        }
        false
    }

    // Keep a resolved prefix even if a later item needs semantic work.
    pub(crate) fn list_item(&self, item: &crate::ListItem<'a>) -> bool {
        let builder = &mut *self.0.borrow_mut();
        builder.prepare_spans();
        if !builder.packed.append_item(item) {
            return false;
        }
        let rows = builder.list.get_or_insert(Rows {
            start: index(builder.packed.items.len() - 1),
            len: 0,
        });
        rows.len += 1;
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
            text_blocks,
            has_candidates,
            ..
        } = self.0.into_inner();
        if packed.blocks.len() == others && packed.items.is_empty() && !has_candidates {
            return document.into();
        }
        packed.sections.reserve_exact(sections);
        packed.other_blocks.reserve_exact(others - text_blocks);
        packed.text_blocks.reserve_exact(text_blocks);
        packed.locations_remapped = true;
        packed.resolve(packed.root, mem::take(&mut document.blocks));
        if packed.blocks.len() == others
            && packed.items.is_empty()
            && packed.text_blocks.is_empty()
            && packed.inlines.is_empty()
            && packed.sections.is_empty()
            && packed.nested.is_empty()
        {
            document.blocks = packed.other_blocks;
            return document.into();
        }
        packed.items.shrink_to_fit();
        packed.item_details.shrink_to_fit();
        // Avoid reallocating tiny row buffers solely to trim a few bytes.
        if packed.blocks.capacity() > 4 {
            packed.blocks.shrink_to_fit();
        }
        packed.lengths.shrink_to_fit();
        packed.tokens.shrink_to_fit();
        packed.sections.shrink_to_fit();
        if packed.inlines.capacity() > 4 {
            packed.inlines.shrink_to_fit();
        }
        packed.nested.shrink_to_fit();
        packed.text_blocks.shrink_to_fit();
        packed.other_blocks.shrink_to_fit();
        packed.other_inlines.shrink_to_fit();
        packed.rich_inlines.shrink_to_fit();
        let mut tree = Tree::from(document);
        tree.install(packed);
        tree
    }
}

impl<'a> Builder<'a> {
    // Initialize locations on the first eligible block. Dense documents
    // already share their bitmap.
    fn prepare_spans(&mut self) {
        let lines = &mut self.packed.lines;
        if lines.starts.is_empty() && lines.dense.is_none() {
            lines.starts = self.map.shared_starts();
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

    fn list_items(
        &mut self,
        marker: &mut std::borrow::Cow<'a, str>,
        items: &mut Vec<crate::ListItem<'a>>,
    ) -> Option<Rows> {
        let Some(mut rows) = self.list.take() else {
            return self.packed.pack_items(items, false);
        };
        *marker = self.packed.marker(self.packed.items(rows).first()?).into();
        if !items.is_empty() {
            // Reserve the remaining sibling slots before the next list starts.
            // Their principals and child blocks stay mutable until resolution.
            if let Some(tail) = self.packed.reserve_items(items) {
                rows.len += tail.len;
            } else {
                self.packed.prepend_items(rows, items);
                self.packed.items.truncate(rows.start as usize);
                return None;
            }
        }
        Some(rows)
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
            if let crate::model::inline_body_block!(node) = &mut block {
                self.has_candidates = true;
                // A long listing may have only one inline. Keep its exact
                // position in the row instead of indexing thousands of lines
                // for it alone. A later block can still request the shared
                // line index before this slot is resolved.
                let lines = node
                    .location
                    .end
                    .line
                    .saturating_sub(node.location.start.line);
                let offsets_per_node = size_of::<InlineNode<'_>>() / size_of::<u32>();
                if self.packed.lines.origins.is_some()
                    || lines as usize <= node.body.len().saturating_mul(offsets_per_node)
                {
                    self.prepare_spans();
                }
                // Verbatim text has no labels or links for the final passes to resolve.
                if let Some(body) = self.packed.take_verbatim(&mut node.body) {
                    self.text_blocks += 1;
                    self.current
                        .rows
                        .push(BlockRow::WithBody { block: 0, body });
                    self.current.pending.push(block);
                    return;
                }
            } else if matches!(
                block,
                Block::DelimitedTable(_)
                    | Block::UnorderedList(_)
                    | Block::OrderedList(_)
                    | Block::Admonition(_)
            ) || matches!(&block, Block::Paragraph(p) if p.content.len() > 1)
                || matches!(block, crate::model::compound_block!(_))
            {
                self.prepare_spans();
                self.has_candidates = true;
            }
            if let Block::Admonition(note) = &mut block
                && let Some(body) = self.packed.take_simple_body(&mut note.blocks)
            {
                self.current
                    .rows
                    .push(BlockRow::WithBody { block: 0, body });
                self.current.pending.push(block);
                return;
            }
            if let Block::DelimitedTable(table) = &mut block
                && let Some(grid) = self
                    .grid
                    .take()
                    .or_else(|| self.packed.table_cells(&mut table.0.body.rows, false))
            {
                self.current.rows.push(BlockRow::Table { block: 0, grid });
                self.current.pending.push(block);
                return;
            }
            let items = if let Block::OrderedList(list) = &mut block {
                self.list_items(&mut list.marker, &mut list.items)
            } else if let Block::UnorderedList(list) = &mut block {
                self.list_items(&mut list.marker, &mut list.items)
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

fn ordinary_cell(cell: &crate::TableCell<'_>) -> bool {
    cell.scope.is_none()
        && cell.colspan == 1
        && cell.rowspan == 1
        && cell.halign.is_none()
        && cell.valign.is_none()
        && cell.style.is_none()
}

impl<'a> Packed<'a> {
    // A fallback inline needs the ordinary location walk. Only detach
    // an entire remapped subtree if every descendant can use the index.
    fn can_detach(&self, nodes: &[InlineNode<'_>]) -> bool {
        self.lines.origins.is_none() || nodes.iter().all(|node| {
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
        // The remaining nodes are temporary. Only trim large buffers.
        if nodes.capacity() > 4 {
            nodes.shrink_to_fit();
        }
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

    fn single_cell(&self, cell: &crate::TableCell<'a>) -> Option<InlineRow> {
        if !ordinary_cell(cell) {
            return None;
        }
        let crate::model::CellContent::Inline(node) = &cell.content else {
            return None;
        };
        self.source_inline(node)
    }

    fn append_item(&mut self, item: &crate::ListItem<'a>) -> bool {
        let start = self.inlines.len();
        if item.blocks.is_empty()
            && self.lines.origins.is_none()
            && let Some(span) = self.span(&item.location)
            && let Ok(marker_len) = u16::try_from(item.marker.len())
            && self.text(span).starts_with(item.marker.as_ref())
            && start
                .checked_add(item.principal.len())
                .is_some_and(|end| u32::try_from(end).is_ok())
            && self.items.len() < u32::MAX as usize
        {
            let tokens = self.tokens.len();
            let nodes = item.principal.inlines();
            let body = if let Some(body) = self.item_suffix(span, nodes) {
                body
            } else {
                self.tokens.truncate(tokens);
                for node in nodes {
                    let Some(row) = self.source_inline(node) else {
                        self.inlines.truncate(start);
                        return false;
                    };
                    self.inlines.push(row);
                }
                self.item_body(
                    Rows {
                        start: index(start),
                        len: index(nodes.len()),
                    },
                    Rows::default(),
                )
            };
            self.items.push(Item {
                span,
                marker_len,
                level: item.level,
                checked: item.checked,
                body,
            });
            return true;
        }
        false
    }

    fn item_body(&mut self, principal: Rows, attached: Rows) -> ItemBody {
        if attached.len == 0
            && let Ok(len) = u16::try_from(principal.len)
        {
            return ItemBody::Inlines {
                start: principal.start,
                len,
            };
        }
        // There is at most one details record per reserved item.
        let id = index(self.item_details.len());
        self.item_details.push(ItemDetails {
            principal,
            attached,
        });
        ItemBody::Extended(id)
    }

    fn item_suffix(&mut self, span: super::Span, nodes: &[InlineNode<'a>]) -> Option<ItemBody> {
        let start = nodes.first()?.location().absolute_start;
        let skip = u8::try_from(start.checked_sub(span.start as usize)?).ok()?;
        let first = self.tokens.len();
        let count = u16::try_from(nodes.len()).ok()?;
        if nodes.last()?.location().absolute_end != span.end as usize
            || skip == 0
            || u32::try_from(self.tokens.len().checked_add(nodes.len())?).is_err()
        {
            return None;
        }
        let mut at = start;
        for node in nodes {
            let source = self.source.get(at..=node.location().absolute_end)?;
            let token = super::Token::encode(node, source, at)?;
            let accepted = self.span(node.location())?;
            if let InlineNode::Formatted(f) = node {
                let [child] = f.content.inlines() else {
                    return None;
                };
                if self.span(child.location())? != accepted.inner(f.form) {
                    return None;
                }
            }
            at += source.len();
            if nodes.len() != 1 || !matches!(node, InlineNode::Plain(_)) {
                self.tokens.push(token);
            }
        }
        Some(ItemBody::Tokens {
            skip,
            start: index(first),
            len: if first == self.tokens.len() { 0 } else { count },
        })
    }

    fn restore_principal(&self, item: &Item) -> crate::Content<'a> {
        let Some(mut tokens) = self.item_tokens(item) else {
            return self
                .inlines(item.principal(self))
                .iter()
                .map(|inline| self.restore_inline(*inline))
                .collect();
        };
        std::iter::from_fn(|| tokens.pop(false))
            .map(|(span, token)| {
                self.restore_inline(if let Some((kind, form, _)) = token.format(span) {
                    InlineRow::Formatted { span, kind, form }
                } else {
                    InlineRow::Plain {
                        span,
                        escaped: false,
                    }
                })
            })
            .collect()
    }

    fn source_inline(&self, node: &InlineNode<'a>) -> Option<InlineRow> {
        let span = self.inline_span(node)?;
        #[expect(
            clippy::wildcard_enum_match_arm,
            reason = "only plain and simple formatted nodes can be restored directly"
        )]
        match node {
            InlineNode::Plain(p) => Some(InlineRow::Plain {
                span,
                escaped: p.escaped,
            }),
            InlineNode::Formatted(f) if self.simple_format(span, f.form, &f.content) => {
                Some(InlineRow::Formatted {
                    span,
                    kind: f.kind,
                    form: f.form,
                })
            }
            _ => None,
        }
    }

    fn restore_inline(&self, inline: InlineRow) -> InlineNode<'a> {
        let location = |span| crate::ast::LocationRef::indexed(&self.lines, span).into();
        let plain = |span, escaped| {
            InlineNode::Plain(crate::Plain {
                content: self.text(span).into(),
                location: location(span),
                escaped,
            })
        };
        #[expect(
            clippy::wildcard_enum_match_arm,
            reason = "only source-backed spans can reach this fallback"
        )]
        match inline {
            InlineRow::Plain { span, escaped } => plain(span, escaped),
            InlineRow::Formatted { span, kind, form } => {
                InlineNode::Formatted(crate::Formatted::new(
                    kind,
                    form,
                    vec![plain(span.inner(form), false)],
                    location(span),
                ))
            }
            #[expect(
                clippy::unreachable,
                reason = "source_inline accepts only plain and simple formatted nodes"
            )]
            _ => unreachable!("invalid source inline"),
        }
    }

    fn restore_cell(&self, inline: InlineRow) -> crate::TableCell<'a> {
        crate::TableCell::with_format(
            crate::model::CellContent::Inline(self.restore_inline(inline)),
            1,
            1,
            None,
            None,
            None,
        )
    }

    // Rectangular rows of ordinary paragraphs need no per-cell formatting,
    // scope or child vectors. Validate the entire grid before moving any cells.
    // Header, footer, nested scopes and spans keep their original representation.
    #[expect(
        clippy::indexing_slicing,
        reason = "one reserved row per validated cell"
    )]
    fn table_cells(&mut self, rows: &mut Vec<crate::TableRow<'a>>, settled: bool) -> Option<Grid> {
        use crate::model::CellContent;
        let width = rows.first()?.columns.len();
        let columns = u16::try_from(width).ok()?;
        let count = width.checked_mul(rows.len())?;
        if count < 2 || self.lines.origins.is_some() {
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
        Some(Grid {
            cells,
            width: columns,
            single: false,
        })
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
                if !ordinary_cell(cell) {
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

    // A single resolved paragraph has no references to register. Leave
    // potential block-macro warnings and source remapping to the full walks.
    fn take_simple_body(&mut self, blocks: &mut Vec<Block<'a>>) -> Option<Rows> {
        let [Block::Paragraph(p)] = blocks.as_mut_slice() else {
            return None;
        };
        if self.lines.origins.is_some() || p.source_text?.contains("::") {
            return None;
        }
        let span = self.paragraph_span(p)?;
        resolved_end(index(self.inlines.len()), p.content.inlines())?;
        let start = u32::try_from(self.blocks.len()).ok()?;
        start.checked_add(1)?;
        let body = self.push_inlines(mem::take(&mut p.content).into_inlines());
        *blocks = Vec::new();
        self.blocks.push(BlockRow::Paragraph {
            span,
            body,
            pending: false,
        });
        Some(Rows { start, len: 1 })
    }

    // Titles, attributes and source text stay with the header. When the
    // line index is absent, push_inlines keeps each node's exact location.
    fn take_body(&mut self, block: &mut Block<'a>) -> Option<Rows> {
        if let crate::model::inline_body_block!(node) = block {
            if let Some(body) = self.take_verbatim(&mut node.body) {
                return Some(body);
            }
            let inlines = node.body.inlines();
            if inlines.is_empty() || !self.fits(inlines) {
                return None;
            }
            Some(self.push_inlines(mem::take(&mut node.body).into_inlines()))
        } else if let Block::Paragraph(p) = block {
            // Keep the authored header and source when only the body can be
            // indexed, for example on a paragraph with a role or a title.
            let nodes = p.content.inlines();
            // One leaf rarely offsets the cost of a new row buffer.
            if nodes.len() < 2
                || !nodes.iter().any(|node| self.inline_span(node).is_some())
                || !self.fits(nodes)
            {
                return None;
            }
            Some(self.push_inlines(mem::take(&mut p.content).into_inlines()))
        } else {
            let children = if let crate::model::compound_block!(node) = block {
                &mut node.body
            } else if let Block::Admonition(node) = block {
                &mut node.blocks
            } else {
                return None;
            };
            let mut counts = Counts {
                inlines: index(self.inlines.len()),
                ..Counts::default()
            };
            counts.blocks(children, self)?;
            if counts.other_blocks == counts.blocks as usize {
                return None;
            }
            u32::try_from(self.blocks.len().checked_add(counts.blocks as usize)?).ok()?;
            u32::try_from(self.nested.len().checked_add(counts.nested)?).ok()?;
            Some(self.push_blocks(mem::take(children)))
        }
    }

    // Retain the list header for title, metadata and bibliography processing.
    // Detach simple principals early. For continuations and references, wait
    // until the semantic walks have visited the entire item and its children.
    fn pack_items(&mut self, items: &mut Vec<crate::ListItem<'a>>, settled: bool) -> Option<Rows> {
        if !settled && items.iter().any(|item| !item.blocks.is_empty()) {
            return None;
        }
        let rows = self.reserve_items(items)?;
        if self.fill_items(rows, items, settled) {
            Some(rows)
        } else {
            self.items.truncate(rows.start as usize);
            None
        }
    }

    fn reserve_items(&mut self, items: &[crate::ListItem<'a>]) -> Option<Rows> {
        u32::try_from(self.items.len().checked_add(items.len())?).ok()?;
        for item in items {
            let span = self.span(&item.location)?;
            u16::try_from(item.marker.len()).ok()?;
            if !self.text(span).starts_with(item.marker.as_ref()) {
                return None;
            }
        }
        let rows = Rows {
            start: index(self.items.len()),
            len: index(items.len()),
        };
        self.items.reserve(items.len());
        for item in items {
            self.items.push(Item {
                span: super::Span::validated(&item.location),
                #[expect(
                    clippy::expect_used,
                    reason = "marker length was checked before moving any items"
                )]
                marker_len: u16::try_from(item.marker.len()).expect("validated marker length"),
                level: item.level,
                checked: item.checked,
                body: ItemBody::Inlines { len: 0, start: 0 },
            });
        }
        Some(rows)
    }

    // Size both ranges before moving any siblings. Nested lists can append
    // further rows while resolving the reserved child slots.
    fn reserve_item_bodies(
        &mut self,
        items: &[crate::ListItem<'a>],
        settled: bool,
    ) -> Option<bool> {
        let mut counts = Counts {
            inlines: index(self.inlines.len()),
            ..Counts::default()
        };
        let mut blocks = 0usize;
        let mut attachments = 0;
        for item in items {
            if settled {
                counts.inlines(item.principal.inlines(), self)?;
                blocks = blocks.checked_add(item.blocks.len())?;
                attachments += usize::from(!item.blocks.is_empty());
            } else {
                if !self.can_detach(item.principal.inlines()) {
                    return None;
                }
                counts.inlines = resolved_end(counts.inlines, item.principal.inlines())?;
            }
        }
        u32::try_from(self.blocks.len().checked_add(blocks)?).ok()?;
        u32::try_from(self.nested.len().checked_add(counts.nested)?).ok()?;
        if blocks > 0 {
            self.blocks.reserve(blocks);
            self.item_details.reserve(attachments);
        }
        Some(blocks > 0)
    }

    #[expect(
        clippy::indexing_slicing,
        reason = "sibling item slots are appended before their children"
    )]
    fn fill_items(
        &mut self,
        rows: Rows,
        items: &mut Vec<crate::ListItem<'a>>,
        settled: bool,
    ) -> bool {
        let Some(has_attachments) = self.reserve_item_bodies(items, settled) else {
            return false;
        };
        let mut siblings = mem::take(items);
        for (i, item) in rows.range().zip(&mut siblings) {
            let principal = self.push_inlines(mem::take(&mut item.principal).into_inlines());
            let attached = if item.blocks.is_empty() {
                Rows::default()
            } else {
                Rows::reserve(&mut self.blocks, item.blocks.len(), BlockRow::Other(0))
            };
            self.items[i].body = self.item_body(principal, attached);
        }
        if has_attachments {
            for (i, item) in rows.range().zip(siblings) {
                if !item.blocks.is_empty() {
                    let attached = self.items[i].attached(self);
                    for (slot, block) in attached.range().zip(item.blocks) {
                        self.blocks[slot] = self.resolved_block(block);
                    }
                }
            }
        }
        true
    }

    fn prepend_items(&self, rows: Rows, items: &mut Vec<crate::ListItem<'a>>) {
        let prefix = self.items(rows).iter().map(|row| crate::ListItem {
            level: row.level,
            checked: row.checked,
            marker: self.marker(row).into(),
            location: crate::ast::LocationRef::indexed(&self.lines, row.span).into(),
            principal: self.restore_principal(row),
            blocks: Vec::new(),
        });
        items.splice(..0, prefix);
    }

    fn resolve_list(&mut self, rows: Rows, block: &mut Block<'a>) -> bool {
        let items = if let Block::OrderedList(list) = block {
            &mut list.items
        } else if let Block::UnorderedList(list) = block {
            &mut list.items
        } else {
            return false;
        };
        if items.is_empty() {
            return true;
        }
        let len = index(items.len());
        let prefix_len = rows.len - len;
        let remaining = Rows {
            start: rows.start + prefix_len,
            len,
        };
        if self.fill_items(remaining, items, true) {
            return true;
        }
        // Expanded substitutions can overflow an index even on short input.
        self.prepend_items(
            Rows {
                len: prefix_len,
                ..rows
            },
            items,
        );
        false
    }

    fn push_with_body(&mut self, header: Block<'a>, body: Rows) -> BlockRow {
        #[expect(
            clippy::wildcard_enum_match_arm,
            reason = "compound headers retain their block children"
        )]
        let text = match header {
            Block::DelimitedListing(node) => TextBlock::Listing(node),
            Block::DelimitedLiteral(node) => TextBlock::Literal(node),
            Block::DelimitedVerse(node) => TextBlock::Verse(node),
            Block::DelimitedPassthrough(node) => TextBlock::Passthrough(node),
            Block::DelimitedComment(node) => TextBlock::Comment(node),
            other => {
                let block = index(self.other_blocks.len());
                self.other_blocks.push(other);
                return BlockRow::WithBody { block, body };
            }
        };
        let header = index(self.text_blocks.len());
        self.text_blocks.push(text);
        BlockRow::Text { header, body }
    }

    pub(super) fn resolved_block(&mut self, mut block: Block<'a>) -> BlockRow {
        if let Block::Paragraph(p) = &block
            && let Some(span) = self.paragraph_span(p)
            && self.fits(p.content.inlines())
            && let Block::Paragraph(p) = block
        {
            return BlockRow::Paragraph {
                span,
                body: self.push_inlines(p.content.into_inlines()),
                pending: false,
            };
        }
        #[expect(
            clippy::wildcard_enum_match_arm,
            reason = "only marked lists have packable principals"
        )]
        let items = match &mut block {
            Block::OrderedList(list) => self.pack_items(&mut list.items, true),
            Block::UnorderedList(list) => self.pack_items(&mut list.items, true),
            _ => None,
        };
        let table = if let Block::DelimitedTable(table) = &mut block {
            self.table_cells(&mut table.0.body.rows, true)
        } else {
            None
        };
        if let Some(body) = self.take_body(&mut block) {
            return self.push_with_body(block, body);
        }
        let id = index(self.other_blocks.len());
        self.other_blocks.push(block);
        if let Some(items) = items {
            BlockRow::List { block: id, items }
        } else if let Some(grid) = table {
            BlockRow::Table { block: id, grid }
        } else {
            BlockRow::Other(id)
        }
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
                    self.push_section(section.record);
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
                (BlockRow::List { items, .. }, mut block) => {
                    let packed = self.resolve_list(items, &mut block);
                    let id = index(self.other_blocks.len());
                    self.other_blocks.push(block);
                    if packed {
                        BlockRow::List { block: id, items }
                    } else {
                        BlockRow::Other(id)
                    }
                }
                (BlockRow::WithBody { body, .. }, header) => self.push_with_body(header, body),
                (BlockRow::Table { grid, .. }, table) => {
                    let block = index(self.other_blocks.len());
                    self.other_blocks.push(table);
                    BlockRow::Table { block, grid }
                }
                (_, block) => self.resolved_block(block),
            };
        }
        debug_assert!(nodes.next().is_none());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_bodies_keep_full_ranges_when_a_short_count_would_overflow() {
        let mut store = Packed::default();
        let mut principal = Rows {
            start: 17,
            len: u32::from(u16::MAX),
        };
        let empty = Rows::default();
        assert!(matches!(
            store.item_body(principal, empty),
            ItemBody::Inlines {
                len: u16::MAX,
                start: 17
            }
        ));
        principal.len += 1;
        let item = Item {
            span: super::super::Span { start: 0, end: 99 },
            marker_len: 1,
            level: 1,
            checked: None,
            body: store.item_body(principal, empty),
        };
        assert_eq!(item.principal(&store).range(), principal.range());
        assert_eq!(item.attached(&store).range(), 0..0);
    }
}
