use super::{
    AnchorRef, AttributesRef, CaptionRef, ContentRef, ElementIdRef, LocationRef, TokensRef,
};

/// Metadata shared by every block kind: ID, anchors, attributes, roles,
/// options, style, title, and caption.
///
/// Read it from [`super::BlockRef::metadata`] to inspect any block without
/// matching its kind, or from a kind view's `metadata()`. Blocks that retain
/// no metadata, such as line comments and document attribute entries, read
/// as empty.
///
/// ```
/// use acdc_parser::{Options, parse, ast::StructuralRef};
///
/// let parsed = parse(
///     "[.warning]\nCareful.\n\n[.warning]\n----\ncode\n----\n\nPlain.\n",
///     &Options::default(),
/// )?;
/// let warnings = parsed
///     .document()
///     .descendants()
///     .filter(|node| {
///         matches!(node, StructuralRef::Block(block)
///             if block.metadata().roles().contains("warning"))
///     })
///     .count();
/// assert_eq!(warnings, 2);
/// # Ok::<(), acdc_parser::Error>(())
/// ```
#[derive(Clone, Copy, Debug)]
pub struct BlockMetadataRef<'doc> {
    attributes: AttributesRef<'doc>,
}

impl<'doc> BlockMetadataRef<'doc> {
    pub(super) fn new(attributes: AttributesRef<'doc>) -> Self {
        Self { attributes }
    }

    pub(super) fn empty() -> Self {
        Self::new(AttributesRef::empty())
    }

    /// Named element attributes, including the dedicated fields read below.
    #[must_use]
    pub fn attributes(self) -> AttributesRef<'doc> {
        self.attributes
    }

    /// The primary ID, including a parser-assigned section or discrete heading ID.
    ///
    /// Blocks with metadata select the dedicated ID or last retained anchor.
    /// Reads never generate an ID themselves; see
    /// [`SectionRef::resolve_id`](super::SectionRef::resolve_id) for a
    /// title-derived fallback.
    ///
    /// ```
    /// use acdc_parser::{Options, parse, ast::IdOrigin};
    ///
    /// let parsed = parse("== Introduction\n", &Options::default())?;
    /// let block = parsed.document().blocks().next().ok_or("section")?;
    /// let id = block.metadata().id().ok_or("assigned ID")?;
    /// assert_eq!(id.as_str(), "_introduction");
    /// assert_eq!(id.origin(), IdOrigin::Generated);
    /// assert!(block.metadata().primary_anchor().is_none());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn id(self) -> Option<ElementIdRef<'doc>> {
        self.attributes.id()
    }

    /// The retained anchor selected as primary. A generated section ID has no
    /// authored anchor; read it through [`Self::id`].
    #[must_use]
    pub fn primary_anchor(self) -> Option<AnchorRef<'doc>> {
        self.attributes.primary_anchor()
    }

    /// The dedicated ID anchor followed by all retained anchors in stored order.
    ///
    /// Duplicates remain visible. These are not necessarily registered targets;
    /// generated section IDs and anchors inside inline content are separate.
    pub fn anchors(self) -> impl Iterator<Item = AnchorRef<'doc>> + Send + Sync + 'doc {
        self.attributes.anchors()
    }

    /// Role tokens in their retained order.
    #[must_use]
    pub fn roles(self) -> TokensRef<'doc> {
        self.attributes.roles()
    }

    /// Option tokens in their retained order.
    #[must_use]
    pub fn options(self) -> TokensRef<'doc> {
        self.attributes.options()
    }

    /// The retained block style, including an explicitly empty style.
    #[must_use]
    pub fn style(self) -> Option<&'doc str> {
        self.attributes.style()
    }

    /// The title, including an explicitly empty title.
    ///
    /// A section or discrete heading returns its heading; an image, audio,
    /// video, or table returns its caption title.
    #[must_use]
    pub fn title(self) -> Option<ContentRef<'doc>> {
        self.attributes.title()
    }

    /// The stored caption: a numbered label, a custom prefix, or no prefix.
    ///
    /// Authored `caption=` content reads as [`CaptionRef::CustomContent`].
    /// Blocks that take no caption return `None`; use [`CaptionRef::resolve`]
    /// for a fallback.
    #[must_use]
    pub fn caption(self) -> Option<CaptionRef<'doc>> {
        self.attributes
            .metadata()
            .and_then(|metadata| metadata.caption.as_ref())
            .map(CaptionRef::from)
    }

    /// The source span of the block's attribute and title lines, if recorded.
    ///
    /// This is separate from the block's own `location()`. Blocks without
    /// metadata and blocks without a recorded span return `None`.
    #[must_use]
    pub fn location(self) -> Option<LocationRef<'doc>> {
        self.attributes
            .metadata()
            .and_then(|metadata| metadata.location.as_ref())
            .map(LocationRef::from)
    }
}
