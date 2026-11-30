//! Media types for `AsciiDoc` documents (images, audio, video).

use std::borrow::Cow;
use std::fmt::Display;

use serde::{
    Serialize,
    ser::{SerializeMap, Serializer},
};

use crate::{Content, Error, SourceLocation};

use super::{
    attributes::{AttributeValue, ElementAttributes},
    location::{Location, Position},
    metadata::{
        BlockMetadata, InlineMetadata, InlineMetadataView, MacroAttributes, ReservedAttribute,
    },
    title::TitleSlot,
};

/// The source location for media content (images, audio, video).
///
/// `Source` is an **enum**, not a struct with a `path` field. Use pattern matching
/// to extract the underlying value:
///
/// # Accessing the Source
///
/// ```
/// # use acdc_parser::edit::Source;
/// # use std::path::PathBuf;
/// fn get_path_string(source: &Source) -> String {
///     match source {
///         Source::Path(path) => path.display().to_string(),
///         Source::Url(url) => url.to_string(),
///         Source::Name(name) => name.to_string(),
///     }
/// }
/// ```
///
/// Or use the `Display` implementation for simple string conversion:
///
/// ```
/// # use acdc_parser::edit::Source;
/// # let source = Source::name("example");
/// let source_str = source.to_string();
/// ```
///
/// # Variants
///
/// - `Path(PathBuf)` - Local filesystem path (e.g., `images/photo.png`)
/// - `Url(SourceUrl)` - Remote URL, retaining its original spelling for display
/// - `Name(Cow<str>)` - Simple identifier (e.g., icon names like `heart`, `github`)
#[derive(Clone, Debug, PartialEq)]
pub enum Source<'a> {
    /// A filesystem path (relative or absolute).
    Path(std::path::PathBuf),
    /// A URL (http, https, ftp, etc.).
    Url(SourceUrl<'a>),
    /// A simple name (used for icon names, menu targets, etc.).
    Name(Cow<'a, str>),
}

/// A parsed URL that preserves the author's original input for display.
///
/// The `url` crate normalizes URLs (e.g., `http://example.com` becomes
/// `http://example.com/`). This wrapper stores the original string so URLs
/// are displayed exactly as written.
///
/// See [issue #335](https://github.com/nlopes/acdc/issues/335).
#[derive(Clone, Debug)]
pub struct SourceUrl<'a> {
    url: url::Url,
    original: Cow<'a, str>,
}

impl<'a> SourceUrl<'a> {
    /// Create a new `SourceUrl` from a string, preserving the original for display.
    ///
    /// # Errors
    ///
    /// Returns an error if the input is not a valid URL.
    pub fn new(original: impl Into<Cow<'a, str>>) -> Result<Self, url::ParseError> {
        let original = original.into();
        let url = url::Url::parse(&original)?;
        Ok(Self { url, original })
    }

    pub(crate) fn original(&self) -> &str {
        &self.original
    }

    /// Get the underlying `url::Url`.
    #[must_use]
    pub fn url(&self) -> &url::Url {
        &self.url
    }
}

impl std::ops::Deref for SourceUrl<'_> {
    type Target = url::Url;
    fn deref(&self) -> &Self::Target {
        &self.url
    }
}

impl PartialEq for SourceUrl<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.url == other.url
    }
}

impl Display for SourceUrl<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.original)
    }
}

impl Source<'_> {
    /// Get the filename from the source.
    ///
    /// For paths, this returns the file name component. For URLs, it returns the last path
    /// segment. For names, it returns the name itself.
    #[must_use]
    pub fn file_name(&self) -> Option<&str> {
        match self {
            Source::Path(path) => path.file_name().and_then(|os_str| os_str.to_str()),
            Source::Url(url) => url
                .path_segments()
                .and_then(std::iter::Iterator::last)
                .filter(|s| !s.is_empty()),
            Source::Name(name) => Some(name),
        }
    }
}

impl<'a> From<SourceUrl<'a>> for Source<'a> {
    fn from(url: SourceUrl<'a>) -> Self {
        Source::Url(url)
    }
}

impl<'a> Source<'a> {
    /// A simple name, such as an icon name or a menu target, without
    /// classifying it as a path or URL.
    #[must_use]
    pub fn name(name: impl Into<Cow<'a, str>>) -> Self {
        Self::Name(name.into())
    }

