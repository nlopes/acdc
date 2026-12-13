//! Converter callbacks over typed AST reads.
//!
//! Use `DocumentVisitor` for document framing, `BlockVisitor` for block dispatch,
//! and `InlineVisitor` for inline content. Callbacks select their children;
//! nested blocks pass through `TraversalContext` to replay document attributes.

use acdc_parser::ast::{BlockKind, BlockRef, InlineKind, InlineRef};

mod block;
mod document;
mod inline;

pub use block::BlockVisitor;
pub use document::DocumentVisitor;
pub use inline::InlineVisitor;

/// Returns true for comments of every form and document attribute entries.
///
/// The tree keeps them, but asciidoctor drops them while parsing, so checks
/// that look at neighboring blocks must skip them.
#[must_use]
pub fn is_non_content_block(block: BlockRef<'_>) -> bool {
    matches!(
        block.kind(),
        BlockKind::Comment(_) | BlockKind::DelimitedComment(_) | BlockKind::DocumentAttribute(_)
    )
}

/// Returns true if the inline node is a formatting span whose children
/// should suppress em-dash boundary replacement at string start/end.
#[must_use]
pub fn is_formatting_span<'inline>(node: impl Into<InlineRef<'inline>>) -> bool {
    matches!(node.into().kind(), InlineKind::Formatted(_))
}
