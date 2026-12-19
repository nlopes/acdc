//! Media types for `AsciiDoc` documents (images, audio, video).

use std::{borrow::Cow, fmt::Display, ops::Range};

use serde::{
    Serialize,
    ser::{SerializeMap, Serializer},
};

use crate::{Content, Error, SourceLocation};

#[cfg(test)]
use super::{attributes::AttributeValue, metadata::ReservedAttribute};
use super::{
    attributes::ElementAttributes,
    location::{Location, Position},
    metadata::{BlockMetadata, InlineMetadata, InlineMetadataView, MacroAttributes},
    title::TitleSlot,
};

/// The source location for media content (images, audio, video).
///
/// `Source` is an **enum**, not a struct with a `path` field. Match on its
/// variants to extract the underlying value, or use its `Display`
/// implementation for simple string conversion.
///
/// # Variants
///
/// - `Path(PathBuf)` - Local filesystem path (e.g., `images/photo.png`)
/// - `Url(SourceUrl)` - Remote URL, retaining its original spelling for display
/// - `Name(Cow<str>)` - Simple identifier (e.g., icon names like `heart`, `github`)
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Source<'a> {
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
pub(crate) struct SourceUrl<'a> {
    original: Cow<'a, str>,
    // Most authored URLs are already canonical. Keep a second spelling
    // only when URL parsing changed it. The range indexes the canonical form.
    normalized: Option<Box<str>>,
    file_name: Range<usize>,
}

impl<'a> SourceUrl<'a> {
    /// Create a new `SourceUrl` from a string, preserving the original for display.
    ///
    /// # Errors
    ///
    /// Returns an error if the input is not a valid URL.
    pub(crate) fn new(original: impl Into<Cow<'a, str>>) -> Result<Self, Error> {
        let original = original.into();
        let url = url::Url::parse(&original).map_err(|error| {
            Error(crate::error::Detail::InvalidUrl(
                Box::new(SourceLocation::at_position(None, Position::default())),
                error,
            ))
        })?;
        let end = url[..url::Position::AfterPath].len();
        let name = url
            .path_segments()
            .and_then(|mut segments| segments.next_back())
            .unwrap_or_default();
        let file_name = end - name.len()..end;
        let normalized = (url.as_str() != original).then(|| String::from(url).into_boxed_str());
        Ok(Self {
            original,
            normalized,
            file_name,
        })
    }

    // An autolink row borrows the exact canonical spelling and keeps
    // the length of the last path segment. A query, fragment, or different
    // normalized spelling requires the full URL.
    pub(crate) fn file_suffix_len(&self) -> Option<u16> {
        (self.normalized.is_none() && self.file_name.end == self.original.len())
            .then(|| u16::try_from(self.file_name.len()).ok())
            .flatten()
    }

    pub(crate) fn from_canonical(original: &'a str, suffix: u16) -> Self {
        Self {
            original: Cow::Borrowed(original),
            normalized: None,
            file_name: original.len() - usize::from(suffix)..original.len(),
        }
    }

    fn canonical(&self) -> &str {
        self.normalized.as_deref().unwrap_or(&self.original)
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.original
    }
}

impl PartialEq for SourceUrl<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.canonical() == other.canonical()
    }
}

impl Display for SourceUrl<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.original)
    }
}

impl Source<'_> {
    pub(crate) fn is_data_uri(target: &str) -> bool {
        target
            .get(..5)
            .is_some_and(|scheme| scheme.eq_ignore_ascii_case("data:"))
    }

    /// Get the filename from the source.
    ///
    /// For paths, this returns the file name component. For URLs, it returns the last path
    /// segment. For names, it returns the name itself.
    #[must_use]
    pub(crate) fn file_name(&self) -> Option<&str> {
        match self {
            Source::Path(path) => path.file_name().and_then(|os_str| os_str.to_str()),
            Source::Url(url) => url
                .canonical()
                .get(url.file_name.clone())
                .filter(|name| !name.is_empty()),
            Source::Name(name) => Some(name),
        }
    }
}

impl<'a> Source<'a> {
    /// A simple name, such as an icon name or a menu target, without
    /// classifying it as a path or URL.
    #[must_use]
    pub(crate) fn name(name: impl Into<Cow<'a, str>>) -> Self {
        Self::Name(name.into())
    }

