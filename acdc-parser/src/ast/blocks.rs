mod bodies;
mod boundaries;
mod document;
mod lists;
mod preparation;

pub(crate) use preparation::{Layout, PreparedBody, PreparedParagraph, Slot};

pub use document::{AuthorRef, DocumentAttributesRef, FootnoteDefinitionRef, HeaderRef};
pub(super) use lists::Items;
pub use lists::{
    CalloutListItemRef, DescriptionListDefinitionRef, DescriptionListItemRef,
    DescriptionListTermRef, ListItemRef,
};

use std::{
    borrow::Cow,
    hash::{Hash, Hasher},
    ptr,
};

use crate::{
    Admonition, Block, Document, OrderedList, Paragraph, Section, UnorderedList,
    model::Delimited,
    storage::{BlockRow, BlockRows, Body, Heading, RowStore, Rows, Span, TextBlock, Tokens},
};

use super::{AttributesRef, BlockMetadataRef, ContentRef, ImageRef, LocationRef, TableRef};

macro_rules! delimited_ref {
    ($name:ident<$lifetime:lifetime>, $body:ty, $doc:literal) => {
        #[doc = $doc]
        #[derive(Clone, Copy, Debug)]
        pub struct $name<$lifetime> {
            node: &$lifetime Delimited<$lifetime, $body>,
            packed: Option<PackedBlocks<$lifetime>>,
        }

        impl<$lifetime> $name<$lifetime> {
            /// The source span of this node.
            #[must_use]
            pub fn location(self) -> LocationRef<$lifetime> {
                LocationRef::new(&self.node.location)
            }
        }
    };
}

node_ref!(
    ExtensionRef<'doc>,
    crate::extensions::ExtensionBlock<'doc>,
    "A pending extension block in a working session."
);
#[derive(Clone, Copy, Debug)]
struct PackedBlocks<'doc> {
    store: &'doc RowStore<'doc>,
    rows: Rows,
}

#[derive(Debug)]
pub(super) enum Blocks<'doc> {
    Cell(Option<ParagraphRef<'doc>>),
    Stored(std::slice::Iter<'doc, Block<'doc>>),
    Packed(&'doc RowStore<'doc>, BlockRows<'doc>),
    Prepared(preparation::Entries<'doc>),
}

impl<'doc> Blocks<'doc> {
    fn new(nodes: &'doc [Block<'doc>], packed: Option<PackedBlocks<'doc>>) -> Self {
        match packed {
            None => Self::Stored(nodes.iter()),
            Some(PackedBlocks { store, rows }) => Self::Packed(store, BlockRows::new(store, rows)),
        }
    }

    pub(super) fn cell(cell: &'doc crate::TableCell<'doc>) -> Self {
        if let Some(p) = cell.content.paragraph() {
            Self::Cell(Some(ParagraphRef {
                node: ParagraphSource::Cell(p),
            }))
        } else {
            Self::Stored(cell.content.explicit_blocks().iter())
        }
    }

    pub(super) fn packed_cell(store: &'doc RowStore<'doc>, span: Span, body: Rows) -> Self {
        Self::Cell(Some(ParagraphRef {
            node: ParagraphSource::PackedCell(store, span, body),
        }))
    }

    pub(super) fn is_empty(&self) -> bool {
        match self {
            Self::Cell(node) => node.is_none(),
            Self::Stored(iter) => iter.len() == 0,
            Self::Packed(_, iter) => iter.is_empty(),
            Self::Prepared(iter) => iter.len() == 0,
        }
    }
}

impl<'doc> Iterator for Blocks<'doc> {
    type Item = BlockRef<'doc>;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::Cell(node) => Some(BlockRef {
                kind: BlockKind::Paragraph(node.take()?),
            }),
            Self::Stored(iter) => iter.next().map(BlockRef::from),
            Self::Packed(store, iter) => Some(StoredBlock(store, iter.next(store)?).view()),
            Self::Prepared(iter) => iter.next().map(preparation::Entry::view),
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        match self {
            Self::Cell(node) => node.iter().size_hint(),
            Self::Stored(iter) => iter.size_hint(),
            Self::Packed(_, iter) => (iter.lower_bound(), None),
            Self::Prepared(iter) => iter.size_hint(),
        }
    }
}

macro_rules! container_ref {
    ($name:ident, $owner:ident, $($children:ident,)? $doc:literal) => {
        #[doc = $doc]
        #[derive(Clone, Copy, Debug)]
        pub struct $name<'doc> {
            pub(super) node: &'doc $owner<'doc>,
            packed: Option<PackedBlocks<'doc>>,
        }

        impl<'doc> $name<'doc> {
            pub(super) fn new(node: &'doc $owner<'doc>) -> Self {
                Self { node, packed: None }
            }

            /// The source span of this node.
            #[must_use]
            pub fn location(self) -> LocationRef<'doc> {
                LocationRef::new(&self.node.location)
            }

            $(pub(super) fn block_iter(self) -> Blocks<'doc> {
                Blocks::new(&self.node.$children, self.packed)
            })?
        }
    };
}

node_ref!(DocumentRef<'doc>, Document<'doc>, "A document.");

impl<'doc> DocumentRef<'doc> {
    pub(super) fn block_iter(self) -> Blocks<'doc> {
        self.node.blocks.iter()
    }
}

impl Body<'_> {
    fn iter(&self) -> Blocks<'_> {
        match self {
            Self::Nodes(nodes) => Blocks::Stored(nodes.iter()),
            Self::Indexed(store) => Blocks::Packed(store, BlockRows::new(store, store.root)),
            Self::Prepared(prepared) => Blocks::Prepared(prepared.entries()),
        }
    }
}

#[cfg(test)]
impl PartialEq for Body<'_> {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Nodes(a), Self::Nodes(b)) => a == b,
            _ => self
                .iter()
                .map(Block::from)
                .eq(other.iter().map(Block::from)),
        }
    }
}

