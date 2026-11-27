use super::{
    AdmonitionRef, AnchorRef, AttributesRef, AudioRef, BlockKind, BlockRef, CalloutListRef,
    ContentRef, DelimitedCommentRef, DescriptionListRef, DiscreteHeadingRef, DocumentRef,
    ElementIdRef, ExampleRef, HeaderRef, ImageRef, InlineKind, InlineRef, ListingRef, LiteralRef,
    OpenRef, OrderedListRef, PageBreakRef, ParagraphRef, PassthroughRef, QuoteRef, SectionRef,
    SidebarRef, StemBlockRef, TableOfContentsRef, TableRef, ThematicBreakRef, UnorderedListRef,
    VerseRef, VideoRef,
};

impl<'doc> BlockRef<'doc> {
    /// The retained title, including a present empty title. Owners without titles
    /// return `None`; captions and inline tooltips are separate.
    #[must_use]
    pub fn title(self) -> Option<ContentRef<'doc>> {
        self.attributes().and_then(AttributesRef::title)
    }

    /// The primary ID, including a parser-assigned section or discrete heading ID.
    ///
    /// Blocks with metadata select the dedicated ID or last retained anchor.
    /// Reads do not generate an ID for a caller-built section or discrete
    /// heading without an assigned one.
    ///
    /// ```
    /// use acdc_parser::{Options, parse, ast::IdOrigin};
    ///
    /// let parsed = parse("== Introduction\n", &Options::default())?;
    /// let block = parsed.document().blocks().next().ok_or("section")?;
    /// let id = block.id().ok_or("assigned ID")?;
    /// assert_eq!(id.as_str(), "_introduction");
    /// assert_eq!(id.origin(), IdOrigin::Generated);
    /// assert!(block.primary_anchor().is_none());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn id(self) -> Option<ElementIdRef<'doc>> {
        self.attributes().and_then(AttributesRef::id)
    }

    /// The retained anchor selected as primary. A generated section ID has no
    /// authored anchor; read it through [`Self::id`].
    #[must_use]
    pub fn primary_anchor(self) -> Option<AnchorRef<'doc>> {
        self.attributes().and_then(AttributesRef::primary_anchor)
    }

    /// The dedicated ID anchor followed by all retained anchors in stored order.
    /// Duplicates remain visible. These are not necessarily registered targets;
    /// generated section IDs and anchors inside inline content are separate.
    pub fn anchors(self) -> impl Iterator<Item = AnchorRef<'doc>> + Send + Sync + 'doc {
        self.attributes()
            .into_iter()
            .flat_map(AttributesRef::anchors)
    }

    /// Named element attributes. Line comments and document attribute
    /// assignments have no element attributes and return `None`.
    #[must_use]
    pub fn attributes(self) -> Option<AttributesRef<'doc>> {
        match self.kind() {
            BlockKind::Extension(node) => Some(super::AttributesRef::extension(node.node)),
            BlockKind::Section(node) => Some(node.attributes()),
            BlockKind::Paragraph(node) => Some(node.attributes()),
            BlockKind::Admonition(node) => Some(node.attributes()),
            BlockKind::TableOfContents(node) => Some(node.attributes()),
            BlockKind::DiscreteHeading(node) => Some(node.attributes()),
            BlockKind::ThematicBreak(node) => Some(node.attributes()),
            BlockKind::PageBreak(node) => Some(node.attributes()),
            BlockKind::UnorderedList(node) => Some(node.attributes()),
            BlockKind::OrderedList(node) => Some(node.attributes()),
            BlockKind::DescriptionList(node) => Some(node.attributes()),
            BlockKind::CalloutList(node) => Some(node.attributes()),
            BlockKind::Image(node) => Some(node.attributes()),
            BlockKind::Audio(node) => Some(node.attributes()),
            BlockKind::Video(node) => Some(node.attributes()),
            BlockKind::DelimitedComment(node) => Some(node.attributes()),
            BlockKind::DelimitedExample(node) => Some(node.attributes()),
            BlockKind::DelimitedListing(node) => Some(node.attributes()),
            BlockKind::DelimitedLiteral(node) => Some(node.attributes()),
            BlockKind::DelimitedOpen(node) => Some(node.attributes()),
            BlockKind::DelimitedSidebar(node) => Some(node.attributes()),
            BlockKind::DelimitedTable(node) => Some(node.attributes()),
            BlockKind::DelimitedPassthrough(node) => Some(node.attributes()),
            BlockKind::DelimitedQuote(node) => Some(node.attributes()),
            BlockKind::DelimitedVerse(node) => Some(node.attributes()),
            BlockKind::DelimitedStem(node) => Some(node.attributes()),
            BlockKind::DocumentAttribute(_) | BlockKind::Comment(_) => None,
        }
    }
}

