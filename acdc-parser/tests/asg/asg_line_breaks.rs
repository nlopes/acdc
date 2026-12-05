#![cfg(feature = "asg")]

use acdc_parser::{CompatibilityMode, Options, asg, parse, parse_file};
use serde_json::{Value, json};
use std::{fs, path::Path};

type Error = Box<dyn std::error::Error + Send + Sync>;

fn count(value: &Value) -> usize {
    match value {
        Value::Object(node) => {
            usize::from(
                node.get("name").and_then(Value::as_str) == Some("break")
                    && node.get("type").and_then(Value::as_str) == Some("inline"),
            ) + node.values().map(count).sum::<usize>()
        }
        Value::Array(nodes) => nodes.iter().map(count).sum(),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => 0,
    }
}

#[test]
fn semantic_breaks_keep_wrapping_literal_text_and_nested_locations() -> Result<(), Error> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/asg/line_breaks.adoc");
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
        assert_eq!(count(&value), 4);
        assert_eq!(
            value.pointer("/blocks/0/inlines"),
            before.pointer("/blocks/0/inlines")
        );
        assert_eq!(
            value.pointer("/blocks/2/inlines"),
            before.pointer("/blocks/2/inlines")
        );
        assert_eq!(
            value.pointer("/blocks/0/inlines/1/name"),
            Some(&json!("break"))
        );
        assert!(value.pointer("/blocks/0/inlines/1/location").is_some());
        assert_eq!(serde_json::to_value(parsed.document())?, before);
        assert!(
            matches!(asg::export_document(parsed.document()), Err(asg::Error::Unsupported{path,..}) if path == "/blocks/0/inlines/1")
        );
    }
    Ok(())
}

#[test]
fn soft_wrapping_and_literal_plus_signs_do_not_become_breaks() -> Result<(), Error> {
    for source in [
        "Soft\nwrap.",
        "----\nLiteral +\nnewline\n----",
        "....\nLiteral +\nnewline\n....",
    ] {
        let parsed = parse(source, &Options::default())?;
        let value = asg::export_document_with_profile(parsed.document(), asg::Profile::Acdc)?;
        assert_eq!(count(&value), 0, "{source}");
        assert!(
            value
                .pointer("/blocks/0/inlines/0/value")
                .and_then(Value::as_str)
                .is_some_and(|text| text.contains('\n'))
        );
    }
    Ok(())
}

#[test]
fn inline_break_schema_is_closed_and_distinct_from_page_breaks() -> Result<(), Error> {
    let parsed = parse("First +\nsecond", &Options::default())?;
    let value = asg::export_document_with_profile(parsed.document(), asg::Profile::Acdc)?;
    let schema: Value = serde_json::from_str(include_str!("../../schemas/asg/acdc-v1.json"))?;
    let validator = jsonschema::validator_for(&schema)?;
    assert!(validator.is_valid(&value));
    for (field, bad) in [
        ("extra", json!(true)),
        ("value", json!("\n")),
        ("type", json!("block")),
        ("variant", json!("page")),
    ] {
        let mut invalid = value.clone();
        invalid
            .pointer_mut("/blocks/0/inlines/1")
            .and_then(Value::as_object_mut)
            .ok_or("break")?
            .insert(field.into(), bad);
        assert!(!validator.is_valid(&invalid), "{field}");
    }
    Ok(())
}
