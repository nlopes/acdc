//! Selecting one part of a document to render with the whole document's context.
//!
//! [`LocatedSubtree::find`] checks that a [`Subtree`] is in its document, and
//! [`DocumentVisitor::visit_subtree`](crate::visitor::DocumentVisitor::visit_subtree)
//! visits it as the whole document's traversal would.
//!
//! ```
//! use std::convert::Infallible;
//! use acdc_converters_core::{
//!     TraversalContext,
//!     subtree::{LocatedSubtree, Subtree},
//!     visitor::{BlockVisitor, DocumentVisitor},
//! };
//! use acdc_parser::{Options, ast::{BlockKind, BlockRef}, parse};
//!
//! #[derive(Default)]
//! struct Directories<'doc>(Vec<&'doc str>);
//!
//! impl<'doc> BlockVisitor<'doc> for Directories<'doc> {
//!     type Error = Infallible;
//!
//!     fn visit_block(
//!         &mut self,
//!         context: &mut TraversalContext<'doc>,
//!         block: BlockRef<'doc>,
//!     ) -> Result<(), Self::Error> {
//!         if let BlockKind::Section(section) = block.kind() {
//!             return context.visit_blocks(self, section.blocks());
//!         }
//!         if matches!(block.kind(), BlockKind::Paragraph(_))
//!             && let Some(directory) = context.get("imagesdir").and_then(|value| value.as_str())
//!         {
//!             self.0.push(directory);
//!         }
//!         Ok(())
//!     }
//! }
//!
//! impl<'doc> DocumentVisitor<'doc> for Directories<'doc> {}
//!
//! let parsed = parse(
//!     "= Title\n\n== One\n\n:imagesdir: first\n\nOne.\n\n== Two\n\nTwo.\n",
//!     &Options::default(),
//! )?;
//! let document = parsed.document();
//! // The second section sees the entry in the first.
//! let part = LocatedSubtree::find(document, Subtree::Blocks(1..2))?;
//! let mut context = TraversalContext::new(document.attributes());
//! let mut directories = Directories::default();
//! directories.visit_subtree(&mut context, &part)?;
//! assert_eq!(directories.0, ["first"]);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

use std::ops::Range;

use acdc_parser::ast::{BlockKind, BlockRef, DocumentRef, SectionRef, StructuralRef};

use crate::TraversalContext;

/// The part of a document to render on its own.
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

/// Why a [`Subtree`] isn't in its document.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum SubtreeError {
    /// The section isn't in the document's section tree.
    #[error(
        "The section to render is not in the document's section tree. Pass a section read from the same document."
    )]
    SectionNotFound,

    /// The block range isn't within the document's top-level blocks.
    #[error("The block range {range:?} is not within the document's {len} top-level blocks.")]
    BlocksOutOfRange {
        /// The requested range.
        range: Range<usize>,
        /// The number of top-level blocks in the document.
        len: usize,
    },
}

/// A [`Subtree`] found in its document.
///
/// It records the sections that enclose the part, so a traversal can apply
/// the attribute entries that come before and after it.
#[derive(Clone, Debug)]
pub struct LocatedSubtree<'doc> {
    document: DocumentRef<'doc>,
    /// The sections enclosing the part, outermost first, each with its index
    /// among its siblings.
    sections: Vec<(usize, SectionRef<'doc>)>,
    /// The part's blocks, indexing the innermost container's blocks.
    range: Range<usize>,
}

impl<'doc> LocatedSubtree<'doc> {
    /// Find `subtree` in `document`.
    ///
    /// # Errors
    ///
    /// Returns [`SubtreeError::SectionNotFound`] if a section isn't in the
    /// document's section tree, or [`SubtreeError::BlocksOutOfRange`] if a
    /// block range is reversed or past the end of the document's blocks.
    pub fn find(document: DocumentRef<'doc>, subtree: Subtree<'doc>) -> Result<Self, SubtreeError> {
        match subtree {
            Subtree::Section(section) => {
                let mut sections = Vec::new();
                let index = find_section(document.blocks(), section, &mut sections)
                    .ok_or(SubtreeError::SectionNotFound)?;
                Ok(Self {
                    document,
                    sections,
                    range: index..index + 1,
                })
            }
            Subtree::Blocks(range) => {
                let len = document.blocks().count();
                if range.start > range.end || range.end > len {
                    return Err(SubtreeError::BlocksOutOfRange { range, len });
                }
                Ok(Self {
                    document,
                    sections: Vec::new(),
                    range,
                })
            }
        }
    }