    /// Construct a `Source` from a borrowed string, classifying it as either a
    /// URL or a filesystem path based on its scheme.
    ///
    /// # Errors
    /// Returns [`crate::ErrorKind::Syntax`] when `value` looks like a URL (starts with a
    /// recognized scheme) but fails URL parsing.
    pub(crate) fn from_str_borrowed(value: &'a str) -> Result<Self, Error> {
        // Try to parse as URL first
        if value.starts_with("http://")
            || value.starts_with("https://")
            || value.starts_with("ftp://")
            || value.starts_with("irc://")
            || value.starts_with("mailto:")
            || Self::is_data_uri(value)
        {
            SourceUrl::new(value).map(Source::Url)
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
                state.serialize_entry("value", url.as_str())?;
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
pub(crate) struct Audio<'a> {
    pub(crate) title: TitleSlot<'a>,
    pub(crate) source: Source<'a>,
    pub(crate) metadata: BlockMetadata<'a>,
    pub(crate) location: Location,
}

#[cfg(test)]
impl<'a> Audio<'a> {
    /// Create a new audio with the given source and location.
    #[must_use]
    pub(crate) fn new(source: Source<'a>, location: Location) -> Self {
        Self {
            title: TitleSlot::default(),
            source,
            metadata: BlockMetadata::default(),
            location,
        }
    }
}

/// A `Video` represents a video block in a document.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub(crate) struct Video<'a> {
    pub(crate) title: TitleSlot<'a>,
    pub(crate) source: Source<'a>,
    pub(crate) metadata: BlockMetadata<'a>,
    pub(crate) location: Location,
}

#[cfg(all(test, feature = "asg"))]
impl<'a> Video<'a> {
    /// Create a new video with the given source and location.
    #[must_use]
    pub(crate) fn new(source: Source<'a>, location: Location) -> Self {
        Self {
            title: TitleSlot::default(),
            source,
            metadata: BlockMetadata::default(),
            location,
        }
    }
}

/// A block image with an optional caption title.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub(crate) struct Image<'a> {
    /// Explicit alternative content. `None` selects the filename fallback.
    pub(crate) alt: Option<Content<'a>>,
    /// The block caption title, independent of alternative text.
    pub(crate) title: TitleSlot<'a>,
    pub(crate) source: Source<'a>,
    pub(crate) metadata: BlockMetadata<'a>,
    pub(crate) location: Location,
}

#[cfg(test)]
impl<'a> Image<'a> {
    /// Create a new image with the given source and location.
    #[must_use]
    pub(crate) fn new(source: Source<'a>, location: Location) -> Self {
        Self {
            title: TitleSlot::default(),
            alt: None,
            source,
            metadata: BlockMetadata::default(),
            location,
        }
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
    pub(crate) fn set_metadata(
        &mut self,
        metadata: BlockMetadata<'a>,
    ) -> Result<(), ReservedAttribute> {
        metadata.validate_attributes(&["alt"])?;
        self.metadata = metadata;
        Ok(())
    }

    /// Remove metadata without changing the target or prepared content.
    #[must_use]
    pub(crate) fn take_metadata(&mut self) -> BlockMetadata<'a> {
        std::mem::take(&mut self.metadata)
    }

    /// Replace prepared title content without rebuilding captions or registrations.
    pub(crate) fn set_title(&mut self, title: Option<Content<'a>>) {
        self.title = TitleSlot::from(title);
    }
}

/// An inline image with distinct alternative text and hover text.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub(crate) struct InlineImage<'a> {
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
    /// Construct an image with no explicit alternative or hover text.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn new(source: Source<'a>, location: Location) -> Self {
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
    pub(crate) fn attributes(&self) -> &ElementAttributes<'a> {
        &self.macro_attributes.attributes
    }

    /// Set an attribute without a dedicated field.
    ///
    /// # Errors
    /// Rejects `alt`, `title`, `id`, `role`/`roles`, and `opts`/`options`.
    /// Use prepared content, metadata, or option edits instead.
    #[cfg(test)]
    pub(crate) fn set_attribute(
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
    #[cfg(test)]
    pub(crate) fn remove_attribute(
        &mut self,
        name: &str,
    ) -> Result<Option<AttributeValue<'a>>, ReservedAttribute> {
        self.macro_attributes.remove(name, &["alt", "title"])
    }

    /// Read the macro's option names in their stored order.
    #[must_use]
    pub(crate) fn options(&self) -> &crate::TokenAssignment<'a> {
        &self.macro_attributes.options
    }

    /// Append a prepared option name without interpreting or splitting it.
    #[cfg(test)]
    pub(crate) fn push_option(&mut self, option: impl Into<Cow<'a, str>>) {
        let option = option.into();
        self.macro_attributes.options.push(option);
    }

    /// Set prepared alternative content; absence selects the converter's fallback.
    #[cfg(all(test, feature = "asg"))]
    pub(crate) fn set_alt(&mut self, alt: Option<Content<'a>>) {
        self.alt = alt;
    }

    /// Set prepared hover content, retaining absent versus explicitly empty values.
    #[cfg(all(test, feature = "asg"))]
    pub(crate) fn set_tooltip(&mut self, tooltip: Option<Content<'a>>) {
        self.tooltip = tooltip;
    }

    pub(super) fn has_metadata(&self) -> bool {
        !self.metadata.is_empty() || !self.macro_attributes.is_empty()
    }

    pub(super) fn metadata_view(&self) -> InlineMetadataView<'_, 'a> {
        InlineMetadataView {
            attributes: &self.macro_attributes.attributes,
            roles: &self.metadata.roles,
            options: &self.macro_attributes.options,
            id: self.metadata.id.as_deref(),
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
