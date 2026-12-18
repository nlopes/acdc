use std::borrow::Cow;

use crate::{
    InlineNode,
    storage::{InlineRow, RowStore, Span, Token, Tokens},
};

use super::{ContentRef, InlineImageRef, LocationRef};

mod hyperlinks;
mod icons;
mod index_terms;
mod notes;
mod spans;
mod stem;
mod text;
mod ui;
mod xrefs;

pub use hyperlinks::HyperlinkRef;
pub use index_terms::{IndexTermLabelsRef, IndexTermRelationshipRef};

/// A resolved typographic symbol.
#[derive(Clone, Copy, Debug)]
pub struct SymbolRef<'doc> {
    kind: crate::SymbolKind,
    location: LocationRef<'doc>,
}

/// Plain text.
#[derive(Clone, Copy, Debug)]
pub struct PlainRef<'doc> {
    text: &'doc str,
    escaped: bool,
    location: LocationRef<'doc>,
}

impl<'doc> PlainRef<'doc> {
    fn new(node: &'doc crate::Plain<'doc>) -> Self {
        Self {
            text: &node.content,
            escaped: node.escaped,
            location: LocationRef::new(&node.location),
        }
    }
}

/// An inline formatting span, such as bold or italic text.
#[derive(Clone, Copy, Debug)]
pub struct FormattedRef<'doc> {
    kind: crate::FormatKind,
    form: crate::FormattingForm,
    content: ContentRef<'doc>,
    location: LocationRef<'doc>,
    attributes: Option<&'doc crate::Formatted<'doc>>,
}

impl<'doc> FormattedRef<'doc> {
    fn new(node: &'doc crate::Formatted<'doc>) -> Self {
        Self {
            kind: node.kind,
            form: node.form,
            content: ContentRef::from(&node.content),
            location: LocationRef::new(&node.location),
            attributes: Some(node),
        }
    }
}

macro_rules! location_read {
    ($($name:ident),*) => {$(
        impl<'doc> $name<'doc> {
            /// The source span of this node.
            #[must_use]
            pub fn location(self) -> LocationRef<'doc> { self.location }
        }
    )*};
}
location_read!(PlainRef, SymbolRef, FormattedRef, VerbatimRef);

node_ref!(
    CharacterReferenceRef<'doc>,
    crate::CharacterReference<'doc>,
    "An identified character reference."
);

node_ref!(
    RawRef<'doc>,
    crate::Raw<'doc>,
    "Passthrough text with its own substitutions."
);
/// Text with verbatim whitespace and escaping.
#[derive(Clone, Copy, Debug)]
pub struct VerbatimRef<'doc> {
    text: &'doc str,
    location: LocationRef<'doc>,
}
node_ref!(
    StandaloneCurvedApostropheRef<'doc>,
    crate::StandaloneCurvedApostrophe,
    "A standalone curved apostrophe."
);
node_ref!(
    LineBreakRef<'doc>,
    crate::LineBreak,
    "An inline line break."
);
node_ref!(AnchorRef<'doc>, crate::Anchor<'doc>, "An anchor.");
node_ref!(
    CalloutMarkerRef<'doc>,
    crate::CalloutMarker,
    "A callout marker."
);
/// A footnote definition or reference.
#[derive(Clone, Copy, Debug)]
pub struct FootnoteRef<'doc> {
    node: Occurrence<'doc>,
}

