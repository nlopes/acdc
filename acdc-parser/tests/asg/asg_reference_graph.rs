#![cfg(feature = "asg")]

use acdc_parser::{CompatibilityMode, Options, asg, parse, parse_file};
use serde_json::{Value, json};
use std::{fs, path::Path};

type Error = Box<dyn std::error::Error + Send + Sync>;

#[test]
fn registrations_preserve_membership_and_point_to_exported_owners() -> Result<(), Error> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/asg/reference_graph.adoc");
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
        let references = value
            .get("references")
            .and_then(Value::as_object)
            .ok_or("references")?;
        assert_eq!(references.len(), parsed.document().references().len());
        for (id, record) in references {
            let owner = record.get("owner").and_then(Value::as_str).ok_or("owner")?;
            assert!(value.pointer(owner).is_some(), "{id}: {owner}");
        }
        assert!(!references.contains_key("earlier"));
        assert_eq!(
            value.pointer("/references/guide/owner"),
            Some(&json!("/header"))
        );
        assert_eq!(
            value.pointer("/references/block/owner"),
            Some(&json!("/blocks/0"))
        );
        assert_eq!(
            value.pointer("/references/inline/owner"),
            Some(&json!("/blocks/0/inlines/1"))
        );
        assert_eq!(
            value.pointer("/references/span/owner"),
            Some(&json!("/blocks/0/inlines/3"))
        );
        assert_eq!(
            value.pointer("/references//reftext/0/variant"),
            Some(&json!("strong"))
        );
        assert!(value.pointer("/references/block/reftext").is_none());
        assert_eq!(
            asg::export_document_with_profile(parsed.document(), asg::Profile::Acdc)?,
            value
        );
        assert_eq!(serde_json::to_value(parsed.document())?, before);
    }
    Ok(())
}

#[test]
fn document_top_uses_resolved_labels_and_first_section_fallback() -> Result<(), Error> {
    for (source, owner, label) in [
        (
            "= Main: Subtitle\n:reftext: *Document*\n\nxref:#[].",
            "/header",
            true,
        ),
        ("== First\n\nxref:#[].", "/blocks/0", false),
        (
            ":reftext: *Document*\n\n== First\n\nxref:#[].",
            "/blocks/0",
            true,
        ),
        ("xref:#[].", "", false),
    ] {
        let parsed = parse(source, &Options::default())?;
        let value = asg::export_document_with_profile(parsed.document(), asg::Profile::Acdc)?;
        assert_eq!(
            value.pointer("/references//owner"),
            Some(&json!(owner)),
            "{source}"
        );
        assert_eq!(
            value.pointer("/references//reftext/0/variant").is_some(),
            label
        );
        assert!(value.pointer(owner).is_some());
        if !label {
            assert!(value.pointer("/references//reftext").is_none());
        }
    }
    Ok(())
}

#[test]
fn registration_schema_is_closed_and_validates_label_and_pointer_types() -> Result<(), Error> {
    let schema: Value = serde_json::from_str(include_str!("../../schemas/asg/acdc-v1.json"))?;
    let validator = jsonschema::validator_for(&schema)?;
    let parsed = parse("[#target]\nBody.", &Options::default())?;
    let value = asg::export_document_with_profile(parsed.document(), asg::Profile::Acdc)?;
    assert!(validator.is_valid(&value));
    for (field, bad) in [
        ("unknown", json!(true)),
        ("owner", json!("relative")),
        ("owner", json!("/invalid~escape")),
        ("target", json!(7)),
        ("reftext", json!("flattened")),
    ] {
        let mut invalid = value.clone();
        invalid
            .pointer_mut("/references/target")
            .and_then(Value::as_object_mut)
            .ok_or("record")?
            .insert(field.into(), bad);
        assert!(!validator.is_valid(&invalid), "{field}");
    }
    Ok(())
}