    /// The document the part is in.
    #[must_use]
    pub const fn document(&self) -> DocumentRef<'doc> {
        self.document
    }

    /// The part's blocks, in source order.
    pub fn blocks(&self) -> impl Iterator<Item = BlockRef<'doc>> + use<'doc> {
        self.container(self.sections.len())
            .skip(self.range.start)
            .take(self.range.len())
    }

    /// The document's blocks at depth zero, or the blocks of the enclosing
    /// section at a greater depth.
    fn container(&self, depth: usize) -> Box<dyn Iterator<Item = BlockRef<'doc>> + 'doc> {
        match depth
            .checked_sub(1)
            .and_then(|index| self.sections.get(index))
        {
            Some((_, section)) => Box::new(section.blocks()),
            None => Box::new(self.document.blocks()),
        }
    }

    /// Apply the attribute entries that come before the part in traversal
    /// order, outermost container first.
    pub(crate) fn apply_entries_before(&self, context: &mut TraversalContext<'doc>) {
        for (depth, (index, _)) in self.sections.iter().enumerate() {
            apply_attribute_entries(context, self.container(depth).take(*index));
        }
        let blocks = self.container(self.sections.len());
        apply_attribute_entries(context, blocks.take(self.range.start));
    }

    /// Apply the attribute entries that come after the part in traversal
    /// order, innermost container first.
    pub(crate) fn apply_entries_after(&self, context: &mut TraversalContext<'doc>) {
        let blocks = self.container(self.sections.len());
        apply_attribute_entries(context, blocks.skip(self.range.end));
        for (depth, (index, _)) in self.sections.iter().enumerate().rev() {
            apply_attribute_entries(context, self.container(depth).skip(index + 1));
        }
    }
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
/// order, as visiting them would.
fn apply_attribute_entries<'doc>(
    context: &mut TraversalContext<'doc>,
    blocks: impl Iterator<Item = BlockRef<'doc>>,
) {
    for block in blocks {
        apply_node_entries(context, StructuralRef::Block(block));
    }
}

fn apply_node_entries<'doc>(context: &mut TraversalContext<'doc>, node: StructuralRef<'doc>) {
    // `AsciiDoc` cells scope their entries to the cell; other cells hold only
    // paragraphs.
    if matches!(node, StructuralRef::TableCell(_)) {
        return;
    }
    if let StructuralRef::Block(block) = node
        && let BlockKind::DocumentAttribute(entry) = block.kind()
    {
        context.apply(entry);
    }
    for child in node.children() {
        apply_node_entries(context, child);
    }
}

#[cfg(test)]
mod tests {
    use std::{convert::Infallible, ops::Range};

    use acdc_parser::{
        Block, DelimitedBlockType, Document, Options,
        ast::{BlockKind, BlockRef, DocumentRef, SectionRef},
        parse,
    };

    use super::{LocatedSubtree, Subtree, SubtreeError};
    use crate::{
        TraversalContext,
        visitor::{BlockVisitor, DocumentVisitor},
    };

    type Error = Box<dyn std::error::Error>;

    const NESTED: &str = "= Doc
:value: header

Intro.

== One

:value: one

=== One A

First.

:value: one-a

=== One B

Second.

:value: one-b

== Two

Third.

:value: two
";

