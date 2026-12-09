use crate::{
    XrefCaptionLabel, XrefSignifier, XrefStyle,
    ast::{AttributesRef, ContentRef, ElementIdRef, TokensRef},
};

use super::{CrossReferenceRef, InlineKind, InlineRef};

impl<'doc> CrossReferenceRef<'doc> {
    /// A symbolic label that converter core must lower before rendering.
    #[must_use]
    pub fn generated_display(self) -> Option<crate::extensions::GeneratedDisplayRef<'doc>> {
        if let crate::extensions::XrefLabel::Deferred(display) = &self.node.generated_display {
            Some(crate::extensions::GeneratedDisplayRef::new(display))
        } else {
            None
        }
    }

    /// Whether links inside a prepared extension label must use this reference's
    /// destination. The original title and authored reference labels keep theirs.
    #[must_use]
    pub fn has_links_in_generated_label(self) -> bool {
        matches!(
            self.node.generated_display,
            crate::extensions::XrefLabel::Prepared
        ) && self.text().inlines().any(contains_link)
    }

    /// Effective target after local reference resolution.
    #[must_use]
    pub fn target(self) -> &'doc str {
        &self.node.target
    }

    /// Whether the target addresses this document, even if no matching ID exists.
    #[must_use]
    pub fn target_is_local(self) -> bool {
        self.node.target_is_local
    }

    /// External source document path without its source extension or fragment.
    /// For `<<guide.asciidoc#part>>` this is `Some("guide")`. For
    /// `xref:guide.asciidoc#part[]` and local targets it is `None`.
    #[must_use]
    pub fn external_source_stem(self) -> Option<&'doc str> {
        self.node.external_source_stem()
    }

    /// Explicit label content. Empty content uses the target's reference text or title.
    #[must_use]
    pub fn text(self) -> ContentRef<'doc> {
        ContentRef::new(self.node.text.inlines())
    }

    /// Document label selected at this automatic reference's source position.
    /// `None` uses the target's header snapshot; empty content uses its title.
    /// Explicit text takes precedence. Other target kinds ignore this value.
    #[must_use]
    pub fn document_reftext(self) -> Option<ContentRef<'doc>> {
        self.node.document_reftext.as_deref().map(ContentRef::from)
    }

    /// Style used when there is no explicit label or target reference text.
    #[must_use]
    pub fn xrefstyle(self) -> XrefStyle {
        self.node.xrefstyle
    }

    /// Policy for choosing the label before an automatic caption number.
    #[must_use]
    pub fn caption_label(self) -> XrefCaptionLabel<'doc> {
        self.node.caption_label
    }

    /// Word before a section number, including an explicit empty or omitted value.
    #[must_use]
    pub fn signifier(self) -> XrefSignifier<'doc> {
        self.node.signifier()
    }

    /// Retained occurrence ID and its source location. This does not register an anchor.
    #[must_use]
    pub fn id(self) -> Option<ElementIdRef<'doc>> {
        self.attributes().id()
    }

    /// Role tokens in their retained order.
    #[must_use]
    pub fn roles(self) -> TokensRef<'doc> {
        self.attributes().roles()
    }

    /// Option tokens in their retained order.
    #[must_use]
    pub fn options(self) -> TokensRef<'doc> {
        self.attributes().options()
    }

    /// Identity, roles, options, effective xref style, and scalar controls.
    /// Named `title` and `reftext` are extensions; neither supplies the display label.
    #[must_use]
    pub fn attributes(self) -> AttributesRef<'doc> {
        AttributesRef::cross_reference(self.node)
    }
}

fn contains_link(node: InlineRef<'_>) -> bool {
    node.as_hyperlink().is_some()
        || matches!(node.kind(), InlineKind::CrossReference(_))
        || matches!(node.kind(), InlineKind::Image(image) if image.attributes().contains("link"))
        || matches!(node.kind(), InlineKind::Icon(icon) if icon.attributes().contains("link"))
        || node
            .content_fields()
            .any(|field| field.content().inlines().any(contains_link))
}
