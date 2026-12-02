#![cfg(feature = "asg")]

use acdc_parser::{
    CompatibilityMode, Location, Options, asg,
    edit::{Content, Footnote, IndexTerm, IndexTermKind, InlineNode, Plain},
    parse, parse_file,
};
use serde_json::{Value, json};
use std::{fs, path::Path};

type Error = Box<dyn std::error::Error + Send + Sync>;

fn text(value: &'static str) -> Vec<InlineNode<'static>> {
    vec![InlineNode::Plain(Plain::new(value, Location::default()))]
}

fn note(number: u32, id: Option<&'static str>) -> InlineNode<'static> {
    let mut note = Footnote::reference(number, Location::default());
    if let Some(id) = id {
        note.replace_id(id);
    }
    InlineNode::Footnote(note)
}

fn captured(content: Vec<InlineNode<'static>>) -> InlineNode<'static> {
    let mut term = IndexTerm::new(IndexTermKind::Flow(content.into()), Location::default());
    term.replace_kind(IndexTermKind::Flow(text("Current").into()));
    InlineNode::IndexTerm(Box::new(term))
}

#[test]
fn combined_constructs_export_deterministically_without_mutation() -> Result<(), Error> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/asg/integration.adoc");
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
        assert_eq!(
            asg::export_document_with_profile(parsed.document(), asg::Profile::Acdc)?,
            value
        );
        assert_eq!(serde_json::to_value(parsed.document())?, before);
        assert_eq!(
            value.pointer("/blocks/0/inlines/0/id"),
            Some(&json!("real"))
        );
        assert_eq!(
            value.pointer("/footnotes/0/inlines/0/value"),
            Some(&json!("Canonical note."))
        );
        assert_eq!(
            value.pointer("/references/real/owner"),
            Some(&json!("/blocks/0/inlines/0"))
        );
    }
    Ok(())
}

#[test]
fn scalar_attributes_cannot_impersonate_identities_or_footnotes() -> Result<(), Error> {
    for source in [
        "= Guide\n:name: span\n:type: inline\n:id: real\n\n[#real]*Bold*",
        "= Guide\n:name: footnote\n:type: inline\n:number: 99\n:form: definition\n:id: real\n\n[#real]*Bold*",
    ] {
        let parsed = parse(source, &Options::default())?;
        let value = asg::export_document_with_profile(parsed.document(), asg::Profile::Acdc)?;
        assert_eq!(value.pointer("/attributes/id"), Some(&json!("real")));
        assert_eq!(
            value.pointer("/blocks/0/inlines/0/id"),
            Some(&json!("real"))
        );
        assert_eq!(
            value.pointer("/references/real/owner"),
            Some(&json!("/blocks/0/inlines/0"))
        );
    }
    Ok(())
}

#[test]
fn standalone_catalog_notes_still_require_document_context() {
    let content = Content::new(vec![captured(vec![note(0, Some("unresolved"))])]);
    assert!(matches!(
        asg::export_inlines_with_profile((&content).into(), asg::Profile::Acdc),
        Err(asg::Error::Unsupported {
            construct: Some("footnote"),
            ..
        })
    ));
}

#[test]
fn strict_and_extension_controls_distinguish_shape_from_meaning() -> Result<(), Error> {
    let parsed = parse(
        "= Title\n\n// Source-only\n\n*Bold* and https://example.org[Link].",
        &Options::default(),
    )?;
    let strict = asg::export_document(parsed.document())?;
    let upstream: Value = serde_json::from_str(include_str!("../../schemas/asg/schema.json"))?;
    assert!(jsonschema::validator_for(&upstream)?.is_valid(&strict));
    let extended = asg::export_document_with_profile(parsed.document(), asg::Profile::Acdc)?;
    let schema: Value = serde_json::from_str(include_str!("../../schemas/asg/acdc-v1.json"))?;
    let validator = jsonschema::validator_for(&schema)?;
    assert!(validator.is_valid(&extended));
    let mut wrong = extended.clone();
    *wrong.pointer_mut("/header/title/0/value").ok_or("title")? = json!("Wrong");
    assert!(validator.is_valid(&wrong));
    assert_ne!(wrong, extended);
    wrong
        .as_object_mut()
        .ok_or("document")?
        .insert("unknown".into(), json!(true));
    assert!(!validator.is_valid(&wrong));
    for source in [
        "----\nLiteral\n----",
        "See <<sample>>.\n\n[[sample]]\n.Title\n====\nBody.\n====",
    ] {
        let parsed = parse(source, &Options::default())?;
        assert!(asg::export_document(parsed.document()).is_err());
    }
    Ok(())
}
