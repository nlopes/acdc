//! The data models for the `AsciiDoc` document.
use std::borrow::Cow;
use std::{collections::HashMap, fmt::Display, str::FromStr, string::ToString};

use bumpalo::Bump;
use serde::{
    Serialize,
    ser::{SerializeMap, Serializer},
};

mod admonition;
mod anchor;
pub(crate) use anchor::{
    BibliographyLabel, DocumentReferenceLabel, SectionOccurrence, SectionReference,
    displayed_reference_label,
};
mod attributes;
mod boundaries;
pub(crate) mod caption;
pub(crate) mod content;
mod delimited;
mod inlines;
mod lists;
mod location;
mod media;
mod metadata;
pub(crate) mod section;
pub(crate) mod substitution;
mod tables;
mod title;
mod token_assignment;

pub use admonition::{Admonition, AdmonitionForm, AdmonitionVariant};
pub use anchor::{Anchor, ReferenceTarget, TocEntry, UNNUMBERED_SECTION_STYLES};
pub(crate) use attributes::RawAttributes;
pub(crate) use attributes::{
    AttributeInlineFragment, AttributeInlineSource, AttributeTextFragment, DocumentAttributeStatus,
    canonical_attribute_name, default_document_attribute_values,
};
pub use attributes::{
    AttributeValue, DocumentAttributeAssignment, DocumentAttributeValue, DocumentAttributes,
    ElementAttributes, MAX_SECTION_LEVELS, MAX_TOC_LEVELS,
};
pub use caption::{Caption, CaptionKind};
pub use content::Content;
pub(crate) use delimited::{
    Delimited, DelimitedBody, compound_block, inline_body_block, verbatim_block,
};
pub use delimited::{
    DelimitedComment, Example, Listing, Literal, Open, Passthrough, Quote, Sidebar, StemBlock,
    Table, Verse,
};
pub use inlines::*;
pub(crate) use lists::ListLevel;
pub use lists::{
    CalloutList, CalloutListItem, DescriptionList, DescriptionListDefinition, DescriptionListItem,
    DescriptionListTerm, ListItem, ListItemCheckedStatus, OrderedList, UnorderedList,
};
pub use location::*;
pub use media::{Audio, Image, InlineImage, Source, SourceUrl, Video};
pub(crate) use metadata::{
    AttributePosition, BlockPrefixEvents, MacroAttributes, PositionalAttribute,
};
pub use metadata::{BlockMetadata, ElementId, InlineMetadata, ReservedAttribute};
pub use section::*;
pub use substitution::*;
pub(crate) use tables::TableContent;
pub use tables::{
    ColumnFormat, ColumnStyle, ColumnWidth, HorizontalAlignment, TableCell, TableFrame, TableGrid,
    TablePresentation, TableRow, TableStripes, VerticalAlignment,
};
pub(crate) use title::TitleSlot;
pub use token_assignment::TokenAssignment;
pub(crate) use token_assignment::{is_token_separator, split_tokens, sub_text};

/// An editable `AsciiDoc` document tree.
///
/// Edits do not reparse content or rebuild reference, TOC, or footnote catalogs.
/// [`Self::renumber_sections`] and [`Self::renumber_captions`] update only their
/// documented numbering state. Use [`Self::rebuild_references_and_toc`] or
/// [`Self::rebuild_captions`] to refresh the corresponding prepared catalogs.
/// Use [`Self::rebuild_footnotes`] for prepared note registrations and
/// [`Self::rebuild_author_attributes`] for author-derived header assignments.
/// When composing repairs after structural edits, rebuild footnotes first,
/// references and TOC second, and captions last. Each repair is atomic on error;
/// the sequence is not a transaction.
/// Reparse source to recompute declaration-order attribute snapshots.
#[derive(Default, Debug, PartialEq)]
#[non_exhaustive]
pub struct Document<'a> {
    pub(crate) has_inline_macros: bool,
    pub(crate) generated_displays: crate::extensions::DisplayState<'a>,
    pub(crate) header: Option<Header<'a>>,
    /// Span of the leading attribute entries and comments of a document
    /// without a title. A titled header records its span in [`Header`].
    /// Not serialized.
    pub(crate) untitled_header_location: Option<Location>,
    /// Effective end-of-header values. Later accepted changes are ordered
    /// [`Block::DocumentAttribute`] nodes and do not update this snapshot.
    pub(crate) attributes: DocumentAttributes<'a>,
    pub(crate) blocks: Vec<Block<'a>>,
    pub(crate) footnotes: Vec<FootnoteDefinition<'a>>,
    pub(crate) toc_entries: Vec<TocEntry<'a>>,
    /// Cross-reference targets keyed by id, for O(1) `<<id>>` resolution.
    /// Covers sections, blocks, explicit inline anchors, and IDs on formatted
    /// inline spans; collected during parsing. `toc_entries` remains the ordered
    /// list used to render the table of contents. An empty key supplies the
    /// document title or label when a reference addresses the document top.
    /// Like `toc_entries` and
    /// `footnotes`, this is not serialized.
    pub(crate) references: HashMap<Cow<'a, str>, ReferenceTarget<'a>>,
    pub(crate) location: Location,
}

