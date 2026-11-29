use serde::{Serialize, Serializer};
use std::sync::Arc;

use super::{Content, InlineNode};

/// A title's content and, for authored titles, the input extensions can read.
///
/// The public API exposes `Option<Content>`: `None` is absent, and an empty
/// `Some` is a supplied empty title. Keeping the retained source beside the
/// content means moving a title moves its source, while a replacement title
/// starts without one.
///
/// Serialization emits the inline array. A containing block omits an absent title.
/// The retained source does not participate in equality or serialization.
#[derive(Clone, Debug, Default)]
pub(crate) struct TitleSlot<'a> {
    content: Option<Content<'a>>,
    source: Option<Arc<crate::extensions::TitleSource<'a>>>,
}

impl PartialEq for TitleSlot<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.content == other.content
    }
}

impl<'a> TitleSlot<'a> {
    /// A present title, including an explicitly empty one.
    pub(crate) fn new(inlines: Vec<InlineNode<'a>>) -> Self {
        Self::from(Some(Content::new(inlines)))
    }

    pub(crate) fn with_source(
        mut self,
        source: Option<Arc<crate::extensions::TitleSource<'a>>>,
    ) -> Self {
        self.source = source;
        self
    }

    pub(crate) fn source(&self) -> Option<&crate::extensions::TitleSource<'a>> {
        self.source.as_deref()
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

    /// The title content, dropping any retained source.
    pub(crate) fn into_content(self) -> Option<Content<'a>> {
        self.content
    }

    /// The title's inline nodes, or an empty vector if absent.
    pub(crate) fn into_inlines(self) -> Vec<InlineNode<'a>> {
        self.content.map_or_else(Vec::new, Content::into_inlines)
    }

    pub(crate) fn as_inlines(&self) -> &[InlineNode<'a>] {
        self.content.as_ref().map_or(&[], Content::as_inlines)
    }

    pub(crate) fn inlines_mut(&mut self) -> &mut [InlineNode<'a>] {
        self.content
            .as_mut()
            .map_or(&mut [], |content| content.inlines_mut().as_mut_slice())
    }
}

impl<'a> From<Option<Content<'a>>> for TitleSlot<'a> {
    fn from(content: Option<Content<'a>>) -> Self {
        Self {
            content,
            source: None,
        }
    }
}

impl Serialize for TitleSlot<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.as_inlines().serialize(serializer)
    }
}
