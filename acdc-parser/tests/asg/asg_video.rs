#![cfg(feature = "asg")]

use acdc_parser::{CompatibilityMode, Options, asg, ast::BlockKind, parse_file};
use serde_json::{Value, json};
use std::{fs, path::Path};
type Error = Box<dyn std::error::Error + Send + Sync>;

#[test]
fn complete_video_targets_and_provider_controls_survive_both_profiles() -> Result<(), Error> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/asg/video_targets.adoc");
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let parsed = parse_file(
            &source,
            &Options::builder().with_compatibility_mode(mode).build()?,
        )?;
        let before = serde_json::to_value(parsed.document())?;
        let value = asg::export_document_with_profile(parsed.document(), asg::Profile::Acdc)?;
        let expected: Value =
            serde_json::from_str(&fs::read_to_string(source.with_extension("json"))?)?;
        assert_eq!(value, expected, "{mode:?}");
        let mut upstream = asg::export_document(parsed.document())?;
        upstream
            .as_object_mut()
            .ok_or("document")?
            .insert("profile".into(), json!(asg::ACDC_SCHEMA_ID));
        assert_eq!(value, upstream);
        for (index, block) in parsed.document().blocks().enumerate() {
            let BlockKind::Video(video) = block.kind() else {
                return Err("video".into());
            };
            assert_eq!(
                value.pointer(&format!("/blocks/{index}/target")),
                Some(&json!(video.source().to_string()))
            );
            assert!(value.pointer(&format!("/blocks/{index}/sources")).is_none());
        }
        for (path, expected) in [
            ("/blocks/2/target", json!("first,second,third")),
            ("/blocks/3/target", json!("first,,third,")),
            ("/blocks/4/target", json!(",first,,last,")),
            ("/blocks/0/metadata/attributes/poster", json!("cover.png")),
            ("/blocks/2/metadata/attributes/poster", json!("youtube")),
            ("/blocks/5/metadata/attributes/poster", json!("vimeo")),
            ("/blocks/6/metadata/attributes/poster", json!("")),
            ("/blocks/2/metadata/options", json!(["loop", "muted"])),
        ] {
            assert_eq!(value.pointer(path), Some(&expected), "{path}");
        }
        assert_eq!(serde_json::to_value(parsed.document())?, before);
    }
    Ok(())
}
