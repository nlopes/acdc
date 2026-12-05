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
    pub(crate) fn new(inlines: Vec<InlineNode<'a>>) -> Self {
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
