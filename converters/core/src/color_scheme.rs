//! The color scheme a document asks for with `:dark-mode:`.

use acdc_parser::ast::DocumentAttributesRef;

/// Which colors a page uses: light by default, dark with `:dark-mode:`, or
/// the reader's preference with `:dark-mode: auto`, an acdc extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorScheme {
    /// Light colors (no `dark-mode`).
    Light,
    /// Dark colors (`:dark-mode:`, with any value but `auto`).
    Dark,
    /// Light or dark, following the reader's preference (`:dark-mode: auto`).
    Auto,
}

impl ColorScheme {
    /// The color scheme the document's `dark-mode` attribute asks for.
    #[must_use]
    pub fn from_attributes(attributes: DocumentAttributesRef<'_>) -> Self {
        let Some(value) = attributes.get("dark-mode") else {
            return Self::Light;
        };
        if value
            .text()
            .is_some_and(|text| text.trim().eq_ignore_ascii_case("auto"))
        {
            Self::Auto
        } else {
            Self::Dark
        }
    }
}