    /// Construct a `Source` from a borrowed string, classifying it as either a
    /// URL or a filesystem path based on its scheme.
    ///
    /// # Errors
    /// Returns [`Error::Parse`] when `value` looks like a URL (starts with a
    /// recognized scheme) but fails URL parsing.
    pub fn from_str_borrowed(value: &'a str) -> Result<Self, Error> {
        // Try to parse as URL first
        if value.starts_with("http://")
            || value.starts_with("https://")
            || value.starts_with("ftp://")
            || value.starts_with("irc://")
            || value.starts_with("mailto:")
        {
            SourceUrl::new(value).map(Source::Url).map_err(|e| {
                Error::Parse(
                    Box::new(SourceLocation {
                        file: None,
                        location: crate::Location::point(Position::default()),
                    }),
                    format!("invalid URL: {e}"),
                )
            })
        } else if value.contains('/') || value.contains('\\') || value.contains('.') {
            // Contains path separators or dot (filename with extension)
            Ok(Source::Path(std::path::PathBuf::from(value)))
        } else {
            // Contains special characters or spaces - treat as a name
            Ok(Source::name(value))
        }
    }
}

impl Display for Source<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Source::Path(path) => write!(f, "{}", path.display()),
            Source::Url(url) => write!(f, "{url}"),
            Source::Name(name) => write!(f, "{name}"),
        }
    }
}

impl Serialize for Source<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut state = serializer.serialize_map(None)?;
        match self {
            Source::Path(path) => {
                state.serialize_entry("type", "path")?;
                state.serialize_entry("value", &path.display().to_string())?;
            }
            Source::Url(url) => {
                state.serialize_entry("type", "url")?;
                state.serialize_entry("value", &url.to_string())?;
            }
            Source::Name(name) => {
                state.serialize_entry("type", "name")?;
                state.serialize_entry("value", name)?;
            }
        }
        state.end()
    }
}

/// An `Audio` represents an audio block in a document.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Audio<'a> {
    pub(crate) title: TitleSlot<'a>,
    pub(crate) source: Source<'a>,
    pub(crate) metadata: BlockMetadata<'a>,
    pub(crate) location: Location,
}

impl<'a> Audio<'a> {
    /// Create a new audio with the given source and location.
    #[must_use]
    pub fn new(source: Source<'a>, location: Location) -> Self {
        Self {
            title: TitleSlot::default(),
            source,
            metadata: BlockMetadata::default(),
            location,
        }
    }

    /// Set the title.
    #[must_use]
    pub fn with_title(mut self, title: impl Into<Content<'a>>) -> Self {
        self.set_title(Some(title.into()));
        self
    }

    /// Attach metadata without interpreting the content.
    #[must_use]
    pub fn with_metadata(mut self, metadata: BlockMetadata<'a>) -> Self {
        self.metadata = metadata;
        self
    }

    /// The metadata, without the title or content.
    #[must_use]
    pub fn metadata(&self) -> &BlockMetadata<'a> {
        &self.metadata
    }

    /// Edit the metadata in place. Document registrations are not updated.
    pub fn metadata_mut(&mut self) -> &mut BlockMetadata<'a> {
        &mut self.metadata
    }
}

/// A `Video` represents a video block in a document.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Video<'a> {
    pub(crate) title: TitleSlot<'a>,
    pub(crate) source: Source<'a>,
    pub(crate) metadata: BlockMetadata<'a>,
    pub(crate) location: Location,
}

impl<'a> Video<'a> {
    /// Create a new video with the given source and location.
    #[must_use]
    pub fn new(source: Source<'a>, location: Location) -> Self {
        Self {
            title: TitleSlot::default(),
            source,
            metadata: BlockMetadata::default(),
            location,
        }
    }

    /// Set the title.
    #[must_use]
    pub fn with_title(mut self, title: impl Into<Content<'a>>) -> Self {
        self.set_title(Some(title.into()));
        self
    }

    /// Attach metadata without interpreting the content.
    #[must_use]
    pub fn with_metadata(mut self, metadata: BlockMetadata<'a>) -> Self {
        self.metadata = metadata;
        self
    }

    /// The metadata, without the title or content.
    #[must_use]
    pub fn metadata(&self) -> &BlockMetadata<'a> {
        &self.metadata
    }

    /// Edit the metadata in place. Document registrations are not updated.
    pub fn metadata_mut(&mut self) -> &mut BlockMetadata<'a> {
        &mut self.metadata
    }
}

/// A block image with an optional caption title.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Image<'a> {
    /// Explicit alternative content. `None` selects the filename fallback.
    pub(crate) alt: Option<Content<'a>>,
    /// The block caption title, independent of alternative text.
    pub(crate) title: TitleSlot<'a>,
    pub(crate) source: Source<'a>,
    pub(crate) metadata: BlockMetadata<'a>,
    pub(crate) location: Location,
}

