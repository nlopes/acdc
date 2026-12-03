#[cfg(all(test, feature = "asg"))]
use crate::{AttributeValue, ReservedAttribute};
use crate::{
    Content, ElementAttributes, InlineMetadata, Location, Source,
    model::metadata::{InlineMetadataView, MacroAttributes},
};
#[cfg(all(test, feature = "asg"))]
use std::borrow::Cow;

/// An inline icon with independent content, identity, and macro controls.
///
/// ```compile_fail,E0616
/// use acdc_parser::edit::Icon;
/// fn edit(node: &mut Icon<'_>) {
///     node.alt = None;
/// }
/// ```
///
/// ```compile_fail,E0599
/// use acdc_parser::edit::Icon;
/// fn edit(node: &mut Icon<'_>) {
///     node.options_mut().push("first");
/// }
/// ```
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Icon<'a> {
    /// Explicit alternative content; the target supplies the default.
    pub(crate) alt: Option<Content<'a>>,
    /// Hover content supplied by `title=`.
    pub(crate) tooltip: Option<Content<'a>>,
    pub(crate) target: Source<'a>,
    pub(crate) metadata: InlineMetadata<'a>,
    pub(crate) macro_attributes: MacroAttributes<'a>,
    pub(crate) location: Location,
}

impl<'a> Icon<'a> {
    /// Construct an icon with no explicit alternative or hover text.
    #[cfg(all(test, feature = "asg"))]
    #[must_use]
    pub(crate) fn new(target: Source<'a>, location: Location) -> Self {
        Self {
            alt: None,
            tooltip: None,
            target,
            metadata: InlineMetadata::default(),
            macro_attributes: MacroAttributes::default(),
            location,
        }
    }

    /// Read scalar macro controls, such as size and link.
    ///
    /// This map excludes alt, tooltip, identity, roles, and options. Read those
    /// values through their dedicated fields or methods.
    #[must_use]
    pub(crate) fn attributes(&self) -> &ElementAttributes<'a> {
        &self.macro_attributes.attributes
    }

    /// Set an attribute without a dedicated field.
    ///
    /// # Errors
    /// Rejects `alt`, `title`, `id`, `role`/`roles`, and `opts`/`options`.
    /// Use prepared content, metadata, or option edits instead.
    #[cfg(all(test, feature = "asg"))]
    pub(crate) fn set_attribute(
        &mut self,
        name: Cow<'a, str>,
        value: AttributeValue<'a>,
    ) -> Result<(), ReservedAttribute> {
        self.macro_attributes.set(name, value, &["alt", "title"])
    }

    /// Read the macro's option names in their stored order.
    #[must_use]
    pub(crate) fn options(&self) -> &crate::TokenAssignment<'a> {
        &self.macro_attributes.options
    }

    /// Set prepared alternative content; absence selects the converter's fallback.
    #[cfg(all(test, feature = "asg"))]
    pub(crate) fn set_alt(&mut self, alt: Option<Content<'a>>) {
        self.alt = alt;
    }

    /// Transfer alternative content, leaving it absent.
    #[must_use]
    pub fn take_alt(&mut self) -> Option<Content<'a>> {
        self.alt.take()
    }

    /// Set prepared hover content, retaining absent versus explicitly empty values.
    #[cfg(all(test, feature = "asg"))]
    pub(crate) fn set_tooltip(&mut self, tooltip: Option<Content<'a>>) {
        self.tooltip = tooltip;
    }

    /// Replace the prepared target without resolving paths, fetching or registration.
    pub fn replace_target(&mut self, source: Source<'a>) -> Source<'a> {
        std::mem::replace(&mut self.target, source)
    }

    pub(in crate::model) fn has_metadata(&self) -> bool {
        !self.metadata.is_empty() || !self.macro_attributes.is_empty()
    }

    pub(in crate::model) fn metadata_view(&self) -> InlineMetadataView<'_, 'a> {
        InlineMetadataView {
            attributes: &self.macro_attributes.attributes,
            roles: &self.metadata.roles,
            options: &self.macro_attributes.options,
            id: &self.metadata.id,
        }
    }
}
