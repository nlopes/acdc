use acdc_parser::{
    Options,
    ast::{BlockKind, BlockRef},
    parse,
};

use crate::{media::with_time_range_from_attributes, video::TryUrl};

#[test]
fn ranges_keep_absent_empty_and_quoted_values() -> Result<(), Box<dyn std::error::Error>> {
    for (attributes, expected) in [
        ("", "clip,audio.ogg?x=1#part"),
        ("start=\"\"", "clip,audio.ogg?x=1#part#t="),
        ("end=\"\"", "clip,audio.ogg?x=1#part#t=,"),
        ("start=\"\",end=\"\"", "clip,audio.ogg?x=1#part#t=,"),
        (
            "start='\"5\"',end=\"'9'\"",
            "clip,audio.ogg?x=1#part#t=\"5\",'9'",
        ),
    ] {
        // The audio macro does not accept the query and fragment, so only the
        // video keeps them in its target.
        let source = format!(
            "audio::clip.ogg[{attributes}]\n\nvideo::clip,audio.ogg?x=1#part[{attributes}]\n"
        );
        let parsed = parse(&source, &Options::default())?;
        let mut blocks = parsed.document().blocks().map(BlockRef::kind);
        let Some(BlockKind::Audio(audio)) = blocks.next() else {
            return Err(format!("expected audio: {source}").into());
        };
        assert_eq!(
            with_time_range_from_attributes(
                &audio.source().to_string(),
                audio.metadata().attributes()
            ),
            expected.replace("clip,audio.ogg?x=1#part", "clip.ogg")
        );
        let Some(BlockKind::Video(video)) = blocks.next() else {
            return Err(format!("expected video: {source}").into());
        };
        assert_eq!(
            with_time_range_from_attributes(
                &video.source().to_string(),
                video.metadata().attributes()
            ),
            expected
        );
        assert_eq!(video.try_url(false)?, expected);
        assert_eq!(video.try_url(true)?, expected);
    }
    Ok(())
}