impl<'a> Image<'a> {
    /// Explicit alternative content. `None` selects the filename fallback.
    #[must_use]
    pub fn alt(&self) -> Option<&Content<'a>> {
        self.alt.as_ref()
    }

    /// Create a new image with the given source and location.
    #[must_use]
    pub fn new(source: Source<'a>, location: Location) -> Self {
        Self {
            title: TitleSlot::default(),
            alt: None,
            source,
            metadata: BlockMetadata::default(),
            location,
        }
    }

    /// Set the title.
    #[must_use]
    pub fn with_title(mut self, title: impl Into<Content<'a>>) -> Self {
        self.set_title(Some(title.into()));
        self
    }

    /// Replace metadata without shadowing dedicated fields.
    ///
    /// # Errors
    /// Rejects scalar attributes for dedicated metadata, title, or alt fields.
    pub fn with_metadata(
        mut self,
        metadata: BlockMetadata<'a>,
    ) -> Result<Self, crate::ReservedAttribute> {
        self.set_metadata(metadata)?;
        Ok(self)
    }

    /// Replace metadata without shadowing the alternative text or other dedicated
    /// fields.
    ///
    /// Images have no `metadata_mut()`: a block image keeps its alternative text in
    /// a dedicated field, so an `alt` attribute is checked here instead of by
    /// [`BlockMetadata`] itself.
    ///
    /// # Errors
    /// Rejects an `alt` attribute and the names [`BlockMetadata::set_attribute`]
    /// rejects, leaving the image unchanged.
    pub fn set_metadata(&mut self, metadata: BlockMetadata<'a>) -> Result<(), ReservedAttribute> {
        metadata.validate_attributes(&["alt"])?;
        self.metadata = metadata;
        Ok(())
    }

    /// The metadata, without the title or content.
    #[must_use]
    pub fn metadata(&self) -> &BlockMetadata<'a> {
        &self.metadata
    }

    /// Remove metadata without changing the target or prepared content.
    #[must_use]
    pub fn take_metadata(&mut self) -> BlockMetadata<'a> {
        std::mem::take(&mut self.metadata)
    }

    /// Replace explicit alternative content. `None` selects the filename fallback.
    pub fn set_alt(&mut self, alt: Option<Content<'a>>) {
        self.alt = alt;
    }

    /// Remove and return explicit alternative content without realizing its fallback.
    #[must_use]
    pub fn take_alt(&mut self) -> Option<Content<'a>> {
        self.alt.take()
    }
}

macro_rules! block_media_edits {
    ($($name:ident),+ $(,)?) => {
        $(
            impl<'a> $name<'a> {
                /// The title, which may be explicitly empty.
                #[must_use]
                pub fn title(&self) -> Option<&Content<'a>> {
                    self.title.as_content()
                }

                /// The media source.
                #[must_use]
                pub fn source(&self) -> &Source<'a> {
                    &self.source
                }

                /// The source span.
                #[must_use]
                pub fn location(&self) -> &Location {
                    &self.location
                }

                /// Replace prepared title content without rebuilding captions or registrations.
                pub fn set_title(&mut self, title: Option<Content<'a>>) {
                    self.title = TitleSlot::from(title);
                }

                /// Remove the title, leaving it absent.
                #[must_use]
                pub fn take_title(&mut self) -> Option<Content<'a>> {
                    std::mem::take(&mut self.title).into_content()
                }

                /// Replace the complete target and return its previous prepared value.
                ///
                /// Does not resolve paths, split playlists or update document registrations.
                pub fn replace_source(&mut self, source: Source<'a>) -> Source<'a> {
                    std::mem::replace(&mut self.source, source)
                }

                /// Replace the media span without relocating content or metadata.
                pub fn set_location(&mut self, location: Location) {
                    self.location = location;
                }
            }
        )+
    };
}

block_media_edits!(Audio, Video, Image);

/// An inline image with distinct alternative text and hover text.
///
/// ```compile_fail,E0616
/// use acdc_parser::{Location, edit::{InlineImage, Source}};
/// let mut node = InlineImage::new(Source::Name("target"), Location::default());
/// node.alt = None;
/// ```
///
/// ```compile_fail,E0624
/// use acdc_parser::{Location, edit::{InlineImage, Source}};
/// let node = InlineImage::new(Source::Name("target"), Location::default());
/// let _ = node.attributes();
/// ```
///
/// ```compile_fail,E0599
/// use acdc_parser::{Location, edit::{InlineImage, Source}};
/// let mut node = InlineImage::new(Source::Name("target"), Location::default());
/// node.options_mut().push("first");
/// ```
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct InlineImage<'a> {
    /// Explicit alternative text. `None` selects the converter's filename fallback.
    pub(crate) alt: Option<Content<'a>>,
    /// Hover text supplied by the inline macro's `title=` attribute.
    pub(crate) tooltip: Option<Content<'a>>,
    pub(crate) source: Source<'a>,
    pub(crate) metadata: InlineMetadata<'a>,
    pub(crate) macro_attributes: MacroAttributes<'a>,
    pub(crate) location: Location,
}

