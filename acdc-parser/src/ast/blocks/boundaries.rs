use std::borrow::Cow;

use crate::{CommentKind, ast::SourceRef};

use super::{AudioRef, CommentRef, ContentRef, DiscreteHeadingRef, VideoRef};

macro_rules! media_reads {
    ($($name:ident),+ $(,)?) => {
        $(
            impl<'doc> $name<'doc> {
                /// The complete target before converter resolution, without splitting commas.
                #[must_use]
                pub fn source(self) -> SourceRef<'doc> {
                    SourceRef::from(&self.node.source)
                }
            }
        )+
    };
}

media_reads!(AudioRef, VideoRef);

#[cfg(test)]
impl<'doc> From<&'doc crate::Audio<'doc>> for AudioRef<'doc> {
    fn from(owner: &'doc crate::Audio<'doc>) -> Self {
        Self::new(owner)
    }
}

#[cfg(test)]
impl<'doc> From<&'doc crate::Video<'doc>> for VideoRef<'doc> {
    fn from(owner: &'doc crate::Video<'doc>) -> Self {
        Self::new(owner)
    }
}

/// Copies the video's current values and source locations. The copy can still
/// borrow source text; changing it does not update the original.
#[cfg(test)]
impl<'doc> From<VideoRef<'doc>> for crate::Video<'doc> {
    fn from(video: VideoRef<'doc>) -> Self {
        video.node.clone()
    }
}

impl<'doc> DiscreteHeadingRef<'doc> {
    /// The heading text, including an explicitly empty heading.
    ///
    /// The same content as `metadata().title()`.
    #[must_use]
    pub fn title(self) -> Option<ContentRef<'doc>> {
        self.node.title.content()
    }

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
