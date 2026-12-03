use crate::{
    AttributeValue, Content, ElementAttributes, InlineMetadata, Location, ReservedAttribute,
    Source,
    model::metadata::{InlineMetadataView, MacroAttributes},
};
use std::borrow::Cow;

/// An explicit link with optional label content.
///
/// ```compile_fail,E0616
/// use acdc_parser::{Location, edit::{Link, Source}};
/// let mut link = Link::new(Source::Name("target".into()), Location::default());
/// link.text = Vec::new();
/// ```
///
/// ```compile_fail,E0599
/// use acdc_parser::{Location, edit::{Link, Source}};
/// let mut link = Link::new(Source::Name("target".into()), Location::default());
/// link.options_mut().push("first");
/// ```
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Link<'a> {
    /// Hover content supplied by `title=`.
    pub(crate) tooltip: Option<Content<'a>>,
    pub(crate) text: Content<'a>,
    pub(crate) target: Source<'a>,
    pub(crate) metadata: InlineMetadata<'a>,
    pub(crate) macro_attributes: MacroAttributes<'a>,
    pub(crate) location: Location,
    pub(crate) hide_uri_scheme: bool,
}

impl<'a> Link<'a> {
    /// Construct an explicit link with automatic display text.
    #[must_use]
    pub fn new(target: Source<'a>, location: Location) -> Self {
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

    /// Sets the link text as inline nodes.
    #[must_use]
    pub fn with_text(mut self, text: impl Into<Content<'a>>) -> Self {
        self.text = text.into();
        self
    }

    /// Whether fallback display text omits the target's URI scheme.
    #[must_use]
    pub(crate) fn hides_uri_scheme(&self) -> bool {
        self.hide_uri_scheme
    }
}

/// A URL macro with optional label content.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct UrlMacro<'a> {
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
///
/// ```compile_fail,E0616
/// use acdc_parser::{Location, edit::{Mailto, Source}};
/// let mut mail = Mailto::new(Source::Name("reader@example.org".into()), Location::default());
/// mail.subject = Some("Subject");
/// ```
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Mailto<'a> {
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

impl<'a> Mailto<'a> {
    /// Construct an email link without a subject or body.
    #[must_use]
    pub fn new(target: Source<'a>, location: Location) -> Self {
        Self {
            text: Vec::new().into(),
            tooltip: None,
            target,
            location,
            subject: None,
            body: None,
            metadata: InlineMetadata::default(),
            macro_attributes: MacroAttributes::default(),
        }
    }
}

/// Implement the controls every hyperlink owner shares, followed by the
/// owner's own `{ ... }` methods.
macro_rules! hyperlink_controls {
    ($($owner:ident { $($methods:tt)* })+) => {
        $(
            impl<'a> $owner<'a> {
                /// Edit the label in place without parsing or updating registrations.
                pub fn text_mut(&mut self) -> &mut Content<'a> {
                    &mut self.text
                }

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
                        id: &self.metadata.id,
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
        pub fn set_attribute(
            &mut self,
            name: Cow<'a, str>,
            value: AttributeValue<'a>,
        ) -> Result<(), ReservedAttribute> {
            self.macro_attributes.set(name, value, &["title"])
        }

        /// Replace prepared options, retaining presence, order and source lifetimes.
        /// An empty vector is an explicit assignment; the default value is absent.
        pub fn replace_options(
            &mut self,
            options: impl Into<crate::TokenAssignment<'a>>,
        ) -> crate::TokenAssignment<'a> {
            std::mem::replace(&mut self.macro_attributes.options, options.into())
        }

        /// Edit identity and roles in place without registering them in a document.
        pub fn metadata_mut(&mut self) -> &mut InlineMetadata<'a> {
            &mut self.metadata
        }
    }
    UrlMacro {}
    Mailto {}
}

impl<'a> Mailto<'a> {
    /// Set the subject without URI encoding or changing named controls,
    /// returning the previous value like [`Option::replace`].
    pub fn replace_subject(&mut self, subject: impl Into<Cow<'a, str>>) -> Option<Cow<'a, str>> {
        self.subject.replace(subject.into())
    }

    /// Remove the subject, leaving it absent.
    pub fn take_subject(&mut self) -> Option<Cow<'a, str>> {
        self.subject.take()
    }

    /// Set the body without URI encoding or changing named controls,
    /// returning the previous value like [`Option::replace`].
    pub fn replace_body(&mut self, body: impl Into<Cow<'a, str>>) -> Option<Cow<'a, str>> {
        self.body.replace(body.into())
    }

    /// Remove the body, leaving it absent.
    pub fn take_body(&mut self) -> Option<Cow<'a, str>> {
        self.body.take()
    }
}