#[derive(Clone, Copy, Debug)]
enum Occurrence<'doc> {
    Stored(&'doc crate::Footnote<'doc>),
    Definition(&'doc RowStore<'doc>, &'doc crate::storage::Note<'doc>),
}
node_ref!(IconRef<'doc>, crate::Icon<'doc>, "An icon macro.");
node_ref!(
    KeyboardShortcutRef<'doc>,
    crate::KeyboardShortcut<'doc>,
    "A keyboard shortcut."
);
node_ref!(ButtonRef<'doc>, crate::Button<'doc>, "A button macro.");
node_ref!(MenuPathRef<'doc>, crate::MenuPath<'doc>, "A menu path.");
node_ref!(
    UrlMacroRef<'doc>,
    crate::UrlMacro<'doc>,
    "A URL with optional label content."
);
node_ref!(LinkRef<'doc>, crate::Link<'doc>, "An explicit link.");
node_ref!(MailtoRef<'doc>, crate::Mailto<'doc>, "An email link.");
/// An automatic link.
#[derive(Clone, Copy, Debug)]
pub struct AutolinkRef<'doc> {
    target: super::SourceRef<'doc>,
    location: LocationRef<'doc>,
    bracketed: bool,
    hide_uri_scheme: bool,
}

impl<'doc> AutolinkRef<'doc> {
    fn new(node: &'doc crate::Autolink<'doc>) -> Self {
        Self {
            target: (&node.url).into(),
            location: (&node.location).into(),
            bracketed: node.bracketed,
            hide_uri_scheme: node.hides_uri_scheme(),
        }
    }

    /// The source span of this node.
    #[must_use]
    pub fn location(self) -> LocationRef<'doc> {
        self.location
    }
}
node_ref!(
    CrossReferenceRef<'doc>,
    crate::CrossReference<'doc>,
    "A cross-reference."
);
node_ref!(
    InlinePassthroughRef<'doc>,
    crate::InlinePassthrough<'doc>,
    "An inline passthrough macro."
);
node_ref!(
    StemRef<'doc>,
    crate::Stem<'doc>,
    "Inline mathematical content."
);
node_ref!(IndexTermRef<'doc>, crate::IndexTerm<'doc>, "An index term.");

/// An inline node with a semantic kind and source location.
#[derive(Clone, Copy, Debug)]
pub struct InlineRef<'doc> {
    node: Read<'doc>,
}

#[derive(Clone, Copy, Debug)]
enum Read<'doc> {
    Stored(&'doc InlineNode<'doc>),
    Packed(&'doc RowStore<'doc>, &'doc InlineRow),
    Short(&'doc RowStore<'doc>, Span, Token),
}

