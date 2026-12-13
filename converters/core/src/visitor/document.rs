use acdc_parser::ast::{BlockKind, DocumentRef, HeaderRef};

use crate::{TraversalContext, subtree::LocatedSubtree};

use super::{BlockVisitor, is_non_content_block};

/// Returns the index of the first top-level section when a preamble precedes it.
///
/// A preamble needs a header, a section, and a block before that section that
/// [`is_non_content_block`] does not skip.
#[must_use]
fn preamble_end(document: DocumentRef<'_>) -> Option<usize> {
    document.header()?;
    let first_section = document
        .blocks()
        .position(|block| matches!(block.kind(), BlockKind::Section(_)))?;
    document
        .blocks()
        .take(first_section)
        .any(|block| !is_non_content_block(block))
        .then_some(first_section)
}

/// Document framing hooks over typed reads.
///
/// The default traversal visits the frame, header, body, and supplements in that
/// order. Blocks go through [`TraversalContext::visit_block`]; callbacks select
/// their children and content. Framing and header hooks default to no-ops.
pub trait DocumentVisitor<'doc>: BlockVisitor<'doc> {
    /// Visit the frame, header, top-level blocks, and supplements.
    ///
    /// A preamble is wrapped only when a header and a section are present, and
    /// a block before the section is not [`is_non_content_block`].
    ///
    /// # Errors
    ///
    /// Returns the first callback error without running later hooks.
    fn visit_document(
        &mut self,
        context: &mut TraversalContext<'doc>,
        document: DocumentRef<'doc>,
    ) -> Result<(), Self::Error> {
        context.with_document(document, |context| {
            self.visit_document_start(context, document)?;
            if let Some(header) = document.header() {
                self.visit_header(context, header)?;
            }
            self.visit_body_content_start(context, document)?;

            let preamble_end_index = preamble_end(document);
            if preamble_end_index.is_some() {
                self.visit_preamble_start(context, document)?;
            }
            for (index, block) in document.blocks().enumerate() {
                if preamble_end_index == Some(index) {
                    self.visit_preamble_end(context, document)?;
                }
                context.visit_block(self, block)?;
            }
            self.visit_document_supplements(context, document)?;
            self.visit_document_end(context, document)
        })
    }

    /// Start the document frame before visiting its header or body.
    ///
    /// # Errors
    ///
    /// Return an error to stop traversal.
    fn visit_document_start(
        &mut self,
        _context: &mut TraversalContext<'doc>,
        _document: DocumentRef<'doc>,
    ) -> Result<(), Self::Error> {
        Ok(())
    }

    /// Handle the header, selecting any title, subtitle, or author content.
    ///
    /// # Errors
    ///
    /// Return an error to stop traversal.
    fn visit_header(
        &mut self,
        _context: &mut TraversalContext<'doc>,
        _header: HeaderRef<'doc>,
    ) -> Result<(), Self::Error> {
        Ok(())
    }

    /// Start the body after the optional header and before any blocks.
    ///
    /// # Errors
    ///
    /// Return an error to stop traversal.
    fn visit_body_content_start(
        &mut self,
        _context: &mut TraversalContext<'doc>,
        _document: DocumentRef<'doc>,
    ) -> Result<(), Self::Error> {
        Ok(())
    }

    /// Open a preamble wrapper before its first block.
    ///
    /// # Errors
    ///
    /// Return an error to stop traversal.
    fn visit_preamble_start(
        &mut self,
        _context: &mut TraversalContext<'doc>,
        _document: DocumentRef<'doc>,
    ) -> Result<(), Self::Error> {
        Ok(())
    }

    /// Close the preamble wrapper before dispatching the first section.
    ///
    /// # Errors
    ///
    /// Return an error to stop traversal.
    fn visit_preamble_end(
        &mut self,
        _context: &mut TraversalContext<'doc>,
        _document: DocumentRef<'doc>,
    ) -> Result<(), Self::Error> {
        Ok(())
    }

    /// Handle supplements after the body and before closing the frame.
    ///
    /// # Errors
    ///
    /// Return an error to stop traversal.
    fn visit_document_supplements(
        &mut self,
        _context: &mut TraversalContext<'doc>,
        _document: DocumentRef<'doc>,
    ) -> Result<(), Self::Error> {
        Ok(())
    }

    /// Close the document frame after its supplements.
    ///
    /// # Errors
    ///
    /// Return an error to stop traversal.
    fn visit_document_end(
        &mut self,
        _context: &mut TraversalContext<'doc>,
        _document: DocumentRef<'doc>,
    ) -> Result<(), Self::Error> {
        Ok(())
    }

    /// Visit one part of the document as the whole document's traversal
    /// visits it, then the part's supplements.
    ///
    /// Body attribute entries before the part apply first, except those
    /// scoped to `AsciiDoc` table cells. Entries after it apply before
    /// [`Self::visit_subtree_supplements`], as entries after the body apply
    /// before [`Self::visit_document_supplements`]. The frame, header and
    /// preamble hooks don't run.
    ///
    /// # Errors
    ///
    /// Returns the first callback error without running later hooks.
    fn visit_subtree(
        &mut self,
        context: &mut TraversalContext<'doc>,
        subtree: &LocatedSubtree<'doc>,
    ) -> Result<(), Self::Error> {
        context.with_document(subtree.document(), |context| {
            subtree.apply_entries_before(context);
            self.visit_subtree_blocks(context, subtree)?;
            subtree.apply_entries_after(context);
            self.visit_subtree_supplements(context, subtree)
        })
    }

    /// Visit a part's blocks, in source order.
    ///
    /// The default dispatches each of [`LocatedSubtree::blocks`] through
    /// [`TraversalContext::visit_blocks`]. Override it to lay the blocks out
    /// as the backend lays out a document's top-level blocks, for example to
    /// separate them.
    ///
    /// # Errors
    ///
    /// Return an error to stop traversal.
    fn visit_subtree_blocks(
        &mut self,
        context: &mut TraversalContext<'doc>,
        subtree: &LocatedSubtree<'doc>,
    ) -> Result<(), Self::Error> {
        context.visit_blocks(self, subtree.blocks())
    }

    /// Handle a part's supplements, such as the definitions of the footnotes
    /// it references, after its blocks.
    ///
    /// # Errors
    ///
    /// Return an error to stop traversal.
    fn visit_subtree_supplements(
        &mut self,
        _context: &mut TraversalContext<'doc>,
        _subtree: &LocatedSubtree<'doc>,
    ) -> Result<(), Self::Error> {
        Ok(())
    }
}
