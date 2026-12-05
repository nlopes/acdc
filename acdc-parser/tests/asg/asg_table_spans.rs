#![cfg(feature = "asg")]

use acdc_parser::{CompatibilityMode, Options, asg, parse, parse_file};
use serde_json::{Value, json};
use std::{fs, path::Path};

type Error = Box<dyn std::error::Error + Send + Sync>;

#[test]
fn spans_preserve_order_and_header_body_footer_transitions() -> Result<(), Error> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/asg/table_spans.adoc");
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
        assert_eq!(serde_json::to_value(parsed.document())?, before);
        for (path, expected) in [
            ("/blocks/0/header/cells/0/colspan", json!(2)),
            ("/blocks/0/rows/0/cells/0/colspan", json!(2)),
            ("/blocks/0/rows/0/cells/0/rowspan", json!(2)),
            (
                "/blocks/0/rows/1/cells/0/blocks/0/inlines/0/value",
                json!("Three"),
            ),
            ("/blocks/0/footer/cells/0/colspan", json!(4)),
            ("/blocks/1/header/cells/0/rowspan", json!(2)),
        ] {
            assert_eq!(value.pointer(path), Some(&expected), "{path}");
        }
        assert!(value.pointer("/blocks/0/rows/0/cells/1/colspan").is_none());
        assert!(
            matches!(asg::export_document(parsed.document()), Err(asg::Error::Unsupported{path,..}) if path=="/blocks/0/inner")
        );
    }
    Ok(())
}

#[test]
fn span_schema_is_positive_and_closed_inside_parent_blocks() -> Result<(), Error> {
    let parsed = parse(
        "====\n[cols=2]\n|===\n2+|Both\n|===\n====",
        &Options::default(),
    )?;
    let value = asg::export_document_with_profile(parsed.document(), asg::Profile::Acdc)?;
    let schema: Value = serde_json::from_str(include_str!("../../schemas/asg/acdc-v1.json"))?;
    let validator = jsonschema::validator_for(&schema)?;
    assert!(validator.is_valid(&value));
    for invalid in [json!(0), json!(-1), json!(1.5), json!("2"), json!(null)] {
        let mut changed = value.clone();
        *changed
            .pointer_mut("/blocks/0/blocks/0/rows/0/cells/0/colspan")
            .ok_or("span")? = invalid;
        assert!(!validator.is_valid(&changed));
    }
    Ok(())
}