impl<'a> InlineImage<'a> {
    /// The image source.
    #[must_use]
    pub fn source(&self) -> &Source<'a> {
        &self.source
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

    /// Construct an image with no explicit alternative or hover text.
    #[must_use]
    pub fn new(source: Source<'a>, location: Location) -> Self {
        Self {
            alt: None,
            tooltip: None,
            source,
            metadata: InlineMetadata::default(),
            macro_attributes: MacroAttributes::default(),
            location,
        }
    }

    /// Read scalar macro controls, such as width and link.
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
    pub fn replace_source(&mut self, source: Source<'a>) -> Source<'a> {
        std::mem::replace(&mut self.source, source)
    }

    /// Replace the node span, keeping the separate ID and content locations.
    pub fn set_location(&mut self, location: Location) {
        self.location = location;
    }

    pub(super) fn has_metadata(&self) -> bool {
        !self.metadata.is_empty() || !self.macro_attributes.is_empty()
    }

    pub(super) fn metadata_view(&self) -> InlineMetadataView<'_, 'a> {
        InlineMetadataView {
            attributes: &self.macro_attributes.attributes,
            roles: &self.metadata.roles,
            options: &self.macro_attributes.options,
            id: &self.metadata.id,
        }
    }
}

impl Serialize for Audio<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut state = serializer.serialize_map(None)?;
        state.serialize_entry("name", "audio")?;
        state.serialize_entry("type", "block")?;
        state.serialize_entry("form", "macro")?;
        if !self.metadata.is_empty_for_serialization() {
            state.serialize_entry("metadata", &self.metadata)?;
        }
        if self.title.is_present() {
            state.serialize_entry("title", &self.title)?;
        }
        state.serialize_entry("source", &self.source)?;
        state.serialize_entry("location", &self.location)?;
        state.end()
    }
}

impl Serialize for Image<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        self.metadata
            .validate_attributes(&["alt"])
            .map_err(serde::ser::Error::custom)?;
        let mut state = serializer.serialize_map(None)?;
        state.serialize_entry("name", "image")?;
        state.serialize_entry("type", "block")?;
        state.serialize_entry("form", "macro")?;
        if !self.metadata.is_empty_for_serialization() {
            state.serialize_entry("metadata", &self.metadata)?;
        }
        if self.title.is_present() {
            state.serialize_entry("title", &self.title)?;
        }
        if let Some(alt) = &self.alt {
            state.serialize_entry("alt", alt)?;
        }
        state.serialize_entry("source", &self.source)?;
        state.serialize_entry("location", &self.location)?;
        state.end()
    }
}

impl Serialize for Video<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut state = serializer.serialize_map(None)?;
        state.serialize_entry("name", "video")?;
        state.serialize_entry("type", "block")?;
        state.serialize_entry("form", "macro")?;
        if !self.metadata.is_empty_for_serialization() {
            state.serialize_entry("metadata", &self.metadata)?;
        }
        if self.title.is_present() {
            state.serialize_entry("title", &self.title)?;
        }
        state.serialize_entry("source", &self.source)?;
        state.serialize_entry("location", &self.location)?;
        state.end()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_display_preserves_trailing_slash() -> Result<(), Error> {
        // Issue #335: URLs with trailing slashes should preserve them
        let source = Source::from_str_borrowed("http://example.com/")?;
        assert_eq!(source.to_string(), "http://example.com/");
        Ok(())
    }

    #[test]
    fn source_display_no_trailing_slash_when_absent() -> Result<(), Error> {
        // Domain-only URL without trailing slash should not gain one
        let source = Source::from_str_borrowed("http://example.com")?;
        assert_eq!(source.to_string(), "http://example.com");
        Ok(())
    }

    #[test]
    fn source_display_preserves_path_trailing_slash() -> Result<(), Error> {
        let source = Source::from_str_borrowed("http://example.com/foo/")?;
        assert_eq!(source.to_string(), "http://example.com/foo/");
        Ok(())
    }

    #[test]
    fn source_display_preserves_path_without_trailing_slash() -> Result<(), Error> {
        let source = Source::from_str_borrowed("http://example.com/foo")?;
        assert_eq!(source.to_string(), "http://example.com/foo");
        Ok(())
    }

    #[test]
    fn source_display_preserves_query_without_path() -> Result<(), Error> {
        // Original URL preserved exactly, even without explicit path before query
        let source = Source::from_str_borrowed("https://example.com?a=1&b=2")?;
        assert_eq!(source.to_string(), "https://example.com?a=1&b=2");
        Ok(())
    }

    #[test]
    fn source_display_preserves_trailing_slash_with_query() -> Result<(), Error> {
        let source = Source::from_str_borrowed("https://example.com/?a=1&b=2")?;
        assert_eq!(source.to_string(), "https://example.com/?a=1&b=2");
        Ok(())
    }
}