/// A section. Equality and hashing identify the same node in the live document.
#[derive(Clone, Copy, Debug)]
pub struct SectionRef<'doc> {
    body: SectionBody<'doc>,
}

#[derive(Clone, Copy, Debug)]
enum SectionBody<'doc> {
    Stored(&'doc Section<'doc>),
    Prepared(&'doc Section<'doc>, &'doc Layout<'doc>),
    Packed(PackedBlocks<'doc>, &'doc crate::storage::SectionRow<'doc>),
}

impl<'doc> SectionRef<'doc> {
    fn new(section: &'doc Section<'doc>) -> Self {
        Self {
            body: SectionBody::Stored(section),
        }
    }

    pub(super) fn record(self) -> &'doc crate::model::section::SectionData<'doc> {
        match self.body {
            SectionBody::Stored(section) | SectionBody::Prepared(section, _) => &section.record,
            SectionBody::Packed(_, row) => &row.record,
        }
    }

    /// The source span of this node.
    #[must_use]
    pub fn location(self) -> LocationRef<'doc> {
        match self.body {
            SectionBody::Stored(section) | SectionBody::Prepared(section, _) => {
                (&section.location).into()
            }
            SectionBody::Packed(blocks, row) => row.locations.body(&blocks.store.lines),
        }
    }

    pub(super) fn heading_location(self) -> LocationRef<'doc> {
        match self.body {
            SectionBody::Stored(section) | SectionBody::Prepared(section, _) => {
                (&section.heading_location).into()
            }
            SectionBody::Packed(blocks, row) => row.locations.heading(&blocks.store.lines),
        }
    }

    pub(super) fn block_iter(self) -> Blocks<'doc> {
        match self.body {
            SectionBody::Stored(section) => Blocks::Stored(section.content.iter()),
            SectionBody::Prepared(section, layout) => {
                Blocks::Prepared(layout.entries(&section.content))
            }
            SectionBody::Packed(blocks, _) => Blocks::new(&[], Some(blocks)),
        }
    }
}

/// A paragraph.
#[derive(Clone, Copy, Debug)]
pub struct ParagraphRef<'doc> {
    node: ParagraphSource<'doc>,
}

#[derive(Clone, Copy, Debug)]
enum ParagraphSource<'doc> {
    Stored(&'doc Paragraph<'doc>, Option<PackedBlocks<'doc>>),
    Cell(crate::model::CellParagraph<'doc>),
    PackedCell(&'doc RowStore<'doc>, Span, Rows),
    Packed(&'doc RowStore<'doc>, Span, Rows),
    Short(&'doc RowStore<'doc>, Span, Rows),
    Prepared(&'doc PreparedParagraph<'doc>),
}

node_ref!(
    TableOfContentsRef<'doc>,
    crate::TableOfContents<'doc>,
    "A table-of-contents block."
);
container_ref!(AdmonitionRef, Admonition, blocks, "An admonition.");
node_ref!(
    DiscreteHeadingRef<'doc>,
    crate::DiscreteHeading<'doc>,
    "A discrete heading."
);
node_ref!(
    DocumentAttributeRef<'doc>,
    crate::DocumentAttribute<'doc>,
    "A document-attribute assignment."
);
node_ref!(
    ThematicBreakRef<'doc>,
    crate::ThematicBreak<'doc>,
    "A thematic break."
);
node_ref!(PageBreakRef<'doc>, crate::PageBreak<'doc>, "A page break.");
container_ref!(UnorderedListRef, UnorderedList, "An unordered list.");
container_ref!(OrderedListRef, OrderedList, "An ordered list.");
node_ref!(
    CalloutListRef<'doc>,
    crate::CalloutList<'doc>,
    "A callout list."
);
node_ref!(
    DescriptionListRef<'doc>,
    crate::DescriptionList<'doc>,
    "A description list."
);
node_ref!(AudioRef<'doc>, crate::Audio<'doc>, "An audio block.");
node_ref!(VideoRef<'doc>, crate::Video<'doc>, "A video block.");
node_ref!(
    CommentRef<'doc>,
    crate::Comment<'doc>,
    "A line or paragraph comment."
);
delimited_ref!(
    DelimitedCommentRef<'doc>,
    crate::Content<'doc>,
    "A delimited comment."
);
delimited_ref!(ExampleRef<'doc>, Vec<Block<'doc>>, "An example block.");
delimited_ref!(ListingRef<'doc>, crate::Content<'doc>, "A listing block.");
delimited_ref!(LiteralRef<'doc>, crate::Content<'doc>, "A literal block.");
delimited_ref!(OpenRef<'doc>, Vec<Block<'doc>>, "An open block.");
delimited_ref!(SidebarRef<'doc>, Vec<Block<'doc>>, "A sidebar.");
delimited_ref!(
    PassthroughRef<'doc>,
    crate::Content<'doc>,
    "A passthrough block."
);
delimited_ref!(QuoteRef<'doc>, Vec<Block<'doc>>, "A quote block.");
delimited_ref!(VerseRef<'doc>, crate::Content<'doc>, "A verse block.");
node_ref!(
    StemBlockRef<'doc>,
    Delimited<'doc, crate::model::StemContent<'doc>>,
    "A mathematical block."
);

/// A block with a semantic kind and source location.
#[derive(Clone, Copy, Debug)]
pub struct BlockRef<'doc> {
    kind: BlockKind<'doc>,
}

