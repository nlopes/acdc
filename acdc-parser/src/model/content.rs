use serde::Serialize;

use super::InlineNode;

/// Owned inline content: a paragraph body, a title, link text, or an attribute value.
///
/// The counterpart of [`crate::ast::ContentRef`]. Optional content uses
/// `Option<Content>`: `None` is absent, while an empty `Some` remains present.
/// Constructors and setters accept `impl Into<Content>`, so a `Vec<InlineNode>`
/// converts directly. Read the nodes with [`Self::inlines`], or use
/// [`Self::into_inlines`] to transfer prepared nodes.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(transparent)]
#[non_exhaustive]
pub(crate) struct Content<'a>(Vec<InlineNode<'a>>);

impl<'a> Content<'a> {
    /// Construct content from prepared inline nodes.
    #[must_use]
    pub(crate) fn new(mut inlines: Vec<InlineNode<'a>>) -> Self {
        // Avoid reallocating nearly full vectors. A short paragraph or title
        // often uses just one of the four slots allocated on the first push.
        if inlines.capacity() - inlines.len() > inlines.len() / 2 {
            inlines.shrink_to_fit();
        }
        Self(inlines)
    }

    /// Consume the content, retaining its inline nodes.
    #[must_use]
    pub(crate) fn into_inlines(self) -> Vec<InlineNode<'a>> {
        self.0
    }

    /// Whether this content contains no inline nodes.
    #[must_use]
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Number of direct inline nodes.
    #[must_use]
    pub(crate) fn len(&self) -> usize {
        self.0.len()
    }

    /// Direct inline nodes in content order.
    #[must_use]
    pub(crate) fn inlines(&self) -> &[InlineNode<'a>] {
        &self.0
    }

    /// Edit the direct inline nodes in place.
    pub(crate) fn inlines_mut(&mut self) -> &mut Vec<InlineNode<'a>> {
        &mut self.0
    }

    pub(crate) fn push(&mut self, inline: InlineNode<'a>) {
        self.0.push(inline);
    }
}

impl<'a> From<Vec<InlineNode<'a>>> for Content<'a> {
    fn from(inlines: Vec<InlineNode<'a>>) -> Self {
        Self::new(inlines)
    }
}

impl<'a> FromIterator<InlineNode<'a>> for Content<'a> {
    fn from_iter<I: IntoIterator<Item = InlineNode<'a>>>(inlines: I) -> Self {
        Self::new(inlines.into_iter().collect())
    }
}

/// Deferred element content, consumed only after attribute precedence is settled.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PendingContentAttribute<'a> {
    pub(crate) source: &'a str,
    pub(crate) input: usize,
    pub(crate) mode: crate::grammar::BlockAttributeMode,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Location, Plain};

    #[test]
    fn short_inline_content_releases_unused_slots() {
        let mut nodes = Vec::with_capacity(32);
        nodes.push(InlineNode::Plain(Plain::new("one", Location::default())));
        let mut content = Content::new(nodes);
        assert_eq!(content.0.capacity(), 1);
        content.push(InlineNode::Plain(Plain::new("two", Location::default())));
        assert_eq!(content.len(), 2);
    }

    #[test]
    #[cfg(target_pointer_width = "64")]
    fn inline_slot_fits_plain_text_and_one_extra_word() {
        assert!(size_of::<InlineNode<'_>>() <= size_of::<Plain<'_>>() + size_of::<usize>());
    }
}
