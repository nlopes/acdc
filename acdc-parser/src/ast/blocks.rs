mod bodies;
mod boundaries;
mod document;
mod lists;

pub use document::{AuthorRef, DocumentAttributesRef, FootnoteDefinitionRef, HeaderRef};
pub use lists::{
    CalloutListItemRef, DescriptionListDefinitionRef, DescriptionListItemRef,
    DescriptionListTermRef, ListItemRef,
};

use std::{
    borrow::Cow,
    hash::{Hash, Hasher},
    ptr,
};

use crate::{Block, Document, Paragraph, Section, model::Delimited};

use super::{AttributesRef, BlockMetadataRef, ContentRef, ImageRef, LocationRef, TableRef};

macro_rules! delimited_ref {
    ($name:ident<$lifetime:lifetime>, $body:ty, $doc:literal) => {
        #[doc = $doc]
        #[derive(Clone, Copy, Debug)]
        pub struct $name<$lifetime> {
            node: &$lifetime Delimited<$lifetime, $body>,
            pub(in crate::ast) body: &$lifetime $body,
        }

        impl<$lifetime> $name<$lifetime> {
            pub(super) fn new(node: &$lifetime Delimited<$lifetime, $body>) -> Self {
                Self { node, body: &node.body }
            }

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
node_ref!(DocumentRef<'doc>, Document<'doc>, "A document.");
node_ref!(
    SectionRef<'doc>,
    Section<'doc>,
    "A section. Equality and hashing identify the same node in the live document."
);
node_ref!(ParagraphRef<'doc>, Paragraph<'doc>, "A paragraph.");
node_ref!(
    TableOfContentsRef<'doc>,
    crate::TableOfContents<'doc>,
    "A table-of-contents block."
);
node_ref!(
    AdmonitionRef<'doc>,
    crate::Admonition<'doc>,
    "An admonition."
);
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
node_ref!(
    UnorderedListRef<'doc>,
    crate::UnorderedList<'doc>,
    "An unordered list."
);
node_ref!(
    OrderedListRef<'doc>,
    crate::OrderedList<'doc>,
    "An ordered list."
);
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
delimited_ref!(
    StemBlockRef<'doc>,
    crate::model::StemContent<'doc>,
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
    SectionRef => section,
    ImageRef => image,
    ExtensionRef,
    AdmonitionRef,
    PageBreakRef,
    UnorderedListRef,
    OrderedListRef,
    CalloutListRef,
    DescriptionListRef,
    ParagraphRef,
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
        self.node.blocks.iter().map(BlockRef::from)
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
        ptr::eq(self.node, other.node)
    }
}

impl Eq for SectionRef<'_> {}

impl Hash for SectionRef<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        ptr::hash(self.node, state);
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
        self.node.id()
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
        self.node.effective_id()
    }

    /// Read direct blocks and subsections in document order.
    pub fn blocks(self) -> impl Iterator<Item = BlockRef<'doc>> + Send + Sync + 'doc {
        self.node.content.iter().map(BlockRef::from)
    }

    /// Read the section heading; a supplied empty heading remains present.
    ///
    /// The same content as `metadata().title()`.
    #[must_use]
    pub fn title(self) -> Option<ContentRef<'doc>> {
        self.node.title.content()
    }

    /// The section's nesting level.
    #[must_use]
    pub fn level(self) -> u8 {
        self.node.level
    }

    /// The section's category, including special-section styles.
    #[must_use]
    pub fn kind(self) -> crate::SectionKind {
        self.node.kind
    }

    /// The assigned number without a signifier or presentation punctuation.
    /// This read does not renumber sections after an edit.
    #[must_use]
    pub fn number(self) -> Option<&'doc str> {
        self.node.number()
    }
}

impl<'doc> ParagraphRef<'doc> {
    /// Caption category for this paragraph's style, including unnumbered paragraphs.
    /// Use [`crate::CaptionKind::for_block`] when visiting a generic block.
    #[must_use]
    pub fn caption_kind(self) -> Option<crate::CaptionKind> {
        crate::CaptionKind::for_style(self.metadata().style())
    }

    /// Read the paragraph body in inline order.
    #[must_use]
    pub fn content(self) -> ContentRef<'doc> {
        ContentRef::new(self.node.content.inlines())
    }

    /// Body text after document preprocessing, before inline substitutions.
    ///
    /// Absent when no source text was retained, including paragraphs an extension built.
    #[must_use]
    pub fn source_text(self) -> Option<&'doc str> {
        self.node.source_text()
    }
}

impl<'doc> DocumentRef<'doc> {
    pub(crate) fn as_document(self) -> &'doc Document<'doc> {
        self.node
    }
}