/// The semantic kind of a block, independent of its backing representation.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub enum BlockKind<'doc> {
    Extension(ExtensionRef<'doc>),
    TableOfContents(TableOfContentsRef<'doc>),
    Admonition(AdmonitionRef<'doc>),
    DiscreteHeading(DiscreteHeadingRef<'doc>),
    DocumentAttribute(DocumentAttributeRef<'doc>),
    ThematicBreak(ThematicBreakRef<'doc>),
    PageBreak(PageBreakRef<'doc>),
    UnorderedList(UnorderedListRef<'doc>),
    OrderedList(OrderedListRef<'doc>),
    CalloutList(CalloutListRef<'doc>),
    DescriptionList(DescriptionListRef<'doc>),
    Section(SectionRef<'doc>),
    Paragraph(ParagraphRef<'doc>),
    Image(ImageRef<'doc>),
    Audio(AudioRef<'doc>),
    Video(VideoRef<'doc>),
    Comment(CommentRef<'doc>),
    DelimitedComment(DelimitedCommentRef<'doc>),
    DelimitedExample(ExampleRef<'doc>),
    DelimitedListing(ListingRef<'doc>),
    DelimitedLiteral(LiteralRef<'doc>),
    DelimitedOpen(OpenRef<'doc>),
    DelimitedSidebar(SidebarRef<'doc>),
    DelimitedTable(TableRef<'doc>),
    DelimitedPassthrough(PassthroughRef<'doc>),
    DelimitedQuote(QuoteRef<'doc>),
    DelimitedVerse(VerseRef<'doc>),
    DelimitedStem(StemBlockRef<'doc>),
}

impl<'doc> BlockRef<'doc> {
    /// Match the semantic kind while retaining a concrete typed handle.
    #[must_use]
    #[inline]
    pub fn kind(self) -> BlockKind<'doc> {
        self.kind
    }

    /// The source span of this block.
    #[must_use]
    pub fn location(self) -> LocationRef<'doc> {
        match self.kind {
            BlockKind::Extension(node) => node.location(),
            BlockKind::TableOfContents(node) => node.location(),
            BlockKind::Admonition(node) => node.location(),
            BlockKind::DiscreteHeading(node) => node.location(),
            BlockKind::DocumentAttribute(node) => node.location(),
            BlockKind::ThematicBreak(node) => node.location(),
            BlockKind::PageBreak(node) => node.location(),
            BlockKind::UnorderedList(node) => node.location(),
            BlockKind::OrderedList(node) => node.location(),
            BlockKind::CalloutList(node) => node.location(),
            BlockKind::DescriptionList(node) => node.location(),
            BlockKind::Section(node) => node.location(),
            BlockKind::Paragraph(node) => node.location(),
            BlockKind::Image(node) => node.location(),
            BlockKind::Audio(node) => node.location(),
            BlockKind::Video(node) => node.location(),
            BlockKind::Comment(node) => node.location(),
            BlockKind::DelimitedComment(node) => node.location(),
            BlockKind::DelimitedExample(node) => node.location(),
            BlockKind::DelimitedListing(node) => node.location(),
            BlockKind::DelimitedLiteral(node) => node.location(),
            BlockKind::DelimitedOpen(node) => node.location(),
            BlockKind::DelimitedSidebar(node) => node.location(),
            BlockKind::DelimitedTable(node) => node.location(),
            BlockKind::DelimitedPassthrough(node) => node.location(),
            BlockKind::DelimitedQuote(node) => node.location(),
            BlockKind::DelimitedVerse(node) => node.location(),
            BlockKind::DelimitedStem(node) => node.location(),
        }
    }

    /// Common metadata, without matching the block's kind.
    ///
    /// Line comments and document attribute entries retain no metadata and
    /// read as empty.
    #[must_use]
    pub fn metadata(self) -> BlockMetadataRef<'doc> {
        match self.kind {
            BlockKind::Extension(node) => node.metadata(),
            BlockKind::TableOfContents(node) => node.metadata(),
            BlockKind::Admonition(node) => node.metadata(),
            BlockKind::DiscreteHeading(node) => node.metadata(),
            BlockKind::ThematicBreak(node) => node.metadata(),
            BlockKind::PageBreak(node) => node.metadata(),
            BlockKind::UnorderedList(node) => node.metadata(),
            BlockKind::OrderedList(node) => node.metadata(),
            BlockKind::CalloutList(node) => node.metadata(),
            BlockKind::DescriptionList(node) => node.metadata(),
            BlockKind::Section(node) => node.metadata(),
            BlockKind::Paragraph(node) => node.metadata(),
            BlockKind::Image(node) => node.metadata(),
            BlockKind::Audio(node) => node.metadata(),
            BlockKind::Video(node) => node.metadata(),
            BlockKind::DelimitedComment(node) => node.metadata(),
            BlockKind::DelimitedExample(node) => node.metadata(),
            BlockKind::DelimitedListing(node) => node.metadata(),
            BlockKind::DelimitedLiteral(node) => node.metadata(),
            BlockKind::DelimitedOpen(node) => node.metadata(),
            BlockKind::DelimitedSidebar(node) => node.metadata(),
            BlockKind::DelimitedTable(node) => node.metadata(),
            BlockKind::DelimitedPassthrough(node) => node.metadata(),
            BlockKind::DelimitedQuote(node) => node.metadata(),
            BlockKind::DelimitedVerse(node) => node.metadata(),
            BlockKind::DelimitedStem(node) => node.metadata(),
            BlockKind::DocumentAttribute(_) | BlockKind::Comment(_) => BlockMetadataRef::empty(),
        }
    }
}

macro_rules! metadata_reads {
    (@attributes $node:expr) => {
        AttributesRef::block(&$node.metadata, &$node.title)
    };
    (@attributes $node:expr => $attributes:ident) => {
        AttributesRef::$attributes($node)
    };
    ($($name:ident $(=> $attributes:ident)?),+ $(,)?) => { $(
        impl<'doc> $name<'doc> {
            /// Common block metadata: ID, anchors, attributes, roles, options,
            /// style, title, and caption.
            #[must_use]
            pub fn metadata(self) -> BlockMetadataRef<'doc> {
                BlockMetadataRef::new(metadata_reads!(@attributes self.node $(=> $attributes)?))
            }
        }
    )+ };
}

// Kinds with their own ID, anchor, title, or alt rules name their reader.
metadata_reads!(
    TableOfContentsRef => table_of_contents,
    DiscreteHeadingRef => discrete_heading,
    ThematicBreakRef => thematic_break,
    ImageRef => image,
    ExtensionRef,
    AdmonitionRef,
    PageBreakRef,
    UnorderedListRef,
    OrderedListRef,
    CalloutListRef,
    DescriptionListRef,
    AudioRef,
    VideoRef,
    DelimitedCommentRef,
    ExampleRef,
    ListingRef,
    LiteralRef,
    OpenRef,
    SidebarRef,
    PassthroughRef,
    QuoteRef,
    VerseRef,
    StemBlockRef,
);

impl<'doc> TableRef<'doc> {
    /// Common block metadata: ID, anchors, attributes, roles, options, style,
    /// title, and caption.
    #[must_use]
    pub fn metadata(self) -> BlockMetadataRef<'doc> {
        BlockMetadataRef::new(AttributesRef::block(
            &self.block.metadata,
            &self.block.title,
        ))
    }
}

impl<'doc> DocumentRef<'doc> {
    /// Whether the parser retained an authored conversion-time inline macro.
    #[must_use]
    pub fn has_inline_macros(self) -> bool {
        self.node.has_inline_macros
    }

    /// Whether the document contains deferred display requests.
    #[must_use]
    pub fn has_deferred_displays(self) -> bool {
        self.node.generated_displays.is_active()
    }
    /// The highest stored caption ordinal for this category, or zero if none is assigned.
    ///
    /// Scans the block tree, including nested lists and table cells, without
    /// renumbering blocks or consulting reference catalogs.
    #[must_use]
    pub fn highest_caption_number(self, kind: crate::CaptionKind) -> u32 {
        self.node.highest_caption_number(kind)
    }

    pub(super) fn store(self) -> Option<&'doc RowStore<'doc>> {
        match &self.node.blocks {
            Body::Nodes(_) | Body::Prepared(_) => None,
            Body::Indexed(store) => Some(store),
        }
    }

    /// Read direct blocks in document order, excluding derived catalogs.
    ///
    /// The iterator cannot outlive the owning parse result:
    ///
    /// ```compile_fail,E0597
    /// use acdc_parser::{Options, parse};
    ///
    /// let blocks = {
    ///     let parsed = parse("A paragraph.", &Options::default()).unwrap();
    ///     parsed.document().blocks()
    /// };
    /// println!("{}", blocks.count());
    /// ```
    pub fn blocks(self) -> impl Iterator<Item = BlockRef<'doc>> + Send + Sync + 'doc {
        self.block_iter()
    }

    /// Read the document title; a supplied empty title remains present.
    #[must_use]
    pub fn title(self) -> Option<ContentRef<'doc>> {
        self.node
            .header
            .as_ref()
            .and_then(|header| header.title.content())
    }
}

impl PartialEq for SectionRef<'_> {
    fn eq(&self, other: &Self) -> bool {
        ptr::eq(self.record(), other.record())
    }
}

impl Eq for SectionRef<'_> {}

impl Hash for SectionRef<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        ptr::hash(self.record(), state);
    }
}

impl<'doc> SectionRef<'doc> {
    /// Return the explicit or assigned ID, or derive one from the title.
    ///
    /// Caller-built sections use a fallback without collision checks. This does
    /// not assign an ID. A section parsed while `sectids` was unset has no ID
    /// unless it has an explicit one; this still derives one from its title.
    /// Use [`Self::effective_id`] to tell whether the section has an ID.
    #[must_use]
    pub fn resolve_id(self) -> Cow<'doc, str> {
        self.record().id()
    }

    /// Return the section ID, or `None` when the section has none.
    ///
    /// This is [`Self::resolve_id`], except for a section parsed while `sectids`
    /// was unset and without an explicit ID: it has no ID, no reference target,
    /// and a TOC entry with an empty ID. An empty generated ID is still an ID.
    ///
    /// ```
    /// use acdc_parser::{Options, ast::BlockKind, parse};
    ///
    /// let parsed = parse(
    ///     "= Doc\n:sectids!:\n\n== Plain\n\n[#named]\n== Named\n",
    ///     &Options::default(),
    /// )?;
    /// let ids: Vec<_> = parsed
    ///     .document()
    ///     .blocks()
    ///     .filter_map(|block| match block.kind() {
    ///         BlockKind::Section(section) => Some(section.effective_id()),
    ///         _ => None,
    ///     })
    ///     .collect();
    /// assert_eq!(ids, [None, Some("named".into())]);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn effective_id(self) -> Option<Cow<'doc, str>> {
        self.record().effective_id()
    }

    /// Read direct blocks and subsections in document order.
    pub fn blocks(self) -> impl Iterator<Item = BlockRef<'doc>> + Send + Sync + 'doc {
        self.block_iter()
    }

    fn model(self, content: Vec<Block<'doc>>) -> Section<'doc> {
        match self.body {
            SectionBody::Stored(section) | SectionBody::Prepared(section, _) => Section {
                record: section.record.clone(),
                content,
                reference_text: section.reference_text,
            },
            SectionBody::Packed(_, row) => Section {
                record: {
                    let mut record = row.record.clone();
                    if row.plain_title.is_some() {
                        record.title = crate::TitleSlot::from(self.title().map(Into::into));
                    }
                    crate::model::section::SectionRecord {
                        data: record,
                        location: self.location().into(),
                        heading_location: self.heading_location().into(),
                    }
                },
                content,
                reference_text: None,
            },
        }
    }

    fn plain_title(self) -> Option<(&'doc RowStore<'doc>, Span)> {
        if let SectionBody::Packed(blocks, row) = self.body {
            return Some((blocks.store, row.plain_title?));
        }
        None
    }

    /// Common block metadata, including the heading and its assigned ID.
    #[must_use]
    pub fn metadata(self) -> BlockMetadataRef<'doc> {
        BlockMetadataRef::new(AttributesRef::section(self))
    }

    /// Read the section heading; a supplied empty heading remains present.
    ///
    /// The same content as `metadata().title()`.
    #[must_use]
    pub fn title(self) -> Option<ContentRef<'doc>> {
        self.plain_title().map_or_else(
            || self.record().title.content(),
            |(store, span)| Some(ContentRef::short(Tokens::plain(store, span))),
        )
    }

    /// The section's nesting level.
    #[must_use]
    pub fn level(self) -> u8 {
        self.record().level
    }

    /// The section's category, including special-section styles.
    #[must_use]
    pub fn kind(self) -> crate::SectionKind {
        self.record().kind
    }

    /// The assigned number without a signifier or presentation punctuation.
    /// This read does not renumber sections after an edit.
    #[must_use]
    pub fn number(self) -> Option<&'doc str> {
        self.record().number()
    }
}

impl<'doc> ParagraphRef<'doc> {
    fn new(node: &'doc Paragraph<'doc>) -> Self {
        Self {
            node: ParagraphSource::Stored(node, None),
        }
    }

    /// The source span of this node.
    #[must_use]
    pub fn location(self) -> LocationRef<'doc> {
        match self.node {
            ParagraphSource::Prepared(p) => LocationRef::indexed(&p.store.lines, p.span),
            ParagraphSource::Stored(p, _) => LocationRef::new(&p.location),
            ParagraphSource::Cell(p) => LocationRef::new(p.location),
            ParagraphSource::PackedCell(store, span, _)
            | ParagraphSource::Short(store, span, _)
            | ParagraphSource::Packed(store, span, _) => LocationRef::indexed(&store.lines, span),
        }
    }

    /// Common block metadata, including the title and caption.
    #[must_use]
    pub fn metadata(self) -> BlockMetadataRef<'doc> {
        BlockMetadataRef::new(match self.node {
            ParagraphSource::Stored(p, _) => AttributesRef::block(&p.metadata, &p.title),
            // Bare paragraphs still accept a fallback caption. A missing
            // metadata owner would make them behave like line comments.
            ParagraphSource::Prepared(_)
            | ParagraphSource::Cell(_)
            | ParagraphSource::PackedCell(..)
            | ParagraphSource::Short(..)
            | ParagraphSource::Packed(..) => {
                AttributesRef::block_metadata(crate::BlockMetadata::EMPTY)
            }
        })
    }

    fn model(self) -> Paragraph<'doc> {
        match self.node {
            ParagraphSource::Stored(p, None) => p.clone(),
            ParagraphSource::Stored(p, Some(_)) => Paragraph {
                content: self.content().as_inlines().into_owned().into(),
                ..p.clone()
            },
            ParagraphSource::Prepared(_)
            | ParagraphSource::Cell(_)
            | ParagraphSource::PackedCell(..)
            | ParagraphSource::Short(..)
            | ParagraphSource::Packed(..) => {
                let mut p = Paragraph::new(
                    self.content().as_inlines().into_owned(),
                    self.location().into(),
                );
                p.source_text = self.source_text();
                p
            }
        }
    }

    /// Caption category for this paragraph's style, including unnumbered paragraphs.
    /// Use [`crate::CaptionKind::for_block`] when visiting a generic block.
    #[must_use]
    pub fn caption_kind(self) -> Option<crate::CaptionKind> {
        crate::CaptionKind::for_style(self.metadata().style())
    }

    /// Read the paragraph body in inline order.
    #[must_use]
    #[inline]
    pub fn content(self) -> ContentRef<'doc> {
        match self.node {
            ParagraphSource::Prepared(p) => ContentRef::prepared(p),
            ParagraphSource::Stored(p, None) => ContentRef::from(&p.content),
            ParagraphSource::Stored(_, Some(body)) => ContentRef::packed(body.store, body.rows),
            ParagraphSource::Cell(p) => ContentRef::new(p.inlines),
            ParagraphSource::Short(store, span, tokens) => {
                ContentRef::short(Tokens::new(store, span, tokens))
            }
            ParagraphSource::PackedCell(store, _, body)
            | ParagraphSource::Packed(store, _, body) => ContentRef::packed(store, body),
        }
    }

    /// Body text before inline substitutions. In Asciidoctor mode, ordinary
    /// paragraphs omit line comments and verbatim paragraphs retain them.
    ///
    /// Absent when no source text was retained, including paragraphs an extension built.
    #[must_use]
    pub fn source_text(self) -> Option<&'doc str> {
        match self.node {
            ParagraphSource::Prepared(p) => Some(p.store.text(p.span)),
            ParagraphSource::Stored(p, _) => p.source_text(),
            ParagraphSource::Cell(_) | ParagraphSource::PackedCell(..) => None,
            ParagraphSource::Short(store, span, _) | ParagraphSource::Packed(store, span, _) => {
                Some(store.text(span))
            }
        }
    }
}

#[cfg(feature = "asg")]
impl DocumentRef<'_> {
    pub(crate) fn with_document<T>(self, read: impl FnOnce(&Document<'_>) -> T) -> T {
        if matches!(self.node.blocks, Body::Nodes(_)) {
            read(self.node)
        } else {
            read(&Document::from(self))
        }
    }
}

impl serde::Serialize for DocumentRef<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        match &self.node.blocks {
            Body::Prepared(body) => self
                .node
                .serialize_content(serializer, Some(&body.entries())),
            Body::Nodes(nodes) => self
                .node
                .serialize_content(serializer, (!nodes.is_empty()).then_some(nodes)),
            Body::Indexed(store) => {
                let blocks = PackedBlocks {
                    store,
                    rows: store.root,
                };
                self.node.serialize_content(serializer, blocks.nonempty())
            }
        }
    }
}

impl PackedBlocks<'_> {
    fn nonempty(&self) -> Option<&Self> {
        (!self.rows.range().is_empty()).then_some(self)
    }
}

impl serde::Serialize for PackedBlocks<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut rows = BlockRows::new(self.store, self.rows);
        serializer.collect_seq(
            std::iter::from_fn(|| rows.next(self.store)).map(|row| StoredBlock(self.store, row)),
        )
    }
}

// Use the model's native projection with borrowed children. Serializing a
// large document must not materialize a second block tree.
pub(super) struct StoredBlock<'doc>(&'doc RowStore<'doc>, BlockRow);

impl<'doc> StoredBlock<'doc> {
    #[inline]
    fn view(self) -> BlockRef<'doc> {
        let store = self.0;
        let kind = match self.1 {
            BlockRow::Section { section, children } => BlockKind::Section(SectionRef {
                body: SectionBody::Packed(
                    PackedBlocks {
                        store,
                        rows: children,
                    },
                    store.section(section),
                ),
            }),
            BlockRow::Paragraph { span, body, .. } => BlockKind::Paragraph(ParagraphRef {
                node: ParagraphSource::Packed(store, span, body),
            }),
            BlockRow::PlainRun {
                span,
                lengths: tokens,
                ..
            }
            | BlockRow::Short { span, tokens } => BlockKind::Paragraph(ParagraphRef {
                node: ParagraphSource::Short(store, span, tokens),
            }),
            BlockRow::List { block, items } => return Self::list(store, block, items),
            BlockRow::Text { header, body } => Self::text(store, header, body),
            BlockRow::WithBody { block, body } => {
                return BlockRef::with_body(
                    store.block(block),
                    Some(PackedBlocks { store, rows: body }),
                );
            }
            BlockRow::Table { block, grid } => {
                BlockKind::DelimitedTable(TableRef::packed(store, block, grid))
            }
            BlockRow::Other(id) => {
                return BlockRef::from(store.block(id));
            }
        };
        BlockRef { kind }
    }

    fn list(store: &'doc RowStore<'doc>, block: u32, items: Rows) -> BlockRef<'doc> {
        let packed = Some(PackedBlocks { store, rows: items });
        let list = store.block(block);
        let kind = if let Block::OrderedList(node) = list {
            BlockKind::OrderedList(OrderedListRef { node, packed })
        } else if let Block::UnorderedList(node) = list {
            BlockKind::UnorderedList(UnorderedListRef { node, packed })
        } else {
            return BlockRef::from(list);
        };
        BlockRef { kind }
    }

    fn text(store: &'doc RowStore<'doc>, header: u32, body: Rows) -> BlockKind<'doc> {
        let packed = Some(PackedBlocks { store, rows: body });
        match store.text_block(header) {
            TextBlock::Listing(node) => BlockKind::DelimitedListing(ListingRef {
                node: &node.0,
                packed,
            }),
            TextBlock::Literal(node) => BlockKind::DelimitedLiteral(LiteralRef {
                node: &node.0,
                packed,
            }),
            TextBlock::Verse(node) => BlockKind::DelimitedVerse(VerseRef {
                node: &node.0,
                packed,
            }),
            TextBlock::Passthrough(node) => BlockKind::DelimitedPassthrough(PassthroughRef {
                node: &node.0,
                packed,
            }),
            TextBlock::Comment(node) => BlockKind::DelimitedComment(DelimitedCommentRef {
                node: &node.0,
                packed,
            }),
        }
    }
}

impl serde::Serialize for StoredBlock<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let store = self.0;
        match self.1 {
            BlockRow::PlainRun {
                span,
                lengths: tokens,
                ..
            }
            | BlockRow::Short { span, tokens } => {
                let location = LocationRef::indexed(&store.lines, span);
                Paragraph::new(Vec::new(), location.into()).serialize_content(
                    serializer,
                    &ContentRef::short(Tokens::new(store, span, tokens)),
                )
            }
            BlockRow::List { block, items } => {
                let items = lists::StoredItems(store, items);
                let list = store.block(block);
                if let Block::OrderedList(node) = list {
                    node.serialize_items(serializer, &items)
                } else if let Block::UnorderedList(node) = list {
                    node.serialize_items(serializer, &items)
                } else {
                    list.serialize(serializer)
                }
            }
            BlockRow::Text { header, body } => {
                let content = ContentRef::packed(store, body);
                match store.text_block(header) {
                    TextBlock::Listing(node) => node.serialize_body(serializer, &content),
                    TextBlock::Literal(node) => node.serialize_body(serializer, &content),
                    TextBlock::Verse(node) => node.serialize_body(serializer, &content),
                    TextBlock::Passthrough(node) => node.serialize_body(serializer, &content),
                    TextBlock::Comment(node) => node.serialize_body(serializer, &content),
                }
            }
            BlockRow::WithBody { block, body } => {
                let header = store.block(block);
                let children = PackedBlocks { store, rows: body };
                #[expect(
                    clippy::wildcard_enum_match_arm,
                    reason = "only blocks with detached bodies use these rows"
                )]
                match header {
                    Block::Admonition(node) => node.serialize_body(serializer, Some(&children)),
                    Block::Paragraph(node) => {
                        node.serialize_content(serializer, &ContentRef::packed(store, body))
                    }
                    Block::DelimitedExample(node) => node.serialize_body(serializer, &children),
                    Block::DelimitedOpen(node) => node.serialize_body(serializer, &children),
                    Block::DelimitedSidebar(node) => node.serialize_body(serializer, &children),
                    Block::DelimitedQuote(node) => node.serialize_body(serializer, &children),
                    _ => header.serialize(serializer),
                }
            }
            BlockRow::Table { block, grid } => {
                super::tables::StoredTable(TableRef::packed(store, block, grid))
                    .serialize(serializer)
            }
            BlockRow::Other(id) => store.block(id).serialize(serializer),
            BlockRow::Section { section, children } => {
                let blocks = PackedBlocks {
                    store,
                    rows: children,
                };
                let row = store.section(section);
                let location = row.locations.body(&store.lines).into();
                if let Some(span) = row.plain_title {
                    row.record.serialize_content(
                        serializer,
                        &location,
                        &ContentRef::short(Tokens::plain(store, span)),
                        blocks.nonempty(),
                    )
                } else {
                    row.record.serialize_content(
                        serializer,
                        &location,
                        &row.record.title,
                        blocks.nonempty(),
                    )
                }
            }
            BlockRow::Paragraph { span, body, .. } => {
                let location = LocationRef::indexed(&store.lines, span);
                Paragraph::new(Vec::new(), location.into())
                    .serialize_content(serializer, &ContentRef::packed(store, body))
            }
        }
    }
}

