use std::{borrow::Cow, ffi::OsStr, path::Path};

use acdc_parser::{
    Position, SourceLocation,
    ast::{
        AttributeValueRef, AttributesRef, ContentRef, ImageRef, LocationRef, TokensRef, VideoRef,
    },
};

use crate::Error;

/// URL schemes the parser recognizes when it classifies an image target.
const URL_PREFIXES: [&str; 5] = ["http://", "https://", "ftp://", "irc://", "mailto:"];

/// What a block image renders: an image block, or the poster a video shows in its place.
pub(crate) struct BlockImage<'i> {
    /// The target as written, before `imagesdir` resolution.
    pub(crate) target: Cow<'i, str>,
    /// Explicit alternative content, written when the image is missing.
    pub(crate) alt: Option<ContentRef<'i>>,
    /// Explicit alt text, the target's filename or "image" for a data URI.
    pub(crate) alt_text: String,
    /// Sizing, alignment and role values.
    pub(crate) attributes: AttributesRef<'i>,
    pub(crate) options: TokensRef<'i>,
    pub(crate) link: Option<&'i str>,
    pub(crate) location: LocationRef<'i>,
    pub(crate) title: Option<ContentRef<'i>>,
    pub(crate) caption: BlockImageCaption,
}

/// How a block image labels its title.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BlockImageCaption {
    /// A figure caption, numbered or custom from the image's own settings.
    Figure,
    /// The title alone.
    TitleOnly,
}

impl<'i> BlockImage<'i> {
    pub(crate) fn from_image(image: ImageRef<'i>) -> Self {
        let attributes = image.metadata().attributes();
        Self {
            target: crate::image_source(image.source()),
            alt: image.alt(),
            alt_text: crate::image_alt(image.source(), image.alt()),
            attributes,
            options: image.metadata().options(),
            link: attributes.get("link").and_then(AttributeValueRef::as_str),
            location: image.location(),
            title: image.metadata().title(),
            caption: BlockImageCaption::Figure,
        }
    }

    /// A video's poster image, linked to `link`.
    ///
    /// The poster keeps the video's title, sizing, alignment, roles and options.
    /// Its alternative text comes from the poster's filename, because a video's
    /// `alt` is an extension value rather than image alternative content. Its
    /// caption is the title alone.
    ///
    /// # Errors
    /// Returns [`Error::Parser`] when `poster` starts with a URL scheme but is not
    /// a valid URL.
    pub(crate) fn poster(
        video: VideoRef<'i>,
        poster: &'i str,
        link: &'i str,
    ) -> Result<Self, Error> {
        Ok(Self {
            target: Cow::Borrowed(poster),
            alt: None,
            alt_text: if crate::is_data_uri(poster) {
                "image".to_owned()
            } else {
                target_file_name(poster)?
                    .as_deref()
                    .and_then(|name| Path::new(name).file_stem())
                    .and_then(OsStr::to_str)
                    .unwrap_or_default()
                    .replace(['-', '_'], " ")
            },
            attributes: video.metadata().attributes(),
            options: video.metadata().options(),
            link: Some(link),
            location: video.location(),
            title: video.metadata().title(),
            caption: BlockImageCaption::TitleOnly,
        })
    }
}

/// The filename the parser reads from an image target.
///
/// A URL uses its final non-empty path segment, a path with a separator or a dot
/// uses its UTF-8 filename, and any other target is a name used whole.
fn target_file_name(target: &str) -> Result<Option<Cow<'_, str>>, Error> {
    if URL_PREFIXES
        .into_iter()
        .any(|prefix| target.starts_with(prefix))
    {
        // Report an unparseable URL as the parser reports an invalid image target.
        let url = url::Url::parse(target).map_err(|error| {
            acdc_parser::Error::syntax(
                SourceLocation::at_position(None, Position::default()),
                format!("invalid URL: {error}"),
            )
        })?;
        Ok(url
            .path_segments()
            .and_then(Iterator::last)
            .filter(|segment| !segment.is_empty())
            .map(|segment| Cow::Owned(segment.to_owned())))
    } else if target.contains(['/', '\\', '.']) {
        Ok(Path::new(target)
            .file_name()
            .and_then(OsStr::to_str)
            .map(Cow::Borrowed))
    } else {
        Ok(Some(Cow::Borrowed(target)))
    }
}

#[cfg(test)]
mod tests {
    use acdc_parser::{
        Options,
        ast::{BlockKind, BlockRef},
        parse,
    };

    use super::{BlockImage, target_file_name};
    use crate::Error;

    type TestError = Box<dyn std::error::Error>;

    /// The alternative text a poster gets, read through a parsed video.
    fn poster_alt_text(poster: &str) -> Result<String, TestError> {
        let parsed = parse("video::clip.mp4[]", &Options::default())?;
        let Some(BlockKind::Video(video)) = parsed.document().blocks().next().map(BlockRef::kind)
        else {
            return Err("expected a video".into());
        };
        Ok(BlockImage::poster(video, poster, "clip.mp4")?.alt_text)
    }

    #[test]
    fn embedded_poster_has_no_filename() -> Result<(), TestError> {
        assert_eq!(poster_alt_text("data:image/png;base64,Ynll")?, "image");
        Ok(())
    }

    #[test]
    fn poster_alt_text_matches_an_image_block_with_the_same_target() -> Result<(), TestError> {
        for target in [
            "poster.svg",
            "media/poster-file_name.svg",
            "media\\poster.png",
            "poster",
            ".hidden",
            "archive.tar.gz",
            "https://example.test/media/intro-clip_poster.png?size=1#frame",
            "https://example.test/media/a%20b.png",
            "https://example.test/",
            "ftp://example.test/posters/poster.png",
            "irc://example.test/channel",
        ] {
            let parsed = parse(&format!("image::{target}[]"), &Options::default())?;
            let Some(BlockKind::Image(image)) =
                parsed.document().blocks().next().map(BlockRef::kind)
            else {
                return Err(format!("expected a block image for {target}").into());
            };
            assert_eq!(
                poster_alt_text(target)?,
                BlockImage::from_image(image).alt_text,
                "{target}"
            );
        }
        Ok(())
    }

    #[test]
    fn poster_url_targets_need_a_valid_url() {
        assert!(matches!(
            target_file_name("mailto:someone@example.test"),
            Ok(None)
        ));
        assert!(matches!(
            target_file_name("http://[invalid"),
            Err(Error::Parser(error)) if error.kind() == acdc_parser::ErrorKind::Syntax
        ));
    }
}
