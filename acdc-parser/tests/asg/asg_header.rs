#![cfg(feature = "asg")]
use acdc_parser::{CompatibilityMode, Options, asg, parse, parse_file};
use serde_json::{Value, json};
use std::{fs, path::Path};
type Error = Box<dyn std::error::Error + Send + Sync>;
#[test]
fn header_fields_remain_separate_and_references_are_reconstructible() -> Result<(), Error> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/asg/header.adoc");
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
        assert_eq!(serde_json::to_value(parsed.document())?, before);
        for (path, expected) in [
            ("/header/id", json!("guide")),
            ("/header/title/1/variant", json!("strong")),
            ("/header/subtitle/1/variant", json!("emphasis")),
            ("/header/reftext/1/variant", json!("strong")),
            ("/header/metadata/roles", json!(["notice"])),
            ("/header/metadata/options", json!(["compact"])),
            ("/header/metadata/attributes/custom", json!("kept")),
            ("/attributes/audience", json!("readers")),
            ("/blocks/1/assignment/value", json!("authors")),
            ("/header/authors/0/firstname", json!("Ada")),
        ] {
            assert_eq!(value.pointer(path), Some(&expected), "{path}");
        }
    }
    Ok(())
}

#[test]
fn raw_tags_after_escaped_characters_stay_intact() -> Result<(), Error> {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        for (value, expected) in [
            ("{lt}!-- x <test> {lt}!-- OK --{gt}", "<!-- OK -->"),
            (
                "{lt}![CDATA[ x & {lt}![CDATA[{lt}K{gt}]]{gt}",
                "<![CDATA[<K>]]>",
            ),
            (
                r#"{lt} <K> {lt}k title="a {gt} b"{gt}"#,
                r#"<k title="a > b">"#,
            ),
        ] {
            let source = format!(":v: {value}\n\n[subs=\"attributes\"]\n{{v}}");
            let parsed = parse(&source, &options)?;
            for profile in [asg::Profile::Upstream, asg::Profile::Acdc] {
                let graph = asg::export_document_with_profile(parsed.document(), profile)?;
                let last = graph
                    .pointer("/blocks/0/inlines")
                    .and_then(Value::as_array)
                    .and_then(|nodes| nodes.last())
                    .ok_or("missing expanded text")?;
                assert_eq!(last.get("name"), Some(&json!("raw")));
                assert_eq!(last.get("value"), Some(&json!(expected)));
            }
        }
    }
    Ok(())
}

#[test]
fn header_extension_is_closed_and_keeps_content_arrays() -> Result<(), Error> {
    let schema: Value = serde_json::from_str(include_str!("../../schemas/asg/acdc-v1.json"))?;
    let validator = jsonschema::validator_for(&schema)?;
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/asg/header.adoc");
    let parsed = parse_file(&source, &Options::default())?;
    let valid = asg::export_document_with_profile(parsed.document(), asg::Profile::Acdc)?;
    assert!(validator.is_valid(&valid));
    for (field, value) in [
        ("subtitle", json!("flattened")),
        ("reftext", json!("flattened")),
        ("unknown", json!(true)),
        ("metadata", json!({"unknown":true})),
        ("id", json!(7)),
    ] {
        let mut invalid = valid.clone();
        invalid
            .get_mut("header")
            .and_then(Value::as_object_mut)
            .ok_or("header")?
            .insert(field.into(), value);
        assert!(!validator.is_valid(&invalid), "{field}");
    }
    Ok(())
}