impl<'doc> From<&'doc Document<'doc>> for DocumentRef<'doc> {
    fn from(document: &'doc Document<'doc>) -> Self {
        Self::new(document)
    }
}

#[cfg(test)]
impl<'doc> From<&'doc Section<'doc>> for SectionRef<'doc> {
    fn from(section: &'doc Section<'doc>) -> Self {
        Self::new(section)
    }
}

impl<'doc> From<&'doc Paragraph<'doc>> for ParagraphRef<'doc> {
    fn from(paragraph: &'doc Paragraph<'doc>) -> Self {
        Self::new(paragraph)
    }
}

impl<'doc> From<&'doc Block<'doc>> for BlockRef<'doc> {
    fn from(block: &'doc Block<'doc>) -> Self {
        Self::with_body(block, None)
    }
}

impl<'doc> BlockRef<'doc> {
    // Every ordinary block enters the public AST here, including nodes
    // retained by an indexed document through BlockRow::Other.
    fn with_body(block: &'doc Block<'doc>, packed: Option<PackedBlocks<'doc>>) -> Self {
        let kind = match block {
            Block::TableOfContents(node) => {
                BlockKind::TableOfContents(TableOfContentsRef::new(node))
            }
            Block::Admonition(node) => BlockKind::Admonition(AdmonitionRef {
                packed,
                ..AdmonitionRef::new(node)
            }),
            Block::DiscreteHeading(node) => {
                BlockKind::DiscreteHeading(DiscreteHeadingRef::new(node))
            }
            Block::DocumentAttribute(node) => {
                BlockKind::DocumentAttribute(DocumentAttributeRef::new(node))
            }
            Block::ThematicBreak(node) => BlockKind::ThematicBreak(ThematicBreakRef::new(node)),
            Block::PageBreak(node) => BlockKind::PageBreak(PageBreakRef::new(node)),
            Block::UnorderedList(node) => BlockKind::UnorderedList(UnorderedListRef::new(node)),
            Block::OrderedList(node) => BlockKind::OrderedList(OrderedListRef::new(node)),
            Block::CalloutList(node) => BlockKind::CalloutList(CalloutListRef::new(node)),
            Block::DescriptionList(node) => {
                BlockKind::DescriptionList(DescriptionListRef::new(node))
            }
            Block::Extension(node) => BlockKind::Extension(ExtensionRef::new(node)),
            Block::Section(node) => BlockKind::Section(SectionRef::new(node)),
            Block::Paragraph(node) => BlockKind::Paragraph(ParagraphRef {
                node: ParagraphSource::Stored(node, packed),
            }),
            Block::Image(node) => BlockKind::Image(ImageRef::new(node)),
            Block::Audio(node) => BlockKind::Audio(AudioRef::new(node)),
            Block::Video(node) => BlockKind::Video(VideoRef::new(node)),
            Block::Comment(node) => BlockKind::Comment(CommentRef::new(node)),
            Block::DelimitedComment(node) => BlockKind::DelimitedComment(DelimitedCommentRef {
                node: &node.0,
                packed,
            }),
            Block::DelimitedExample(node) => BlockKind::DelimitedExample(ExampleRef {
                node: &node.0,
                packed,
            }),
            Block::DelimitedListing(node) => BlockKind::DelimitedListing(ListingRef {
                node: &node.0,
                packed,
            }),
            Block::DelimitedLiteral(node) => BlockKind::DelimitedLiteral(LiteralRef {
                node: &node.0,
                packed,
            }),
            Block::DelimitedOpen(node) => BlockKind::DelimitedOpen(OpenRef {
                node: &node.0,
                packed,
            }),
            Block::DelimitedSidebar(node) => BlockKind::DelimitedSidebar(SidebarRef {
                node: &node.0,
                packed,
            }),
            Block::DelimitedTable(node) => BlockKind::DelimitedTable(TableRef::new(&node.0)),
            Block::DelimitedPassthrough(node) => BlockKind::DelimitedPassthrough(PassthroughRef {
                node: &node.0,
                packed,
            }),
            Block::DelimitedQuote(node) => BlockKind::DelimitedQuote(QuoteRef {
                node: &node.0,
                packed,
            }),
            Block::DelimitedVerse(node) => BlockKind::DelimitedVerse(VerseRef {
                node: &node.0,
                packed,
            }),
            Block::DelimitedStem(node) => BlockKind::DelimitedStem(StemBlockRef::new(&node.0)),
        };
        Self { kind }
    }
}

