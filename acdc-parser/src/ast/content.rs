use std::{borrow::Cow, ops::Range, slice::Iter};

use crate::{
    Content, InlineNode,
    storage::{InlineRow, RowStore, Rows, Tokens},
};

use super::{InlineRef, PreparedParagraph, inlines::StoredInline};

#[derive(Clone, Copy, Debug)]
enum Nodes<'doc> {
    Stored(&'doc [InlineNode<'doc>]),
    Packed(&'doc RowStore<'doc>, Rows),
    Short(Tokens<'doc>),
    Prepared(&'doc PreparedParagraph<'doc>),
}

/// Inline content, which may be empty.
///
/// Optional content uses `Option<ContentRef>`: `None` is absent, while an empty
/// `Some` remains present.
///
/// Serde serialization produces acdc's native inline array. Use `asg::export_inlines`
/// for checked ASG export.
///
/// Content cannot outlive its owner:
///
/// ```compile_fail,E0597
/// use acdc_parser::{Options, parse, ast::BlockKind};
///
/// let content = {
///     let parsed = parse("A paragraph.", &Options::default()).unwrap();
///     let BlockKind::Paragraph(paragraph) = parsed.document().blocks().next().unwrap().kind()
///         else { panic!("expected paragraph") };
///     paragraph.content()
/// };
/// println!("{}", content.is_empty());
/// ```
#[derive(Clone, Copy, Debug)]
pub struct ContentRef<'doc> {
    nodes: Nodes<'doc>,
}

impl PartialEq for ContentRef<'_> {
    fn eq(&self, other: &Self) -> bool {
        match (self.nodes, other.nodes) {
            (Nodes::Stored(left), Nodes::Stored(right)) => left == right,
            _ => {
                self.len() == other.len()
                    && self
                        .inlines()
                        .zip(other.inlines())
                        .all(|(a, b)| a.same_value(b))
            }
        }
    }
}

impl<'doc> ContentRef<'doc> {
    pub(super) fn new(nodes: &'doc [InlineNode<'doc>]) -> Self {
        Self {
            nodes: Nodes::Stored(nodes),
        }
    }

    pub(super) fn packed(store: &'doc RowStore<'doc>, rows: Rows) -> Self {
        Self {
            nodes: Nodes::Packed(store, rows),
        }
    }

    pub(super) fn prepared(p: &'doc PreparedParagraph<'doc>) -> Self {
        Self {
            nodes: Nodes::Prepared(p),
        }
    }

    pub(super) fn short(tokens: Tokens<'doc>) -> Self {
        Self {
            nodes: Nodes::Short(tokens),
        }
    }

    fn len(self) -> usize {
        match self.nodes {
            Nodes::Prepared(p) => p.len,
            Nodes::Stored(nodes) => nodes.len(),
            Nodes::Packed(_, rows) => rows.range().len(),
            Nodes::Short(tokens) => tokens.len(),
        }
    }

    #[inline]
    pub(super) fn iter(self) -> Inlines<'doc> {
        match self.nodes {
            Nodes::Prepared(p) => Inlines::Prepared(p, 0..p.len),
            Nodes::Stored(nodes) => Inlines::Stored(nodes.iter()),
            Nodes::Short(tokens) => Inlines::Short(tokens),
            Nodes::Packed(store, rows) => Inlines::Packed(store, store.inlines(rows).iter()),
        }
    }

    pub(crate) fn as_inlines(self) -> Cow<'doc, [InlineNode<'doc>]> {
        match self.nodes {
            Nodes::Stored(nodes) => Cow::Borrowed(nodes),
            Nodes::Prepared(_) | Nodes::Packed(_, _) | Nodes::Short(_) => {
                Cow::Owned(self.inlines().map(|n| n.model().into_owned()).collect())
            }
        }
    }

    /// Read direct inline children in content order.
    #[inline]
    pub fn inlines(
        self,
    ) -> impl DoubleEndedIterator<Item = InlineRef<'doc>> + ExactSizeIterator + Clone + Send + Sync + 'doc
    {
        self.iter()
    }

    /// Whether this content contains no inline nodes.
    #[must_use]
    pub fn is_empty(self) -> bool {
        self.len() == 0
    }
}

#[derive(Clone, Debug)]
pub(super) enum Inlines<'doc> {
    Stored(Iter<'doc, InlineNode<'doc>>),
    Packed(&'doc RowStore<'doc>, Iter<'doc, InlineRow>),
    Short(Tokens<'doc>),
    Prepared(&'doc PreparedParagraph<'doc>, Range<usize>),
}

impl<'doc> Iterator for Inlines<'doc> {
    type Item = InlineRef<'doc>;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::Prepared(p, range) => p.inline(range.next()?),
            Self::Stored(iter) => iter.next().map(InlineRef::from),
            Self::Short(t) => t
                .pop(false)
                .map(|(span, token)| InlineRef::short(t.store, span, token)),
            Self::Packed(store, iter) => iter.next().map(|row| InlineRef::packed(store, row)),
        }
    }

    // Select the reader once per search. Advance the original iterator so
    // callers can resume immediately after a match.
    #[inline]
    fn find_map<B, F>(&mut self, mut visit: F) -> Option<B>
    where
        F: FnMut(Self::Item) -> Option<B>,
    {
        match self {
            Self::Stored(iter) => iter.find_map(|node| visit(InlineRef::from(node))),
            Self::Packed(store, iter) => iter.find_map(|row| visit(InlineRef::packed(store, row))),
            Self::Short(tokens) => {
                while let Some((span, token)) = tokens.pop(false) {
                    if let Some(value) = visit(InlineRef::short(tokens.store, span, token)) {
                        return Some(value);
                    }
                }
                None
            }
            Self::Prepared(paragraph, range) => range
                .by_ref()
                .map_while(|i| paragraph.inline(i))
                .find_map(visit),
        }
    }

    // Typography readers take a short window on either side of each
    // sibling. Jump directly to that window in fixed-width storage.
    #[inline]
    fn nth(&mut self, n: usize) -> Option<Self::Item> {
        match self {
            Self::Prepared(p, range) => p.inline(range.nth(n)?),
            Self::Stored(iter) => iter.nth(n).map(InlineRef::from),
            Self::Packed(store, iter) => iter.nth(n).map(|row| InlineRef::packed(store, row)),
            Self::Short(t) => {
                for _ in 0..n {
                    t.pop(false)?;
                }
                self.next()
            }
        }
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        match self {
            Self::Prepared(_, range) => range.size_hint(),
            Self::Stored(iter) => iter.size_hint(),
            Self::Packed(_, iter) => iter.size_hint(),
            Self::Short(t) => (t.len(), Some(t.len())),
        }
    }
}