impl<'a> Document<'a> {
    /// The document header, if any.
    #[must_use]
    pub fn header(&self) -> Option<&Header<'a>> {
        self.header.as_ref()
    }

    /// Document attributes at the end of the header.
    #[must_use]
    pub fn attributes(&self) -> &DocumentAttributes<'a> {
        &self.attributes
    }

    /// Registered footnote bodies, in number order.
    #[must_use]
    pub fn footnotes(&self) -> &[FootnoteDefinition<'a>] {
        &self.footnotes
    }

    /// Table of contents entries, in document order.
    #[must_use]
    pub fn toc_entries(&self) -> &[TocEntry<'a>] {
        &self.toc_entries
    }

    /// The source span.
    #[must_use]
    pub fn location(&self) -> &Location {
        &self.location
    }

    /// Replace the header without updating author-derived document attributes.
    pub fn set_header(&mut self, header: Option<Header<'a>>) {
        self.header = header;
    }

    /// Remove and return the header without updating derived attributes.
    #[must_use]
    pub fn take_header(&mut self) -> Option<Header<'a>> {
        self.header.take()
    }

    /// Replace the end-of-header snapshot without reinterpreting stored content.
    pub fn set_attributes(&mut self, attributes: DocumentAttributes<'a>) {
        self.attributes = attributes;
    }

    /// Remove the end-of-header snapshot, leaving empty document attributes.
    #[must_use]
    pub fn take_attributes(&mut self) -> DocumentAttributes<'a> {
        std::mem::take(&mut self.attributes)
    }

    /// Top-level blocks in document order.
    #[must_use]
    pub fn blocks(&self) -> &[Block<'a>] {
        &self.blocks
    }

    /// Edit top-level blocks in place. Registrations and numbering are not rebuilt.
    pub fn blocks_mut(&mut self) -> &mut Vec<Block<'a>> {
        &mut self.blocks
    }

    /// Replace prepared footnote registrations without changing tree occurrences.
    pub fn set_footnotes(&mut self, footnotes: impl IntoIterator<Item = FootnoteDefinition<'a>>) {
        self.footnotes = footnotes.into_iter().collect();
    }

    /// Remove footnote registrations without changing tree occurrences.
    pub fn take_footnotes(
        &mut self,
    ) -> impl DoubleEndedIterator<Item = FootnoteDefinition<'a>> + ExactSizeIterator + use<'a> {
        std::mem::take(&mut self.footnotes).into_iter()
    }

    /// Replace prepared TOC entries without changing the section tree.
    pub fn set_toc_entries(&mut self, entries: impl IntoIterator<Item = TocEntry<'a>>) {
        self.toc_entries = entries.into_iter().collect();
    }

    /// Remove TOC entries without changing the section tree.
    pub fn take_toc_entries(
        &mut self,
    ) -> impl DoubleEndedIterator<Item = TocEntry<'a>> + ExactSizeIterator + use<'a> {
        std::mem::take(&mut self.toc_entries).into_iter()
    }

    /// Replace prepared reference snapshots without registering tree targets.
    ///
    /// If a key occurs more than once, the last value wins. Stored title presence
    /// and source identity are preserved; catalog coherence is not checked.
    pub fn set_references<K: Into<Cow<'a, str>>>(
        &mut self,
        references: impl IntoIterator<Item = (K, ReferenceTarget<'a>)>,
    ) {
        self.references = references
            .into_iter()
            .map(|(target, reference)| (target.into(), reference))
            .collect();
    }

    /// Remove reference snapshots without changing target elements.
    pub fn take_references(
        &mut self,
    ) -> impl ExactSizeIterator<Item = (Cow<'a, str>, ReferenceTarget<'a>)> + use<'a> {
        std::mem::take(&mut self.references).into_iter()
    }

    /// Replace the document span without relocating its children or catalogs.
    pub fn set_location(&mut self, location: Location) {
        self.location = location;
    }

    /// Reassign section numbers from the current section tree.
    ///
    /// Parsing does this automatically. Call it after changing the section tree or a
    /// section's numbering policy. Existing cross-reference targets and
    /// table-of-contents entries receive the new numbers, but this method does not
    /// add, remove, or reorder those entries.
    ///
    /// Automatic cross-references select the signifier for the target's current
    /// category from their original source-position attributes. Explicit
    /// [`CrossReference::set_signifier`] overrides are preserved.
    pub fn renumber_sections(&mut self) {
        let is_book = matches!(
            self.attributes.get("doctype"),
            Some(value) if value.as_str() == Some("book")
        );
        section::renumber_sections(
            &mut self.blocks,
            &mut self.toc_entries,
            &mut self.references,
            is_book,
        );
        let section_names = self
            .references
            .iter()
            .filter_map(|(target, reference)| {
                Some((target.clone(), reference.section.as_ref()?.name))
            })
            .collect::<HashMap<_, _>>();
        crate::grammar::walk_document_inline_nodes_mut(self, &mut |inline| {
            if let InlineNode::CrossReference(xref) = inline {
                xref.refresh_signifier(section_names.get(&*xref.target).copied());
            }
        });
    }

    /// Reassign every automatic caption ordinal, numbering a block's content before the block
    /// itself as asciidoctor does.
    ///
    /// Parsing does this already. Call it after reordering or removing blocks, changing titles,
    /// or inserting a block whose `metadata.caption` has been set. A caller-built block whose
    /// `metadata.caption` is `None` stays unnumbered: nothing knows the document attributes at
    /// a source position it never had, so a converter's own fallback owns it.
    /// Use [`Self::rebuild_captions`] to refresh reference caption snapshots too.
    pub fn renumber_captions(&mut self) {
        caption::renumber_captions(&mut self.blocks);
    }

    /// The highest caption ordinal assigned to any block of `kind`, or 0 when none carries one.
    ///
    /// A converter that renders a title the parser never numbered — one on a caller-built
    /// block, or added after parsing — should start its own counter here, so its numbers
    /// cannot collide with the parser's.
    #[must_use]
    pub fn highest_caption_number(&self, kind: CaptionKind) -> u32 {
        caption::highest_caption_number(&self.blocks, kind)
    }
}