impl<'doc> From<DocumentRef<'doc>> for Document<'doc> {
    fn from(document: DocumentRef<'doc>) -> Self {
        let blocks = match &document.node.blocks {
            Body::Nodes(nodes) => nodes.clone(),
            Body::Indexed(_) | Body::Prepared(_) => document.blocks().map(Block::from).collect(),
        };
        document.copy_with_blocks(blocks)
    }
}

impl<'doc> DocumentRef<'doc> {
    fn copy_with_blocks(self, blocks: Vec<Block<'doc>>) -> Document<'doc> {
        let toc_entries: Vec<_> = self.toc_entries().map(crate::TocEntry::from).collect();
        let references = match &self.node.blocks {
            Body::Nodes(_) | Body::Prepared(_) => self.node.references.clone(),
            Body::Indexed(store) => {
                let mut references = self.node.references.clone();
                if store.indexed_headings() {
                    references.extend(
                        toc_entries
                            .iter()
                            .map(|entry| (entry.id.clone(), Heading::section_target(entry))),
                    );
                }
                references.extend(store.headings.iter().map(|(key, heading)| {
                    #[expect(
                        clippy::indexing_slicing,
                        reason = "heading indices refer to immutable TOC order"
                    )]
                    (
                        Cow::Borrowed(*key),
                        heading.expand(&toc_entries[heading.index()]),
                    )
                }));
                references
            }
        };
        let footnotes = if self.store().is_some_and(|store| !store.notes.is_empty()) {
            self.footnotes().map(FootnoteDefinitionRef::model).collect()
        } else {
            self.node.footnotes.clone()
        };
        let node = self.node;
        Document {
            header: node.header.as_ref().map(|header| crate::Header {
                metadata: header.metadata.clone(),
                title: header.title.clone(),
                subtitle: header.subtitle.clone(),
                authors: header
                    .authors
                    .iter()
                    .map(|author| crate::Author {
                        first_name: author.first_name.clone(),
                        middle_name: author.middle_name.as_deref().map(Into::into),
                        last_name: author.last_name.clone(),
                        initials: author.initials.clone(),
                        email: author.email.as_deref().map(Into::into),
                    })
                    .collect(),
                location: header.location.clone(),
            }),
            untitled_header_location: node.untitled_header_location.clone(),
            has_inline_macros: node.has_inline_macros,
            generated_displays: node.generated_displays.clone(),
            attributes: node.attributes.clone(),
            blocks: Body::Nodes(blocks),
            footnotes,
            toc_entries,
            references,
            location: node.location.clone(),
        }
    }
}

