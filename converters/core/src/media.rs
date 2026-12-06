//! Media target resolution for URI-producing converters.

use std::{borrow::Cow, path::Path};

use acdc_parser::{
    ContentAttribute, Source,
    ast::{AttributeValueRef, AttributesRef, ContentRef, SourceRef},
};
use relative_path::RelativePath;

use crate::TraversalContext;

fn uri_prefix_end(target: &str) -> Option<usize> {
    let scheme_end = target.find(':')?;
    let scheme = target.get(..scheme_end)?;
    let has_valid_scheme = !scheme.is_empty()
        && scheme
            .bytes()
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic())
        && scheme
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'+' | b'-'));
    if !has_valid_scheme {
        return None;
    }

    let path_start = scheme_end + 1;
    let slash_count = target
        .get(path_start..)?
        .bytes()
        .take(2)
        .take_while(|byte| *byte == b'/')
        .count();
    Some(path_start + slash_count)
}

fn target_parts(target: &str) -> (&str, &str, &str) {
    let (prefix, target) = uri_prefix_end(target).map_or(("", target), |end| target.split_at(end));
    if target == "." {
        return (prefix, "./", "");
    }
    if let Some(target) = target.strip_prefix("./") {
        return (prefix, "./", target);
    }

    let root_len = target.bytes().take_while(|byte| *byte == b'/').count();
    let (root, target) = target.split_at(root_len);
    (prefix, root, target)
}

fn normalize_target(target: &str) -> String {
    let (prefix, root, target) = target_parts(target);
    let target = RelativePath::new(target).normalize();
    format!("{prefix}{root}{target}")
}

fn join_target(start: &str, target: &str) -> String {
    let (prefix, root, start) = target_parts(start);
    let target = RelativePath::new(start).join_normalized(RelativePath::new(target));
    format!("{prefix}{root}{target}")
}

fn drive_rooted(path: &str) -> bool {
    match path.as_bytes() {
        [_, b':', b'/', b'/', ..] => false,
        [drive, b':', b'/' | b'\\', ..] => drive.is_ascii_alphabetic(),
        _ => false,
    }
}

