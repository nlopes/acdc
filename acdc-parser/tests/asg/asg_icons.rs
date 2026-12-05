#![cfg(feature = "asg")]

use acdc_parser::{CompatibilityMode, Options, asg, parse_file};
use serde_json::{Value, json};
use std::{fs, path::Path};

type Error = Box<dyn std::error::Error + Send + Sync>;

#[test]
fn source_icon_modes_controls_and_content_are_preserved() -> Result<(), Error> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/asg/icons.adoc");
    let expected: Value =
        serde_json::from_str(&fs::read_to_string(source.with_extension("json"))?)?;
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let parsed = parse_file(
            &source,
            &Options::builder().with_compatibility_mode(mode).build()?,
        )?;
        let before = serde_json::to_value(parsed.document())?;
        let value = asg::export_document_with_profile(parsed.document(), asg::Profile::Acdc)?;
        assert_eq!(value, expected, "{mode:?}");
        for (path, expected) in [
            ("/attributes/icons", json!("font")),
            ("/blocks/0/inlines/0/target", json!("star")),
            ("/blocks/0/inlines/0/id", json!("first")),
            ("/blocks/0/inlines/0/alt/0/variant", json!("strong")),
            ("/blocks/0/inlines/0/tooltip/0/variant", json!("emphasis")),
            ("/blocks/0/inlines/0/metadata/roles", json!(["red", "blue"])),
            (
                "/blocks/0/inlines/0/metadata/options",
                json!(["nofollow", "custom"]),
            ),
            ("/blocks/1/inlines/2/alt", json!([])),
            ("/blocks/1/inlines/2/tooltip", json!([])),
        ] {
            assert_eq!(value.pointer(path), Some(&expected), "{path}");
        }
        let controls = value
            .pointer("/blocks/0/inlines/0/metadata/attributes")
            .ok_or("controls")?;
        for (name, expected) in [
            ("size", "2x"),
            ("rotate", "90"),
            ("flip", "horizontal"),
            ("link", "https://example.org"),
            ("window", "preview"),
            ("custom", "kept"),
        ] {
            assert_eq!(controls.get(name), Some(&json!(expected)), "{name}");
        }
        assert!(value.pointer("/blocks/1/inlines/0/alt").is_none());
        assert!(value.pointer("/blocks/0/inlines/0/location").is_some());
        for (path, expected) in [
            ("/blocks/3/assignment/value", json!("image")),
            ("/blocks/4/attribute", json!("iconsdir")),
            ("/blocks/4/assignment/value", json!("assets/icons")),
            ("/blocks/5/attribute", json!("icontype")),
            ("/blocks/5/assignment/value", json!("svg")),
            (
                "/blocks/7/rows/0/cells/0/blocks/0/inlines/1/target",
                json!("star"),
            ),
            ("/blocks/8/assignment/kind", json!("unset")),
            ("/blocks/9/inlines/0/alt/0/value", json!("Information")),
        ] {
            assert_eq!(value.pointer(path), Some(&expected), "{path}");
        }
        assert_eq!(serde_json::to_value(parsed.document())?, before);
    }
    Ok(())
}

#[test]
fn icon_schema_is_closed_and_uses_content_and_metadata_contracts() -> Result<(), Error> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/asg/icons.adoc");
    let parsed = parse_file(&source, &Options::default())?;
    let value = asg::export_document_with_profile(parsed.document(), asg::Profile::Acdc)?;
    let schema: Value = serde_json::from_str(include_str!("../../schemas/asg/acdc-v1.json"))?;
    let validator = jsonschema::validator_for(&schema)?;
    assert!(validator.is_valid(&value));
    for (field, bad) in [
        ("unknown", json!(true)),
        ("alt", json!("Star")),
        ("tooltip", json!("Tip")),
        ("target", json!({"name":"star"})),
        ("metadata", json!({"attributes":{"custom":false}})),
        ("mode", json!("font")),
    ] {
        let mut invalid = value.clone();
        invalid
            .pointer_mut("/blocks/0/inlines/0")
            .and_then(Value::as_object_mut)
            .ok_or("icon")?
            .insert(field.into(), bad);
        assert!(!validator.is_valid(&invalid), "{field}");
    }
    Ok(())
}
