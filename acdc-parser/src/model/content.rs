use serde::Serialize;

use super::InlineNode;

/// Owned inline content: a paragraph body, a title, link text, or an attribute value.
///
/// The counterpart of [`crate::ast::ContentRef`]. Optional content uses
/// `Option<Content>`: `None` is absent, while an empty `Some` remains present.
/// Constructors and setters accept `impl Into<Content>`, so a `Vec<InlineNode>`
/// converts directly. Read the nodes with [`Self::inlines`] and edit them in
/// place with [`Self::inlines_mut`]. Use [`Self::into_inlines`] to transfer
/// prepared nodes, or `Content::from(content_ref)` to copy selected content.
///
/// ```
/// use acdc_parser::{Options, ast::ContentRef, parse_inline, edit::Content};
/// let parsed = parse_inline("*Bold* text", &Options::default())?;
/// let copied = Content::from(parsed.content());
/// assert_eq!(ContentRef::from(&copied), parsed.content());
/// # Ok::<(), acdc_parser::Error>(())
/// ```
///
/// ```
/// use acdc_parser::{
///     Location, Options,
///     ast::{BlockKind, BlockRef, DocumentRef},
///     edit::{Block, Document, InlineNode, Plain},
///     parse,
/// };
/// let parsed = parse("First paragraph.", &Options::default())?;
/// let mut edited = Document::from(parsed.document());
/// if let Some(Block::Paragraph(paragraph)) = edited.blocks_mut().first_mut() {
///     paragraph
///         .content_mut()
///         .inlines_mut()
///         .push(InlineNode::Plain(Plain::new(" Edited.", Location::default())));
/// }
/// let read = DocumentRef::from(&edited);
/// let Some(BlockKind::Paragraph(paragraph)) = read.blocks().next().map(BlockRef::kind) else {
///     return Err("expected a paragraph".into());
/// };
/// assert_eq!(paragraph.content().inlines().count(), 2);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// ```compile_fail,E0308
/// use acdc_parser::{edit::{Content, InlineNode}};
/// let content = Content::default();
/// let _: &[InlineNode<'_>] = &content;
/// ```
///
/// ```compile_fail,E0599
/// use acdc_parser::{edit::{Content, InlineNode}};
/// let content = Content::default();
/// let _: &[InlineNode<'_>] = content.as_ref();
/// ```
///
/// ```compile_fail,E0277
/// use acdc_parser::edit::Content;
/// let content = Content::default();
/// for _ in &content {}
/// ```
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(transparent)]
#[non_exhaustive]
pub struct Content<'a>(Vec<InlineNode<'a>>);

impl<'a> Content<'a> {
    /// Construct content from prepared inline nodes.
    #[must_use]
    pub fn new(inlines: Vec<InlineNode<'a>>) -> Self {
        Self(inlines)
    }

    /// Consume the content, retaining its inline nodes.
    #[must_use]
    pub fn into_inlines(self) -> Vec<InlineNode<'a>> {
        self.0
    }

    /// Whether this content contains no inline nodes.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Number of direct inline nodes.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Direct inline nodes in content order.
    #[must_use]
    pub fn inlines(&self) -> &[InlineNode<'a>] {
        &self.0
    }

    /// Edit the direct inline nodes in place.
    pub fn inlines_mut(&mut self) -> &mut Vec<InlineNode<'a>> {
        &mut self.0
    }

    pub(crate) fn push(&mut self, inline: InlineNode<'a>) {
        self.0.push(inline);
    }
}

impl<'a> From<Vec<InlineNode<'a>>> for Content<'a> {
    fn from(inlines: Vec<InlineNode<'a>>) -> Self {
        Self::new(inlines)
    }
}

impl<'a> FromIterator<InlineNode<'a>> for Content<'a> {
    fn from_iter<I: IntoIterator<Item = InlineNode<'a>>>(inlines: I) -> Self {
        Self::new(inlines.into_iter().collect())
    }
}

/// Deferred element content, consumed only after attribute precedence is settled.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PendingContentAttribute<'a> {
    pub(crate) source: &'a str,
    pub(crate) input: usize,
    pub(crate) mode: crate::grammar::BlockAttributeMode,
}