fn local_uri_path(path: &str) -> String {
    // A verbatim disk prefix belongs to the Windows filesystem API, not the media URI.
    path.strip_prefix(r"\\?\")
        .filter(|rest| drive_rooted(rest))
        .unwrap_or(path)
        .replace('\\', "/")
}

fn encode_spaces(target: &str) -> String {
    target.replace(' ', "%20")
}

/// Resolves a media target for use as a URI in converter output.
///
/// Relative targets use `imagesdir` when it is set. Absolute paths and targets
/// with a URI scheme ignore `imagesdir`. Local paths use forward slashes and
/// are normalized, while literal spaces are encoded as `%20`.
#[must_use]
pub fn resolve_target(target: &str, attributes: &TraversalContext<'_>) -> String {
    if uri_prefix_end(target).is_some() && !drive_rooted(target) {
        return encode_spaces(target);
    }

    let target = local_uri_path(target);
    let target = if target.starts_with('/') || drive_rooted(&target) {
        normalize_target(&target)
    } else if let Some(images_dir) = attributes
        .get("imagesdir")
        .and_then(|value| value.text())
        .filter(|images_dir| !images_dir.is_empty())
    {
        let images_dir = local_uri_path(images_dir);
        join_target(&images_dir, &target)
    } else {
        normalize_target(&target)
    };
    encode_spaces(&target)
}

/// Use explicit alternative text, including an empty value, or the filename.
#[must_use]
pub fn image_alt<'a>(source: &Source<'_>, alt: Option<&ContentAttribute<'_>>) -> Cow<'a, str> {
    Cow::Owned(image_alt_from_content(
        source.into(),
        alt.map(ContentRef::from),
    ))
}

/// Use typed alternative content, including an empty value, or the filename.
///
/// Explicit content becomes plain text. Otherwise, the filename stem is used,
/// with hyphens and underscores replaced by spaces. The result is always owned.
#[must_use]
pub fn image_alt_from_content(source: SourceRef<'_>, alt: Option<ContentRef<'_>>) -> String {
    if let Some(alt) = alt {
        return crate::inline_text::InlineTextTransform::default()
            .rendered()
            .decode_char_refs(true)
            .content_to_string(alt);
    }
    source
        .file_name()
        .and_then(|filename| Path::new(filename).file_stem())
        .and_then(std::ffi::OsStr::to_str)
        .unwrap_or_default()
        .replace(['-', '_'], " ")
}

/// Append the authored start/end playback range to a media URI.
#[must_use]
#[cfg(test)]
fn with_time_range(target: &str, attributes: &acdc_parser::ElementAttributes<'_>) -> String {
    let start = attributes.get_string("start");
    let end = attributes.get_string("end");
    append_time_range(target, start.as_deref(), end.as_deref())
}

/// Append a playback range from typed `start` and `end` attributes.
///
/// Text values are preserved, including literal quotes and empty values.
/// Nontext values are ignored. The target and any existing fragment stay intact.
#[must_use]
pub fn with_time_range_from_attributes(target: &str, attributes: AttributesRef<'_>) -> String {
    let time = |name| match attributes.get(name) {
        Some(AttributeValueRef::Text(value)) => Some(value),
        _ => None,
    };
    append_time_range(target, time("start"), time("end"))
}

fn append_time_range(target: &str, start: Option<&str>, end: Option<&str>) -> String {
    match (start, end) {
        (Some(start), Some(end)) => format!("{target}#t={start},{end}"),
        (Some(start), None) => format!("{target}#t={start}"),
        (None, Some(end)) => format!("{target}#t=,{end}"),
        (None, None) => target.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    mod playback_ranges;

    use super::*;

    fn target(
        target: &str,
        images_dir: Option<&'static str>,
    ) -> Result<String, acdc_parser::Error> {
        let mut attributes = std::collections::HashMap::<
            std::borrow::Cow<'_, str>,
            acdc_parser::AttributeValue<'_>,
        >::new();
        if let Some(images_dir) = images_dir {
            attributes.insert("imagesdir".into(), images_dir.into());
        }
        Ok(resolve_target(
            target,
            &TraversalContext::new(
                &acdc_parser::Options::builder()
                    .with_defaults(attributes)
                    .build()?
                    .into_document_attributes(),
            ),
        ))
    }

    #[test]
    fn resolves_portable_media_targets() -> Result<(), Box<dyn std::error::Error>> {
        for (input, images_dir, expected) in [
            ("x://example.net/a/../b", None, "x://example.net/a/../b"),
            (r"D:\media\demo.png", Some("assets"), "D:/media/demo.png"),
            ("demo.png", Some(r"\\?\D:\media"), "D:/media/demo.png"),
            ("./clips/../demo file.mp4", None, "./demo%20file.mp4"),
            (
                "./clips/../demo file.mp4",
                Some("media/library/"),
                "media/library/demo%20file.mp4",
            ),
            ("./demo.mp4", Some("."), "./demo.mp4"),
            ("demo.mp4", Some("'assets π'"), "'assets%20π'/demo.mp4"),
            ("demo.mp4", Some("\"assets"), "\"assets/demo.mp4"),
            ("demo.mp4", Some("./assets"), "./assets/demo.mp4"),
            (
                "../clips/./demo.mp4",
                Some("../assets/media"),
                "../assets/clips/demo.mp4",
            ),
            ("clips/../demo.mp4", Some("/assets"), "/assets/demo.mp4"),
            ("/media/../demo.mp4", Some("assets"), "/demo.mp4"),
            (
                "already%20encoded.png",
                Some("media library"),
                "media%20library/already%20encoded.png",
            ),
            (
                "clips/../demo.mp4",
                Some("https://cdn.example/media"),
                "https://cdn.example/media/demo.mp4",
            ),
            (
                r"clips\..\demo.mp4",
                Some(r"media\library"),
                "media/library/demo.mp4",
            ),
            (
                "https://media.example/demo folder/../clip.mp4",
                Some("assets"),
                "https://media.example/demo%20folder/../clip.mp4",
            ),
        ] {
            assert_eq!(target(input, images_dir)?, expected);
        }
        Ok(())
    }
}