/// A `Header` represents the header of a document with a title.
///
/// A document without a title can still have header attribute entries; read
/// their span with [`crate::ast::DocumentRef::header_location`].
///
/// The header contains the title, subtitle, authors, and optional metadata
/// (such as ID and roles) that can be applied to the document title.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[non_exhaustive]
pub struct Header<'a> {
    #[serde(skip_serializing_if = "BlockMetadata::is_empty_for_serialization")]
    pub(crate) metadata: BlockMetadata<'a>,
    #[serde(skip_serializing_if = "TitleSlot::is_empty")]
    pub(crate) title: TitleSlot<'a>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) subtitle: Option<Content<'a>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) authors: Vec<Author<'a>>,
    pub(crate) location: Location,
}

/// An `Author` represents the author of a document.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[non_exhaustive]
pub struct Author<'a> {
    #[serde(rename = "firstname")]
    pub(crate) first_name: Cow<'a, str>,
    #[serde(skip_serializing_if = "Option::is_none", rename = "middlename")]
    pub(crate) middle_name: Option<Cow<'a, str>>,
    #[serde(rename = "lastname")]
    pub(crate) last_name: Cow<'a, str>,
    pub(crate) initials: Cow<'a, str>,
    #[serde(skip_serializing_if = "Option::is_none", rename = "address")]
    pub(crate) email: Option<Cow<'a, str>>,
}

impl<'a> Header<'a> {
    /// The title, which may be explicitly empty.
    #[must_use]
    pub fn title(&self) -> Option<&Content<'a>> {
        self.title.as_content()
    }

    /// The subtitle, if any.
    #[must_use]
    pub fn subtitle(&self) -> Option<&Content<'a>> {
        self.subtitle.as_ref()
    }

    /// The source span.
    #[must_use]
    pub fn location(&self) -> &Location {
        &self.location
    }

    /// Create a header without a title. Add one with [`Self::with_title`].
    #[must_use]
    pub fn new(location: Location) -> Self {
        Self {
            metadata: BlockMetadata::default(),
            title: TitleSlot::default(),
            subtitle: None,
            authors: Vec::new(),
            location,
        }
    }

    /// Set the title, which may be explicitly empty.
    #[must_use]
    pub fn with_title(mut self, title: impl Into<Content<'a>>) -> Self {
        self.set_title(Some(title.into()));
        self
    }

    /// Attach metadata without interpreting the content.
    #[must_use]
    pub fn with_metadata(mut self, metadata: BlockMetadata<'a>) -> Self {
        self.metadata = metadata;
        self
    }

    /// Set the subtitle.
    #[must_use]
    pub fn with_subtitle(mut self, subtitle: impl Into<Content<'a>>) -> Self {
        self.set_subtitle(Some(subtitle.into()));
        self
    }

    /// Set the authors.
    #[must_use]
    pub fn with_authors(mut self, authors: Vec<Author<'a>>) -> Self {
        self.authors = authors;
        self
    }

    /// The metadata, without the title or content.
    #[must_use]
    pub fn metadata(&self) -> &BlockMetadata<'a> {
        &self.metadata
    }

    /// Edit the metadata in place. Document registrations are not updated.
    pub fn metadata_mut(&mut self) -> &mut BlockMetadata<'a> {
        &mut self.metadata
    }

    /// Replace the title, including an explicitly empty value.
    pub fn set_title(&mut self, title: Option<Content<'a>>) {
        self.title = TitleSlot::from(title);
    }

    /// Remove the title, leaving it absent.
    #[must_use]
    pub fn take_title(&mut self) -> Option<Content<'a>> {
        std::mem::take(&mut self.title).into_content()
    }

    /// Replace the optional subtitle. `Some` retains explicit empty content.
    pub fn set_subtitle(&mut self, subtitle: Option<Content<'a>>) {
        self.subtitle = subtitle;
    }

    /// Remove and return the optional subtitle.
    #[must_use]
    pub fn take_subtitle(&mut self) -> Option<Content<'a>> {
        self.subtitle.take()
    }

    /// Authors in source order.
    #[must_use]
    pub fn authors(&self) -> &[Author<'a>] {
        &self.authors
    }

    /// Edit authors in place. Author-derived document attributes are not updated.
    pub fn authors_mut(&mut self) -> &mut Vec<Author<'a>> {
        &mut self.authors
    }

    /// Replace the header span without relocating its content or metadata.
    pub fn set_location(&mut self, location: Location) {
        self.location = location;
    }
}

impl<'a> Author<'a> {
    /// The first name.
    #[must_use]
    pub fn first_name(&self) -> &str {
        &self.first_name
    }

    /// The middle name, if any.
    #[must_use]
    pub fn middle_name(&self) -> Option<&str> {
        self.middle_name.as_deref()
    }

    /// The last name.
    #[must_use]
    pub fn last_name(&self) -> &str {
        &self.last_name
    }

    /// The initials.
    #[must_use]
    pub fn initials(&self) -> &str {
        &self.initials
    }

    /// The email address, if any.
    #[must_use]
    pub fn email(&self) -> Option<&str> {
        self.email.as_deref()
    }