/// Copy a block and its descendants for independent edits, preserving retained
/// source and resolved values. The copy can still borrow source text.
impl<'doc> From<BlockRef<'doc>> for Block<'doc> {
    fn from(block: BlockRef<'doc>) -> Self {
        use crate::{
            DelimitedComment, Example, Listing, Literal, Open, Passthrough, Quote, Sidebar,
            StemBlock, Verse,
        };

        match block.kind() {
            BlockKind::TableOfContents(node) => Self::TableOfContents(node.node.clone()),
            BlockKind::Admonition(node) => {
                let mut model = node.node.clone();
                if node.packed.is_some() {
                    model.blocks = node.blocks().map(Self::from).collect();
                }
                Self::Admonition(model)
            }
            BlockKind::DiscreteHeading(node) => Self::DiscreteHeading(Box::new(node.node.clone())),
            BlockKind::DocumentAttribute(node) => Self::DocumentAttribute(node.node.clone()),
            BlockKind::ThematicBreak(node) => Self::ThematicBreak(node.node.clone()),
            BlockKind::PageBreak(node) => Self::PageBreak(node.node.clone()),
            BlockKind::UnorderedList(node) => Self::UnorderedList(node.model()),
            BlockKind::OrderedList(node) => Self::OrderedList(node.model()),
            BlockKind::CalloutList(node) => Self::CalloutList(node.node.clone()),
            BlockKind::DescriptionList(node) => Self::DescriptionList(node.node.clone()),
            BlockKind::Extension(node) => Self::Extension(Box::new(node.node.clone())),
            BlockKind::Section(node) => Self::Section(Box::new(
                node.model(node.blocks().map(Block::from).collect()),
            )),
            BlockKind::Paragraph(node) => Self::Paragraph(node.model()),
            BlockKind::Image(node) => Self::Image(Box::new(node.node.clone())),
            BlockKind::Audio(node) => Self::Audio(Box::new(node.node.clone())),
            BlockKind::Video(node) => Self::Video(Box::new(node.node.clone())),
            BlockKind::Comment(node) => Self::Comment(node.node.clone()),
            BlockKind::DelimitedComment(node) => {
                Self::DelimitedComment(DelimitedComment(Box::new(node.model())))
            }
            BlockKind::DelimitedExample(node) => {
                Self::DelimitedExample(Example(Box::new(node.model())))
            }
            BlockKind::DelimitedListing(node) => {
                Self::DelimitedListing(Listing(Box::new(node.model())))
            }
            BlockKind::DelimitedLiteral(node) => {
                Self::DelimitedLiteral(Literal(Box::new(node.model())))
            }
            BlockKind::DelimitedOpen(node) => Self::DelimitedOpen(Open(Box::new(node.model()))),
            BlockKind::DelimitedSidebar(node) => {
                Self::DelimitedSidebar(Sidebar(Box::new(node.model())))
            }
            BlockKind::DelimitedPassthrough(node) => {
                Self::DelimitedPassthrough(Passthrough(Box::new(node.model())))
            }
            BlockKind::DelimitedQuote(node) => Self::DelimitedQuote(Quote(Box::new(node.model()))),
            BlockKind::DelimitedVerse(node) => Self::DelimitedVerse(Verse(Box::new(node.model()))),
            BlockKind::DelimitedStem(node) => {
                Self::DelimitedStem(StemBlock(Box::new(node.node.clone())))
            }
            BlockKind::DelimitedTable(node) => Self::DelimitedTable(node.model()),
        }
    }
}
