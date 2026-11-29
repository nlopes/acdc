use crate::{
    FormatKind, FormattingForm,
    ast::{AttributesRef, ContentRef, ElementIdRef, TokensRef},
};

use super::FormattedRef;

impl<'doc> FormattedRef<'doc> {
    /// Which formatting this span applies.
    #[must_use]
    pub fn kind(self) -> FormatKind {
        self.node.kind
    }

    /// Read this span's direct inline content.
    #[must_use]
    pub fn content(self) -> ContentRef<'doc> {
        ContentRef::new(self.node.content.as_inlines())
    }

    /// Whether the source used constrained or unconstrained formatting.
    #[must_use]
    pub fn form(self) -> FormattingForm {
        self.node.form.clone()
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
        AttributesRef::formatted(self.node)
    }

    /// Whether this is an unadorned [`FormatKind::Highlight`] mark rather than an
    /// attributed generic span. Always `false` for other kinds.
    ///
    /// A retained ID or role makes a highlight generic, even when the value is empty.
    #[must_use]
    pub fn is_marked(self) -> bool {
        self.node.kind == FormatKind::Highlight
            && self.node.id.is_none()
            && self.node.role.is_none()
    }
}

/// Copy only the selected span and its prepared descendants.
impl<'doc> From<FormattedRef<'doc>> for crate::Formatted<'doc> {
    fn from(value: FormattedRef<'doc>) -> Self {
        value.node.clone()
    }
}

impl<'doc> From<&'doc crate::Formatted<'doc>> for FormattedRef<'doc> {
    fn from(owner: &'doc crate::Formatted<'doc>) -> Self {
        Self::new(owner)
    }
}