    /// Create an author from display-ready names, without normalization. The
    /// initials are the first letter of each non-empty name; set others with
    /// [`Self::with_initials`] after the names.
    #[must_use]
    pub fn new(first_name: impl Into<Cow<'a, str>>, last_name: impl Into<Cow<'a, str>>) -> Self {
        let mut author = Self {
            first_name: first_name.into(),
            middle_name: None,
            last_name: last_name.into(),
            initials: Cow::Borrowed(""),
            email: None,
        };
        author.derive_initials();
        author
    }

    /// Set the middle name and re-derive the initials.
    #[must_use]
    pub fn with_middle_name(mut self, middle_name: impl Into<Cow<'a, str>>) -> Self {
        self.replace_middle_name(middle_name);
        self
    }

    /// Set initials other than the derived ones. A later name change derives
    /// them again.
    #[must_use]
    pub fn with_initials(mut self, initials: impl Into<Cow<'a, str>>) -> Self {
        self.initials = initials.into();
        self
    }

    /// Replace the first name without normalization and re-derive the initials.
    pub fn set_first_name(&mut self, first_name: impl Into<Cow<'a, str>>) {
        self.first_name = first_name.into();
        self.derive_initials();
    }

    /// Set the middle name without normalization, returning the previous one like
    /// [`Option::replace`]. The initials are derived again.
    pub fn replace_middle_name(
        &mut self,
        middle_name: impl Into<Cow<'a, str>>,
    ) -> Option<Cow<'a, str>> {
        let previous = self.middle_name.replace(middle_name.into());
        self.derive_initials();
        previous
    }

    /// Remove the middle name and re-derive the initials.
    pub fn take_middle_name(&mut self) -> Option<Cow<'a, str>> {
        let previous = self.middle_name.take();
        self.derive_initials();
        previous
    }

    /// Replace the last name without normalization and re-derive the initials.
    pub fn set_last_name(&mut self, last_name: impl Into<Cow<'a, str>>) {
        self.last_name = last_name.into();
        self.derive_initials();
    }

    /// Replace the initials. A later name change derives them again.
    pub fn set_initials(&mut self, initials: impl Into<Cow<'a, str>>) {
        self.initials = initials.into();
    }

    fn derive_initials(&mut self) {
        let names = [
            Some(&self.first_name),
            self.middle_name.as_ref(),
            Some(&self.last_name),
        ];
        self.initials = Cow::Owned(
            names
                .into_iter()
                .flatten()
                .filter_map(|name| name.chars().next())
                .collect(),
        );
    }

    /// Set the email address without updating document attributes, returning the
    /// previous one like [`Option::replace`].
    pub fn replace_email(&mut self, email: impl Into<Cow<'a, str>>) -> Option<Cow<'a, str>> {
        self.email.replace(email.into())
    }

    /// Remove the email address without updating document attributes.
    pub fn take_email(&mut self) -> Option<Cow<'a, str>> {
        self.email.take()
    }

    /// Create a parsed author. Arena-allocates any underscore-normalized
    /// strings and computed initials.
    #[must_use]
    pub(crate) fn parsed(
        arena: &'a Bump,
        first_name: &'a str,
        middle_name: Option<&'a str>,
        last_name: Option<&'a str>,
    ) -> Self {
        let first_processed = first_name.replace('_', " ");
        let middle_processed = middle_name.map(|m| m.replace('_', " "));
        let last_processed = last_name.map(|l| l.replace('_', " "));

        let initials = Self::generate_initials(
            &first_processed,
            middle_processed.as_deref(),
            last_processed.as_deref(),
        );

        Self {
            first_name: if first_processed == first_name {
                Cow::Borrowed(first_name)
            } else {
                Cow::Borrowed(arena.alloc_str(&first_processed))
            },
            middle_name: middle_name
                .zip(middle_processed.as_ref())
                .map(|(orig, proc)| {
                    if proc == orig {
                        Cow::Borrowed(orig)
                    } else {
                        Cow::Borrowed(&*arena.alloc_str(proc))
                    }
                }),
            last_name: last_name.zip(last_processed.as_ref()).map_or(
                Cow::Borrowed(""),
                |(orig, proc)| {
                    if proc == orig {
                        Cow::Borrowed(orig)
                    } else {
                        Cow::Borrowed(&*arena.alloc_str(proc))
                    }
                },
            ),
            initials: Cow::Borrowed(arena.alloc_str(&initials)),
            email: None,
        }
    }

    /// Set the email address.
    #[must_use]
    pub fn with_email(mut self, email: impl Into<Cow<'a, str>>) -> Self {
        self.replace_email(email);
        self
    }

    /// Generate initials from first, optional middle, and last name parts
    fn generate_initials(first: &str, middle: Option<&str>, last: Option<&str>) -> String {
        let first_initial = first.chars().next().unwrap_or_default().to_string();
        let middle_initial = middle
            .map(|m| m.chars().next().unwrap_or_default().to_string())
            .unwrap_or_default();
        let last_initial = last
            .map(|m| m.chars().next().unwrap_or_default().to_string())
            .unwrap_or_default();
        first_initial + &middle_initial + &last_initial
    }
}

/// The syntactic form a [`Comment`] originated from.
///
/// A `[comment]`-styled `--` block is represented as a
/// [`DelimitedComment`] (distinguished from a `////` block
/// by its retained `comment` style), so it is not covered here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum CommentKind {
    /// A `//` single-line comment.
    #[default]
    Line,
    /// A `[comment]`-styled paragraph.
    Paragraph,
}