impl serde::Serialize for DocumentRef<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        self.as_document().serialize(serializer)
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
        let kind = match block {
            Block::TableOfContents(node) => {
                BlockKind::TableOfContents(TableOfContentsRef::new(node))
            }
            Block::Admonition(node) => BlockKind::Admonition(AdmonitionRef::new(node)),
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
            Block::Paragraph(node) => BlockKind::Paragraph(ParagraphRef::new(node)),
            Block::Image(node) => BlockKind::Image(ImageRef::new(node)),
            Block::Audio(node) => BlockKind::Audio(AudioRef::new(node)),
            Block::Video(node) => BlockKind::Video(VideoRef::new(node)),
            Block::Comment(node) => BlockKind::Comment(CommentRef::new(node)),
            Block::DelimitedComment(node) => {
                BlockKind::DelimitedComment(DelimitedCommentRef::new(&node.0))
            }
            Block::DelimitedExample(node) => BlockKind::DelimitedExample(ExampleRef::new(&node.0)),
            Block::DelimitedListing(node) => BlockKind::DelimitedListing(ListingRef::new(&node.0)),
            Block::DelimitedLiteral(node) => BlockKind::DelimitedLiteral(LiteralRef::new(&node.0)),
            Block::DelimitedOpen(node) => BlockKind::DelimitedOpen(OpenRef::new(&node.0)),
            Block::DelimitedSidebar(node) => BlockKind::DelimitedSidebar(SidebarRef::new(&node.0)),
            Block::DelimitedTable(node) => BlockKind::DelimitedTable(TableRef::new(&node.0)),
            Block::DelimitedPassthrough(node) => {
                BlockKind::DelimitedPassthrough(PassthroughRef::new(&node.0))
            }
            Block::DelimitedQuote(node) => BlockKind::DelimitedQuote(QuoteRef::new(&node.0)),
            Block::DelimitedVerse(node) => BlockKind::DelimitedVerse(VerseRef::new(&node.0)),
            Block::DelimitedStem(node) => BlockKind::DelimitedStem(StemBlockRef::new(&node.0)),
        };
        Self { kind }
    }
}

// Prepared displays expand a private copy of the document.
impl<'doc> From<DocumentRef<'doc>> for Document<'doc> {
    fn from(document: DocumentRef<'doc>) -> Self {
        let document = document.node;
        Self {
            header: document.header.as_ref().map(|header| crate::Header {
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
            untitled_header_location: document.untitled_header_location.clone(),
            has_inline_macros: document.has_inline_macros,
            generated_displays: document.generated_displays.clone(),
            attributes: document.attributes.clone(),
            blocks: document.blocks.clone(),
            footnotes: document.footnotes.clone(),
            toc_entries: document.toc_entries.clone(),
            references: document.references.clone(),
            location: document.location.clone(),
        }
    }
}

/// Copy a block and its descendants for independent edits, preserving retained
/// source and resolved values. The copy can still borrow source text.
#[cfg(test)]
impl<'doc> From<BlockRef<'doc>> for Block<'doc> {
    fn from(block: BlockRef<'doc>) -> Self {
        use crate::{
            DelimitedComment, Example, Listing, Literal, Open, Passthrough, Quote, Sidebar,
            StemBlock, Table, Verse,
        };

        match block.kind() {
            BlockKind::TableOfContents(node) => Self::TableOfContents(node.node.clone()),
            BlockKind::Admonition(node) => Self::Admonition(node.node.clone()),
            BlockKind::DiscreteHeading(node) => Self::DiscreteHeading(Box::new(node.node.clone())),
            BlockKind::DocumentAttribute(node) => Self::DocumentAttribute(node.node.clone()),
            BlockKind::ThematicBreak(node) => Self::ThematicBreak(node.node.clone()),
            BlockKind::PageBreak(node) => Self::PageBreak(node.node.clone()),
            BlockKind::UnorderedList(node) => Self::UnorderedList(node.node.clone()),
            BlockKind::OrderedList(node) => Self::OrderedList(node.node.clone()),
            BlockKind::CalloutList(node) => Self::CalloutList(node.node.clone()),
            BlockKind::DescriptionList(node) => Self::DescriptionList(node.node.clone()),
            BlockKind::Extension(node) => Self::Extension(Box::new(node.node.clone())),
            BlockKind::Section(node) => Self::Section(Box::new(node.node.clone())),
            BlockKind::Paragraph(node) => Self::Paragraph(node.node.clone()),
            BlockKind::Image(node) => Self::Image(Box::new(node.node.clone())),
            BlockKind::Audio(node) => Self::Audio(Box::new(node.node.clone())),
            BlockKind::Video(node) => Self::Video(Box::new(node.node.clone())),
            BlockKind::Comment(node) => Self::Comment(node.node.clone()),
            BlockKind::DelimitedComment(node) => {
                Self::DelimitedComment(DelimitedComment(Box::new(node.node.clone())))
            }
            BlockKind::DelimitedExample(node) => {
                Self::DelimitedExample(Example(Box::new(node.node.clone())))
            }
            BlockKind::DelimitedListing(node) => {
                Self::DelimitedListing(Listing(Box::new(node.node.clone())))
            }
            BlockKind::DelimitedLiteral(node) => {
                Self::DelimitedLiteral(Literal(Box::new(node.node.clone())))
            }
            BlockKind::DelimitedOpen(node) => {
                Self::DelimitedOpen(Open(Box::new(node.node.clone())))
            }
            BlockKind::DelimitedSidebar(node) => {
                Self::DelimitedSidebar(Sidebar(Box::new(node.node.clone())))
            }
            BlockKind::DelimitedPassthrough(node) => {
                Self::DelimitedPassthrough(Passthrough(Box::new(node.node.clone())))
            }
            BlockKind::DelimitedQuote(node) => {
                Self::DelimitedQuote(Quote(Box::new(node.node.clone())))
            }
            BlockKind::DelimitedVerse(node) => {
                Self::DelimitedVerse(Verse(Box::new(node.node.clone())))
            }
            BlockKind::DelimitedStem(node) => {
                Self::DelimitedStem(StemBlock(Box::new(node.node.clone())))
            }
            BlockKind::DelimitedTable(node) => {
                Self::DelimitedTable(Table(Box::new(node.block.clone())))
            }
        }
    }
}
