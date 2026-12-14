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
    BibliographyLabel, DefinitionOrigin, DocumentReferenceLabel, SectionOccurrence,
    SectionReference, displayed_reference_label,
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

pub(crate) use admonition::Admonition;
pub use admonition::{AdmonitionForm, AdmonitionVariant};
pub(crate) use anchor::{Anchor, ReferenceTarget, TocEntry};
pub(crate) use attributes::{
    AttributeInlineFragment, AttributeInlineSource, AttributeTextFragment, DocumentAttributeStatus,
    RawAttributes, canonical_attribute_name, default_document_attribute_values,
};
pub use attributes::{
    AttributeValue, DocumentAttributeAssignment, DocumentAttributeValue, DocumentAttributes,
    ElementAttributes, MAX_SECTION_LEVELS, MAX_TOC_LEVELS,
};
pub(crate) use caption::Caption;
pub use caption::CaptionKind;
pub(crate) use content::Content;
pub(crate) use delimited::{
    Delimited, DelimitedComment, Example, Listing, Literal, Open, Passthrough, Quote, Sidebar,
    StemBlock, Table, Verse, compound_block, inline_body_block, verbatim_block,
};
pub use inlines::*;
pub use lists::ListItemCheckedStatus;
pub(crate) use lists::{
    CalloutList, CalloutListItem, DescriptionList, DescriptionListDefinition, DescriptionListItem,
    DescriptionListTerm, ListItem, ListLevel, OrderedList, UnorderedList,
};
pub use location::*;
#[cfg(test)]
pub(crate) use media::SourceUrl;
pub(crate) use media::{Audio, Image, InlineImage, Source, Video};
pub(crate) use metadata::{
    AttributePosition, BlockMetadata, BlockPrefixEvents, ElementId, InlineMetadata,
    MacroAttributes, PositionalAttribute,
};
pub use section::*;
pub use substitution::*;
pub(crate) use tables::{
    CellContent, CellParagraph, CellScope, ColumnFormat, InitialAttributes, TableCell,
    TableContent, TableRow,
};
pub use tables::{
    ColumnStyle, ColumnWidth, HorizontalAlignment, TableFrame, TableGrid, TablePresentation,
    TableStripes, VerticalAlignment,
};
pub(crate) use title::TitleSlot;
pub(crate) use token_assignment::{TokenAssignment, is_token_separator, split_tokens, sub_text};

/// The owned tree behind a [`crate::ParseResult`].
///
/// Footnote definitions, table of contents entries, references, numbering,
/// captions and author attributes are derived while parsing. Extension edits
/// repair footnotes and references with [`Self::rebuild_footnotes`] and
/// [`Self::rebuild_extension_references`], keeping assigned numbers.
#[derive(Default, Debug, PartialEq)]
pub(crate) struct Document<'a> {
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

