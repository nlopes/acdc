//! Conversion can replace inlines but cannot insert, reorder or remove blocks.
//! Leave independent blocks in the original document. Expand and repair the
//! others in document order, then merge the two sequences on every read.
//! For a paragraph with only direct macros, keep the same source rows and
//! record just the replacement inlines. Generated siblings can share a
//! location, so both lookups use positions in the sequence.

use std::mem;

use serde::{Serialize, Serializer};

use super::{
    BlockKind, BlockRef, DocumentRef, ParagraphRef, ParagraphSource, SectionBody, SectionRef,
    StoredBlock,
};
use crate::{
    Block, BlockMetadata, Caption, Document, InlineNode, Section,
    ast::{ContentRef, InlineRef},
    extensions::RetainedInline,
    storage::{BlockRow, Body, InlineRow, RowStore, Rows, Span, TextBlock},
};

#[derive(Debug)]
pub(crate) struct PreparedBody<'a> {
    pub(crate) source: &'a Body<'a>,
    layout: Layout<'a>,
    blocks: Vec<Block<'a>>,
}

impl PreparedBody<'_> {
    pub(super) fn entries(&self) -> Entries<'_> {
        self.layout.entries(&self.blocks)
    }
}

#[derive(Clone, Copy, Debug)]
enum Source<'a> {
    Nodes(&'a [Block<'a>]),
    Rows(&'a RowStore<'a>, &'a [BlockRow]),
}

#[derive(Debug)]
pub(crate) struct Layout<'a> {
    source: Source<'a>,
    // A slot maps a source position to a shared paragraph or the next
    // editable block. A section can have its own layout for its children.
    slots: Vec<(usize, Option<Box<Slot<'a>>>)>,
}

#[derive(Debug)]
pub(crate) enum Slot<'a> {
    Section(Layout<'a>),
    Paragraph(PreparedParagraph<'a>),
}

impl<'a> Layout<'a> {
    pub(crate) fn slots_mut(&mut self) -> impl Iterator<Item = Option<&mut Slot<'a>>> {
        self.slots.iter_mut().map(|(_, slot)| slot.as_deref_mut())
    }
}

impl<'a> DocumentRef<'a> {
    pub(crate) fn for_preparation(self, expand: bool) -> (Document<'a>, Option<Layout<'a>>) {
        let source = match &self.node.blocks {
            Body::Nodes(nodes) => Source::Nodes(nodes),
            Body::Indexed(store) => Source::Rows(store, store.blocks(store.root)),
            // A second pass may supply a registry after display-only preparation.
            Body::Prepared(_) => return (self.into(), None),
        };
        let Some((blocks, layout)) = source.copy_for_expansion(expand) else {
            return (self.into(), None);
        };
        (self.copy_with_blocks(blocks), layout)
    }
}

impl<'a> Source<'a> {
    fn len(self) -> usize {
        match self {
            Self::Nodes(nodes) => nodes.len(),
            Self::Rows(_, rows) => rows.len(),
        }
    }

