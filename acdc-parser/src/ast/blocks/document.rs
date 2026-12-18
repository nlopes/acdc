use std::borrow::Cow;

use crate::{
    Author, CompatibilityMode, DocumentAttributeAssignment, DocumentAttributeValue,
    DocumentAttributes, FootnoteDefinition,
};

use super::{AttributesRef, ContentRef, DocumentAttributeRef, DocumentRef, LocationRef};
use crate::ast::{ElementIdRef, TokensRef};

node_ref!(HeaderRef<'doc>, crate::Header<'doc>, "A document header.");

/// A registered footnote definition from a document or cell catalog.
#[derive(Clone, Copy, Debug)]
pub struct FootnoteDefinitionRef<'doc> {
    source: DefinitionSource<'doc>,
}

#[derive(Clone, Copy, Debug)]
enum DefinitionSource<'doc> {
    Stored(&'doc FootnoteDefinition<'doc>),
    Packed(
        &'doc crate::storage::RowStore<'doc>,
        &'doc crate::storage::Note<'doc>,
    ),
}

/// An author's retained name parts and optional email address.
#[derive(Clone, Copy, Debug)]
pub struct AuthorRef<'doc> {
    author: &'doc Author<'doc>,
}

/// Document attribute values and explicit assignments at one snapshot.
///
/// Effective values include referenceable defaults. Explicit assignments retain
/// unsets, even when the registry supplies a fallback value. Names use document
/// attribute policy; element aliases such as `roles` and `options` do not apply.
#[derive(Clone, Copy, Debug)]
pub struct DocumentAttributesRef<'doc> {
    pub(in crate::ast) attributes: &'doc DocumentAttributes<'doc>,
}

impl<'doc> DocumentRef<'doc> {
    /// The header of a document with a title; `None` without one.
    ///
    /// Use [`Self::header_location`] for the header span with or without a title.
    #[must_use]
    pub fn header(self) -> Option<HeaderRef<'doc>> {
        self.node.header.as_ref().map(HeaderRef::from)
    }

    /// The source span of the document header, with or without a title.
    ///
    /// With a title, this is the header's own [`HeaderRef::location`]. Without
    /// one, it covers the attribute entries and comments that form the header.
    /// In Asciidoctor mode, those include the entries among the first block's
    /// anchors, attribute lists, and block titles, so the span can also cover
    /// that metadata, which still belongs to the first block.
    /// `None` means the document has no header. Comment lines above the header
    /// are not part of it. Like other locations, the span uses original source
    /// coordinates, so it also covers preprocessor directive lines between its
    /// first and last lines.
    ///
    /// ```
    /// use acdc_parser::{Options, parse};
    ///
    /// let parsed = parse(":toc:\n:icons: font\n\nBody text.", &Options::default())?;
    /// let document = parsed.document();
    /// assert!(document.header().is_none());
    /// let span = document.header_location().expect("untitled header");
    /// assert_eq!((span.start().line(), span.end().line()), (1, 2));
    /// # Ok::<(), acdc_parser::Error>(())
    /// ```
    #[must_use]
    pub fn header_location(self) -> Option<LocationRef<'doc>> {
        self.node
            .header
            .as_ref()
            .map(|header| &header.location)
            .or(self.node.untitled_header_location.as_ref())
            .map(LocationRef::new)
    }

    /// The end-of-header attribute snapshot. Later assignments remain in `blocks()`.
    #[must_use]
    pub fn attributes(self) -> DocumentAttributesRef<'doc> {
        DocumentAttributesRef::from(&self.node.attributes)
    }

    /// Definitions owned by the outer document, in numbering order.
    /// Cell definitions are read through [`super::super::TableCellRef::footnotes`].
    /// Reads preserve the catalog without refreshing it.
    pub fn footnotes(
        self,
    ) -> impl Iterator<Item = FootnoteDefinitionRef<'doc>> + Send + Sync + 'doc {
        self.node
            .footnotes
            .iter()
            .map(FootnoteDefinitionRef::from)
            .chain(self.store().into_iter().flat_map(|store| {
                store
                    .notes
                    .iter()
                    .map(move |note| FootnoteDefinitionRef::packed(store, note))
            }))
    }
}