/// A comment in a document that produces no output.
///
/// Either a `//` single-line comment or a `[comment]`-styled paragraph; the
/// [`ast::CommentRef::kind`](crate::ast::CommentRef::kind) distinguishes them.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Comment<'a> {
    pub(crate) kind: CommentKind,
    pub(crate) content: Cow<'a, str>,
    pub(crate) location: Location,
    // Styled paragraph comments must retain preceding source events without metadata.
    pub(crate) prefix_events: Option<Box<BlockPrefixEvents<'a>>>,
}

/// A `Block` represents a block in a document.
///
/// A block is a structural element in a document that can contain other blocks.
/// Variants match [`crate::ast::BlockKind`] one to one.
// The variant sizes differ widely by design: delimited blocks and `Image` are large
// value types while `PageBreak`/`Comment` are tiny. Boxing the large variants is a
// separate refactor; the disparity is structural, not a per-node-allocation concern.
#[allow(clippy::large_enum_variant)]
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Block<'a> {
    // TODO(nlopes): we shouldn't have an admonition type here, instead it should be
    // picked up from the style attribute from the block metadata.
    //
    // The main one that would need changing is the Paragraph and the Delimited Example
    // blocks, where we currently use this but don't need to.
    Admonition(Admonition<'a>),
    Audio(Audio<'a>),
    CalloutList(CalloutList<'a>),
    Comment(Comment<'a>),
    DelimitedComment(DelimitedComment<'a>),
    DelimitedExample(Example<'a>),
    DelimitedListing(Listing<'a>),
    DelimitedLiteral(Literal<'a>),
    DelimitedOpen(Open<'a>),
    DelimitedPassthrough(Passthrough<'a>),
    DelimitedQuote(Quote<'a>),
    DelimitedSidebar(Sidebar<'a>),
    DelimitedStem(StemBlock<'a>),
    DelimitedTable(Table<'a>),
    DelimitedVerse(Verse<'a>),
    DescriptionList(DescriptionList<'a>),
    DiscreteHeading(DiscreteHeading<'a>),
    DocumentAttribute(DocumentAttribute<'a>),
    Extension(Box<crate::extensions::ExtensionBlock<'a>>),
    Image(Image<'a>),
    OrderedList(OrderedList<'a>),
    PageBreak(PageBreak<'a>),
    Paragraph(Paragraph<'a>),
    Section(Section<'a>),
    TableOfContents(TableOfContents<'a>),
    ThematicBreak(ThematicBreak<'a>),
    UnorderedList(UnorderedList<'a>),
    Video(Video<'a>),
}

impl<'a> Block<'a> {
    /// The source location of this block.
    #[must_use]
    pub fn location(&self) -> &Location {
        match self {
            Block::Extension(e) => &e.location,
            Block::Section(s) => &s.location,
            Block::Paragraph(p) => &p.location,
            Block::UnorderedList(l) => &l.location,
            Block::OrderedList(l) => &l.location,
            Block::DescriptionList(l) => &l.location,
            Block::CalloutList(l) => &l.location,
            crate::model::compound_block!(d) => &d.location,
            crate::model::inline_body_block!(d) => &d.location,
            Block::DelimitedStem(crate::model::StemBlock(d)) => &d.location,
            Block::DelimitedTable(crate::model::Table(d)) => &d.location,
            Block::Admonition(a) => &a.location,
            Block::TableOfContents(t) => &t.location,
            Block::DiscreteHeading(h) => &h.location,
            Block::DocumentAttribute(a) => &a.location,
            Block::ThematicBreak(tb) => &tb.location,
            Block::PageBreak(pb) => &pb.location,
            Block::Image(i) => &i.location,
            Block::Audio(a) => &a.location,
            Block::Video(v) => &v.location,
            Block::Comment(c) => &c.location,
        }
    }

    /// This block's metadata, for the blocks that carry any.
    #[must_use]
    pub fn metadata(&self) -> Option<&BlockMetadata<'a>> {
        match self {
            Block::Extension(e) => Some(&e.metadata),
            Block::Section(block) => Some(&block.metadata),
            crate::model::compound_block!(block) => Some(&block.metadata),
            crate::model::inline_body_block!(block) => Some(&block.metadata),
            Block::DelimitedStem(crate::model::StemBlock(block)) => Some(&block.metadata),
            Block::DelimitedTable(crate::model::Table(block)) => Some(&block.metadata),
            Block::Admonition(block) => Some(&block.metadata),
            Block::DiscreteHeading(block) => Some(&block.metadata),
            Block::PageBreak(block) => Some(&block.metadata),
            Block::Paragraph(block) => Some(&block.metadata),
            Block::Image(block) => Some(&block.metadata),
            Block::Audio(block) => Some(&block.metadata),
            Block::Video(block) => Some(&block.metadata),
            Block::UnorderedList(block) => Some(&block.metadata),
            Block::OrderedList(block) => Some(&block.metadata),
            Block::CalloutList(block) => Some(&block.metadata),
            Block::DescriptionList(block) => Some(&block.metadata),
            Block::TableOfContents(block) => Some(&block.metadata),
            Block::ThematicBreak(_) | Block::DocumentAttribute(_) | Block::Comment(_) => None,
        }
    }

    /// This block's metadata, for the blocks that carry any.
    pub(crate) fn metadata_mut(&mut self) -> Option<&mut BlockMetadata<'a>> {
        match self {
            Block::Extension(e) => Some(&mut e.metadata),
            Block::Section(block) => Some(&mut block.metadata),
            crate::model::compound_block!(block) => Some(&mut block.metadata),
            crate::model::verbatim_block!(block) => Some(&mut block.metadata),
            Block::DelimitedComment(crate::model::DelimitedComment(block)) => {
                Some(&mut block.metadata)
            }
            Block::DelimitedStem(crate::model::StemBlock(block)) => Some(&mut block.metadata),
            Block::DelimitedTable(crate::model::Table(block)) => Some(&mut block.metadata),
            Block::Admonition(block) => Some(&mut block.metadata),
            Block::DiscreteHeading(block) => Some(&mut block.metadata),
            Block::PageBreak(block) => Some(&mut block.metadata),
            Block::Paragraph(block) => Some(&mut block.metadata),
            Block::Image(block) => Some(&mut block.metadata),
            Block::Audio(block) => Some(&mut block.metadata),
            Block::Video(block) => Some(&mut block.metadata),
            Block::UnorderedList(block) => Some(&mut block.metadata),
            Block::OrderedList(block) => Some(&mut block.metadata),
            Block::CalloutList(block) => Some(&mut block.metadata),
            Block::DescriptionList(block) => Some(&mut block.metadata),
            Block::TableOfContents(block) => Some(&mut block.metadata),
            Block::ThematicBreak(_) | Block::DocumentAttribute(_) | Block::Comment(_) => None,
        }
    }

    /// The authored anchor selected as this block's cross-reference target.
    pub(crate) fn anchor(&self) -> Option<&Anchor<'a>> {
        match self {
            Block::Extension(e) => e.metadata.id_anchor(),
            Block::Section(b) => b.metadata.id_anchor(),
            crate::model::compound_block!(b) => b.metadata.id_anchor(),
            crate::model::inline_body_block!(b) => b.metadata.id_anchor(),
            Block::DelimitedStem(crate::model::StemBlock(b)) => b.metadata.id_anchor(),
            Block::DelimitedTable(crate::model::Table(b)) => b.metadata.id_anchor(),
            Block::Admonition(b) => b.metadata.id_anchor(),
            Block::DiscreteHeading(b) => b.metadata.id_anchor(),
            Block::PageBreak(b) => b.metadata.id_anchor(),
            Block::Paragraph(b) => b.metadata.id_anchor(),
            Block::Image(b) => b.metadata.id_anchor(),
            Block::Audio(b) => b.metadata.id_anchor(),
            Block::Video(b) => b.metadata.id_anchor(),
            Block::UnorderedList(b) => b.metadata.id_anchor(),
            Block::OrderedList(b) => b.metadata.id_anchor(),
            Block::CalloutList(b) => b.metadata.id_anchor(),
            Block::DescriptionList(b) => b.metadata.id_anchor(),
            Block::TableOfContents(b) => b.metadata.id_anchor(),
            Block::ThematicBreak(b) => b.primary_anchor(),
            Block::DocumentAttribute(_) | Block::Comment(_) => None,
        }
    }

    /// This block's title, if one was supplied (used as the cross-reference
    /// text when an `<<id>>` to this block has no explicit label).
    pub(crate) fn title(&self) -> Option<&TitleSlot<'a>> {
        let title = match self {
            Block::Extension(e) => &e.title,
            Block::Section(b) => &b.title,
            crate::model::compound_block!(b) => &b.title,
            crate::model::inline_body_block!(b) => &b.title,
            Block::DelimitedStem(crate::model::StemBlock(b)) => &b.title,
            Block::DelimitedTable(crate::model::Table(b)) => &b.title,
            Block::Admonition(b) => &b.title,
            Block::DiscreteHeading(b) => &b.title,
            Block::PageBreak(b) => &b.title,
            Block::Paragraph(b) => &b.title,
            Block::Image(b) => &b.title,
            Block::Audio(b) => &b.title,
            Block::Video(b) => &b.title,
            Block::UnorderedList(b) => &b.title,
            Block::OrderedList(b) => &b.title,
            Block::CalloutList(b) => &b.title,
            Block::DescriptionList(b) => &b.title,
            Block::ThematicBreak(b) => &b.title,
            Block::TableOfContents(_) | Block::DocumentAttribute(_) | Block::Comment(_) => {
                return None;
            }
        };
        title.is_present().then_some(title)
    }
}

impl Block<'_> {
    /// Mutable access to this block's own location (the post-parse source remap
    /// pass rewrites it). Counterpart to [`Self::location`].
    pub(crate) fn location_mut(&mut self) -> &mut Location {
        match self {
            Block::Extension(e) => &mut e.location,
            Block::Section(s) => &mut s.location,
            Block::Paragraph(p) => &mut p.location,
            Block::UnorderedList(l) => &mut l.location,
            Block::OrderedList(l) => &mut l.location,
            Block::DescriptionList(l) => &mut l.location,
            Block::CalloutList(l) => &mut l.location,
            crate::model::compound_block!(d) => &mut d.location,
            crate::model::inline_body_block!(d) => &mut d.location,
            Block::DelimitedStem(crate::model::StemBlock(d)) => &mut d.location,
            Block::DelimitedTable(crate::model::Table(d)) => &mut d.location,
            Block::Admonition(a) => &mut a.location,
            Block::TableOfContents(t) => &mut t.location,
            Block::DiscreteHeading(h) => &mut h.location,
            Block::DocumentAttribute(a) => &mut a.location,
            Block::ThematicBreak(tb) => &mut tb.location,
            Block::PageBreak(pb) => &mut pb.location,
            Block::Image(i) => &mut i.location,
            Block::Audio(a) => &mut a.location,
            Block::Video(v) => &mut v.location,
            Block::Comment(c) => &mut c.location,
        }
    }
}

/// An accepted document-attribute assignment in the document body.
#[derive(Clone, PartialEq)]
#[non_exhaustive]
pub struct DocumentAttribute<'a> {
    pub(crate) name: Cow<'a, str>,
    pub(crate) location: Location,
    assignment: DocumentAttributeAssignment<'a>,
    accepted: bool,
}

impl<'a> DocumentAttribute<'a> {
    /// The attribute name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    pub(crate) fn accepted(
        name: Cow<'a, str>,
        applied: DocumentAttributeAssignment<'a>,
        location: Location,
    ) -> Self {
        Self {
            name,
            location,
            assignment: applied,
            accepted: true,
        }
    }

    pub(crate) fn rejected(name: Cow<'a, str>, location: Location) -> Self {
        Self {
            name,
            location,
            assignment: DocumentAttributeAssignment::Unset,
            accepted: false,
        }
    }

    pub(crate) const fn is_accepted(&self) -> bool {
        self.accepted
    }

    /// Borrow the accepted set or unset assignment.
    #[must_use]
    pub const fn assignment(&self) -> &DocumentAttributeAssignment<'a> {
        &self.assignment
    }
}

impl std::fmt::Debug for DocumentAttribute<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("DocumentAttribute")
            .field("name", &self.name)
            .field("assignment", &self.assignment)
            .field("location", &self.location)
            .field("accepted", &self.accepted)
            .finish()
    }
}

impl Serialize for DocumentAttribute<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut state = serializer.serialize_map(None)?;
        state.serialize_entry("name", &self.name)?;
        state.serialize_entry("type", "attribute")?;
        state.serialize_entry("value", &self.assignment.serialized_value())?;
        state.serialize_entry("location", &self.location)?;
        state.end()
    }
}

/// A heading outside the section hierarchy.
///
/// Discrete headings are useful for making headings inside of other blocks, like a
/// sidebar.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct DiscreteHeading<'a> {
    pub(crate) metadata: BlockMetadata<'a>,
    pub(crate) title: TitleSlot<'a>,
    pub(crate) level: u8,
    // Assigned by the reference catalog when the heading has no explicit ID.
    pub(crate) id: Option<Cow<'a, str>>,
    pub(crate) id_settings: section::SectionIdSettings<'a>,
    // Retained until the reference catalog registers the heading.
    pub(crate) reference_text: Option<&'a str>,
    pub(crate) location: Location,
}

/// A `ThematicBreak` represents a thematic break in a document.
#[derive(Clone, Default, Debug, PartialEq)]
#[non_exhaustive]
pub struct ThematicBreak<'a> {
    pub(crate) anchors: Vec<Anchor<'a>>,
    pub(crate) title: TitleSlot<'a>,
    pub(crate) location: Location,
}

impl Serialize for ThematicBreak<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut state = serializer.serialize_map(None)?;
        state.serialize_entry("name", "break")?;
        state.serialize_entry("type", "block")?;
        state.serialize_entry("variant", "thematic")?;
        if !self.anchors.is_empty() {
            state.serialize_entry("anchors", &self.anchors)?;
        }
        if self.title.is_present() {
            state.serialize_entry("title", &self.title)?;
        }
        state.serialize_entry("location", &self.location)?;
        state.end()
    }
}

/// A `PageBreak` represents a page break in a document.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct PageBreak<'a> {
    pub(crate) title: TitleSlot<'a>,
    pub(crate) metadata: BlockMetadata<'a>,
    pub(crate) location: Location,
}

impl Serialize for PageBreak<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut state = serializer.serialize_map(None)?;
        state.serialize_entry("name", "break")?;
        state.serialize_entry("type", "block")?;
        state.serialize_entry("variant", "page")?;
        if self.title.is_present() {
            state.serialize_entry("title", &self.title)?;
        }
        if !self.metadata.is_empty_for_serialization() {
            state.serialize_entry("metadata", &self.metadata)?;
        }
        state.serialize_entry("location", &self.location)?;
        state.end()
    }
}

impl Serialize for Comment<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut state = serializer.serialize_map(None)?;
        state.serialize_entry("name", "comment")?;
        state.serialize_entry("type", "block")?;
        // Omit the default `Line` kind so plain `//` comments serialize unchanged.
        if self.kind != CommentKind::Line {
            state.serialize_entry("variant", &self.kind)?;
        }
        if !self.content.is_empty() {
            state.serialize_entry("content", &self.content)?;
        }
        state.serialize_entry("location", &self.location)?;
        state.end()
    }
}

/// A `TableOfContents` represents a table of contents block.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct TableOfContents<'a> {
    pub(crate) metadata: BlockMetadata<'a>,
    pub(crate) location: Location,
}

impl Serialize for TableOfContents<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut state = serializer.serialize_map(None)?;
        state.serialize_entry("name", "toc")?;
        state.serialize_entry("type", "block")?;
        if !self.metadata.is_empty_for_serialization() {
            state.serialize_entry("metadata", &self.metadata)?;
        }
        state.serialize_entry("location", &self.location)?;
        state.end()
    }
}

/// A `Paragraph` represents a paragraph in a document.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Paragraph<'a> {
    pub(crate) metadata: BlockMetadata<'a>,
    pub(crate) title: TitleSlot<'a>,
    pub(crate) content: Content<'a>,
    pub(crate) location: Location,
    pub(crate) source_text: Option<&'a str>,
}

impl PartialEq for Paragraph<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.metadata == other.metadata
            && self.title == other.title
            && self.content == other.content
            && self.location == other.location
    }
}

