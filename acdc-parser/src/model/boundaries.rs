//! Construction and detached edits for structural boundary blocks.

use std::borrow::Cow;

use super::Content;
use super::{
    Anchor, BlockMetadata, Comment, CommentKind, DiscreteHeading, DocumentAttribute, Location,
    PageBreak, Section, TableOfContents, ThematicBreak, TitleSlot, section::SectionIdSettings,
};

macro_rules! metadata_edits {
    ($($name:ident),+ $(,)?) => {
        $(
            impl<'a> $name<'a> {
                /// Replace metadata without shadowing dedicated fields.
                ///
                /// # Errors
                /// Rejects conflicting scalar attributes without changing the block.
                pub fn set_metadata(
                    &mut self,
                    metadata: BlockMetadata<'a>,
                ) -> Result<(), crate::ReservedAttribute> {
                    metadata.validate_attributes(&[])?;
                    self.metadata = metadata;
                    Ok(())
                }

                /// Attach checked metadata without interpreting its content.
                ///
                /// # Errors
                /// Rejects scalar attributes for dedicated fields.
                pub fn with_metadata(
                    mut self,
                    metadata: BlockMetadata<'a>,
                ) -> Result<Self, crate::ReservedAttribute> {
                    self.set_metadata(metadata)?;
                    Ok(self)
                }

                /// Copy metadata to prepare a checked replacement.
                #[must_use]
                pub fn clone_metadata(&self) -> BlockMetadata<'a> {
                    self.metadata.clone()
                }

                /// Remove metadata without rebuilding document registrations.
                #[must_use]
                pub fn take_metadata(&mut self) -> BlockMetadata<'a> {
                    std::mem::take(&mut self.metadata)
                }
            }
        )+
    };
}

metadata_edits!(DiscreteHeading, PageBreak, TableOfContents);

macro_rules! title_edits {
    ($($name:ident),+ $(,)?) => {
        $(
            impl<'a> $name<'a> {
                /// Replace the prepared title, including an explicitly empty value.
                pub fn set_title(&mut self, title: Option<Content<'a>>) {
                    self.title = TitleSlot::from(title);
                }

                /// Attach a prepared title without parsing or registering content.
                #[must_use]
                pub fn with_title(mut self, title: impl Into<Content<'a>>) -> Self {
                    self.set_title(Some(title.into()));
                    self
                }

                /// Remove the title, leaving it absent.
                #[must_use]
                pub fn take_title(&mut self) -> Option<Content<'a>> {
                    std::mem::take(&mut self.title).into_content()
                }
            }
        )+
    };
}

title_edits!(DiscreteHeading, PageBreak, ThematicBreak);

macro_rules! location_edits {
    ($($name:ident),+ $(,)?) => {
        $(
            impl $name<'_> {
                /// Replace the block span without relocating content or rebuilding registrations.
                pub fn set_location(&mut self, location: Location) {
                    self.location = location;
                }
            }
        )+
    };
}

location_edits!(
    DiscreteHeading,
    PageBreak,
    TableOfContents,
    ThematicBreak,
    Comment,
    DocumentAttribute
);

impl<'a> DiscreteHeading<'a> {
    /// Construct a discrete heading without assigning an ID or registering a target.
    #[must_use]
    pub fn new(title: impl Into<Content<'a>>, level: u8, location: Location) -> Self {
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

    /// Replace the heading level without changing document structure or catalogs.
    pub fn set_level(&mut self, level: u8) {
        self.level = level;
    }
}

impl PageBreak<'_> {
    /// Construct a page break with no title or metadata.
    #[must_use]
    pub fn new(location: Location) -> Self {
        Self {
            title: TitleSlot::default(),
            metadata: BlockMetadata::default(),
            location,
        }
    }
}

impl TableOfContents<'_> {
    /// Construct a TOC placement without rebuilding its document's registered entries.
    #[must_use]
    pub fn new(location: Location) -> Self {
        Self {
            metadata: BlockMetadata::default(),
            location,
        }
    }
}

impl<'a> ThematicBreak<'a> {
    /// Construct a thematic break with no title or anchors.
    #[must_use]
    pub fn new(location: Location) -> Self {
        Self {
            location,
            ..Self::default()
        }
    }

    /// The final retained anchor, if any.
    pub(crate) fn primary_anchor(&self) -> Option<&Anchor<'a>> {
        self.anchors.last()
    }

    /// Replace anchors in their supplied order without rebuilding reference catalogs.
    /// The last anchor supplies the primary ID and reference text.
    pub fn set_anchors(&mut self, anchors: impl IntoIterator<Item = Anchor<'a>>) {
        self.anchors = anchors.into_iter().collect();
    }

    /// Append an anchor and select it as primary without rebuilding reference catalogs.
    pub fn push_anchor(&mut self, anchor: Anchor<'a>) {
        self.anchors.push(anchor);
    }

    /// Remove anchors, retaining their content and source lifetimes.
    pub fn take_anchors(
        &mut self,
    ) -> impl DoubleEndedIterator<Item = Anchor<'a>> + ExactSizeIterator + use<'a> {
        std::mem::take(&mut self.anchors).into_iter()
    }
}

impl<'a> Comment<'a> {
    /// Construct a comment without interpreting or normalizing its text.
    #[must_use]
    pub fn new(kind: CommentKind, text: impl Into<Cow<'a, str>>, location: Location) -> Self {
        let text = text.into();
        Self {
            kind,
            content: text,
            location,
            prefix_events: None,
        }
    }

    /// Replace the retained syntactic category without changing text.
    pub fn set_kind(&mut self, kind: CommentKind) {
        self.kind = kind;
    }

    /// Replace comment text and transfer the previous text's source borrow.
    pub fn replace_text(&mut self, text: impl Into<Cow<'a, str>>) -> Cow<'a, str> {
        let text = text.into();
        std::mem::replace(&mut self.content, text)
    }
}