impl<'doc> HeaderRef<'doc> {
    /// The title, including an explicitly empty title.
    #[must_use]
    pub fn title(self) -> Option<ContentRef<'doc>> {
        self.node.title.content()
    }

    /// The subtitle, including a present empty subtitle.
    #[must_use]
    pub fn subtitle(self) -> Option<ContentRef<'doc>> {
        self.node
            .subtitle
            .as_ref()
            .map(|title| ContentRef::new(title.inlines()))
    }

    /// Authors in header order, after parser normalization and overrides.
    pub fn authors(self) -> impl Iterator<Item = AuthorRef<'doc>> + Send + Sync + 'doc {
        self.node.authors.iter().map(AuthorRef::from)
    }

    /// Element attributes on the document title, separate from document attributes.
    #[must_use]
    pub fn attributes(self) -> AttributesRef<'doc> {
        AttributesRef::header(self.node)
    }

    /// The primary ID, if present.
    #[must_use]
    pub fn id(self) -> Option<ElementIdRef<'doc>> {
        self.attributes().id()
    }

    /// The retained title style.
    #[must_use]
    pub fn style(self) -> Option<&'doc str> {
        self.attributes().style()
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
}

impl<'doc> From<&'doc crate::Header<'doc>> for HeaderRef<'doc> {
    fn from(header: &'doc crate::Header<'doc>) -> Self {
        Self::new(header)
    }
}

impl<'doc> AuthorRef<'doc> {
    /// The first name.
    #[must_use]
    pub fn first_name(self) -> &'doc str {
        &self.author.first_name
    }

    /// The middle name, when present.
    #[must_use]
    pub fn middle_name(self) -> Option<&'doc str> {
        self.author.middle_name.as_deref()
    }

    /// The last name; empty for a single-name author.
    #[must_use]
    pub fn last_name(self) -> &'doc str {
        &self.author.last_name
    }

    /// The stored initials, without recomputing them from the names.
    #[must_use]
    pub fn initials(self) -> &'doc str {
        &self.author.initials
    }

    /// The email address, when present.
    #[must_use]
    pub fn email(self) -> Option<&'doc str> {
        self.author.email.as_deref()
    }
}

impl<'doc> From<&'doc Author<'doc>> for AuthorRef<'doc> {
    fn from(author: &'doc Author<'doc>) -> Self {
        Self { author }
    }
}

impl<'doc> DocumentAttributesRef<'doc> {
    /// The compatibility mode that parsed the document, which decides how
    /// attribute names are read. Attributes built outside a parse report the
    /// default mode.
    #[must_use]
    pub fn compatibility_mode(self) -> CompatibilityMode {
        self.attributes.reference_mode()
    }

