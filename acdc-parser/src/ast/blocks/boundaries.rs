use std::borrow::Cow;

use crate::{
    CommentKind,
    ast::{AnchorRef, SourceRef},
};

use super::{
    AttributesRef, AudioRef, CommentRef, ContentRef, DiscreteHeadingRef, ElementIdRef,
    PageBreakRef, TableOfContentsRef, ThematicBreakRef, TokensRef, VideoRef,
};

macro_rules! metadata_reads {
    ($($name:ident, $owner:ident, $attributes:ident);+ $(;)?) => {
        $(
            impl<'doc> $name<'doc> {
                /// Read this element's retained attributes.
                #[must_use]
                pub fn attributes(self) -> AttributesRef<'doc> {
                    AttributesRef::$attributes(self.node)
                }

                /// The primary ID, if present.
                #[must_use]
                pub fn id(self) -> Option<ElementIdRef<'doc>> {
                    self.attributes().id()
                }

                /// The dedicated ID, when present, followed by the retained anchor list.
                pub fn anchors(self) -> impl Iterator<Item = AnchorRef<'doc>> + Send + Sync + 'doc {
                    self.attributes().anchors()
                }

                /// The retained block style.
                #[must_use]
                pub fn style(self) -> Option<&'doc str> {
                    self.attributes().style()
                }

                /// Role tokens in their retained order.
                #[must_use]
                pub fn roles(self) -> TokensRef<'doc> {
                    self.attributes().roles()
                }

                /// Option tokens in their retained order.
                #[must_use]
                pub fn options(self) -> TokensRef<'doc> {
                    self.attributes().options()
                }
            }

            impl<'doc> From<&'doc crate::$owner<'doc>> for $name<'doc> {
                fn from(owner: &'doc crate::$owner<'doc>) -> Self {
                    Self::new(owner)
                }
            }
        )+
    };
}

metadata_reads!(
    AudioRef, Audio, audio;
    VideoRef, Video, video;
    TableOfContentsRef, TableOfContents, table_of_contents;
    DiscreteHeadingRef, DiscreteHeading, discrete_header;
    PageBreakRef, PageBreak, page_break;
);

macro_rules! title_reads {
    ($($name:ident),+ $(,)?) => {
        $(
            impl<'doc> $name<'doc> {
                /// The title, including an explicitly empty title.
                #[must_use]
                pub fn title(self) -> Option<ContentRef<'doc>> {
                    self.node.title.content()
                }
            }
        )+
    };
}

title_reads!(
    AudioRef,
    VideoRef,
    DiscreteHeadingRef,
    PageBreakRef,
    ThematicBreakRef
);

macro_rules! media_reads {
    ($($name:ident),+ $(,)?) => {
        $(
            impl<'doc> $name<'doc> {
                /// The complete target before converter resolution, without splitting commas.
                #[must_use]
                pub fn source(self) -> SourceRef<'doc> {
                    SourceRef::from(&self.node.source)
                }

                /// Authored caption content, separate from the title and generated counters.
                #[must_use]
                pub fn caption_content(self) -> Option<ContentRef<'doc>> {
                    self.node.metadata.caption_content().map(ContentRef::from)
                }
            }
        )+
    };
}

media_reads!(AudioRef, VideoRef);

/// Copies the video's current values and source locations. The copy can still
/// borrow source text; changing it does not update the original.
impl<'doc> From<VideoRef<'doc>> for crate::Video<'doc> {
    fn from(video: VideoRef<'doc>) -> Self {
        video.node.clone()
    }
}

impl<'doc> DiscreteHeadingRef<'doc> {
    /// Resolve the heading ID from the explicit ID, last anchor, parser-assigned
    /// ID, or title.
    ///
    /// Title-derived fallbacks are not assigned or checked for collisions. A
    /// heading parsed while `sectids` was unset has no ID unless it has an
    /// explicit one; this still derives one from its title. Use
    /// [`Self::effective_id`] to tell whether the heading has an ID.
    #[must_use]
    pub fn resolve_id(self) -> Cow<'doc, str> {
        self.node
            .effective_id()
            .unwrap_or_else(|| Cow::Owned(self.node.derived_id()))
    }

    /// Return the heading ID, or `None` when the heading has none.
    ///
    /// This is [`Self::resolve_id`], except for a heading parsed while `sectids`
    /// was unset and without an explicit ID: it has no ID and no reference
    /// target. An empty generated ID is still an ID.
    #[must_use]
    pub fn effective_id(self) -> Option<Cow<'doc, str>> {
        self.node.effective_id()
    }

    /// The heading's parsed level; discrete headings do not create sections.
    #[must_use]
    pub fn level(self) -> u8 {
        self.node.level
    }
}

impl<'doc> ThematicBreakRef<'doc> {
    /// The retained title and primary ID. Thematic breaks have no scalar attribute map.
    #[must_use]
    pub fn attributes(self) -> AttributesRef<'doc> {
        AttributesRef::thematic_break(self.node)
    }

    /// The last retained anchor's ID, if present.
    #[must_use]
    pub fn id(self) -> Option<ElementIdRef<'doc>> {
        self.attributes().id()
    }

    /// Anchors in their retained order.
    pub fn anchors(self) -> impl Iterator<Item = AnchorRef<'doc>> + Send + Sync + 'doc {
        self.attributes().anchors()
    }
}

impl<'doc> From<&'doc crate::ThematicBreak<'doc>> for ThematicBreakRef<'doc> {
    fn from(owner: &'doc crate::ThematicBreak<'doc>) -> Self {
        Self::new(owner)
    }
}

impl<'doc> CommentRef<'doc> {
    /// Whether this retained comment came from a line or a styled paragraph.
    #[must_use]
    pub fn kind(self) -> CommentKind {
        self.node.kind
    }

    /// Retained comment text, without inline parsing or whitespace normalization.
    #[must_use]
    pub fn text(self) -> &'doc str {
        &self.node.content
    }
}

impl<'doc> From<&'doc crate::Comment<'doc>> for CommentRef<'doc> {
    fn from(owner: &'doc crate::Comment<'doc>) -> Self {
        Self::new(owner)
    }
}