    fn entry(self, index: usize) -> Option<Entry<'a>> {
        match self {
            Self::Nodes(nodes) => nodes.get(index).map(Entry::Node),
            Self::Rows(store, rows) => Some(Entry::Row(StoredBlock(store, *rows.get(index)?))),
        }
    }

    fn copy_for_expansion(self, expand: bool) -> Option<(Vec<Block<'a>>, Option<Layout<'a>>)> {
        // A dense sequence needs no position table. Start one only when
        // we borrow a block or part of one, including section children.
        let positions = |len| (0..len).map(|i| (i, None)).collect::<Vec<_>>();
        let mut slots = None;
        let mut count = 0;
        let mut edits = 0;
        for index in 0..self.len() {
            let entry = self.entry(index)?;
            // Only direct parses produce multi-block rows today. If they ever
            // reach preparation, read through the regular run decoder instead.
            if matches!(entry, Entry::Row(StoredBlock(_, BlockRow::PlainRun { .. }))) {
                return None;
            }
            if entry.can_borrow() {
                slots.get_or_insert_with(|| positions(count));
            } else if expand && let Some(p) = entry.shared_paragraph() {
                slots
                    .get_or_insert_with(|| positions(count))
                    .push((index, Some(Box::new(Slot::Paragraph(p)))));
                count += 1;
            } else {
                edits += 1;
                if let Some(slots) = &mut slots {
                    slots.push((index, None));
                }
                count += 1;
            }
        }
        let mut blocks = Vec::with_capacity(edits);
        for slot in 0..count {
            let index = match &slots {
                Some(slots) => {
                    let (index, child) = slots.get(slot)?;
                    if child.is_some() {
                        continue;
                    }
                    *index
                }
                None => slot,
            };
            let view = self.entry(index)?.view();
            if let BlockKind::Section(section) = view.kind() {
                let source = match section.body {
                    SectionBody::Stored(s) => Self::Nodes(&s.content),
                    SectionBody::Packed(p, _) => Self::Rows(p.store, p.store.blocks(p.rows)),
                    SectionBody::Prepared(..) => return None,
                };
                let (content, layout) = source.copy_for_expansion(expand)?;
                blocks.push(Block::Section(Box::new(section.model(content))));
                if let Some(layout) = layout {
                    let slots = slots.get_or_insert_with(|| positions(count));
                    slots.get_mut(slot)?.1 = Some(Box::new(Slot::Section(layout)));
                }
            } else {
                blocks.push(Block::from(view));
            }
        }
        Some((
            blocks,
            slots.map(|slots| Layout {
                source: self,
                slots,
            }),
        ))
    }
}

impl<'a> Layout<'a> {
    pub(crate) fn install(self, source: DocumentRef<'a>, doc: &mut Document<'a>) {
        let blocks = mem::take(doc.blocks.editable_nodes_mut());
        debug_assert_eq!(
            blocks.len(),
            self.slots
                .iter()
                .filter(|(_, s)| !matches!(s.as_deref(), Some(Slot::Paragraph(_))))
                .count()
        );
        doc.blocks = Body::Prepared(Box::new(PreparedBody {
            source: &source.node.blocks,
            layout: self,
            blocks,
        }));
    }

    pub(super) fn entries<'b>(&'b self, blocks: &'b [Block<'b>]) -> Entries<'b> {
        Entries {
            layout: self,
            blocks,
            index: 0,
            slot: 0,
        }
    }
}

#[derive(Clone, Debug)]
pub(in crate::ast) struct Entries<'a> {
    layout: &'a Layout<'a>,
    blocks: &'a [Block<'a>],
    index: usize,
    slot: usize,
}

impl<'a> Iterator for Entries<'a> {
    type Item = Entry<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        let index = self.index;
        let item = if let Some((position, children)) = self.layout.slots.get(self.slot)
            && *position == index
        {
            self.slot += 1;
            if let Some(Slot::Paragraph(p)) = children.as_deref() {
                Entry::Paragraph(p)
            } else {
                let (block, tail) = self.blocks.split_first()?;
                self.blocks = tail;
                if let (Block::Section(section), Some(Slot::Section(layout))) =
                    (block, children.as_deref())
                {
                    Entry::Section(section, layout)
                } else {
                    Entry::Node(block)
                }
            }
        } else {
            self.layout.source.entry(index)?
        };
        self.index += 1;
        Some(item)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let remaining = self.layout.source.len() - self.index;
        (remaining, Some(remaining))
    }
}

impl ExactSizeIterator for Entries<'_> {}

pub(in crate::ast) enum Entry<'a> {
    Node(&'a Block<'a>),
    Row(StoredBlock<'a>),
    Paragraph(&'a PreparedParagraph<'a>),
    Section(&'a Section<'a>, &'a Layout<'a>),
}

