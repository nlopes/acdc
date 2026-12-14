use crate::ast::ContentRef;

use super::{FootnoteRef, LocationRef, Occurrence};

impl<'doc> FootnoteRef<'doc> {
    pub(super) fn new(node: &'doc crate::Footnote<'doc>) -> Self {
        Self {
            node: Occurrence::Stored(node),
        }
    }

    /// The source span of this node.
    #[must_use]
    pub fn location(self) -> LocationRef<'doc> {
        match self.node {
            Occurrence::Stored(note) => (&note.location).into(),
            Occurrence::Definition(store, note) => note.location(store),
        }
    }

    /// The named footnote key; `None` for an anonymous note.
    #[must_use]
    pub fn id(self) -> Option<&'doc str> {
        match self.node {
            Occurrence::Stored(note) => note.id.as_deref(),
            Occurrence::Definition(_, note) => note.id.as_deref(),
        }
    }

    /// The assigned footnote number, shared by references to the same definition.
    #[must_use]
    pub fn number(self) -> u32 {
        match self.node {
            Occurrence::Stored(note) => note.number,
            Occurrence::Definition(_, note) => note.number,
        }
    }

    /// The retained definition body, including an explicitly empty body.
    /// References, including repeated source definitions, return `None`.
    #[must_use]
    pub fn content(self) -> Option<ContentRef<'doc>> {
        match self.node {
            Occurrence::Stored(note) => note.content.as_deref().map(ContentRef::from),
            Occurrence::Definition(store, note) => Some(ContentRef::packed(store, note.body)),
        }
    }
}