impl<'a> Paragraph<'a> {
    /// The title, which may be explicitly empty.
    #[must_use]
    pub fn title(&self) -> Option<&Content<'a>> {
        self.title.as_content()
    }

    /// The source span.
    #[must_use]
    pub fn location(&self) -> &Location {
        &self.location
    }

    /// Create a new paragraph with the given content and location.
    #[must_use]
    pub fn new(content: impl Into<Content<'a>>, location: Location) -> Self {
        let content = content.into();
        Self {
            metadata: BlockMetadata::default(),
            title: TitleSlot::default(),
            content,
            location,
            source_text: None,
        }
    }

    /// The original body after document preprocessing, before inline substitutions.
    ///
    /// Semantic edits retain this source snapshot. It is absent for constructed
    /// paragraphs and is not part of ASG serialization or semantic equality.
    #[must_use]
    pub fn source_text(&self) -> Option<&'a str> {
        self.source_text
    }

    /// Attach metadata without interpreting the content.
    #[must_use]
    pub fn with_metadata(mut self, metadata: BlockMetadata<'a>) -> Self {
        self.metadata = metadata;
        self
    }

    /// Set the title.
    #[must_use]
    pub fn with_title(mut self, title: impl Into<Content<'a>>) -> Self {
        self.set_title(Some(title.into()));
        self
    }

    /// The metadata, without the title or content.
    #[must_use]
    pub fn metadata(&self) -> &BlockMetadata<'a> {
        &self.metadata
    }

    /// Edit the metadata in place. Document registrations are not updated.
    pub fn metadata_mut(&mut self) -> &mut BlockMetadata<'a> {
        &mut self.metadata
    }

    /// Replace the title, including an explicitly empty value.
    pub fn set_title(&mut self, title: Option<Content<'a>>) {
        self.title = TitleSlot::from(title);
    }

    /// Remove the title, leaving it absent.
    #[must_use]
    pub fn take_title(&mut self) -> Option<Content<'a>> {
        std::mem::take(&mut self.title).into_content()
    }

    /// The paragraph body.
    #[must_use]
    pub fn content(&self) -> &Content<'a> {
        &self.content
    }

    /// Edit the body in place, retaining the original source snapshot.
    ///
    /// Footnote and reference registrations are not rebuilt.
    pub fn content_mut(&mut self) -> &mut Content<'a> {
        &mut self.content
    }

    /// Replace the paragraph span without relocating content or its source snapshot.
    pub fn set_location(&mut self, location: Location) {
        self.location = location;
    }
}

