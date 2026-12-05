#![cfg(feature = "asg")]
use acdc_parser::{CompatibilityMode, Options, asg, parse_file};
use serde_json::{Value, json};
use std::{fs, path::Path};
type Error = Box<dyn std::error::Error + Send + Sync>;
#[test]
fn basic_tables_preserve_sections_cells_and_formatting() -> Result<(), Error> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/asg/tables.adoc");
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
            ("/blocks/0/name", json!("table")),
            ("/blocks/0/delimiter", json!("|====")),
            ("/blocks/0/id", json!("record")),
            ("/blocks/0/caption/counter", json!("table")),
            (
                "/blocks/0/header/cells/0/blocks/0/inlines/0/value",
                json!("Name"),
            ),
            (
                "/blocks/0/footer/cells/1/blocks/0/inlines/0/value",
                json!("2"),
            ),
            ("/blocks/0/rows/1/cells/0/halign", json!("center")),
            ("/blocks/0/rows/1/cells/0/valign", json!("middle")),
            (
                "/blocks/0/presentation",
                json!({"frame":"none","grid":"none","stripes":"even"}),
            ),
            (
                "/blocks/2/presentation",
                json!({"frame":"ends","grid":"rows","stripes":"odd"}),
            ),
            ("/blocks/2/columns/0/style", json!("strong")),
            (
                "/blocks/2/rows/0/cells/3/blocks/0/inlines/0/name",
                json!("text"),
            ),
            (
                "/blocks/2/rows/0/cells/3/blocks/0/inlines/0/value",
                json!("<raw>"),
            ),
            ("/blocks/3/columns/0/width/kind", json!("auto")),
            ("/blocks/3/rows/0/cells/1/blocks", json!([])),
        ] {
            assert_eq!(value.pointer(path), Some(&expected), "{path}");
        }
        assert_eq!(
            value.pointer("/blocks/0/location"),
            before.pointer("/blocks/0/location")
        );
        assert_eq!(
            value.pointer("/blocks/0/delimited_location"),
            before.pointer("/blocks/0/content/location")
        );
    }
    Ok(())
}

#[test]
fn table_schema_rejects_unknown_fields_wrong_types_and_zero_spans() -> Result<(), Error> {
    let schema: Value = serde_json::from_str(include_str!("../../schemas/asg/acdc-v1.json"))?;
    let validator = jsonschema::validator_for(&schema)?;
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/asg/tables.adoc");
    let parsed = parse_file(&source, &Options::default())?;
    let valid = asg::export_document_with_profile(parsed.document(), asg::Profile::Acdc)?;
    assert!(validator.is_valid(&valid));
    for (path, field, value) in [
        ("/blocks/0", "unknown", json!(true)),
        ("/blocks/0/header", "unknown", json!(true)),
        ("/blocks/0/rows/0/cells/0", "unknown", json!(true)),
        ("/blocks/0/rows/0/cells/0", "blocks", json!("flattened")),
        ("/blocks/0/rows/0/cells/0", "colspan", json!(0)),
        ("/blocks/0/rows/0/cells/0", "rowspan", json!(0)),
        ("/blocks/0/rows/0/cells/0", "initial_attributes", json!({})),
        (
            "/blocks/0/columns/0",
            "width",
            json!({"kind":"auto","value":1}),
        ),
        (
            "/blocks/0/columns/0",
            "width",
            json!({"kind":"proportional","value":-1}),
        ),
        ("/blocks/0/columns/0", "style", json!("unknown")),
        ("/blocks/0/presentation", "frame", json!("unknown")),
        ("/blocks/0", "header", json!(null)),
    ] {
        let mut invalid = valid.clone();
        invalid
            .pointer_mut(path)
            .and_then(Value::as_object_mut)
            .ok_or("object")?
            .insert(field.into(), value);
        assert!(!validator.is_valid(&invalid), "{path}/{field}");
    }
    Ok(())
}
