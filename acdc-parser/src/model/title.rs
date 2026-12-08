use serde::{Serialize, Serializer};

use super::{Content, InlineNode};

/// A document, section, or block title, including whether one was supplied.
///
/// `None` content is absent, and an empty `Some` is a supplied empty title.
///
/// Serialization emits the inline array. A containing block omits an absent title.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct TitleSlot<'a> {
    content: Option<Content<'a>>,
}

impl<'a> TitleSlot<'a> {
    /// A present title, including an explicitly empty one.
    pub(crate) fn new(inlines: Vec<InlineNode<'a>>) -> Self {
        Self::from(Some(Content::new(inlines)))
    }

    /// Whether a title was supplied, independently of its text length.
    pub(crate) fn is_present(&self) -> bool {
        self.content.is_some()
    }

    /// Whether the title has no inline nodes, including an absent title.
    pub(crate) fn is_empty(&self) -> bool {
        self.as_inlines().is_empty()
    }

    pub(crate) fn as_content(&self) -> Option<&Content<'a>> {
        self.content.as_ref()
    }

    /// The title's inline nodes, or an empty vector if absent.
    pub(crate) fn into_inlines(self) -> Vec<InlineNode<'a>> {
        self.content.map_or_else(Vec::new, Content::into_inlines)
    }

    pub(crate) fn as_inlines(&self) -> &[InlineNode<'a>] {
        self.content.as_ref().map_or(&[], Content::inlines)
    }

    pub(crate) fn inlines_mut(&mut self) -> &mut [InlineNode<'a>] {
        self.content
            .as_mut()
            .map_or(&mut [], |content| content.inlines_mut().as_mut_slice())
    }
}

impl<'a> From<Option<Content<'a>>> for TitleSlot<'a> {
    fn from(content: Option<Content<'a>>) -> Self {
        Self { content }
    }
}

impl Serialize for TitleSlot<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.as_inlines().serialize(serializer)
    }
}
