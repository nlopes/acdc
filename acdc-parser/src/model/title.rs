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
    // A heading and its catalog entry usually have identical content.
    // Extension edits and location walks get independent copies on write.
    content: Option<Arc<TitleContent<'a>>>,
    source: Option<Arc<crate::extensions::TitleSource<'a>>>,
}

#[derive(Clone, Debug)]
struct TitleContent<'a> {
    nodes: Content<'a>,
    // After attribute expansion, before formatting. Keep this with the parsed
    // title so untitled blocks need no extra storage.
    natural: Option<&'a str>,
}

impl PartialEq for TitleSlot<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.as_content() == other.as_content()
    }
}

impl<'a> TitleSlot<'a> {
    /// A present title, including an explicitly empty one.
    pub(crate) fn new(inlines: Vec<InlineNode<'a>>) -> Self {
        Self::from(Some(Content::new(inlines)))
    }

    pub(crate) fn block(inlines: Vec<InlineNode<'a>>, natural: &'a str) -> Self {
        Self {
            content: Some(Arc::new(TitleContent {
                nodes: Content::new(inlines),
                natural: Some(natural),
            })),
            source: None,
        }
    }

    pub(crate) fn natural(&self) -> Option<&'a str> {
        self.content.as_ref()?.natural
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
        self.content.as_ref().map(|title| &title.nodes)
    }

    pub(crate) fn as_content_mut(&mut self) -> Option<&mut Content<'a>> {
        self.content
            .as_mut()
            .map(|title| &mut Arc::make_mut(title).nodes)
    }

    pub(crate) fn shares_storage(&self, other: &Self) -> bool {
        fn same<T>(left: Option<&Arc<T>>, right: Option<&Arc<T>>) -> bool {
            match (left, right) {
                (Some(left), Some(right)) => Arc::ptr_eq(left, right),
                (None, None) => true,
                _ => false,
            }
        }
        same(self.content.as_ref(), other.content.as_ref())
            && same(self.source.as_ref(), other.source.as_ref())
    }

    pub(crate) fn share_content(&mut self, other: &Self) {
        if self.as_content() == other.as_content() && self.natural() == other.natural() {
            self.content.clone_from(&other.content);
        }
    }

    /// The title's inline nodes, or an empty vector if absent.
    pub(crate) fn into_inlines(self) -> Vec<InlineNode<'a>> {
        self.content.map_or_else(Vec::new, |content| {
            Arc::unwrap_or_clone(content).nodes.into_inlines()
        })
    }

    pub(crate) fn as_inlines(&self) -> &[InlineNode<'a>] {
        self.as_content().map_or(&[], Content::inlines)
    }

    pub(crate) fn inlines_mut(&mut self) -> &mut [InlineNode<'a>] {
        self.as_content_mut()
            .map_or(&mut [], |content| content.inlines_mut().as_mut_slice())
    }
}

impl<'a> From<Option<Content<'a>>> for TitleSlot<'a> {
    fn from(content: Option<Content<'a>>) -> Self {
        Self {
            content: content.map(|nodes| {
                Arc::new(TitleContent {
                    nodes,
                    natural: None,
                })
            }),
            source: None,
        }
    }
}

impl Serialize for TitleSlot<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.as_inlines().serialize(serializer)
    }
}