/// Notation type for mathematical expressions.
/// Parsing accepts `latexmath`, `latex`, and `tex` for LaTeX, or `asciimath`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum StemNotation {
    Latexmath,
    Asciimath,
}

impl StemNotation {
    pub(crate) fn resolve(value: Option<&str>) -> Self {
        match value {
            Some("latexmath" | "latex" | "tex") => Self::Latexmath,
            _ => Self::Asciimath,
        }
    }
}

impl Display for StemNotation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StemNotation::Latexmath => write!(f, "latexmath"),
            StemNotation::Asciimath => write!(f, "asciimath"),
        }
    }
}

impl FromStr for StemNotation {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "latexmath" | "latex" | "tex" => Ok(Self::Latexmath),
            "asciimath" => Ok(Self::Asciimath),
            _ => Err(format!("unknown stem notation: {s}")),
        }
    }
}

/// The formula and notation stored in a [`StemBlock`].
#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct StemContent<'a> {
    pub(crate) content: Cow<'a, str>,
    pub(crate) notation: StemNotation,
}

impl<'a> StemContent<'a> {
    /// Create a new stem content with the given content and notation.
    #[must_use]
    pub(crate) fn new(content: impl Into<Cow<'a, str>>, notation: StemNotation) -> Self {
        Self {
            content: content.into(),
            notation,
        }
    }
}

