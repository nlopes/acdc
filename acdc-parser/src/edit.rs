//! The owned document tree, for building and editing documents.
//!
//! [`crate::ParseResult::document`] returns read views from [`crate::ast`]. Copy
//! a document or block into this tree with `Document::from(document_ref)` or
//! `Block::from(block_ref)` when you need to change it, and read it again with
//! `DocumentRef::from(&document)`.
//!
//! [`Block`] and [`InlineNode`] have the same variants as
//! [`crate::ast::BlockKind`] and [`crate::ast::InlineKind`], so code that reads
//! and code that edits match on the same names. [`InlineNode::Extension`] is the
//! one addition: retained extension spellings read as plain text.
//!
//! Copies can borrow text from the parse result, so they cannot outlive it.

use std::borrow::Cow;

use crate::{SectionKind, model::DelimitedBody};

pub use crate::{
    error::{CaptionRepairError, ReferenceRepairError},
    grammar::footnotes::FootnoteRebuildError,
    model::{
        Admonition, Anchor, Audio, Author, Autolink, Block, BlockMetadata, Button, CalloutList,
        CalloutListItem, CalloutMarker, Caption, CharacterReference, ColumnFormat, Comment,
        Content, CrossReference, DelimitedComment, DescriptionList, DescriptionListDefinition,
        DescriptionListItem, DescriptionListTerm, DiscreteHeading, Document, DocumentAttribute,
        ElementId, Example, Footnote, FootnoteDefinition, Formatted, Header, Icon, Image,
        IndexTerm, IndexTermKind, IndexTermRelationship, InlineImage, InlineMetadata, InlineNode,
        InlinePassthrough, KeyboardShortcut, LineBreak, Link, ListItem, Listing, Literal, Mailto,
        MenuPath, Open, OrderedList, PageBreak, Paragraph, Passthrough, Plain, Quote, Raw,
        ReferenceTarget, ReservedAttribute, Section, Sidebar, Source, SourceUrl,
        StandaloneCurvedApostrophe, Stem, StemBlock, Symbol, Table, TableCell, TableOfContents,
        TableRow, ThematicBreak, TocEntry, TokenAssignment, UnorderedList, UrlMacro, Verbatim,
        Verse, Video,
    },
};

/// Mutable access to the metadata of a block that derives state from it.
///
/// Dereferences to [`BlockMetadata`]. Dropping the guard updates what the block
/// derives from its metadata: a section's kind and authored ID assignment, or a
/// table's decoration. Like other edits, it does not update document catalogs.
///
/// ```
/// use acdc_parser::{
///     Location, SectionKind,
///     ast::SectionRef,
///     edit::{Content, Section},
/// };
///
/// let mut section = Section::new(Content::default(), 1, Vec::new(), Location::default());
/// section.metadata_mut().replace_style("appendix");
/// assert_eq!(SectionRef::from(&section).kind(), SectionKind::Appendix);
///
/// let metadata = std::mem::take(&mut *section.metadata_mut());
/// assert_eq!(metadata.style(), Some("appendix"));
/// assert_eq!(SectionRef::from(&section).kind(), SectionKind::Normal);
/// ```
pub struct MetadataMut<'n, 'a> {
    metadata: &'n mut BlockMetadata<'a>,
    derived: DerivedFromMetadata<'n, 'a>,
}

pub(crate) enum DerivedFromMetadata<'n, 'a> {
    Section(SectionMetadataSync<'n, 'a>),
    Body(&'n mut (dyn DelimitedBody + 'n)),
}

impl<'n, 'a> MetadataMut<'n, 'a> {
    pub(crate) fn new(
        metadata: &'n mut BlockMetadata<'a>,
        derived: DerivedFromMetadata<'n, 'a>,
    ) -> Self {
        Self { metadata, derived }
    }
}

impl<'a> std::ops::Deref for MetadataMut<'_, 'a> {
    type Target = BlockMetadata<'a>;

    fn deref(&self) -> &Self::Target {
        self.metadata
    }
}

impl std::ops::DerefMut for MetadataMut<'_, '_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.metadata
    }
}

impl Drop for MetadataMut<'_, '_> {
    fn drop(&mut self) {
        match &mut self.derived {
            DerivedFromMetadata::Section(section) => section.metadata_changed(self.metadata),
            DerivedFromMetadata::Body(body) => body.metadata_changed(self.metadata),
        }
    }
}

impl std::fmt::Debug for MetadataMut<'_, '_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("MetadataMut").field(&self.metadata).finish()
    }
}

/// Section state derived from metadata, updated when a metadata edit ends.
pub(crate) struct SectionMetadataSync<'n, 'a> {
    pub(crate) kind: &'n mut SectionKind,
    pub(crate) id: &'n mut Option<Cow<'a, str>>,
    pub(crate) id_generated: &'n mut bool,
    pub(crate) previous_id: Option<Cow<'a, str>>,
}

impl<'a> SectionMetadataSync<'_, 'a> {
    pub(crate) fn metadata_changed(&mut self, metadata: &BlockMetadata<'a>) {
        if Section::explicit_id(metadata) != self.previous_id.as_ref() {
            *self.id = None;
            *self.id_generated = false;
        }
        *self.kind = SectionKind::from_style(metadata.style.as_deref());
    }
}
