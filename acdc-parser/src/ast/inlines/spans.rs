use crate::{
    FormatKind, Formatted, FormattingForm,
    ast::{AttributesRef, ContentRef, ElementIdRef, TokensRef},
};

use super::FormattedRef;

impl<'doc> From<&'doc Formatted<'doc>> for FormattedRef<'doc> {
    fn from(span: &'doc Formatted<'doc>) -> Self {
        Self::new(span)
    }
}

impl<'doc> FormattedRef<'doc> {
    /// Which formatting this span applies.
    #[must_use]
    pub fn kind(self) -> FormatKind {
        self.kind
    }

    /// Read this span's direct inline content.
    #[must_use]
    pub fn content(self) -> ContentRef<'doc> {
        self.content
    }

    /// Whether the source used constrained or unconstrained formatting.
    #[must_use]
    pub fn form(self) -> FormattingForm {
        self.form
    }

    /// The retained ID and the source range that supplied it.
    #[must_use]
    pub fn id(self) -> Option<ElementIdRef<'doc>> {
        self.attributes().id()
    }

    /// Role tokens in retained order, including duplicates.
    ///
    /// [`TokensRef::is_present`] distinguishes an explicitly empty role from no role.
    #[must_use]
    pub fn roles(self) -> TokensRef<'doc> {
        self.attributes().roles()
    }

    /// The span's retained ID and role tokens.
    #[must_use]
    pub fn attributes(self) -> AttributesRef<'doc> {
        self.attributes
            .map_or_else(AttributesRef::empty, AttributesRef::formatted)
    }

    /// Whether this is an unadorned [`FormatKind::Highlight`] mark rather than an
    /// attributed generic span. Always `false` for other kinds.
    ///
    /// A retained ID or role makes a highlight generic, even when the value is empty.
    #[must_use]
    pub fn is_marked(self) -> bool {
        self.kind == FormatKind::Highlight
            && self
                .attributes
                .is_none_or(|span| span.id().is_none() && span.role().is_none())
    }
}
