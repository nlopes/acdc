//! Rendering one part of a document with the whole document's context.

use std::{io::Write, ops::Range};

use acdc_converters_core::TraversalContext;
use acdc_parser::ast::{BlockKind, BlockRef, DocumentRef, SectionRef, StructuralRef};

use crate::{Error, HtmlVisitor};

/// The part of a document that [`crate::Converter::convert_subtree_to_writer`]
/// renders.
///
/// Sections must be in the document's section tree: a top-level section or
/// one of its subsections. Block ranges index the blocks
/// [`DocumentRef::blocks`] yields, with each section counting as one block.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum Subtree<'doc> {
    /// A section with its heading, blocks and subsections.
    Section(SectionRef<'doc>),
    /// A range of the document's top-level blocks.
    Blocks(Range<usize>),
}

/// A subtree found in its document.
pub(crate) struct Located<'doc> {
    /// The sections enclosing the subtree, outermost first, each with its
    /// index among its siblings.
    sections: Vec<(usize, SectionRef<'doc>)>,
    /// The subtree's blocks, indexing the innermost container's blocks.
    range: Range<usize>,
}

impl<'doc> Located<'doc> {
    /// Find `subtree` in `document`.
    ///
    /// Sections are found in the document's section tree: top-level sections
    /// and their subsections.
    pub(crate) fn find(document: DocumentRef<'doc>, subtree: Subtree<'doc>) -> Result<Self, Error> {
        match subtree {
            Subtree::Section(section) => {
                let (sections, index) = locate_section(document, section)?;
                Ok(Self {
                    sections,
                    range: index..index + 1,
                })
            }
            Subtree::Blocks(range) => Self::checked(Vec::new(), range, document.blocks().count()),
        }
    }

    fn checked(
        sections: Vec<(usize, SectionRef<'doc>)>,
        range: Range<usize>,
        len: usize,
    ) -> Result<Self, Error> {
        if range.end > len {
            return Err(Error::IndexOutOfBounds("blocks", range.end));
        }
        if range.start > range.end {
            return Err(Error::IndexOutOfBounds("blocks", range.start));
        }
        Ok(Self { sections, range })
    }

    /// The blocks of the document at depth zero, or of the enclosing section
    /// at a greater depth.
    fn container(
        &self,
        document: DocumentRef<'doc>,
        depth: usize,
    ) -> Box<dyn Iterator<Item = BlockRef<'doc>> + 'doc> {
        match depth
            .checked_sub(1)
            .and_then(|index| self.sections.get(index))
        {
            Some((_, section)) => Box::new(section.blocks()),
            None => Box::new(document.blocks()),
        }
    }

    fn blocks(&self, document: DocumentRef<'doc>) -> impl Iterator<Item = BlockRef<'doc>> + 'doc {
        self.container(document, self.sections.len())
            .skip(self.range.start)
            .take(self.range.len())
    }

    /// Apply the attribute entries that come before the subtree in traversal
    /// order.
    fn apply_entries_before(
        &self,
        traversal: &mut TraversalContext<'doc>,
        document: DocumentRef<'doc>,
    ) {
        for (depth, (index, _)) in self.sections.iter().enumerate() {
            apply_attribute_entries(traversal, self.container(document, depth).take(*index));
        }
        let blocks = self.container(document, self.sections.len());
        apply_attribute_entries(traversal, blocks.take(self.range.start));
    }

    /// Apply the attribute entries that come after the subtree in traversal
    /// order, innermost container first.
    fn apply_entries_after(
        &self,
        traversal: &mut TraversalContext<'doc>,
        document: DocumentRef<'doc>,
    ) {
        let blocks = self.container(document, self.sections.len());
        apply_attribute_entries(traversal, blocks.skip(self.range.end));
        for (depth, (index, _)) in self.sections.iter().enumerate().rev() {
            apply_attribute_entries(traversal, self.container(document, depth).skip(index + 1));
        }
    }
}

/// The sections enclosing `section`, with their indexes, and its own index
/// among its siblings.
fn locate_section<'doc>(
    document: DocumentRef<'doc>,
    section: SectionRef<'doc>,
) -> Result<(Vec<(usize, SectionRef<'doc>)>, usize), Error> {
    let mut enclosing = Vec::new();
    let index =
        find_section(document.blocks(), section, &mut enclosing).ok_or(Error::SectionNotFound)?;
    Ok((enclosing, index))
}

/// Find `target` among the sections in `blocks` and their subsections,
/// recording the sections that enclose it. Returns its index among its
/// siblings.
fn find_section<'doc>(
    blocks: impl Iterator<Item = BlockRef<'doc>>,
    target: SectionRef<'doc>,
    enclosing: &mut Vec<(usize, SectionRef<'doc>)>,
) -> Option<usize> {
    for (index, block) in blocks.enumerate() {
        let BlockKind::Section(section) = block.kind() else {
            continue;
        };
        if section == target {
            return Some(index);
        }
        enclosing.push((index, section));
        if let Some(found) = find_section(section.blocks(), target, enclosing) {
            return Some(found);
        }
        enclosing.pop();
    }
    None
}

/// Apply the attribute entries in `blocks` and their descendants, in traversal
/// order, as rendering them would.
fn apply_attribute_entries<'doc>(
    traversal: &mut TraversalContext<'doc>,
    blocks: impl Iterator<Item = BlockRef<'doc>>,
) {
    for block in blocks {
        apply_node_entries(traversal, StructuralRef::Block(block));
    }
}

fn apply_node_entries<'doc>(traversal: &mut TraversalContext<'doc>, node: StructuralRef<'doc>) {
    // `AsciiDoc` cells scope their entries to the cell; other cells hold only
    // paragraphs.
    if matches!(node, StructuralRef::TableCell(_)) {
        return;
    }
    if let StructuralRef::Block(block) = node
        && let BlockKind::DocumentAttribute(entry) = block.kind()
    {
        traversal.apply(entry);
    }
    for child in node.children() {
        apply_node_entries(traversal, child);
    }
}

impl<'a, W: Write> HtmlVisitor<'a, '_, W> {
    /// Render a subtree as it renders in the whole document, then the
    /// definitions of the footnotes it links to.
    ///
    /// Attribute entries before the subtree apply first. A section sets its
    /// own style and title as it renders. The footnotes render after the
    /// remaining entries, at the document's end, as in the whole document.
    pub(crate) fn render_subtree(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        document: DocumentRef<'a>,
        subtree: &Located<'a>,
    ) -> Result<(), Error> {
        traversal.with_document(document, |traversal| {
            subtree.apply_entries_before(traversal, document);
            traversal.visit_blocks(self, subtree.blocks(document))?;
            subtree.apply_entries_after(traversal, document);
            let referenced = std::mem::take(&mut self.referenced_footnotes);
            self.render_footnotes(
                traversal,
                document
                    .footnotes()
                    .filter(|note| referenced.contains(&note.number())),
                false,
            )
        })
    }
}
