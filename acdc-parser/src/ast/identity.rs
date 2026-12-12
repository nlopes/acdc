use super::{AnchorRef, DocumentRef, ElementIdRef, HeaderRef, InlineKind, InlineRef};

impl<'doc> HeaderRef<'doc> {
    /// The retained primary anchor; generated IDs have no authored anchor.
    /// See [`BlockMetadataRef::id`](super::BlockMetadataRef::id) for selection order.
    #[must_use]
    pub fn primary_anchor(self) -> Option<AnchorRef<'doc>> {
        self.attributes().primary_anchor()
    }

    /// All retained anchors in
    /// [`BlockMetadataRef::anchors`](super::BlockMetadataRef::anchors) order,
    /// without registration.
    pub fn anchors(self) -> impl Iterator<Item = AnchorRef<'doc>> + Send + Sync + 'doc {
        self.attributes().anchors()
    }
}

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
            InlineKind::Formatted(node) => node.id(),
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