impl Serialize for Document<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut state = serializer.serialize_map(None)?;
        state.serialize_entry("name", "document")?;
        state.serialize_entry("type", "block")?;
        if let Some(header) = &self.header {
            state.serialize_entry("header", header)?;
            // We serialize the attributes even if they're empty because that's what the
            // TCK expects (odd but true)
            state.serialize_entry("attributes", &self.attributes)?;
        } else if !self.attributes.serialization_is_empty() {
            state.serialize_entry("attributes", &self.attributes)?;
        }
        if !self.blocks.is_empty() {
            state.serialize_entry("blocks", &self.blocks)?;
        }
        state.serialize_entry("location", &self.location)?;
        state.end()
    }
}

impl Serialize for DiscreteHeading<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut state = serializer.serialize_map(None)?;
        state.serialize_entry("name", "heading")?;
        state.serialize_entry("type", "block")?;
        if self.title.is_present() {
            state.serialize_entry("title", &self.title)?;
        }
        state.serialize_entry("level", &self.level)?;
        if !self.metadata.is_empty_for_serialization() {
            state.serialize_entry("metadata", &self.metadata)?;
        }
        state.serialize_entry("location", &self.location)?;
        state.end()
    }
}

impl Serialize for Paragraph<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut state = serializer.serialize_map(None)?;
        state.serialize_entry("name", "paragraph")?;
        state.serialize_entry("type", "block")?;
        if self.title.is_present() {
            state.serialize_entry("title", &self.title)?;
        }
        state.serialize_entry("inlines", &self.content)?;
        if !self.metadata.is_empty_for_serialization() {
            state.serialize_entry("metadata", &self.metadata)?;
        }
        state.serialize_entry("location", &self.location)?;
        state.end()
    }
}
