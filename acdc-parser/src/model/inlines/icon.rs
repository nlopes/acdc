use crate::{
    AttributeValue, Content, ElementAttributes, InlineMetadata, Location, ReservedAttribute,
    Source,
    model::metadata::{InlineMetadataView, MacroAttributes},
};
use std::borrow::Cow;

/// An inline icon with independent content, identity, and macro controls.
///
/// ```compile_fail,E0616
/// use acdc_parser::{Location, edit::{Icon, Source}};
/// let mut node = Icon::new(Source::Name("target"), Location::default());
/// node.alt = None;
/// ```
///
/// ```compile_fail,E0624
/// use acdc_parser::{Location, edit::{Icon, Source}};
/// let node = Icon::new(Source::Name("target"), Location::default());
/// let _ = node.attributes();
/// ```
///
/// ```compile_fail,E0599
/// use acdc_parser::{Location, edit::{Icon, Source}};
/// let mut node = Icon::new(Source::Name("target"), Location::default());
/// node.options_mut().push("first");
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
    /// The icon name or image source.
    #[must_use]
    pub fn target(&self) -> &Source<'a> {
        &self.target
    }

    /// Alternative content, if set.
    #[must_use]
    pub fn alt(&self) -> Option<&Content<'a>> {
        self.alt.as_ref()
    }

    /// Hover content, if set.
    #[must_use]
    pub fn tooltip(&self) -> Option<&Content<'a>> {
        self.tooltip.as_ref()
    }

    /// The source span.
    #[must_use]
    pub fn location(&self) -> &Location {
        &self.location
    }

    /// Construct an icon with no explicit alternative or hover text.
    #[must_use]
    pub fn new(target: Source<'a>, location: Location) -> Self {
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
    pub fn attributes(&self) -> &ElementAttributes<'a> {
        &self.macro_attributes.attributes
    }

    /// Set an attribute without a dedicated field.
    ///
    /// # Errors
    /// Rejects `alt`, `title`, `id`, `role`/`roles`, and `opts`/`options`.
    /// Use prepared content, metadata, or option edits instead.
    pub fn set_attribute(
        &mut self,
        name: Cow<'a, str>,
        value: AttributeValue<'a>,
    ) -> Result<(), ReservedAttribute> {
        self.macro_attributes.set(name, value, &["alt", "title"])
    }

    /// Remove an attribute without a dedicated field and return its previous value.
    ///
    /// # Errors
    /// Rejects the dedicated names listed by [`Self::set_attribute`].
    pub fn remove_attribute(
        &mut self,
        name: &str,
    ) -> Result<Option<AttributeValue<'a>>, ReservedAttribute> {
        self.macro_attributes.remove(name, &["alt", "title"])
    }

    /// Read the macro's option names in their stored order.
    #[must_use]
    pub fn options(&self) -> &crate::TokenAssignment<'a> {
        &self.macro_attributes.options
    }

    /// Replace scalar controls after validating the complete map.
    ///
    /// # Errors
    /// Rejects dedicated content, identity, role and option names, including aliases.
    /// On error, this node stays unchanged.
    pub fn set_attributes(
        &mut self,
        attributes: ElementAttributes<'a>,
    ) -> Result<(), ReservedAttribute> {
        self.macro_attributes.replace(attributes, &["alt", "title"])
    }

    /// Transfer scalar controls, leaving none.
    #[must_use]
    pub fn take_attributes(&mut self) -> ElementAttributes<'a> {
        std::mem::take(&mut self.macro_attributes.attributes)
    }

    /// Replace prepared options, retaining presence, order and source lifetimes.
    /// An empty vector is an explicit assignment; the default value is absent.
    pub fn replace_options(
        &mut self,
        options: impl Into<crate::TokenAssignment<'a>>,
    ) -> crate::TokenAssignment<'a> {
        std::mem::replace(&mut self.macro_attributes.options, options.into())
    }

    /// Transfer the option assignment, leaving it absent.
    pub fn take_options(&mut self) -> crate::TokenAssignment<'a> {
        std::mem::take(&mut self.macro_attributes.options)
    }

    /// Append a prepared option name without interpreting or splitting it.
    pub fn push_option(&mut self, option: impl Into<Cow<'a, str>>) {
        let option = option.into();
        self.macro_attributes.options.push(option);
    }

    /// The metadata, without the title or content.
    #[must_use]
    pub fn metadata(&self) -> &InlineMetadata<'a> {
        &self.metadata
    }

    /// Edit identity and roles in place without registering them in a document.
    pub fn metadata_mut(&mut self) -> &mut InlineMetadata<'a> {
        &mut self.metadata
    }

    /// Set prepared alternative content; absence selects the converter's fallback.
    pub fn set_alt(&mut self, alt: Option<Content<'a>>) {
        self.alt = alt;
    }

    /// Transfer alternative content, leaving it absent.
    #[must_use]
    pub fn take_alt(&mut self) -> Option<Content<'a>> {
        self.alt.take()
    }

    /// Set prepared hover content, retaining absent versus explicitly empty values.
    pub fn set_tooltip(&mut self, tooltip: Option<Content<'a>>) {
        self.tooltip = tooltip;
    }

    /// Transfer hover content, leaving it absent.
    #[must_use]
    pub fn take_tooltip(&mut self) -> Option<Content<'a>> {
        self.tooltip.take()
    }

    /// Replace the prepared target without resolving paths, fetching or registration.
    pub fn replace_target(&mut self, source: Source<'a>) -> Source<'a> {
        std::mem::replace(&mut self.target, source)
    }

    /// Replace the node span, keeping the separate ID and content locations.
    pub fn set_location(&mut self, location: Location) {
        self.location = location;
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
