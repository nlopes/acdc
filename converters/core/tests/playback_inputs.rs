//! Playback links preserve provider precedence, scalar values, and owned results.

use acdc_converters_core::{
    media::with_time_range_from_attributes,
    video::{TryUrl, UrlError},
};
use acdc_parser::{
    Options, ParseResult,
    ast::{AttributeValueRef, BlockKind, BlockRef, VideoRef},
    parse,
};

type Error = Box<dyn std::error::Error>;

/// Quote an attribute value so the parser keeps it literally.
fn quoted(value: &str) -> String {
    if value.contains('"') {
        format!("'{value}'")
    } else {
        format!("\"{value}\"")
    }
}

/// Parse a video macro with named controls and options.
fn video(target: &str, values: &[(&str, &str)], options: &[&str]) -> Result<ParseResult, Error> {
    let mut attributes = values
        .iter()
        .map(|(key, value)| format!("{key}={}", quoted(value)))
        .collect::<Vec<_>>();
    if !options.is_empty() {
        attributes.push(format!("opts=\"{}\"", options.join(",")));
    }
    let source = format!(
        ":empty:\n\nvideo::{}[{}]\n",
        if target.is_empty() { "{empty}" } else { target },
        attributes.join(",")
    );
    let parsed = parse(&source, &Options::default())?;
    let video = video_ref(&parsed)?;
    for &(key, value) in values {
        assert_eq!(
            video.metadata().attributes().get(key),
            Some(AttributeValueRef::Text(value)),
            "{source}"
        );
    }
    for &option in options {
        assert!(video.metadata().options().contains(option), "{source}");
    }
    Ok(parsed)
}

fn video_ref(parsed: &ParseResult) -> Result<VideoRef<'_>, Error> {
    parsed
        .document()
        .blocks()
        .find_map(|block| {
            if let BlockKind::Video(video) = block.kind() {
                Some(video)
            } else {
                None
            }
        })
        .ok_or_else(|| "expected a video".into())
}

fn assert_urls(parsed: &ParseResult, watch: &str, embed: &str) -> Result<(), Error> {
    let video = video_ref(parsed)?;
    assert_eq!(video.try_url(false)?, watch);
    assert_eq!(video.try_url(true)?, embed);
    Ok(())
}

#[test]
fn youtube_playlists_keep_shorthand_and_named_precedence() -> Result<(), Error> {
    for (target, controls, watch, embed) in [
        (
            "one,two,three",
            vec![("playlist", "ignored")],
            "https://www.youtube.com/watch?v=one&playlist=one,two,three",
            "https://www.youtube.com/embed/one?rel=0&loop=1&playlist=one,two,three",
        ),
        (
            "one,two,three/list",
            vec![("list", "ignored")],
            "https://www.youtube.com/watch?v=one,two,three&list=list",
            "https://www.youtube.com/embed/one,two,three?rel=0&loop=1&list=list",
        ),
        (
            "one,two",
            vec![("list", "named"), ("playlist", "ignored")],
            "https://www.youtube.com/watch?v=one,two&list=named",
            "https://www.youtube.com/embed/one,two?rel=0&loop=1&list=named",
        ),
        (
            "one",
            vec![("playlist", "two,three")],
            "https://www.youtube.com/watch?v=one&playlist=one,two,three",
            "https://www.youtube.com/embed/one?rel=0&loop=1&playlist=one,two,three",
        ),
        (
            "one",
            vec![("playlist", "")],
            "https://www.youtube.com/watch?v=one&playlist=one,",
            "https://www.youtube.com/embed/one?rel=0&loop=1&playlist=one,",
        ),
    ] {
        let mut controls = controls;
        controls.push(("poster", "youtube"));
        assert_urls(&video(target, &controls, &["loop"])?, watch, embed)?;
    }
    Ok(())
}

#[test]
fn youtube_controls_keep_literal_time_and_language_values() -> Result<(), Error> {
    let video = video(
        "one",
        &[
            ("poster", "youtube"),
            ("start", "\"5\""),
            ("end", ""),
            ("theme", "\"dark\""),
            ("lang", "\"en\""),
        ],
        &[
            "related",
            "autoplay",
            "loop",
            "muted",
            "nocontrols",
            "nofullscreen",
            "modest",
        ],
    )?;
    assert_urls(
        &video,
        "https://www.youtube.com/watch?v=one&t=\"5\"&end=",
        "https://www.youtube.com/embed/one?rel=1&start=\"5\"&end=&theme=\"dark\"&autoplay=1&loop=1&playlist=one&mute=1&controls=0&fs=0&hl=\"en\"&modestbranding=1",
    )
}