impl<'a> Entry<'a> {
    pub(super) fn view(self) -> BlockRef<'a> {
        match self {
            Self::Node(block) => BlockRef::from(block),
            Self::Paragraph(p) => BlockRef {
                kind: BlockKind::Paragraph(ParagraphRef {
                    node: ParagraphSource::Prepared(p),
                }),
            },
            Self::Row(row) => row.view(),
            Self::Section(section, layout) => BlockRef {
                kind: BlockKind::Section(SectionRef {
                    body: SectionBody::Prepared(section, layout),
                }),
            },
        }
    }

    fn shared_paragraph(&self) -> Option<PreparedParagraph<'a>> {
        let Self::Row(StoredBlock(store, BlockRow::Paragraph { span, body, .. })) = self else {
            return None;
        };
        PreparedParagraph::new(store, *span, *body)
    }

    // Only skip blocks that cannot affect expansion, references, or footnotes.
    // Unknown shapes always go through the full walker.
    fn can_borrow(&self) -> bool {
        match self {
            Self::Node(block) => independent_block(block),
            Self::Section(..) | Self::Paragraph(_) => false,
            Self::Row(StoredBlock(store, row)) => independent_row(store, *row),
        }
    }
}

fn independent_row(store: &RowStore<'_>, row: BlockRow) -> bool {
    match row {
        BlockRow::Paragraph { body, .. } => independent_inlines(store, body),
        BlockRow::WithBody { block, body } => {
            let header = store.block(block);
            independent_header(header)
                && if matches!(header, Block::Paragraph(_)) {
                    independent_inlines(store, body)
                } else {
                    store
                        .blocks(body)
                        .iter()
                        .all(|child| independent_row(store, *child))
                }
        }
        BlockRow::Other(id) => independent_block(store.block(id)),
        BlockRow::Short { .. } => true,
        BlockRow::List { block, items } => {
            independent_header(store.block(block))
                && store.items(items).iter().all(|item| {
                    store.blocks(item.attached(store)).is_empty()
                        && (store.item_tokens(item).is_some()
                            || independent_inlines(store, item.principal(store)))
                })
        }
        BlockRow::Text { header, body } => {
            let block = store.text_block(header);
            let title = match block {
                TextBlock::Listing(n) => &n.0.title,
                TextBlock::Literal(n) => &n.0.title,
                TextBlock::Passthrough(n) => &n.0.title,
                TextBlock::Verse(n) => &n.0.title,
                TextBlock::Comment(n) => &n.0.title,
            };
            title.is_empty()
                && independent_metadata(block.metadata())
                && independent_inlines(store, body)
        }
        BlockRow::Table { block, grid } => {
            let header = store.block(block);
            matches!(header, Block::DelimitedTable(table) if table.0.body.header.is_none() && table.0.body.footer.is_none())
                && independent_header(header)
                && if grid.single {
                    independent_inlines(store, grid.cells)
                } else {
                    grid.cells
                        .indices()
                        .all(|i| independent_inlines(store, store.nested(i).1))
                }
        }
        BlockRow::Section { .. } | BlockRow::PlainRun { .. } => false,
    }
}

fn independent_header(block: &Block<'_>) -> bool {
    block.title().is_none() && block.metadata().is_some_and(independent_metadata)
}

fn independent_metadata(metadata: &BlockMetadata<'_>) -> bool {
    metadata.is_default()
        || (metadata.id.is_none()
            && metadata.extra.is_none()
            && metadata.reftext.is_none()
            && !matches!(metadata.caption, Some(Caption::CustomContent(_))))
}

fn independent_block(block: &Block<'_>) -> bool {
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "only known leaf blocks can skip the walker"
    )]
    let nodes = match block {
        Block::Paragraph(p) => &p.content,
        crate::model::inline_body_block!(b) => &b.body,
        Block::DocumentAttribute(_) | Block::Comment(_) => return true,
        _ => return false,
    };
    independent_header(block) && nodes.inlines().iter().all(independent_node)
}

fn independent_node(node: &InlineNode<'_>) -> bool {
    matches!(
        node,
        InlineNode::Plain(_)
            | InlineNode::Verbatim(_)
            | InlineNode::Symbol(_)
            | InlineNode::LineBreak(_)
            | InlineNode::CharacterReference(_)
            | InlineNode::StandaloneCurvedApostrophe(_)
    )
}

