use crate::{AdmonitionForm, AdmonitionVariant, Block, StemNotation};

use super::{
    AdmonitionRef, BlockRef, ContentRef, DelimitedCommentRef, ExampleRef, ListingRef, LiteralRef,
    LocationRef, OpenRef, ParagraphRef, PassthroughRef, QuoteRef, SidebarRef, StemBlockRef,
    VerseRef,
};

macro_rules! quotation_reads {
    ($($name:ident),+ $(,)?) => {
        $(
            impl<'doc> $name<'doc> {
                /// The attribution, including an explicitly empty value.
                #[must_use]
                pub fn attribution(self) -> Option<ContentRef<'doc>> {
                    self.node.metadata.attribution.as_ref().map(ContentRef::from)
                }

                /// The citation title, including an explicitly empty value.
                #[must_use]
                pub fn citetitle(self) -> Option<ContentRef<'doc>> {
                    self.node.metadata.citetitle.as_ref().map(ContentRef::from)
                }
            }
        )+
    };
}

quotation_reads!(QuoteRef, VerseRef);

macro_rules! delimited_source {
    ($($name:ident),+ $(,)?) => {
        $(
            impl<'doc> $name<'doc> {
                /// The retained delimiter; empty for a form without one.
                #[must_use]
                pub fn delimiter(self) -> &'doc str {
                    &self.node.delimiter
                }

                /// The opening delimiter's source span, if retained.
                #[must_use]
                pub fn open_delimiter_location(self) -> Option<LocationRef<'doc>> {
                    self.node.open_delimiter_location.as_ref().map(LocationRef::from)
                }

                /// The closing delimiter's source span, if retained.
                #[must_use]
                pub fn close_delimiter_location(self) -> Option<LocationRef<'doc>> {
                    self.node.close_delimiter_location.as_ref().map(LocationRef::from)
                }

                /// Body text after document preprocessing, before inline substitutions.
                ///
                /// Excludes metadata and delimiters. Absent when no source text was retained.
                #[must_use]
                pub fn source_text(self) -> Option<&'doc str> {
                    self.node.source_text
                }
            }
        )+
    };
}

delimited_source!(
    ExampleRef,
    OpenRef,
    SidebarRef,
    QuoteRef,
    VerseRef,
    ListingRef,
    LiteralRef,
    PassthroughRef,
    DelimitedCommentRef,
    StemBlockRef,
);

macro_rules! compound_body {
    ($($name:ident),+ $(,)?) => {
        $(
            impl<'doc> $name<'doc> {
                /// Direct child blocks in content order.
                pub fn blocks(self) -> impl Iterator<Item = BlockRef<'doc>> + Send + Sync + 'doc {
                    self.block_iter()
                }

                pub(in crate::ast) fn block_iter(self) -> super::Blocks<'doc> {
                    super::Blocks::new(&self.node.body, self.packed)
                }

                pub(super) fn model(self) -> crate::model::Delimited<'doc,Vec<Block<'doc>>> {
                    let mut node = self.node.clone();
                    if self.packed.is_some() {
                        node.body = self.blocks().map(Block::from).collect();
                    }
                    node
                }
            }
        )+
    };
}

compound_body!(ExampleRef, OpenRef, SidebarRef, QuoteRef);

macro_rules! inline_body {
    ($($name:ident),+ $(,)?) => {
        $(
            impl<'doc> $name<'doc> {
                /// Parsed body content, preserving inline kinds and whitespace.
                #[must_use]
                pub fn content(self) -> ContentRef<'doc> {
                    match self.packed {
                        Some(body) => ContentRef::packed(body.store,body.rows),
                        None => ContentRef::from(&self.node.body),
                    }
                }

                pub(super) fn model(self) -> crate::model::Delimited<'doc,crate::Content<'doc>> {
                    let mut node = self.node.clone();
                    if self.packed.is_some() {
                        node.body = self.content().into();
                    }
                    node
                }
            }
        )+
    };
}

inline_body!(
    ListingRef,
    LiteralRef,
    VerseRef,
    PassthroughRef,
    DelimitedCommentRef
);

impl<'doc> StemBlockRef<'doc> {
    /// The formula text, without rendering.
    #[must_use]
    pub fn text(self) -> &'doc str {
        &self.node.body.content
    }

    /// The formula's resolved notation.
    #[must_use]
    pub fn notation(self) -> StemNotation {
        self.node.body.notation
    }
}

impl<'doc> AdmonitionRef<'doc> {
    /// The authored source form.
    #[must_use]
    pub fn form(self) -> AdmonitionForm<'doc> {
        self.node.form
    }

    /// The body paragraph of a paragraph-form admonition.
    #[must_use]
    pub fn simple_paragraph(self) -> Option<ParagraphRef<'doc>> {
        if !matches!(
            self.node.form,
            AdmonitionForm::Paragraph | AdmonitionForm::Indented
        ) {
            return None;
        }
        let mut children = self.block_iter();
        let super::BlockKind::Paragraph(paragraph) = children.next()?.kind() else {
            return None;
        };
        children.is_empty().then_some(paragraph)
    }

    /// Direct child blocks in content order.
    pub fn blocks(self) -> impl Iterator<Item = BlockRef<'doc>> + Send + Sync + 'doc {
        self.block_iter()
    }

    /// The admonition's category.
    #[must_use]
    pub fn variant(self) -> AdmonitionVariant {
        self.node.variant
    }
}