/// The semantic kind of an inline, including macros.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub enum InlineKind<'doc> {
    Plain(PlainRef<'doc>),
    Symbol(SymbolRef<'doc>),
    CharacterReference(CharacterReferenceRef<'doc>),
    Raw(RawRef<'doc>),
    Verbatim(VerbatimRef<'doc>),
    Formatted(FormattedRef<'doc>),
    StandaloneCurvedApostrophe(StandaloneCurvedApostropheRef<'doc>),
    LineBreak(LineBreakRef<'doc>),
    Anchor(AnchorRef<'doc>),
    Callout(CalloutMarkerRef<'doc>),
    Footnote(FootnoteRef<'doc>),
    Icon(IconRef<'doc>),
    Image(InlineImageRef<'doc>),
    KeyboardShortcut(KeyboardShortcutRef<'doc>),
    Button(ButtonRef<'doc>),
    MenuPath(MenuPathRef<'doc>),
    UrlMacro(UrlMacroRef<'doc>),
    Link(LinkRef<'doc>),
    Mailto(MailtoRef<'doc>),
    Autolink(AutolinkRef<'doc>),
    CrossReference(CrossReferenceRef<'doc>),
    Passthrough(InlinePassthroughRef<'doc>),
    Stem(StemRef<'doc>),
    IndexTerm(IndexTermRef<'doc>),
}

// These variants already own their payload in a Box. Keep the box and its
// discriminant without reserving space for the largest inline at every slot.
// The typed view and native serializer both borrow the original payload.
macro_rules! rich_inlines {
    ($($kind:ident($model:ident) => $view:ident),+ $(,)?) => {
        #[derive(PartialEq, serde::Serialize)]
        #[serde(untagged)]
        pub(crate) enum RichInline<'a> {
            $($kind(Box<crate::$model<'a>>)),+
        }

        impl<'a> RichInline<'a> {
            pub(crate) fn supports(node: &InlineNode<'_>) -> bool {
                matches!(node, $(InlineNode::$kind(_))|+)
            }

            pub(crate) fn pack(node: InlineNode<'a>) -> Result<Self, InlineNode<'a>> {
                match node {
                    $(InlineNode::$kind(value) => Ok(Self::$kind(value)),)+
                    other => Err(other),
                }
            }

            fn kind(&self) -> InlineKind<'_> {
                match self {
                    $(Self::$kind(value) => InlineKind::$kind($view::new(value)),)+
                }
            }

            fn location(&self) -> &crate::Location {
                match self {
                    $(Self::$kind(value) => &value.location,)+
                }
            }

            fn model(&self) -> InlineNode<'a> {
                match self {
                    $(Self::$kind(value) => InlineNode::$kind(value.clone()),)+
                }
            }
        }
    };
}

rich_inlines! {
    Autolink(Autolink) => AutolinkRef,
    CrossReference(CrossReference) => CrossReferenceRef,
    Footnote(Footnote) => FootnoteRef,
    Icon(Icon) => IconRef,
    Image(InlineImage) => InlineImageRef,
    IndexTerm(IndexTerm) => IndexTermRef,
    Link(Link) => LinkRef,
    Mailto(Mailto) => MailtoRef,
    MenuPath(MenuPath) => MenuPathRef,
    Passthrough(InlinePassthrough) => InlinePassthroughRef,
    Raw(Raw) => RawRef,
    UrlMacro(UrlMacro) => UrlMacroRef,
}

impl<'doc> InlineRef<'doc> {
    pub(super) fn packed(store: &'doc RowStore<'doc>, row: &'doc InlineRow) -> Self {
        Self {
            node: Read::Packed(store, row),
        }
    }

    pub(super) fn short(store: &'doc RowStore<'doc>, span: Span, token: Token) -> Self {
        Self {
            node: Read::Short(store, span, token),
        }
    }

    // A span stored in a row has no ID or roles. Compare children through their
    // views so even a deeply formatted title needs no temporary tree.
    pub(super) fn same_value(self, other: Self) -> bool {
        let span = |read: Self| match read.node {
            Read::Short(_, s, t) => t.format(s).is_some(),
            Read::Packed(_, InlineRow::Formatted { .. } | InlineRow::Nested { .. }) => true,
            Read::Stored(_) | Read::Packed(..) => false,
        };
        if span(self) || span(other) {
            let (InlineKind::Formatted(a), InlineKind::Formatted(b)) = (self.kind(), other.kind())
            else {
                return false;
            };
            return a.kind == b.kind
                && a.form == b.form
                && a.location == b.location
                && a.attributes().is_empty()
                && b.attributes().is_empty()
                && a.content == b.content;
        }
        if let (Read::Packed(a, InlineRow::Rich(x)), Read::Packed(b, InlineRow::Rich(y))) =
            (self.node, other.node)
        {
            return a.rich(*x) == b.rich(*y);
        }
        self.model() == other.model()
    }

    // Only APIs that require an owned model value need to expand a span.
    pub(super) fn model(self) -> Cow<'doc, InlineNode<'doc>> {
        let (store, row) = match self.node {
            Read::Stored(node) => return Cow::Borrowed(node),
            Read::Short(store, span, token) => {
                let location = self.location().into();
                return Cow::Owned(if let Some((kind, form, child)) = token.format(span) {
                    InlineNode::Formatted(crate::Formatted::new(
                        kind,
                        form,
                        ContentRef::short(Tokens::plain(store, child))
                            .as_inlines()
                            .into_owned(),
                        location,
                    ))
                } else {
                    InlineNode::Plain(crate::Plain {
                        content: Cow::Borrowed(store.text(span)),
                        escaped: false,
                        location,
                    })
                });
            }
            Read::Packed(store, row) => (store, row),
        };
        let location = self.location().into();
        Cow::Owned(match *row {
            InlineRow::Autolink {
                span,
                suffix,
                hide_uri_scheme,
            } => InlineNode::Autolink(Box::new(crate::Autolink {
                url: crate::Source::Url(crate::model::SourceUrl::from_canonical(
                    store.text(span),
                    suffix,
                )),
                bracketed: false,
                hide_uri_scheme,
                location,
            })),
            InlineRow::Plain { span, escaped } => InlineNode::Plain(crate::Plain {
                content: Cow::Borrowed(store.text(span)),
                escaped,
                location,
            }),
            InlineRow::Verbatim { span } => {
                InlineNode::Verbatim(crate::Verbatim::new(store.text(span), location))
            }
            InlineRow::Symbol { kind, .. } => InlineNode::Symbol(crate::Symbol { kind, location }),
            InlineRow::Formatted { span, kind, form } => {
                InlineNode::Formatted(crate::Formatted::new(
                    kind,
                    form,
                    ContentRef::short(Tokens::plain(store, span.inner(form)))
                        .as_inlines()
                        .into_owned(),
                    location,
                ))
            }
            InlineRow::Nested { kind, form, id } => InlineNode::Formatted(crate::Formatted::new(
                kind,
                form,
                ContentRef::packed(store, store.nested(id).1)
                    .as_inlines()
                    .into_owned(),
                location,
            )),
            InlineRow::Definition(id) => {
                let note = store.note(id);
                InlineNode::Footnote(Box::new(crate::Footnote {
                    location,
                    id: note.id.clone(),
                    number: note.number,
                    content: Some(std::sync::Arc::new(
                        ContentRef::packed(store, note.body).into(),
                    )),
                    definition_source: None,
                    registration_substitutions: None,
                }))
            }
            InlineRow::Rich(id) => store.rich(id).model(),
            InlineRow::Other(id) => return Cow::Borrowed(store.inline(id)),
        })
    }

    /// Match the semantic kind while retaining a concrete typed handle.
    #[must_use]
    #[inline]
    pub fn kind(self) -> InlineKind<'doc> {
        match self.node {
            Read::Stored(node) => InlineKind::from(node),
            Read::Short(store, span, token) => {
                if let Some((kind, form, child)) = token.format(span) {
                    InlineKind::Formatted(FormattedRef {
                        kind,
                        form,
                        location: LocationRef::indexed(&store.lines, span),
                        content: ContentRef::short(Tokens::plain(store, child)),
                        attributes: None,
                    })
                } else {
                    InlineKind::Plain(PlainRef {
                        text: store.text(span),
                        escaped: false,
                        location: LocationRef::indexed(&store.lines, span),
                    })
                }
            }
            Read::Packed(store, row) => match *row {
                InlineRow::Autolink {
                    span,
                    suffix,
                    hide_uri_scheme,
                } => InlineKind::Autolink(AutolinkRef {
                    target: super::SourceRef::canonical(store.text(span), suffix),
                    location: LocationRef::indexed(&store.lines, span),
                    bracketed: false,
                    hide_uri_scheme,
                }),
                InlineRow::Plain { span, escaped } => InlineKind::Plain(PlainRef {
                    text: store.text(span),
                    escaped,
                    location: LocationRef::indexed(&store.lines, span),
                }),
                InlineRow::Verbatim { span } => InlineKind::Verbatim(VerbatimRef {
                    text: store.text(span),
                    location: LocationRef::indexed(&store.lines, span),
                }),
                InlineRow::Symbol { kind, span } => InlineKind::Symbol(SymbolRef {
                    kind,
                    location: LocationRef::indexed(&store.lines, span),
                }),
                InlineRow::Formatted { span, kind, form } => InlineKind::Formatted(FormattedRef {
                    kind,
                    form,
                    location: LocationRef::indexed(&store.lines, span),
                    content: ContentRef::short(Tokens::plain(store, span.inner(form))),
                    attributes: None,
                }),
                InlineRow::Nested { kind, form, id } => {
                    let (span, children) = store.nested(id);
                    InlineKind::Formatted(FormattedRef {
                        kind,
                        form,
                        location: LocationRef::indexed(&store.lines, span),
                        content: ContentRef::packed(store, children),
                        attributes: None,
                    })
                }
                InlineRow::Definition(id) => InlineKind::Footnote(FootnoteRef {
                    node: Occurrence::Definition(store, store.note(id)),
                }),
                InlineRow::Rich(id) => store.rich(id).kind(),
                InlineRow::Other(id) => InlineKind::from(store.inline(id)),
            },
        }
    }

    /// The source span of this inline node.
    #[must_use]
    #[inline]
    pub fn location(self) -> LocationRef<'doc> {
        match self.node {
            Read::Stored(node) => LocationRef::from(node.location()),
            Read::Short(store, span, _) => LocationRef::indexed(&store.lines, span),
            Read::Packed(store, row) => match *row {
                InlineRow::Verbatim { span }
                | InlineRow::Autolink { span, .. }
                | InlineRow::Plain { span, .. }
                | InlineRow::Symbol { span, .. }
                | InlineRow::Formatted { span, .. } => LocationRef::indexed(&store.lines, span),
                InlineRow::Nested { id, .. } => {
                    LocationRef::indexed(&store.lines, store.nested(id).0)
                }
                InlineRow::Definition(id) => store.note(id).location(store),
                InlineRow::Rich(id) => LocationRef::new(store.rich(id).location()),
                InlineRow::Other(id) => LocationRef::new(store.inline(id).location()),
            },
        }
    }
}

pub(super) struct StoredInline<'doc>(pub(super) InlineRef<'doc>);

impl serde::Serialize for StoredInline<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;

        if let Read::Packed(store, InlineRow::Rich(id)) = self.0.node {
            return store.rich(*id).serialize(serializer);
        }
        if !matches!(self.0.node, Read::Stored(_))
            && let InlineKind::Formatted(f) = self.0.kind()
            && f.attributes.is_none()
        {
            let span = crate::Formatted::new(f.kind, f.form, Vec::new(), self.0.location().into());
            let mut map = serializer.serialize_map(None)?;
            span.serialize_content(&mut map, &f.content)?;
            map.end()
        } else {
            self.0.model().serialize(serializer)
        }
    }
}

impl<'doc> From<&'doc InlineNode<'doc>> for InlineRef<'doc> {
    fn from(inline: &'doc InlineNode<'doc>) -> Self {
        Self {
            node: Read::Stored(inline),
        }
    }
}

#[cfg(test)]
impl<'doc> From<InlineRef<'doc>> for InlineNode<'doc> {
    fn from(read: InlineRef<'doc>) -> Self {
        read.model().into_owned()
    }
}

impl<'doc> From<&'doc InlineNode<'doc>> for InlineKind<'doc> {
    fn from(inline: &'doc InlineNode<'doc>) -> Self {
        match inline {
            InlineNode::Symbol(node) => InlineKind::Symbol(SymbolRef {
                kind: node.kind,
                location: LocationRef::new(&node.location),
            }),
            InlineNode::CharacterReference(node) => {
                InlineKind::CharacterReference(CharacterReferenceRef::new(node))
            }
            InlineNode::Extension(call) => InlineKind::Plain(PlainRef::new(&call.literal)),
            InlineNode::Plain(node) => InlineKind::Plain(PlainRef::new(node)),
            InlineNode::Raw(node) => InlineKind::Raw(RawRef::new(node)),
            InlineNode::Verbatim(node) => InlineKind::Verbatim(VerbatimRef {
                text: &node.content,
                location: LocationRef::new(&node.location),
            }),
            InlineNode::Formatted(node) => InlineKind::Formatted(FormattedRef::new(node)),
            InlineNode::StandaloneCurvedApostrophe(node) => {
                InlineKind::StandaloneCurvedApostrophe(StandaloneCurvedApostropheRef::new(node))
            }
            InlineNode::LineBreak(node) => InlineKind::LineBreak(LineBreakRef::new(node)),
            InlineNode::Anchor(node) => InlineKind::Anchor(AnchorRef::new(node)),
            InlineNode::Callout(node) => InlineKind::Callout(CalloutMarkerRef::new(node)),
            InlineNode::Footnote(node) => InlineKind::Footnote(FootnoteRef::new(node)),
            InlineNode::Icon(node) => InlineKind::Icon(IconRef::new(node)),
            InlineNode::Image(node) => InlineKind::Image(InlineImageRef::new(node)),
            InlineNode::KeyboardShortcut(node) => {
                InlineKind::KeyboardShortcut(KeyboardShortcutRef::new(node))
            }
            InlineNode::Button(node) => InlineKind::Button(ButtonRef::new(node)),
            InlineNode::MenuPath(node) => InlineKind::MenuPath(MenuPathRef::new(node)),
            InlineNode::UrlMacro(node) => InlineKind::UrlMacro(UrlMacroRef::new(node)),
            InlineNode::Link(node) => InlineKind::Link(LinkRef::new(node)),
            InlineNode::Mailto(node) => InlineKind::Mailto(MailtoRef::new(node)),
            InlineNode::Autolink(node) => InlineKind::Autolink(AutolinkRef::new(node)),
            InlineNode::CrossReference(node) => {
                InlineKind::CrossReference(CrossReferenceRef::new(node))
            }
            InlineNode::Passthrough(node) => {
                InlineKind::Passthrough(InlinePassthroughRef::new(node))
            }
            InlineNode::Stem(node) => InlineKind::Stem(StemRef::new(node)),
            InlineNode::IndexTerm(node) => InlineKind::IndexTerm(IndexTermRef::new(node)),
        }
    }
}

impl<'doc> AnchorRef<'doc> {
    #[cfg(feature = "asg")]
    pub(crate) fn label_storage(self) -> Option<&'doc crate::Content<'doc>> {
        self.node.xreflabel.as_ref()
    }

    /// The anchor's ID text.
    #[must_use]
    pub fn id(self) -> &'doc str {
        &self.node.id
    }

    /// Supplied reference text, including explicitly empty content.
    #[must_use]
    pub fn reftext(self) -> Option<ContentRef<'doc>> {
        self.node.xreflabel.as_ref().map(ContentRef::from)
    }

    /// Whether this anchor identifies a bibliography entry.
    #[must_use]
    pub fn is_bibliography(self) -> bool {
        self.node.is_bibliography()
    }

    /// The bibliography entry's display label, separate from citation `reftext()`.
    /// `None` means an ordinary anchor or an entry that uses its ID as the label.
    #[must_use]
    pub fn bibliography_label(self) -> Option<ContentRef<'doc>> {
        self.node
            .bibliography_label()
            .map(|label| ContentRef::new(label.inlines()))
    }
}

impl<'doc> From<&'doc crate::Anchor<'doc>> for AnchorRef<'doc> {
    fn from(owner: &'doc crate::Anchor<'doc>) -> Self {
        Self::new(owner)
    }
}

impl CalloutMarkerRef<'_> {
    /// Whether the marker was explicit or automatically numbered.
    #[must_use]
    pub fn kind(self) -> crate::CalloutMarkerKind {
        self.node.kind
    }

    /// The resolved number within its callout sequence, not a global identity.
    #[must_use]
    pub fn number(self) -> usize {
        self.node.number
    }
}

impl<'doc> From<&'doc crate::CalloutMarker> for CalloutMarkerRef<'doc> {
    fn from(owner: &'doc crate::CalloutMarker) -> Self {
        Self::new(owner)
    }
}
