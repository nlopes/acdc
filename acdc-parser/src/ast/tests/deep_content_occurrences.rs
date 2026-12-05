//! Content walks over inline nesting deeper than any source produces run on a
//! small stack. `tests/allocations` measures their storage on parsed nesting.

use crate::{
    Block, FormatKind, Formatted, FormattingForm, InlineNode, Location, Paragraph, ast::BlockRef,
};

#[test]
fn deep_inline_walk_and_skipping_do_not_recurse() -> Result<(), Box<dyn std::error::Error>> {
    let result = std::thread::Builder::new()
        .stack_size(128 * 1024)
        .spawn(|| {
            let mut content = Vec::new();
            for _ in 0..4096 {
                content = vec![InlineNode::Formatted(Formatted::new(
                    FormatKind::Bold,
                    FormattingForm::Constrained,
                    content,
                    Location::default(),
                ))];
            }
            let block = Block::Paragraph(Paragraph::new(content, Location::default()));
            let root = BlockRef::from(&block);
            let mut skipped = root.content_occurrences();
            assert!(skipped.next().is_some());
            skipped.skip_descendants();
            assert!(skipped.next().is_none());
            drop(skipped);
            assert_eq!(root.content_occurrences().count(), 4097);
            // Dismantle iteratively: dropping the nested tree would recurse.
            if let Block::Paragraph(mut paragraph) = block {
                let mut pending: Vec<_> = std::mem::take(paragraph.content_mut()).into_inlines();
                while let Some(inline) = pending.pop() {
                    if let InlineNode::Formatted(mut span) = inline {
                        pending.extend(std::mem::take(span.content_mut()).into_inlines());
                    }
                }
            }
        })?
        .join();
    assert!(result.is_ok());
    Ok(())
}