impl DoubleEndedIterator for Inlines<'_> {
    #[inline]
    fn nth_back(&mut self, n: usize) -> Option<Self::Item> {
        match self {
            Self::Prepared(p, range) => p.inline(range.nth_back(n)?),
            Self::Stored(iter) => iter.nth_back(n).map(InlineRef::from),
            Self::Packed(store, iter) => iter.nth_back(n).map(|row| InlineRef::packed(store, row)),
            Self::Short(t) => {
                for _ in 0..n {
                    t.pop(true)?;
                }
                self.next_back()
            }
        }
    }

    #[inline]
    fn next_back(&mut self) -> Option<Self::Item> {
        match self {
            Self::Prepared(p, range) => p.inline(range.next_back()?),
            Self::Stored(iter) => iter.next_back().map(InlineRef::from),
            Self::Short(t) => t
                .pop(true)
                .map(|(span, token)| InlineRef::short(t.store, span, token)),
            Self::Packed(store, iter) => iter.next_back().map(|row| InlineRef::packed(store, row)),
        }
    }
}

impl ExactSizeIterator for Inlines<'_> {}

impl<'doc> From<&'doc Content<'doc>> for ContentRef<'doc> {
    fn from(content: &'doc Content<'doc>) -> Self {
        Self::new(content.inlines())
    }
}

/// Copy selected inline content without reparsing or registering it.
impl<'doc> From<ContentRef<'doc>> for Content<'doc> {
    fn from(content: ContentRef<'doc>) -> Self {
        Self::new(content.as_inlines().into_owned())
    }
}

impl crate::ParseInlineResult {
    /// Read parsed inline content through the typed AST API without copying it.
    ///
    /// The content cannot outlive its parse result:
    ///
    /// ```compile_fail,E0597
    /// use acdc_parser::{Options, parse_inline};
    ///
    /// let content = {
    ///     let parsed = parse_inline("*Bold* text", &Options::default()).unwrap();
    ///     parsed.content()
    /// };
    /// println!("{}", content.inlines().count());
    /// ```
    #[must_use]
    pub fn content(&self) -> ContentRef<'_> {
        ContentRef::new(self.inlines())
    }
}

/// An ordered collection of separate inline-content values.
#[derive(Clone, Copy, Debug)]
pub struct ContentListRef<'doc> {
    source: ContentList<'doc>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum ContentList<'doc> {
    Values(&'doc [Content<'doc>]),
    IndexTerms(&'doc crate::IndexTerm<'doc>),
}

impl PartialEq for ContentListRef<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.iter().eq(other.iter())
    }
}

impl<'doc> ContentListRef<'doc> {
    pub(super) fn new(items: &'doc [Content<'doc>]) -> Self {
        Self {
            source: ContentList::Values(items),
        }
    }

    pub(super) fn index_terms(node: &'doc crate::IndexTerm<'doc>) -> Self {
        Self {
            source: ContentList::IndexTerms(node),
        }
    }

    /// Read each content value in order, including empty values.
    pub fn iter(self) -> impl Iterator<Item = ContentRef<'doc>> + Send + Sync + 'doc {
        let (levels, values) = match self.source {
            ContentList::Values(values) => ([None, None, None], values),
            ContentList::IndexTerms(node) => (
                [Some(node.term()), node.secondary(), node.tertiary()],
                &[][..],
            ),
        };
        levels
            .into_iter()
            .flatten()
            .map(ContentRef::new)
            .chain(values.iter().map(ContentRef::from))
    }

    /// Whether there are no content values, rather than one empty value.
    #[must_use]
    pub fn is_empty(self) -> bool {
        self.iter().next().is_none()
    }
}

impl crate::model::TitleSlot<'_> {
    /// The title content; `None` if no title was supplied.
    pub(crate) fn content(&self) -> Option<ContentRef<'_>> {
        self.as_content().map(ContentRef::from)
    }
}

impl serde::Serialize for ContentRef<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        match self.nodes {
            Nodes::Stored(nodes) => serde::Serialize::serialize(nodes, serializer),
            Nodes::Prepared(_) | Nodes::Packed(_, _) | Nodes::Short(_) => {
                serializer.collect_seq(self.inlines().map(StoredInline))
            }
        }
    }
}
