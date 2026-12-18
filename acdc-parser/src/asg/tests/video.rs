use serde_json::json;

use crate::{Block, Document, Location, Source, Video, asg, model::SourceUrl};

type Error = Box<dyn std::error::Error + Send + Sync>;

fn with_video(source: Source<'_>) -> Document<'_> {
    Document {
        blocks: crate::storage::Body::Nodes(vec![Block::Video(Box::new(Video::new(
            source,
            Location::default(),
        )))]),
        ..Document::default()
    }
}

#[test]
fn video_source_variants_preserve_original_target_text() -> Result<(), Error> {
    for source in [
        Source::name("first,,third,"),
        Source::Path("movie.mp4".into()),
        Source::Url(SourceUrl::new(
            "HTTPS://Example.org/Video%20A.mp4?x=1,2#t=3",
        )?),
    ] {
        let expected = source.to_string();
        let document = with_video(source);
        for profile in [asg::Profile::Upstream, asg::Profile::Acdc] {
            let value = asg::export_document_with_profile((&document).into(), profile)?;
            assert_eq!(value.pointer("/blocks/0/target"), Some(&json!(expected)));
        }
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn non_utf8_video_paths_are_rejected_without_replacement_characters() {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt, path::PathBuf};
    let source = Source::Path(PathBuf::from(OsString::from_vec(vec![b'x', 0xff])));
    let document = with_video(source);
    for profile in [asg::Profile::Upstream, asg::Profile::Acdc] {
        assert!(
            matches!(asg::export_document_with_profile((&document).into(),profile),Err(asg::Error::Unsupported {path,construct:Some("video"),..}) if path=="/blocks/0/target")
        );
    }
}
