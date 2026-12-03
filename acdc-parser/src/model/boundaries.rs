//! Construction and detached edits for structural boundary blocks.

use std::borrow::Cow;

use super::{
    Anchor, BlockMetadata, DiscreteHeading, Location, Section, TableOfContents, ThematicBreak,
    TitleSlot, section::SectionIdSettings,
};
#[cfg(test)]
use super::{Comment, CommentKind, Content};

impl<'a> TableOfContents<'a> {
    /// Edit the metadata in place. Document registrations are not updated.
    pub fn metadata_mut(&mut self) -> &mut BlockMetadata<'a> {
        &mut self.metadata
    }
}

impl<'a> DiscreteHeading<'a> {
    /// Construct a discrete heading without assigning an ID or registering a target.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn new(title: impl Into<Content<'a>>, level: u8, location: Location) -> Self {
        Self {
            metadata: BlockMetadata::default(),
            title: TitleSlot::from(Some(title.into())),
            level,
            id: None,
            id_settings: SectionIdSettings::default(),
            reference_text: None,
            location,
        }
    }

    pub(crate) fn parsed(
        metadata: BlockMetadata<'a>,
        title: TitleSlot<'a>,
        level: u8,
        id_settings: SectionIdSettings<'a>,
        location: Location,
    ) -> Self {
        Self {
            metadata,
            title,
            level,
            id: None,
            id_settings,
            reference_text: None,
            location,
        }
    }

    /// Return the heading ID, or `None` when the heading has none.
    ///
    /// The ID is the explicit ID, the parser-assigned ID, or a title-derived
    /// fallback without collision checks. A heading parsed while `sectids` was
    /// unset has no ID unless it has an explicit one.
    pub(crate) fn effective_id(&self) -> Option<Cow<'a, str>> {
        if let Some(id) = Section::explicit_id(&self.metadata).or(self.id.as_ref()) {
            return Some(id.clone());
        }
        self.id_settings
            .sectids
            .then(|| Cow::Owned(self.derived_id()))
    }

    /// Derive the heading ID from its title, without collision checks.
    pub(crate) fn derived_id(&self) -> String {
        self.id_settings
            .derive(&self.metadata, self.title.as_inlines())
    }
}

impl<'a> ThematicBreak<'a> {
    /// Construct a thematic break with no title or anchors.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn new(location: Location) -> Self {
        Self {
            location,
            ..Self::default()
        }
    }

    /// The final retained anchor, if any.
    pub(crate) fn primary_anchor(&self) -> Option<&Anchor<'a>> {
        self.anchors.last()
    }

    /// Edit anchors in place. Reference catalogs are not rebuilt.
    #[cfg(test)]
    pub(crate) fn anchors_mut(&mut self) -> &mut Vec<Anchor<'a>> {
        &mut self.anchors
    }
}

#[cfg(test)]
impl<'a> Comment<'a> {
    /// Construct a comment without interpreting or normalizing its text.
    #[must_use]
    pub(crate) fn new(
        kind: CommentKind,
        text: impl Into<Cow<'a, str>>,
        location: Location,
    ) -> Self {
        let text = text.into();
        Self {
            kind,
            content: text,
            location,
            prefix_events: None,
        }
    }
}