#[test]
fn vimeo_hashes_and_times_keep_watch_and_embed_policies() -> Result<(), Error> {
    for (target, hash) in [("123/secret", "ignored"), ("123", "secret")] {
        assert_urls(
            &video(
                target,
                &[("poster", "vimeo"), ("hash", hash), ("start", "\"5\"")],
                &["autoplay", "loop", "muted"],
            )?,
            "https://vimeo.com/123/secret#t=\"5\"",
            "https://player.vimeo.com/video/123?h=secret&autoplay=1&loop=1&muted=1#at=\"5\"",
        )?;
    }
    assert_urls(
        &video(
            "123",
            &[("poster", "vimeo"), ("hash", ""), ("start", "")],
            &[],
        )?,
        "https://vimeo.com/123/#t=",
        "https://player.vimeo.com/video/123?h=#at=",
    )
}

#[test]
fn playback_results_outlive_temporary_targets_and_changed_controls() -> Result<(), Error> {
    let (before, after) = {
        let target = String::from("one,two,three");
        let start = String::from("5");
        let before = video_ref(&video(
            &target,
            &[("poster", "youtube"), ("start", &start)],
            &[],
        )?)?
        .try_url(true)?;
        let start = String::from("9");
        let after = video_ref(&video(
            &target,
            &[("poster", "youtube"), ("start", &start)],
            &["muted"],
        )?)?
        .try_url(true)?;
        (before, after)
    };
    assert_eq!(
        before,
        "https://www.youtube.com/embed/one?rel=0&start=5&playlist=one,two,three"
    );
    assert_eq!(
        after,
        "https://www.youtube.com/embed/one?rel=0&start=9&mute=1&playlist=one,two,three"
    );
    Ok(())
}

#[test]
fn empty_targets_fail_before_provider_specific_controls() -> Result<(), Error> {
    for poster in ["", "youtube", "vimeo"] {
        let parsed = video("", &[("poster", poster)], &[])?;
        let video = video_ref(&parsed)?;
        for embed in [false, true] {
            assert!(matches!(video.try_url(embed), Err(UrlError::MissingSource)));
        }
    }
    Ok(())
}

#[test]
fn range_results_outlive_temporary_attribute_values() -> Result<(), Error> {
    let range = {
        let source = String::from("audio::track.ogg[start='\"5\"']\n");
        let parsed = parse(&source, &Options::default())?;
        let Some(BlockKind::Audio(audio)) = parsed.document().blocks().next().map(BlockRef::kind)
        else {
            return Err("expected audio".into());
        };
        with_time_range_from_attributes(&audio.source().to_string(), audio.metadata().attributes())
    };
    assert_eq!(range, "track.ogg#t=\"5\"");
    Ok(())
}

#[test]
fn quoted_provider_names_are_local_poster_values() -> Result<(), Error> {
    for provider in ["'youtube'", "\"vimeo\"", "''"] {
        assert_urls(
            &video("clip.mp4", &[("poster", provider)], &[])?,
            "clip.mp4",
            "clip.mp4",
        )?;
    }
    Ok(())
}

#[test]
fn named_playlist_and_hash_values_preserve_literal_quotes() -> Result<(), Error> {
    assert_urls(
        &video("one", &[("poster", "youtube"), ("list", "'π'")], &[])?,
        "https://www.youtube.com/watch?v=one&list='π'",
        "https://www.youtube.com/embed/one?rel=0&list='π'",
    )?;
    assert_urls(
        &video("one", &[("poster", "youtube"), ("playlist", "''")], &[])?,
        "https://www.youtube.com/watch?v=one&playlist=one,''",
        "https://www.youtube.com/embed/one?rel=0&playlist=one,''",
    )?;
    assert_urls(
        &video("123", &[("poster", "vimeo"), ("hash", "'π'")], &[])?,
        "https://vimeo.com/123/'π'",
        "https://player.vimeo.com/video/123?h='π'",
    )
}