macro_rules! primary_anchor_reads {
    ($($name:ident),+ $(,)?) => { $(
        impl<'doc> $name<'doc> {
            /// The retained primary anchor; generated IDs have no authored anchor.
            /// See [`BlockRef::id`] for selection order.
            #[must_use]
            pub fn primary_anchor(self) -> Option<AnchorRef<'doc>> {
                self.attributes().primary_anchor()
            }
        }
    )+ };
}

primary_anchor_reads!(
    HeaderRef,
    SectionRef,
    ParagraphRef,
    AdmonitionRef,
    TableOfContentsRef,
    DiscreteHeadingRef,
    ThematicBreakRef,
    PageBreakRef,
    UnorderedListRef,
    OrderedListRef,
    DescriptionListRef,
    CalloutListRef,
    ImageRef,
    AudioRef,
    VideoRef,
    DelimitedCommentRef,
    ExampleRef,
    ListingRef,
    LiteralRef,
    OpenRef,
    SidebarRef,
    TableRef,
    PassthroughRef,
    QuoteRef,
    VerseRef,
    StemBlockRef,
);

macro_rules! anchor_reads {
    ($($name:ident),+ $(,)?) => { $(
        impl<'doc> $name<'doc> {
            /// All retained anchors in [`BlockRef::anchors`] order, without registration.
            pub fn anchors(self) -> impl Iterator<Item = AnchorRef<'doc>> + Send + Sync + 'doc {
                self.attributes().anchors()
            }
        }
    )+ };
}

anchor_reads!(
    HeaderRef,
    SectionRef,
    ParagraphRef,
    AdmonitionRef,
    UnorderedListRef,
    OrderedListRef,
    DescriptionListRef,
    CalloutListRef,
    ImageRef,
    DelimitedCommentRef,
    ExampleRef,
    ListingRef,
    LiteralRef,
    OpenRef,
    SidebarRef,
    TableRef,
    PassthroughRef,
    QuoteRef,
    VerseRef,
    StemBlockRef,
);

impl<'doc> DocumentRef<'doc> {
    /// The header's primary ID. The whole-document reference target `""` is separate.
    #[must_use]
    pub fn id(self) -> Option<ElementIdRef<'doc>> {
        self.header().and_then(HeaderRef::id)
    }

    /// The header's selected anchor, when present.
    #[must_use]
    pub fn primary_anchor(self) -> Option<AnchorRef<'doc>> {
        self.header().and_then(HeaderRef::primary_anchor)
    }

    /// Retained header anchors; this does not walk the document body.
    pub fn anchors(self) -> impl Iterator<Item = AnchorRef<'doc>> + Send + Sync + 'doc {
        self.header().into_iter().flat_map(HeaderRef::anchors)
    }
}

impl<'doc> InlineRef<'doc> {
    /// The retained element ID, including inline anchors. A footnote key or xref
    /// target is not this occurrence's ID. Retention does not imply registration
    /// in the document's reference catalog.
    #[must_use]
    pub fn id(self) -> Option<ElementIdRef<'doc>> {
        match self.kind() {
            InlineKind::Raw(node) => node.id(),
            InlineKind::Bold(node) => node.id(),
            InlineKind::Italic(node) => node.id(),
            InlineKind::Monospace(node) => node.id(),
            InlineKind::Highlight(node) => node.id(),
            InlineKind::Subscript(node) => node.id(),
            InlineKind::Superscript(node) => node.id(),
            InlineKind::DoubleQuotedSpan(node) => node.id(),
            InlineKind::SingleQuotedSpan(node) => node.id(),
            InlineKind::Image(node) => node.id(),
            InlineKind::Icon(node) => node.id(),
            InlineKind::Link(node) => node.id(),
            InlineKind::UrlMacro(node) => node.id(),
            InlineKind::Mailto(node) => node.id(),
            InlineKind::CrossReference(node) => node.id(),
            InlineKind::IndexTerm(node) => node.id(),
            InlineKind::Anchor(node) => Some(node.element_id()),
            InlineKind::Plain(_)
            | InlineKind::Verbatim(_)
            | InlineKind::StandaloneCurvedApostrophe(_)
            | InlineKind::Symbol(_)
            | InlineKind::CharacterReference(_)
            | InlineKind::LineBreak(_)
            | InlineKind::Callout(_)
            | InlineKind::Footnote(_)
            | InlineKind::KeyboardShortcut(_)
            | InlineKind::Button(_)
            | InlineKind::MenuPath(_)
            | InlineKind::Autolink(_)
            | InlineKind::Passthrough(_)
            | InlineKind::Stem(_) => None,
        }
    }
}

impl<'doc> AnchorRef<'doc> {
    /// The same ID as [`Self::id`], with its recorded location and explicit origin.
    #[must_use]
    pub fn element_id(self) -> ElementIdRef<'doc> {
        ElementIdRef::from(self.node)
    }
}
