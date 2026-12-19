//! Shared mutable AST traversal for location and inline-node passes.
//!
//! The common walk keeps the child set and visit order consistent. Each callback
//! runs before the callbacks for a node's children.

use std::{collections::HashMap, convert::Infallible, sync::Arc};

use crate::{
    ast::{Layout, Slot},
    model::{
        Anchor, Block, BlockMetadata, Content, Document, Header, InlineNode, Location, TableCell,
    },
};

/// Visit every location in a whole document.
pub(super) fn walk_document_locations_mut<'a, F: FnMut(&mut Location)>(
    doc: &mut Document<'a>,
    original: Option<&'a str>,
    visit: &mut F,
) {
    let mut walker = AstWalker::new(
        |location| {
            visit(location);
            Ok(())
        },
        |_| Ok(()),
        |_, _| Ok(()),
        |_| Ok(true),
    );
    walker.id_source = original.map(str::as_bytes);
    walker
        .document(doc)
        .unwrap_or_else(|never: Infallible| match never {});
}

/// Visit locations emitted by one child block sequence, including its copied TOC entries.
pub(super) fn walk_block_locations_mut<'a>(
    blocks: &mut [Block<'a>],
    entries: &mut [crate::TocEntry<'a>],
    footnotes: &mut [crate::FootnoteDefinition<'a>],
    visit: &mut impl FnMut(&mut Location),
) {
    let mut walker = AstWalker::new(
        |loc| {
            visit(loc);
            Ok(())
        },
        |_| Ok(()),
        |_, _| Ok(()),
        |_| Ok(true),
    );
    walker
        .blocks(blocks)
        .and_then(|()| walker.toc_entries(entries))
        .and_then(|()| walker.footnotes(footnotes))
        .unwrap_or_else(|never: Infallible| match never {});
}

/// Visit every inline node in a whole document.
pub(crate) fn walk_document_inline_nodes_mut<'a, F: FnMut(&mut InlineNode<'a>)>(
    doc: &mut Document<'a>,
    visit: &mut F,
) {
    AstWalker::new(
        |_| Ok(()),
        |node| {
            visit(node);
            Ok(())
        },
        |_, _| Ok(()),
        |_| Ok(true),
    )
    .document(doc)
    .unwrap_or_else(|never: Infallible| match never {});
}

/// A footnote repair can be skipped only if neither a use nor a catalog remains.
pub(super) fn has_footnotes(document: &mut Document<'_>) -> bool {
    if !document.footnotes.is_empty() {
        return true;
    }
    let mut walker = AstWalker::new(
        |_| Ok(()),
        |node| {
            if matches!(node, InlineNode::Footnote(_)) {
                Err(())
            } else {
                Ok(())
            }
        },
        |_, _| Ok(()),
        |cell| match &cell.scope {
            Some(scope) if !scope.footnotes.is_empty() => Err(()),
            _ => Ok(true),
        },
    );
    // With no registrations the derived labels have no bindings to update.
    // Only authored uses and nonempty owner catalogs can require repair.
    walker.include_derived = false;
    if let Some(header) = &mut document.header
        && walker.header(header).is_err()
    {
        return true;
    }
    walker.blocks(document.blocks.editable_nodes_mut()).is_err()
}

/// Visit a single inline node's location and recurse into any inline children.
pub(super) fn walk_inline_locations_mut<F: FnMut(&mut Location)>(
    node: &mut InlineNode<'_>,
    visit: &mut F,
) {
    try_walk_inline_locations_mut(node, &mut |location| {
        visit(location);
        Ok(())
    })
    .unwrap_or_else(|never: Infallible| match never {});
}

/// Generated nodes display the location of the extension invocation. Keep
/// each ID's original input byte so two definitions there remain distinct.
pub(super) fn map_generated_locations<'a>(
    nodes: &mut [InlineNode<'a>],
    input: &'a str,
    origin: &Location,
) {
    let mut walker = AstWalker::new(
        |location: &mut Location| {
            location.clone_from(origin);
            Ok(())
        },
        |_| Ok(()),
        |_, _| Ok(()),
        |_| Ok(true),
    );
    walker.id_source = Some(input.as_bytes());
    walker
        .inline_slice(nodes)
        .unwrap_or_else(|never: Infallible| match never {});
}

/// Visit inline locations in preorder, stopping at the first error.
pub(super) fn try_walk_inline_locations_mut<E>(
    node: &mut InlineNode<'_>,
    visit: &mut impl FnMut(&mut Location) -> Result<(), E>,
) -> Result<(), E> {
    AstWalker::new(visit, |_| Ok(()), |_, _| Ok(()), |_| Ok(true)).inline(node)
}

/// Visit an inline node, then recurse into its children.
pub(crate) fn walk_inline_nodes_mut<'a, F: FnMut(&mut InlineNode<'a>)>(
    node: &mut InlineNode<'a>,
    visit: &mut F,
) {
    AstWalker::new(
        |_| Ok(()),
        |node| {
            visit(node);
            Ok(())
        },
        |_, _| Ok(()),
        |_| Ok(true),
    )
    .inline(node)
    .unwrap_or_else(|never: Infallible| match never {});
}