impl Document<'_> {
    /// The highest caption ordinal assigned to any block of `kind`, or 0 when none carries one.
    ///
    /// A converter that renders a title the parser never numbered — one on a caller-built
    /// block, or added after parsing — should start its own counter here, so its numbers
    /// cannot collide with the parser's.
    #[must_use]
    pub(crate) fn highest_caption_number(&self, kind: CaptionKind) -> u32 {
        caption::highest_caption_number(&self.blocks, &[], kind)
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
pub(crate) struct Header<'a> {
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
pub(crate) struct Author<'a> {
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

#[cfg(all(test, feature = "asg"))]
impl<'a> Header<'a> {
    /// Create a header without a title. Add one with [`Self::with_title`].
    #[must_use]
    pub(crate) fn new(location: Location) -> Self {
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
    pub(crate) fn with_title(mut self, title: impl Into<Content<'a>>) -> Self {
        self.set_title(Some(title.into()));
        self
    }

    /// Attach metadata without interpreting the content.
    #[must_use]
    pub(crate) fn with_metadata(mut self, metadata: BlockMetadata<'a>) -> Self {
        self.metadata = metadata;
        self
    }

    /// Replace the title, including an explicitly empty value.
    pub(crate) fn set_title(&mut self, title: Option<Content<'a>>) {
        self.title = TitleSlot::from(title);
    }

    /// Replace the optional subtitle. `Some` retains explicit empty content.
    pub(crate) fn set_subtitle(&mut self, subtitle: Option<Content<'a>>) {
        self.subtitle = subtitle;
    }
}

impl<'a> Author<'a> {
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

/// The syntactic form a retained comment ([`crate::ast::CommentRef`]) originated from.
///
/// A `[comment]`-styled `--` block reads as
/// [`crate::ast::BlockKind::DelimitedComment`] (distinguished from a `////` block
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
pub(crate) struct Comment<'a> {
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
/// Keep the large, less frequent payloads out of line. Every paragraph in
/// a block vector otherwise reserves room for an entire table or section.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub(crate) enum Block<'a> {
    // TODO(nlopes): we shouldn't have an admonition type here, instead it should be
    // picked up from the style attribute from the block metadata.
    //
    // The main one that would need changing is the Paragraph and the Delimited Example
    // blocks, where we currently use this but don't need to.
    Admonition(Admonition<'a>),
    Audio(Box<Audio<'a>>),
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
    DiscreteHeading(Box<DiscreteHeading<'a>>),
    DocumentAttribute(DocumentAttribute<'a>),
    Extension(Box<crate::extensions::ExtensionBlock<'a>>),
    Image(Box<Image<'a>>),
    OrderedList(OrderedList<'a>),
    PageBreak(PageBreak<'a>),
    Paragraph(Paragraph<'a>),
    Section(Box<Section<'a>>),
    TableOfContents(TableOfContents<'a>),
    ThematicBreak(ThematicBreak<'a>),
    UnorderedList(UnorderedList<'a>),
    Video(Box<Video<'a>>),
}

impl<'a> Block<'a> {
    /// The source location of this block.
    #[must_use]
    pub(crate) fn location(&self) -> &Location {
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
    pub(crate) fn metadata(&self) -> Option<&BlockMetadata<'a>> {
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
pub(crate) struct DocumentAttribute<'a> {
    pub(crate) name: Cow<'a, str>,
    pub(crate) location: Location,
    assignment: DocumentAttributeAssignment<'a>,
    accepted: bool,
}

impl<'a> DocumentAttribute<'a> {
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
    pub(crate) const fn assignment(&self) -> &DocumentAttributeAssignment<'a> {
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
pub(crate) struct DiscreteHeading<'a> {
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
pub(crate) struct ThematicBreak<'a> {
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
pub(crate) struct PageBreak<'a> {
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
pub(crate) struct TableOfContents<'a> {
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
pub(crate) struct Paragraph<'a> {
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
    /// Create a new paragraph with the given content and location.
    #[must_use]
    pub(crate) fn new(content: impl Into<Content<'a>>, location: Location) -> Self {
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
    pub(crate) fn source_text(&self) -> Option<&'a str> {
        self.source_text
    }

    /// Attach metadata without interpreting the content.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn with_metadata(mut self, metadata: BlockMetadata<'a>) -> Self {
        self.metadata = metadata;
        self
    }

    /// Set the title.
    #[cfg(all(test, feature = "asg"))]
    #[must_use]
    pub(crate) fn with_title(mut self, title: impl Into<Content<'a>>) -> Self {
        self.set_title(Some(title.into()));
        self
    }

    /// Edit the metadata in place. Document registrations are not updated.
    #[cfg(test)]
    pub(crate) fn metadata_mut(&mut self) -> &mut BlockMetadata<'a> {
        &mut self.metadata
    }

    /// Replace the title, including an explicitly empty value.
    #[cfg(test)]
    pub(crate) fn set_title(&mut self, title: Option<Content<'a>>) {
        self.title = TitleSlot::from(title);
    }

    /// Edit the body in place, retaining the original source snapshot.
    ///
    /// Footnote and reference registrations are not rebuilt.
    #[cfg(test)]
    pub(crate) fn content_mut(&mut self) -> &mut Content<'a> {
        &mut self.content
    }

    /// Replace the paragraph span without relocating content or its source snapshot.
    #[cfg(all(test, feature = "asg"))]
    pub(crate) fn set_location(&mut self, location: Location) {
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
    type Err = crate::ParseEnumError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "latexmath" | "latex" | "tex" => Ok(Self::Latexmath),
            "asciimath" => Ok(Self::Asciimath),
            _ => Err(Self::Err::new(format!("unknown stem notation: {s}"))),
        }
    }
}

/// The formula and notation stored in a [`StemBlock`].
#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct StemContent<'a> {
    pub(crate) content: Cow<'a, str>,
    pub(crate) notation: StemNotation,
}

#[cfg(all(test, feature = "asg"))]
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
        self.serialize_content(
            serializer,
            (!self.blocks.is_empty()).then_some(&self.blocks),
        )
    }
}

impl Document<'_> {
    pub(crate) fn serialize_content<S: Serializer>(
        &self,
        serializer: S,
        content: Option<&impl Serialize>,
    ) -> Result<S::Ok, S::Error> {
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
        if let Some(blocks) = content {
            state.serialize_entry("blocks", blocks)?;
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
        self.serialize_content(serializer, &self.content)
    }
}

impl Paragraph<'_> {
    pub(crate) fn serialize_content<S: Serializer>(
        &self,
        serializer: S,
        content: &impl Serialize,
    ) -> Result<S::Ok, S::Error> {
        let mut state = serializer.serialize_map(None)?;
        state.serialize_entry("name", "paragraph")?;
        state.serialize_entry("type", "block")?;
        if self.title.is_present() {
            state.serialize_entry("title", &self.title)?;
        }
        state.serialize_entry("inlines", content)?;
        if !self.metadata.is_empty_for_serialization() {
            state.serialize_entry("metadata", &self.metadata)?;
        }
        state.serialize_entry("location", &self.location)?;
        state.end()
    }
}
