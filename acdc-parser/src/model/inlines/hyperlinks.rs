#[cfg(all(test, feature = "asg"))]
use crate::{AttributeValue, model::metadata::ReservedAttribute};
use crate::{
    Content, ElementAttributes, InlineMetadata, Location, Source,
    model::metadata::{InlineMetadataView, MacroAttributes},
};
use std::borrow::Cow;

/// An explicit link with optional label content.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub(crate) struct Link<'a> {
    /// Hover content supplied by `title=`.
    pub(crate) tooltip: Option<Content<'a>>,
    pub(crate) text: Content<'a>,
    pub(crate) target: Source<'a>,
    pub(crate) metadata: InlineMetadata<'a>,
    pub(crate) macro_attributes: MacroAttributes<'a>,
    pub(crate) location: Location,
    pub(crate) hide_uri_scheme: bool,
}

#[cfg(all(test, feature = "asg"))]
impl<'a> Link<'a> {
    /// Construct an explicit link with automatic display text.
    #[must_use]
    pub(crate) fn new(target: Source<'a>, location: Location) -> Self {
        Self {
            text: Vec::new().into(),
            tooltip: None,
            target,
            metadata: InlineMetadata::default(),
            macro_attributes: MacroAttributes::default(),
            location,
            hide_uri_scheme: false,
        }
    }
}

impl Link<'_> {
    /// Whether fallback display text omits the target's URI scheme.
    #[must_use]
    pub(crate) fn hides_uri_scheme(&self) -> bool {
        self.hide_uri_scheme
    }
}

/// A URL macro with optional label content.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub(crate) struct UrlMacro<'a> {
    /// Hover content supplied by `title=`.
    pub(crate) tooltip: Option<Content<'a>>,
    pub(crate) text: Content<'a>,
    pub(crate) target: Source<'a>,
    pub(crate) metadata: InlineMetadata<'a>,
    pub(crate) macro_attributes: MacroAttributes<'a>,
    pub(crate) location: Location,
    pub(crate) hide_uri_scheme: bool,
}

impl UrlMacro<'_> {
    /// Whether fallback display text omits the target's URI scheme.
    #[must_use]
    pub(crate) fn hides_uri_scheme(&self) -> bool {
        self.hide_uri_scheme
    }
}

/// An email link with optional positional query values.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub(crate) struct Mailto<'a> {
    /// Hover content supplied by `title=`.
    pub(crate) tooltip: Option<Content<'a>>,
    pub(crate) text: Content<'a>,
    pub(crate) target: Source<'a>,
    /// The second positional argument, before URI encoding.
    pub(crate) subject: Option<Cow<'a, str>>,
    /// The third positional argument, before URI encoding.
    pub(crate) body: Option<Cow<'a, str>>,
    pub(crate) metadata: InlineMetadata<'a>,
    pub(crate) macro_attributes: MacroAttributes<'a>,
    pub(crate) location: Location,
}

/// Implement the controls every hyperlink owner shares, followed by the
/// owner's own `{ ... }` methods.
macro_rules! hyperlink_controls {
    ($($owner:ident { $($methods:tt)* })+) => {
        $(
            impl<'a> $owner<'a> {
                /// Scalar controls and accepted extensions, excluding identity, roles,
                /// options, and tooltip.
                #[must_use]
                pub(crate) fn attributes(&self) -> &ElementAttributes<'a> {
                    &self.macro_attributes.attributes
                }

                /// Option tokens in their retained order.
                #[must_use]
                pub(crate) fn options(&self) -> &crate::TokenAssignment<'a> {
                    &self.macro_attributes.options
                }

                pub(in crate::model) fn metadata_view(&self) -> InlineMetadataView<'_, 'a> {
                    InlineMetadataView {
                        attributes: &self.macro_attributes.attributes,
                        roles: &self.metadata.roles,
                        options: &self.macro_attributes.options,
                        id: self.metadata.id.as_deref(),
                    }
                }

                $($methods)*
            }
        )+
    };
}

hyperlink_controls! {
    Link {
        /// Set a scalar control or extension attribute.
        ///
        /// # Errors
        /// Rejects `title`, `id`, `role`/`roles`, and `opts`/`options`.
        /// Use prepared tooltip, metadata, or option edits instead.
        #[cfg(all(test, feature = "asg"))]
        pub(crate) fn set_attribute(
            &mut self,
            name: Cow<'a, str>,
            value: AttributeValue<'a>,
        ) -> Result<(), ReservedAttribute> {
            self.macro_attributes.set(name, value, &["title"])
        }
    }
    UrlMacro {}
    Mailto {}
}