    /// Expand known attribute references in `text` once, leaving unresolved
    /// references unchanged.
    ///
    /// Names follow the document's compatibility mode. A backslash before a
    /// valid reference is removed and protects it from expansion. Inserted values
    /// are never rescanned. No other substitutions or shell quoting apply.
    /// For position-dependent values and errors on missing names, use
    /// [`CompatibilityMode::try_substitute_attributes`].
    ///
    /// The result borrows the input when no reference is replaced or escape
    /// removed.
    ///
    /// ```
    /// use acdc_parser::{Options, parse};
    ///
    /// let parsed = parse("Text.\n", &Options::from_attributes([("name", "value")])?)?;
    /// let attributes = parsed.document().attributes();
    /// let expanded = attributes.substitute_attributes(r"{name} \{name} {missing}");
    /// assert_eq!(expanded, "value {name} {missing}");
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn substitute_attributes(self, text: &str) -> Cow<'_, str> {
        self.attributes.substitute_attributes(text)
    }

    /// The effective value, including referenceable defaults.
    #[must_use]
    pub fn get(self, name: &str) -> Option<&'doc DocumentAttributeValue<'doc>> {
        self.attributes.get(name)
    }

    /// Whether an effective value exists.
    #[must_use]
    pub fn contains(self, name: &str) -> bool {
        self.attributes.contains_key(name)
    }

    /// Effective values, including defaults, in unspecified order.
    pub fn iter(
        self,
    ) -> impl Iterator<Item = (&'doc str, &'doc DocumentAttributeValue<'doc>)> + Send + Sync + 'doc
    {
        self.attributes.iter()
    }

    /// Whether there are no effective values.
    #[must_use]
    pub fn is_empty(self) -> bool {
        self.attributes.is_empty()
    }

    /// An explicit assignment, including an unset; `None` means no assignment.
    #[must_use]
    pub fn assignment(self, name: &str) -> Option<&'doc DocumentAttributeAssignment<'doc>> {
        self.attributes.assignment(name)
    }

    /// Explicit assignments, including unsets, in unspecified order.
    ///
    /// This snapshot does not retain header assignment order. Body assignments
    /// retain their order and source locations in the block tree.
    pub fn assignments(
        self,
    ) -> impl Iterator<Item = (&'doc str, &'doc DocumentAttributeAssignment<'doc>)> + Send + Sync + 'doc
    {
        self.attributes.assignments()
    }

    /// Whether the document supplied the current assignment, including an unset.
    /// A caller override or processor default returns false.
    #[must_use]
    pub fn has_document_assignment(self, name: &str) -> bool {
        self.attributes.is_document_value(name)
    }

    /// Whether an explicit assignment exists, including caller input and unsets.
    #[must_use]
    pub fn is_explicit(self, name: &str) -> bool {
        self.attributes.is_explicit(name)
    }
}

impl<'doc> From<&'doc DocumentAttributes<'doc>> for DocumentAttributesRef<'doc> {
    fn from(attributes: &'doc DocumentAttributes<'doc>) -> Self {
        Self { attributes }
    }
}

impl<'doc> DocumentAttributeRef<'doc> {
    /// The assignment's document attribute name.
    #[must_use]
    pub fn name(self) -> &'doc str {
        self.node.name.as_ref()
    }

    /// The accepted set or unset assignment at this point in the block tree.
    #[must_use]
    pub fn assignment(self) -> &'doc DocumentAttributeAssignment<'doc> {
        self.node.assignment()
    }
}

impl<'doc> FootnoteDefinitionRef<'doc> {
    pub(in crate::ast) fn packed(
        store: &'doc crate::storage::RowStore<'doc>,
        note: &'doc crate::storage::Note<'doc>,
    ) -> Self {
        Self {
            source: DefinitionSource::Packed(store, note),
        }
    }

    pub(super) fn model(self) -> FootnoteDefinition<'doc> {
        FootnoteDefinition {
            id: self.id().map(Cow::Borrowed),
            number: self.number(),
            location: self.location().into(),
            content: std::sync::Arc::new(self.content().into()),
            registration_substitutions: None,
        }
    }

    /// The source span of this node.
    #[must_use]
    pub fn location(self) -> LocationRef<'doc> {
        match self.source {
            DefinitionSource::Stored(node) => (&node.location).into(),
            DefinitionSource::Packed(store, note) => note.location(store),
        }
    }

    /// The named footnote key; `None` for an anonymous note.
    #[must_use]
    pub fn id(self) -> Option<&'doc str> {
        match self.source {
            DefinitionSource::Stored(node) => node.id.as_deref(),
            DefinitionSource::Packed(_, note) => note.id.as_deref(),
        }
    }

    /// The assigned number referenced by footnote occurrences.
    #[must_use]
    pub fn number(self) -> u32 {
        match self.source {
            DefinitionSource::Stored(node) => node.number,
            DefinitionSource::Packed(_, note) => note.number,
        }
    }

    /// The registered body, with the defining occurrence's source locations.
    #[must_use]
    pub fn content(self) -> ContentRef<'doc> {
        match self.source {
            DefinitionSource::Stored(node) => ContentRef::from(node.content.as_ref()),
            DefinitionSource::Packed(store, note) => ContentRef::packed(store, note.body),
        }
    }
}

/// Copies values, defaults, unsets, and assignment provenance without revalidation.
/// Source text remains borrowed; use [`DocumentAttributes::into_static`] when needed.
impl<'doc> From<DocumentAttributesRef<'doc>> for DocumentAttributes<'doc> {
    fn from(attributes: DocumentAttributesRef<'doc>) -> Self {
        attributes.attributes.clone()
    }
}

impl<'doc> From<&'doc FootnoteDefinition<'doc>> for FootnoteDefinitionRef<'doc> {
    fn from(owner: &'doc FootnoteDefinition<'doc>) -> Self {
        Self {
            source: DefinitionSource::Stored(owner),
        }
    }
}
