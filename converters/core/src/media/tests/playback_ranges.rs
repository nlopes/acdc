use acdc_parser::{
    AttributeValue, Location,
    ast::{AudioRef, VideoRef},
    edit::{Audio, Source, Video},
};

use crate::{
    media::{with_time_range, with_time_range_from_attributes},
    video::TryUrl,
};

#[test]
fn ranges_keep_absent_empty_nontext_and_quoted_values() -> Result<(), Box<dyn std::error::Error>> {
    for (start, end, expected) in [
        (None, None, "clip,audio.ogg?x=1#part"),
        (Some(""), None, "clip,audio.ogg?x=1#part#t="),
        (None, Some(""), "clip,audio.ogg?x=1#part#t=,"),
        (Some(""), Some(""), "clip,audio.ogg?x=1#part#t=,"),
        (
            Some("\"5\""),
            Some("'9'"),
            "clip,audio.ogg?x=1#part#t=\"5\",'9'",
        ),
    ] {
        let mut audio = Audio::new(Source::name("clip,audio.ogg?x=1#part"), Location::default());
        let metadata = audio.metadata_mut();
        metadata.set_attribute("start".into(), AttributeValue::Bool(true))?;
        metadata.set_attribute("end".into(), AttributeValue::None)?;
        for (key, value) in [("start", start), ("end", end)] {
            if let Some(value) = value {
                metadata.set_attribute(key.into(), value.into())?;
            }
        }
        assert_eq!(
            with_time_range(
                &AudioRef::from(&audio).source().to_string(),
                audio.metadata().attributes()
            ),
            expected
        );
        assert_eq!(
            with_time_range_from_attributes(
                &AudioRef::from(&audio).source().to_string(),
                AudioRef::from(&audio).attributes()
            ),
            expected
        );
        let mut video = Video::new(Source::name("clip,audio.ogg?x=1#part"), Location::default());
        video
            .metadata_mut()
            .set_attributes(audio.metadata_mut().take_attributes())?;
        assert_eq!(video.try_url(false)?, expected);
        assert_eq!(video.try_url(true)?, expected);
        assert_eq!(VideoRef::from(&video).try_url(false)?, expected);
        assert_eq!(VideoRef::from(&video).try_url(true)?, expected);
    }
    Ok(())
}