/// Visit reference-label owners before building the derived catalog.
pub(super) fn walk_reference_texts_mut<'a, E>(
    header: &mut Option<Header<'a>>,
    blocks: &mut [Block<'a>],
    visit: &mut impl FnMut(&mut Option<Content<'a>>, &mut Option<usize>) -> Result<(), E>,
) -> Result<(), E> {
    let mut walker = AstWalker::new(|_| Ok(()), |_| Ok(()), visit, |_| Ok(true));
    walker.inline_visit = InlineVisit::Registered;
    if let Some(header) = header {
        walker.header(header)?;
    }
    walker.blocks(blocks)
}

pub(super) fn walk_document_reference_texts_mut<'a, E>(
    document: &mut Document<'a>,
    visit: &mut impl FnMut(&mut Option<Content<'a>>, &mut Option<usize>) -> Result<(), E>,
) -> Result<(), E> {
    let mut walker = AstWalker::new(|_| Ok(()), |_| Ok(()), visit, |_| Ok(true));
    walker.inline_visit = InlineVisit::Registered;
    walker.document(document)
}

pub(super) fn walk_inline_reference_texts_mut<'a, E>(
    inlines: &mut [InlineNode<'a>],
    visit: &mut impl FnMut(&mut Option<Content<'a>>, &mut Option<usize>) -> Result<(), E>,
) -> Result<(), E> {
    AstWalker::new(|_| Ok(()), |_| Ok(()), visit, |_| Ok(true)).inline_slice(inlines)
}

/// Visit selected footnote roots; the callback owns traversal into note bodies.
pub(super) fn try_walk_footnote_roots_mut<'a, E>(
    header: &mut Option<Header<'a>>,
    blocks: &mut [Block<'a>],
    visit: &mut impl FnMut(&mut crate::Footnote<'a>) -> Result<(), E>,
) -> Result<(), E> {
    let mut walker = AstWalker::new(
        |_| Ok(()),
        |node| {
            if let InlineNode::Footnote(note) = node {
                visit(note)?;
            }
            Ok(())
        },
        |_, _| Ok(()),
        |cell| Ok(cell.scope.is_none()),
    );
    walker.include_derived = false;
    walker.footnote_bodies = false;
    if let Some(header) = header {
        walker.header(header)?;
    }
    walker.blocks(blocks)
}

pub(super) fn try_walk_content_footnote_roots_mut<'a, E>(
    nodes: &mut [InlineNode<'a>],
    visit: &mut impl FnMut(&mut crate::Footnote<'a>) -> Result<(), E>,
) -> Result<(), E> {
    let mut walker = AstWalker::new(
        |_| Ok(()),
        |node| {
            if let InlineNode::Footnote(note) = node {
                visit(note)?;
            }
            Ok(())
        },
        |_, _| Ok(()),
        |_| Ok(true),
    );
    walker.include_derived = false;
    walker.footnote_bodies = false;
    walker.inline_slice(nodes)
}

/// Visit inline nodes inside captured document reference labels.
pub(super) fn try_walk_document_reftext_inlines_mut<'a, E>(
    document: &mut Document<'a>,
    visit: &mut impl FnMut(&mut InlineNode<'a>) -> Result<(), E>,
) -> Result<(), E> {
    let mut walker = AstWalker::new(|_| Ok(()), visit, |_, _| Ok(()), |_| Ok(true));
    walker.inline_visit = InlineVisit::DocumentLabels;
    walker.document(document)
}

/// Visit owned inline content without entering nested catalog copies.
pub(super) fn try_walk_owned_inline_nodes_mut<'a, E>(
    node: &mut InlineNode<'a>,
    visit: &mut impl FnMut(&mut InlineNode<'a>) -> Result<(), E>,
) -> Result<(), E> {
    let mut walker = AstWalker::new(|_| Ok(()), visit, |_, _| Ok(()), |_| Ok(true));
    walker.include_derived = false;
    walker.inline(node)
}

pub(crate) fn try_walk_document_inline_nodes_mut<'a, E>(
    document: &mut Document<'a>,
    visit: &mut impl FnMut(&mut InlineNode<'a>) -> Result<(), E>,
) -> Result<(), E> {
    AstWalker::new(|_| Ok(()), visit, |_, _| Ok(()), |_| Ok(true)).document(document)
}

/// Finalize references, index terms and footnotes. Plain titles cannot
/// contain any of those, so keep the title shared with its TOC entry.
pub(super) fn try_walk_registered_inlines_mut<'a, E>(
    document: &mut Document<'a>,
    visit: &mut impl FnMut(&mut InlineNode<'a>) -> Result<(), E>,
) -> Result<(), E> {
    let mut walker = AstWalker::new(|_| Ok(()), visit, |_, _| Ok(()), |_| Ok(true));
    walker.inline_visit = InlineVisit::Registered;
    walker.document(document)
}

pub(super) fn try_walk_table_cells_mut<'a, E>(
    blocks: &mut [Block<'a>],
    visit: &mut impl FnMut(&mut TableCell<'a>) -> Result<bool, E>,
) -> Result<(), E> {
    let mut walker = AstWalker::new(|_| Ok(()), |_| Ok(()), |_, _| Ok(()), visit);
    walker.include_derived = false;
    // Cells can own blocks, but inline content cannot own a table.
    // Avoid detaching shared titles merely to walk their text.
    walker.inline_visit = InlineVisit::Skip;
    walker.blocks(blocks)
}

pub(super) fn try_walk_scoped_footnote_roots_mut<'a, E>(
    header: &mut Option<Header<'a>>,
    blocks: &mut [Block<'a>],
    visit: &mut impl FnMut(&mut crate::Footnote<'a>) -> Result<(), E>,
    visit_owner: &mut impl FnMut(&mut TableCell<'a>) -> Result<(), E>,
) -> Result<(), E> {
    let mut walker = AstWalker::new(
        |_| Ok(()),
        |node| {
            if let InlineNode::Footnote(note) = node {
                visit(note)?;
            }
            Ok(())
        },
        |_, _| Ok(()),
        |cell| {
            if cell.scope.is_some() {
                visit_owner(cell)?;
                Ok(false)
            } else {
                Ok(true)
            }
        },
    );
    walker.include_derived = false;
    walker.footnote_bodies = false;
    if let Some(header) = header {
        walker.header(header)?;
    }
    walker.blocks(blocks)
}

pub(super) fn try_walk_scoped_inline_nodes_mut<'a, E>(
    header: &mut Option<Header<'a>>,
    blocks: &mut [Block<'a>],
    footnotes: &mut [crate::FootnoteDefinition<'a>],
    visit: &mut impl FnMut(&mut InlineNode<'a>) -> Result<(), E>,
) -> Result<(), E> {
    let mut walker = AstWalker::new(
        |_| Ok(()),
        visit,
        |_, _| Ok(()),
        |cell| Ok(cell.scope.is_none()),
    );
    if let Some(header) = header {
        walker.header(header)?;
    }
    walker.blocks(blocks)?;
    for definition in footnotes {
        walker.inlines(std::sync::Arc::make_mut(&mut definition.content).inlines_mut())?;
    }
    Ok(())
}

type ExpandInline<'walk, 'a, E> =
    dyn FnMut(&crate::extensions::RetainedInline<'a>) -> Result<Vec<InlineNode<'a>>, E> + 'walk;

pub(crate) fn expand_document_inlines<'a, E>(
    document: &mut Document<'a>,
    layout: Option<&mut Layout<'a>>,
    visit: &mut impl FnMut(&mut InlineNode<'a>) -> Result<(), E>,
    mut expand: Option<
        impl FnMut(&crate::extensions::RetainedInline<'a>) -> Result<Vec<InlineNode<'a>>, E>,
    >,
) -> Result<(), E> {
    let mut walker = AstWalker::new(|_| Ok(()), visit, |_, _| Ok(()), |_| Ok(true));
    if let Some(expand) = &mut expand {
        walker.expand = Some(expand);
    }
    walker.document_with_layout(document, layout)
}

enum InlineVisit {
    All,
    Skip,
    Registered,
    DocumentLabels,
}

struct AstWalker<'walk, 'a, FL, FI, FR, FC, E> {
    expand: Option<&'walk mut ExpandInline<'walk, 'a, E>>,
    id_source: Option<&'a [u8]>,
    include_derived: bool,
    footnote_bodies: bool,
    inline_visit: InlineVisit,
    visit_location: FL,
    visit_inline: FI,
    visit_reference_text: FR,
    visit_cell: FC,
    document_labels: HashMap<*const Content<'a>, Arc<Content<'a>>>,
}

impl<'a, FL, FI, FR, FC, E> AstWalker<'_, 'a, FL, FI, FR, FC, E>
where
    FL: FnMut(&mut Location) -> Result<(), E>,
    FI: FnMut(&mut InlineNode<'a>) -> Result<(), E>,
    FR: FnMut(&mut Option<Content<'a>>, &mut Option<usize>) -> Result<(), E>,
    FC: FnMut(&mut TableCell<'a>) -> Result<bool, E>,
{
    fn new(visit_location: FL, visit_inline: FI, visit_reference_text: FR, visit_cell: FC) -> Self {
        Self {
            expand: None,
            id_source: None,
            include_derived: true,
            footnote_bodies: true,
            inline_visit: InlineVisit::All,
            visit_location,
            visit_inline,
            visit_reference_text,
            visit_cell,
            document_labels: HashMap::new(),
        }
    }

    fn document(&mut self, doc: &mut Document<'a>) -> Result<(), E> {
        self.document_with_layout(doc, None)
    }

    fn document_with_layout(
        &mut self,
        doc: &mut Document<'a>,
        layout: Option<&mut Layout<'a>>,
    ) -> Result<(), E> {
        (self.visit_location)(&mut doc.location)?;
        if let Some(header) = &mut doc.header {
            self.header(header)?;
        }
        if let Some(location) = &mut doc.untitled_header_location {
            (self.visit_location)(location)?;
        }
        self.blocks_with_layout(doc.blocks.editable_nodes_mut(), layout)?;

        // `footnotes`, `toc_entries`, and `references` are independent owned copies (not
        // aliases of block-tree nodes), so each location is visited exactly once here. They
        // are `#[serde(skip)]` (absent from the ASG) but drive consumers — notably LSP
        // go-to-definition on `references` — which must land in the originating file. (The
        // footnote tracker finalizes its entries to document-absolute coordinates during
        // parsing, so they are safe to remap here like the rest.)
        self.footnotes(&mut doc.footnotes)?;
        self.toc_entries(&mut doc.toc_entries)?;
        for reference in doc.references.values_mut() {
            (self.visit_location)(&mut reference.location)?;
            if let Some(label) = &mut reference.xreflabel {
                self.inlines(label.inlines_mut())?;
            }
            if let Some(title) = &mut reference.title {
                self.inlines(title.inlines_mut())?;
            }
            if let Some(crate::Caption::CustomContent(caption)) = &mut reference.caption {
                self.inlines(caption.inlines_mut())?;
            }
        }
        Ok(())
    }

    fn toc_entries(&mut self, entries: &mut [crate::TocEntry<'a>]) -> Result<(), E> {
        for entry in entries {
            (self.visit_location)(&mut entry.location)?;
            self.title(&mut entry.title)?;
            if let Some(label) = &mut entry.xreflabel {
                self.inlines(label.inlines_mut())?;
            }
        }
        Ok(())
    }

    fn footnotes(&mut self, footnotes: &mut [crate::FootnoteDefinition<'a>]) -> Result<(), E> {
        for footnote in footnotes {
            (self.visit_location)(&mut footnote.location)?;
            self.inlines(std::sync::Arc::make_mut(&mut footnote.content).inlines_mut())?;
        }
        Ok(())
    }

    fn header(&mut self, header: &mut Header<'a>) -> Result<(), E> {
        (self.visit_location)(&mut header.location)?;
        self.metadata(&mut header.metadata)?;
        self.title(&mut header.title)?;
        if let Some(subtitle) = &mut header.subtitle {
            self.inlines(subtitle.inlines_mut())?;
        }
        Ok(())
    }

    fn element_id(&mut self, id: &mut crate::ElementId<'a>) -> Result<(), E> {
        if let Some(input) = self.id_source {
            id.origin.remember(input, id.location.absolute_start);
        }
        (self.visit_location)(&mut id.location)
    }

    fn anchor(&mut self, anchor: &mut Anchor<'a>) -> Result<(), E> {
        if let Some(input) = self.id_source {
            anchor
                .origin
                .remember(input, anchor.location.absolute_start);
        }
        (self.visit_location)(&mut anchor.location)?;
        self.reference_text(&mut anchor.xreflabel, &mut anchor.reftext_source)?;
        if self.include_derived
            && let Some(label) = &mut anchor.bibliography_label
        {
            self.inlines(label.content.inlines_mut())?;
        }
        Ok(())
    }

    fn reference_text(
        &mut self,
        content: &mut Option<Content<'a>>,
        source: &mut Option<usize>,
    ) -> Result<(), E> {
        (self.visit_reference_text)(content, source)?;
        if let Some(content) = content {
            self.inlines(content.inlines_mut())?;
        }
        Ok(())
    }

    fn blocks(&mut self, blocks: &mut [Block<'a>]) -> Result<(), E> {
        for block in blocks {
            self.block(block, None)?;
        }
        Ok(())
    }

    // Interleave borrowed paragraphs and editable blocks so the processor
    // sees calls in exactly the same order as in a full document walk.
    fn blocks_with_layout(
        &mut self,
        blocks: &mut [Block<'a>],
        layout: Option<&mut Layout<'a>>,
    ) -> Result<(), E> {
        let Some(layout) = layout else {
            return self.blocks(blocks);
        };
        // Interleave borrowed paragraphs with the editable blocks so counters
        // and diagnostics follow source order, including inside sections.
        let mut blocks = blocks.iter_mut();
        for slot in layout.slots_mut() {
            if let Some(Slot::Paragraph(p)) = slot {
                if let Some(expand) = &mut self.expand {
                    p.expand(expand)?;
                }
            } else if let Some(block) = blocks.next() {
                let children = if let Some(Slot::Section(sub)) = slot {
                    Some(sub)
                } else {
                    None
                };
                self.block(block, children)?;
            }
        }
        debug_assert_eq!(blocks.len(), 0);
        Ok(())
    }

    fn block(&mut self, block: &mut Block<'a>, layout: Option<&mut Layout<'a>>) -> Result<(), E> {
        (self.visit_location)(block.location_mut())?;
        match block {
            Block::Section(s) => {
                (self.visit_location)(&mut s.heading_location)?;
                self.metadata(&mut s.metadata)?;
                self.title(&mut s.title)?;
                self.blocks_with_layout(&mut s.content, layout)?;
            }
            Block::Paragraph(p) => {
                self.metadata(&mut p.metadata)?;
                self.title(&mut p.title)?;
                self.inlines(p.content.inlines_mut())?;
            }
            Block::UnorderedList(l) => {
                self.metadata(&mut l.metadata)?;
                self.title(&mut l.title)?;
                for item in &mut l.items {
                    (self.visit_location)(&mut item.location)?;
                    self.inlines(item.principal.inlines_mut())?;
                    self.blocks(&mut item.blocks)?;
                }
            }
            Block::OrderedList(l) => {
                self.metadata(&mut l.metadata)?;
                self.title(&mut l.title)?;
                for item in &mut l.items {
                    (self.visit_location)(&mut item.location)?;
                    self.inlines(item.principal.inlines_mut())?;
                    self.blocks(&mut item.blocks)?;
                }
            }
            Block::DescriptionList(l) => {
                self.metadata(&mut l.metadata)?;
                self.title(&mut l.title)?;
                self.description_items(&mut l.items)?;
            }
            Block::CalloutList(l) => {
                self.metadata(&mut l.metadata)?;
                self.title(&mut l.title)?;
                for item in &mut l.items {
                    (self.visit_location)(&mut item.location)?;
                    (self.visit_location)(&mut item.callout.location)?;
                    self.inlines(item.principal.inlines_mut())?;
                    self.blocks(&mut item.blocks)?;
                }
            }
            Block::Admonition(a) => {
                self.metadata(&mut a.metadata)?;
                self.title(&mut a.title)?;
                self.blocks(&mut a.blocks)?;
            }
            Block::DiscreteHeading(h) => {
                self.metadata(&mut h.metadata)?;
                self.title(&mut h.title)?;
            }
            crate::model::compound_block!(d) => self.compound(d)?,
            crate::model::verbatim_block!(d) => self.inline_body(d, true)?,
            Block::DelimitedComment(crate::DelimitedComment(d)) => {
                self.inline_body(d, self.include_derived)?;
            }
            Block::DelimitedStem(crate::StemBlock(d)) => self.delimited_fields(d)?,
            Block::DelimitedTable(crate::Table(d)) => self.delimited_table(d)?,
            Block::ThematicBreak(tb) => {
                self.title(&mut tb.title)?;
                for anchor in &mut tb.anchors {
                    self.anchor(anchor)?;
                }
            }
            Block::Image(i) => {
                self.metadata(&mut i.metadata)?;
                self.title(&mut i.title)?;
                if let Some(alt) = &mut i.alt {
                    self.inlines(alt.inlines_mut())?;
                }
            }
            Block::Audio(a) => {
                self.metadata(&mut a.metadata)?;
                self.title(&mut a.title)?;
            }
            Block::Video(v) => {
                self.metadata(&mut v.metadata)?;
                self.title(&mut v.title)?;
            }
            Block::PageBreak(block) => {
                self.metadata(&mut block.metadata)?;
                self.title(&mut block.title)?;
            }
            Block::TableOfContents(block) => self.metadata(&mut block.metadata)?,
            Block::Extension(block) => {
                self.metadata(&mut block.metadata)?;
                self.title(&mut block.title)?;
            }
            Block::DocumentAttribute(_) | Block::Comment(_) => {}
        }
        Ok(())
    }

    fn description_items(&mut self, items: &mut [crate::DescriptionListItem<'a>]) -> Result<(), E> {
        for item in items {
            (self.visit_location)(&mut item.location)?;
            for term in &mut item.terms {
                (self.visit_location)(&mut term.location)?;
                self.optional_location(&mut term.delimiter_location)?;
                for anchor in &mut term.anchors {
                    self.anchor(anchor)?;
                }
                self.inlines(term.content.inlines_mut())?;
            }
            if let Some(definition) = &mut item.definition {
                (self.visit_location)(&mut definition.location)?;
                if let Some(principal) = &mut definition.principal {
                    self.inlines(principal.inlines_mut())?;
                }
                self.blocks(&mut definition.blocks)?;
            }
        }
        Ok(())
    }

    fn title(&mut self, title: &mut crate::TitleSlot<'a>) -> Result<(), E> {
        if matches!(self.inline_visit, InlineVisit::Skip)
            || (matches!(self.inline_visit, InlineVisit::Registered)
                && matches!(title.as_inlines(), [InlineNode::Plain(_)]))
        {
            return Ok(());
        }
        if let Some(content) = title.as_content_mut() {
            self.inlines(content.inlines_mut())?;
        }
        Ok(())
    }

    fn inlines(&mut self, nodes: &mut Vec<InlineNode<'a>>) -> Result<(), E> {
        if self.expand.is_none() {
            return self.inline_slice(nodes);
        }
        // Only rebuild lists that contain a macro. Visit nested calls in source
        // order and leave generated text untouched.
        let Some(first) = nodes
            .iter()
            .position(|node| matches!(node, InlineNode::Extension(_)))
        else {
            return self.inline_slice(nodes);
        };
        let tail = nodes.split_off(first);
        self.inline_slice(nodes)?;
        for mut node in tail {
            if let InlineNode::Extension(call) = &node
                && let Some(expand) = &mut self.expand
            {
                nodes.extend(expand(call)?);
            } else {
                self.inline(&mut node)?;
                nodes.push(node);
            }
        }
        Ok(())
    }

    fn inline_slice(&mut self, nodes: &mut [InlineNode<'a>]) -> Result<(), E> {
        if matches!(self.inline_visit, InlineVisit::Skip) {
            return Ok(());
        }
        for node in nodes {
            self.inline(node)?;
        }
        Ok(())
    }

    fn inline(&mut self, node: &mut InlineNode<'a>) -> Result<(), E> {
        if let Some(input) = self.id_source
            && let InlineNode::Anchor(anchor) = node
        {
            anchor
                .origin
                .remember(input, anchor.location.absolute_start);
        }
        (self.visit_location)(node.location_mut())?;
        if !matches!(self.inline_visit, InlineVisit::DocumentLabels) {
            (self.visit_inline)(node)?;
        }
        node.try_for_each_content_attribute_mut(|nodes| self.inlines(nodes))?;
        match node {
            InlineNode::Formatted(t) => {
                if let Some(id) = t.id_mut() {
                    self.element_id(id)?;
                }
                self.inlines(t.content.inlines_mut())?;
            }
            InlineNode::Footnote(f) => {
                if self.footnote_bodies
                    && let Some(content) = &mut f.content
                {
                    self.inlines(Arc::make_mut(content).inlines_mut())?;
                }
            }
            InlineNode::Link(l) => {
                if let Some(id) = &mut l.metadata.id {
                    self.element_id(id)?;
                }
                self.inlines(l.text.inlines_mut())?;
            }
            InlineNode::UrlMacro(u) => {
                if let Some(id) = &mut u.metadata.id {
                    self.element_id(id)?;
                }
                self.inlines(u.text.inlines_mut())?;
            }
            InlineNode::Mailto(m) => {
                if let Some(id) = &mut m.metadata.id {
                    self.element_id(id)?;
                }
                self.inlines(m.text.inlines_mut())?;
            }
            InlineNode::CrossReference(x) => self.cross_reference(x)?,
            InlineNode::IndexTerm(term) => self.index_term(term)?,
            InlineNode::Icon(icon) => {
                if let Some(id) = &mut icon.metadata.id {
                    self.element_id(id)?;
                }
            }
            InlineNode::Image(image) => {
                if let Some(id) = &mut image.metadata.id {
                    self.element_id(id)?;
                }
            }
            InlineNode::KeyboardShortcut(_)
            | InlineNode::Button(_)
            | InlineNode::MenuPath(_)
            | InlineNode::Autolink(_)
            | InlineNode::Passthrough(_)
            | InlineNode::Stem(_)
            | InlineNode::Extension(_)
            | InlineNode::Plain(_)
            | InlineNode::Verbatim(_)
            | InlineNode::StandaloneCurvedApostrophe(_)
            | InlineNode::Symbol(_)
            | InlineNode::CharacterReference(_)
            | InlineNode::LineBreak(_)
            | InlineNode::Callout(_) => {}

            InlineNode::Anchor(anchor) => {
                self.reference_text(&mut anchor.xreflabel, &mut anchor.reftext_source)?;
                if self.include_derived
                    && let Some(label) = &mut anchor.bibliography_label
                {
                    self.inlines(label.content.inlines_mut())?;
                }
            }
            InlineNode::Raw(raw) => {
                if let Some(id) = raw
                    .metadata
                    .as_mut()
                    .and_then(|metadata| metadata.id.as_mut())
                {
                    self.element_id(id)?;
                }
            }
        }
        Ok(())
    }

    fn cross_reference(&mut self, x: &mut crate::CrossReference<'a>) -> Result<(), E> {
        if self.include_derived
            && let Some(content) = &mut x.document_reftext
        {
            let key = Arc::as_ptr(content);
            if let Some(visited) = self.document_labels.get(&key) {
                *content = Arc::clone(visited);
            } else {
                // Keep one mapped copy per declaration across all occurrences.
                let mut mapped = Arc::clone(content);
                let visit = std::mem::replace(&mut self.inline_visit, InlineVisit::All);
                let result = self.inlines(Arc::make_mut(&mut mapped).inlines_mut());
                self.inline_visit = visit;
                result?;
                self.document_labels.insert(key, Arc::clone(&mapped));
                *content = mapped;
            }
        }
        if let Some(id) = &mut x.metadata.id {
            self.element_id(id)?;
        }
        self.inlines(x.text.inlines_mut())?;
        Ok(())
    }

    fn index_term(&mut self, term: &mut crate::IndexTerm<'a>) -> Result<(), E> {
        if let Some(id) = &mut term.metadata.id {
            self.element_id(id)?;
        }
        match &mut term.kind {
            crate::IndexTermKind::Flow(term) => self.inlines(term.inlines_mut())?,
            crate::IndexTermKind::Concealed {
                term,
                secondary,
                tertiary,
            } => {
                self.inlines(term.inlines_mut())?;
                if let Some(secondary) = secondary {
                    self.inlines(secondary.inlines_mut())?;
                }
                if let Some(tertiary) = tertiary {
                    self.inlines(tertiary.inlines_mut())?;
                }
            }
        }
        if let Some(relationship) = &mut term.relationship {
            match relationship {
                crate::IndexTermRelationship::See { target } => {
                    self.inlines(target.inlines_mut())?;
                }
                crate::IndexTermRelationship::SeeAlso { targets } => {
                    for target in targets {
                        self.inlines(target.inlines_mut())?;
                    }
                }
            }
        }
        if self.include_derived
            && let Some(catalog) = &mut term.catalog
        {
            // Catalog labels share locations but are not new occurrences.
            (self.visit_location)(&mut catalog.location)?;
            self.index_term(catalog)?;
        }
        Ok(())
    }

    fn metadata(&mut self, metadata: &mut BlockMetadata<'a>) -> Result<(), E> {
        let Some(metadata) = metadata.existing_mut() else {
            return Ok(());
        };
        self.optional_location(&mut metadata.location)?;
        self.reference_text(&mut metadata.reftext, &mut metadata.reftext_source)?;
        if let Some(crate::Caption::CustomContent(caption)) = &mut metadata.caption {
            self.inlines(caption.inlines_mut())?;
        }
        if let Some(anchor) = &mut metadata.id {
            self.anchor(anchor)?;
        }
        for attribute in &mut metadata.positional_attributes {
            self.optional_location(&mut attribute.location)?;
        }
        if let Some(attributes) = &mut metadata.retained_positional_attributes {
            for attribute in attributes {
                self.optional_location(&mut attribute.location)?;
            }
        }
        let Some(metadata) = &mut metadata.extra else {
            return Ok(());
        };
        for anchor in &mut metadata.anchors {
            self.anchor(anchor)?;
        }
        // Quote/verse attribution and citetitle are inline-bearing and ASG-serialized,
        // so their locations need remapping like any other inline content.
        if let Some(attribution) = &mut metadata.attribution {
            self.inlines(attribution.inlines_mut())?;
        }
        if let Some(citetitle) = &mut metadata.citetitle {
            self.inlines(citetitle.inlines_mut())?;
        }
        Ok(())
    }

    /// Visit the fields every delimited block shares.
    fn compound(&mut self, d: &mut crate::model::Delimited<'a, Vec<Block<'a>>>) -> Result<(), E> {
        self.delimited_fields(d)?;
        self.blocks(&mut d.body)
    }

    /// Visit a delimited block with inline content; `visit_body` is false for
    /// comment bodies that are only walked for derived data.
    fn inline_body(
        &mut self,
        d: &mut crate::model::Delimited<'a, crate::Content<'a>>,
        visit_body: bool,
    ) -> Result<(), E> {
        self.delimited_fields(d)?;
        if visit_body {
            self.inlines(d.body.inlines_mut())?;
        }
        Ok(())
    }

    fn delimited_table(
        &mut self,
        d: &mut crate::model::Delimited<'a, crate::model::TableContent<'a>>,
    ) -> Result<(), E> {
        self.delimited_fields(d)?;
        self.table(&mut d.body)
    }

    fn delimited_fields<B>(&mut self, d: &mut crate::model::Delimited<'a, B>) -> Result<(), E> {
        self.metadata(&mut d.metadata)?;
        self.title(&mut d.title)?;
        self.optional_location(&mut d.open_delimiter_location)?;
        self.optional_location(&mut d.close_delimiter_location)
    }

    fn table(&mut self, table: &mut crate::model::TableContent<'a>) -> Result<(), E> {
        (self.visit_location)(&mut table.location)?;
        let rows = table
            .header
            .iter_mut()
            .chain(table.rows.iter_mut())
            .chain(table.footer.iter_mut());
        for row in rows {
            for col in &mut row.columns {
                if (self.visit_cell)(col)? {
                    match &mut col.content {
                        crate::model::CellContent::Inline(node) => self.inline(node)?,
                        crate::model::CellContent::Paragraph { content, location } => {
                            (self.visit_location)(location)?;
                            self.inlines(content.inlines_mut())?;
                        }
                        crate::model::CellContent::Blocks(blocks) => self.blocks(blocks)?,
                    }
                    if self.include_derived
                        && let Some(scope) = &mut col.scope
                    {
                        for definition in &mut scope.footnotes {
                            (self.visit_location)(&mut definition.location)?;
                            self.inlines(
                                std::sync::Arc::make_mut(&mut definition.content).inlines_mut(),
                            )?;
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn optional_location(&mut self, location: &mut Option<Location>) -> Result<(), E> {
        if let Some(location) = location {
            (self.visit_location)(location)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{try_walk_inline_locations_mut, walk_inline_locations_mut};
    use crate::{Block, Options, editable::parse};

    #[rstest::rstest]
    #[case("*Outer _nested_ tail*")]
    #[case("image:photo.png[*Alt*,title='Tip']")]
    #[case("footnote:[Body *bold*]")]
    #[case("((Term *bold*))")]
    fn error_stops_before_remaining_descendants_and_siblings(
        #[case] source: &str,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let parsed = parse(source, &Options::default())?;
        let Some(Block::Paragraph(paragraph)) =
            parsed.document_storage().blocks.editable_nodes().first()
        else {
            return Err("expected a paragraph".into());
        };
        let original = paragraph
            .content
            .inlines()
            .first()
            .ok_or("missing inline")?;
        let mut expected = Vec::new();
        walk_inline_locations_mut(&mut original.clone(), &mut |location| {
            expected.push(location.clone());
        });
        assert!(expected.len() > 1, "the input must exercise nested content");

        for fail_at in 0..expected.len() {
            let mut visited = Vec::new();
            let result = try_walk_inline_locations_mut(&mut original.clone(), &mut |location| {
                let index = visited.len();
                visited.push(location.clone());
                if index == fail_at { Err(index) } else { Ok(()) }
            });
            assert_eq!(result, Err(fail_at));
            assert_eq!(
                visited,
                expected.get(..=fail_at).ok_or("missing visited prefix")?
            );
        }
        Ok(())
    }
}