    /// The section with `id` in the document's section tree.
    fn section<'doc>(document: DocumentRef<'doc>, id: &str) -> Result<SectionRef<'doc>, Error> {
        let mut pending: Vec<_> = document.blocks().collect();
        while let Some(block) = pending.pop() {
            if let BlockKind::Section(section) = block.kind() {
                if section.effective_id().as_deref() == Some(id) {
                    return Ok(section);
                }
                pending.extend(section.blocks());
            }
        }
        Err(format!("no section {id}").into())
    }

    /// Records the value of `value` at each paragraph and at the supplements.
    #[derive(Default)]
    struct Trace(Vec<(&'static str, Option<String>)>);

    impl Trace {
        fn record(&mut self, phase: &'static str, context: &TraversalContext<'_>) {
            let value = context
                .get("value")
                .and_then(|value| value.text())
                .map(str::to_owned);
            self.0.push((phase, value));
        }
    }

    impl<'doc> BlockVisitor<'doc> for Trace {
        type Error = Infallible;

        fn visit_block(
            &mut self,
            context: &mut TraversalContext<'doc>,
            block: BlockRef<'doc>,
        ) -> Result<(), Self::Error> {
            if let BlockKind::Section(section) = block.kind() {
                return context.visit_blocks(self, section.blocks());
            }
            if matches!(block.kind(), BlockKind::Paragraph(_)) {
                self.record("paragraph", context);
            }
            Ok(())
        }
    }

    impl<'doc> DocumentVisitor<'doc> for Trace {
        fn visit_document_start(
            &mut self,
            context: &mut TraversalContext<'doc>,
            _document: DocumentRef<'doc>,
        ) -> Result<(), Self::Error> {
            self.record("start", context);
            Ok(())
        }

        fn visit_document_supplements(
            &mut self,
            context: &mut TraversalContext<'doc>,
            _document: DocumentRef<'doc>,
        ) -> Result<(), Self::Error> {
            self.record("document-supplements", context);
            Ok(())
        }

        fn visit_subtree_blocks(
            &mut self,
            context: &mut TraversalContext<'doc>,
            subtree: &LocatedSubtree<'doc>,
        ) -> Result<(), Self::Error> {
            self.record("subtree-blocks", context);
            context.visit_blocks(self, subtree.blocks())
        }

        fn visit_subtree_supplements(
            &mut self,
            context: &mut TraversalContext<'doc>,
            _subtree: &LocatedSubtree<'doc>,
        ) -> Result<(), Self::Error> {
            self.record("subtree-supplements", context);
            Ok(())
        }
    }

    fn trace(subtree: &LocatedSubtree<'_>) -> Vec<(&'static str, Option<String>)> {
        let mut context = TraversalContext::new(subtree.document().attributes());
        let mut trace = Trace::default();
        let Ok(()) = trace.visit_subtree(&mut context, subtree);
        trace.0
    }

    fn entry(phase: &'static str, value: &str) -> (&'static str, Option<String>) {
        (phase, Some(value.to_owned()))
    }

    #[test]
    fn a_nested_section_sees_the_entries_before_it_in_every_enclosing_section() -> Result<(), Error>
    {
        let parsed = parse(NESTED, &Options::default())?;
        let document = parsed.document();
        let part = LocatedSubtree::find(document, Subtree::Section(section(document, "_one_b")?))?;
        assert_eq!(
            trace(&part),
            [
                entry("subtree-blocks", "one-a"),
                entry("paragraph", "one-a"),
                entry("subtree-supplements", "two"),
            ]
        );
        Ok(())
    }

    #[test]
    fn a_block_range_sees_the_entries_before_it_and_its_own() -> Result<(), Error> {
        let parsed = parse(NESTED, &Options::default())?;
        let document = parsed.document();
        let part = LocatedSubtree::find(document, Subtree::Blocks(1..2))?;
        assert_eq!(
            trace(&part),
            [
                entry("subtree-blocks", "header"),
                entry("paragraph", "one"),
                entry("paragraph", "one-a"),
                entry("subtree-supplements", "two"),
            ]
        );
        let part = LocatedSubtree::find(document, Subtree::Blocks(0..1))?;
        assert_eq!(
            trace(&part),
            [
                entry("subtree-blocks", "header"),
                entry("paragraph", "header"),
                entry("subtree-supplements", "two"),
            ]
        );
        Ok(())
    }

    #[test]
    fn subtree_blocks_are_the_selected_part() -> Result<(), Error> {
        let parsed = parse(NESTED, &Options::default())?;
        let document = parsed.document();
        let one_a = section(document, "_one_a")?;
        let part = LocatedSubtree::find(document, Subtree::Section(one_a))?;
        let blocks: Vec<_> = part.blocks().collect();
        let [block] = blocks.as_slice() else {
            return Err(format!("expected one block: {blocks:?}").into());
        };
        assert!(
            matches!(block.kind(), BlockKind::Section(found) if found == one_a),
            "{block:?}"
        );
        let part = LocatedSubtree::find(document, Subtree::Blocks(1..3))?;
        assert_eq!(part.blocks().count(), 2);
        let end = document.blocks().count();
        let part = LocatedSubtree::find(document, Subtree::Blocks(end..end))?;
        assert_eq!(part.blocks().count(), 0);
        Ok(())
    }

    #[test]
    fn parts_outside_the_document_are_rejected() -> Result<(), Error> {
        let parsed = parse("= Doc\n\n== One\n\nText.\n", &Options::default())?;
        let other = parse("= Other\n\n== One\n\nText.\n", &Options::default())?;
        let document = parsed.document();
        let foreign = section(other.document(), "_one")?;
        let result = LocatedSubtree::find(document, Subtree::Section(foreign));
        assert!(
            matches!(result, Err(SubtreeError::SectionNotFound)),
            "{result:?}"
        );
        let result = LocatedSubtree::find(document, Subtree::Blocks(0..2));
        assert!(
            matches!(&result, Err(SubtreeError::BlocksOutOfRange { range, len: 1 }) if *range == (0..2)),
            "{result:?}"
        );
        let reversed = Range { start: 1, end: 0 };
        let result = LocatedSubtree::find(document, Subtree::Blocks(reversed));
        assert!(
            matches!(&result, Err(SubtreeError::BlocksOutOfRange { len: 1, .. })),
            "{result:?}"
        );
        Ok(())
    }

    /// Move the first section's attribute entry into the first cell of its
    /// table, as an edit could. The parser keeps entries in a cell as the
    /// cell's initial attributes instead.
    fn move_entry_into_cell(document: &mut Document<'_>) -> Result<(), Error> {
        let mut blocks: Vec<_> = document.take_blocks().collect();
        let Some(Block::Section(section)) = blocks.first_mut() else {
            return Err("no section".into());
        };
        let mut content: Vec<_> = section.take_blocks().collect();
        let entry = content
            .iter()
            .position(|block| matches!(block, Block::DocumentAttribute(_)))
            .ok_or("no attribute entry")?;
        let entry = content.remove(entry);
        let Some(Block::DelimitedBlock(delimited)) = content.first_mut() else {
            return Err("no table".into());
        };
        let DelimitedBlockType::DelimitedTable(mut table) = delimited.clone_body() else {
            return Err("no table".into());
        };
        let mut rows: Vec<_> = table.take_rows().collect();
        let row = rows.first_mut().ok_or("no row")?;
        let mut cells: Vec<_> = row.take_cells().collect();
        cells.first_mut().ok_or("no cell")?.push_block(entry);
        row.set_cells(cells);
        table.set_rows(rows);
        delimited.replace_body(DelimitedBlockType::DelimitedTable(table));
        section.set_blocks(content);
        document.set_blocks(blocks);
        Ok(())
    }

    #[test]
    fn entries_in_a_table_cell_stay_in_the_cell() -> Result<(), Error> {
        let parsed = parse(
            "= Doc\n\n== One\n\n:value: one\n\n|===\n|Cell\n|===\n\n== Two\n\nText.\n",
            &Options::default(),
        )?;
        let mut owned = Document::from(parsed.document());
        move_entry_into_cell(&mut owned)?;
        let document = DocumentRef::from(&owned);
        let part = LocatedSubtree::find(document, Subtree::Section(section(document, "_two")?))?;
        assert_eq!(
            trace(&part),
            [
                ("subtree-blocks", None),
                ("paragraph", None),
                ("subtree-supplements", None),
            ]
        );
        let part = LocatedSubtree::find(document, Subtree::Blocks(0..1))?;
        assert_eq!(
            trace(&part),
            [("subtree-blocks", None), ("subtree-supplements", None)]
        );
        Ok(())
    }
}
