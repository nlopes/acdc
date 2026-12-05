use super::InlineSpec;

use crate::CaptionKind;

/// Ordinary content whose strings are allocated by the document host.
///
/// Body text is literal. Converters apply the block's normal output policies.
/// Attribute lists use ordinary metadata interpretation and source-position
/// substitutions. Construction never invokes block grammar or callbacks.
#[derive(Clone, Debug)]
#[expect(dead_code, reason = "builder lowering is not implemented yet")]
pub struct BlockBuilder {
    pub(crate) content: BuilderBody,
    pub(super) id: Option<String>,
    pub(crate) attributes: Vec<String>,
    pub(crate) defaults: Option<String>,
    pub(crate) unsets: Vec<String>,
    caption: Option<CaptionKind>,
}

#[derive(Clone, Debug)]
#[expect(dead_code, reason = "builder lowering is not implemented yet")]
pub(crate) enum BuilderBody {
    Paragraph(String),
    UnorderedList(Vec<InlineSpec>),
    ParagraphInlines(Vec<InlineSpec>),
    Image(String),
    Literal(String),
    Listing(String),
}

impl BlockBuilder {
    fn new(content: BuilderBody) -> Self {
        Self {
            content,
            id: None,
            attributes: Vec::new(),
            defaults: None,
            unsets: Vec::new(),
            caption: None,
        }
    }

    /// Build a paragraph of literal text.
    #[must_use]
    pub fn paragraph(text: impl Into<String>) -> Self {
        Self::new(BuilderBody::Paragraph(text.into()))
    }

    /// Build an unordered list with literal text or structured inline content.
    ///
    /// Strings remain literal. Arrays and vectors of [`InlineSpec`] group
    /// fragments into one item; an individual specification can also be an item.
    ///
    /// ```
    /// use acdc_parser::extensions::{BlockBuilder, InlineSpec};
    ///
    /// let literal = BlockBuilder::unordered_list(["One", "Two"]);
    /// let owned = BlockBuilder::unordered_list(vec![String::from("Owned")]);
    /// let structured = BlockBuilder::unordered_list([
    ///     InlineSpec::from("Literal *markup*"),
    ///     InlineSpec::from([
    ///         InlineSpec::from("Several "),
    ///         InlineSpec::from("fragments"),
    ///     ]),
    /// ]);
    /// ```
    #[must_use]
    pub fn unordered_list(items: impl IntoIterator<Item = impl Into<InlineSpec>>) -> Self {
        Self::new(BuilderBody::UnorderedList(
            items.into_iter().map(Into::into).collect(),
        ))
    }

    /// Build a paragraph from literal text, hard breaks, groups, and captured displays.
    /// Sequences preserve fragment order without adding spacing or breaks.
    #[must_use]
    pub fn paragraph_inlines(content: impl IntoIterator<Item = impl Into<InlineSpec>>) -> Self {
        Self::new(BuilderBody::ParagraphInlines(
            content.into_iter().map(Into::into).collect(),
        ))
    }

    /// Build an ordinary image without interpreting its target as markup.
    #[must_use]
    pub fn image(target: impl Into<String>) -> Self {
        Self::new(BuilderBody::Image(target.into()))
    }

    /// Build literal text, preserving whitespace and markup characters.
    #[must_use]
    pub fn literal(text: impl Into<String>) -> Self {
        Self::new(BuilderBody::Literal(text.into()))
    }

    /// Build listing text, preserving whitespace and markup characters.
    #[must_use]
    pub fn listing(text: impl Into<String>) -> Self {
        Self::new(BuilderBody::Listing(text.into()))
    }

    /// Interpret an attribute list through the parser's ordinary attribute rules.
    /// Supply the list contents without square brackets. This interprets metadata,
    /// not the generated body, and never invokes block processors.
    #[must_use]
    pub fn with_attributes(mut self, source: impl Into<String>) -> Self {
        self.attributes.push(source.into());
        self
    }

    /// Supply weak attribute defaults. Inherited and explicit attributes take precedence.
    #[must_use]
    pub fn with_default_attributes(mut self, source: impl Into<String>) -> Self {
        self.defaults = Some(source.into());
        self
    }

    /// Remove an inherited or default attribute, including dedicated metadata.
    #[must_use]
    pub fn without_attribute(mut self, name: impl Into<String>) -> Self {
        self.unsets.push(name.into());
        self
    }

    /// Request a host caption category, including for textual diagram output.
    #[must_use]
    pub fn with_caption_kind(mut self, kind: CaptionKind) -> Self {
        self.caption = Some(kind);
        self
    }

    /// Request an explicit output ID. The editor rejects empty or duplicate IDs.
    #[must_use]
    pub fn with_id(mut self, id: impl Into<String>) -> Self {
        self.id = Some(id.into());
        self
    }
}