fn independent_inlines(store: &RowStore<'_>, rows: Rows) -> bool {
    store
        .inlines(rows)
        .iter()
        .all(|row| independent_inline(store, *row))
}

#[inline]
fn independent_inline(store: &RowStore<'_>, row: InlineRow) -> bool {
    match row {
        InlineRow::Plain { .. }
        | InlineRow::Symbol { .. }
        | InlineRow::Formatted { .. }
        | InlineRow::Verbatim { .. }
        | InlineRow::Autolink { .. } => true,
        InlineRow::Nested { id, .. } => independent_inlines(store, store.nested(id).1),
        InlineRow::Other(id) => independent_node(store.inline(id)),
        InlineRow::Rich(_) | InlineRow::Definition(_) => false,
    }
}

impl Serialize for Entries<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.clone())
    }
}

impl Serialize for Entry<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Node(block) => block.serialize(serializer),
            Self::Row(row) => row.serialize(serializer),
            Self::Paragraph(p) => {
                let node = ParagraphRef {
                    node: ParagraphSource::Prepared(p),
                };
                crate::Paragraph::new(Vec::new(), node.location().into())
                    .serialize_content(serializer, &ContentRef::prepared(p))
            }
            Self::Section(section, layout) => section.serialize_content(
                serializer,
                &section.location,
                &section.title,
                Some(&layout.entries(&section.content)),
            ),
        }
    }
}

/// A bare paragraph can keep its source rows when its only work is expanding
/// direct macros. Nested calls, anchors and notes need the full tree walk.
#[derive(Debug)]
pub(crate) struct PreparedParagraph<'a> {
    pub(super) store: &'a RowStore<'a>,
    pub(super) span: Span,
    rows: &'a [InlineRow],
    edits: Vec<Replacement<'a>>,
    pub(in crate::ast) len: usize,
}

#[derive(Debug)]
struct Replacement<'a> {
    original: usize,
    start: usize,
    nodes: Vec<InlineNode<'a>>,
}

impl<'a> PreparedParagraph<'a> {
    fn new(store: &'a RowStore<'a>, span: Span, body: Rows) -> Option<Self> {
        let rows = store.inlines(body);
        let mut calls = 0;
        for row in rows {
            if let InlineRow::Other(id) = row
                && matches!(store.inline(*id), InlineNode::Extension(_))
            {
                calls += 1;
            } else if !independent_inline(store, *row) {
                return None;
            }
        }
        Some(Self {
            store,
            span,
            rows,
            edits: Vec::with_capacity(calls),
            len: rows.len(),
        })
    }

    pub(crate) fn expand<E>(
        &mut self,
        expand: &mut impl FnMut(&RetainedInline<'a>) -> Result<Vec<InlineNode<'a>>, E>,
    ) -> Result<(), E> {
        for (original, row) in self.rows.iter().enumerate() {
            if let InlineRow::Other(id) = row
                && let InlineNode::Extension(call) = self.store.inline(*id)
            {
                // Subtract the unprocessed suffix to get the output position.
                let start = self.len - (self.rows.len() - original);
                let nodes = expand(call)?;
                self.len = self.len - 1 + nodes.len();
                self.edits.push(Replacement {
                    original,
                    start,
                    nodes,
                });
            }
        }
        Ok(())
    }

    // Find the last invocation that starts at or before this output position.
    // Empty and adjacent expansions can have the same start.
    pub(in crate::ast) fn inline(&self, index: usize) -> Option<InlineRef<'_>> {
        let end = self.edits.partition_point(|edit| edit.start <= index);
        let original = if let Some(edit) = self.edits.get(..end)?.last() {
            let offset = index - edit.start;
            if let Some(node) = edit.nodes.get(offset) {
                return Some(InlineRef::from(node));
            }
            edit.original + 1 + (offset - edit.nodes.len())
        } else {
            index
        };
        Some(InlineRef::packed(self.store, self.rows.get(original)?))
    }
}
