use acdc_parser::{
    AttributeValue, CompatibilityMode, ElementAttributes, Options, Substitution,
    ast::{AttributeValueRef, BlockKind, InlineKind},
    extensions::{BlockBuilder, BlockStyle, RawBlockContext, RawBlockInput, Registry},
    parse,
};
use serde_json::{Value, json};

type TestError = Box<dyn std::error::Error>;

#[rstest::rstest]
fn document_json_keeps_semantic_types_and_body_order(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), TestError> {
    let source = "= Values\n:toc:\n:toclevels: 03\n:max-include-depth: 03\n:custom-presence:\n:custom-number-text: 007\n\nBody.\n\n:toc!:\n:toc:\n:toclevels: 02\n:max-include-depth: 02\n:custom-presence!:\n:custom-presence:\n\nAfter.\n";
    let parsed = parse(
        source,
        &Options::builder()
            .with_compatibility_mode(mode)
            .with_attribute("max-include-depth", "03")
            .build()?,
    )?;
    let doc = parsed.document();
    assert_eq!(
        doc.attributes()
            .get("max-include-depth")
            .and_then(acdc_parser::DocumentAttributeValue::as_integer),
        Some(3)
    );
    assert_eq!(
        doc.attributes()
            .get("max-include-depth")
            .and_then(acdc_parser::DocumentAttributeValue::text),
        Some("03")
    );
    let value = serde_json::to_value(doc)?;
    assert_eq!(value.pointer("/attributes/toc"), Some(&json!(true)));
    assert_eq!(
        value.pointer("/attributes/max-include-depth"),
        Some(&json!(3))
    );
    assert_eq!(value.pointer("/attributes/toclevels"), Some(&json!("03")));
    assert_eq!(
        value.pointer("/attributes/custom-presence"),
        Some(&json!(true))
    );
    assert_eq!(
        value.pointer("/attributes/custom-number-text"),
        Some(&json!("007"))
    );
    let events = value
        .get("blocks")
        .and_then(Value::as_array)
        .ok_or("blocks")?
        .iter()
        .filter(|node| node.get("type").and_then(Value::as_str) == Some("attribute"))
        .map(|node| (node.get("name").cloned(), node.get("value").cloned()))
        .collect::<Vec<_>>();
    assert_eq!(
        events,
        [
            (Some(json!("toc")), Some(json!(false))),
            (Some(json!("toc")), Some(json!(true))),
            (Some(json!("toclevels")), Some(json!("02"))),
            (Some(json!("custom-presence")), Some(json!(false))),
            (Some(json!("custom-presence")), Some(json!(true))),
        ]
    );
    Ok(())
}

#[test]
fn scalar_metadata_does_not_apply_document_toc_encoding() -> Result<(), TestError> {
    // No source spells a boolean block attribute; a style default supplies one.
    let mut defaults = ElementAttributes::default();
    defaults.set("toc".into(), AttributeValue::Bool(true));
    let mut registry = Registry::builder();
    registry.register(
        BlockStyle::raw(
            "carrier",
            [RawBlockContext::Listing],
            |_: RawBlockInput<'_>| Ok(Some(BlockBuilder::paragraph("Text."))),
        )
        .with_defaults(defaults),
    )?;
    let options = Options::builder()
        .with_extension_registry(registry.build())
        .build()?;
    let parsed = acdc_parser::parse("[carrier]\n----\nbody\n----\n", &options)?;
    let block = parsed.document().blocks().next().ok_or("paragraph")?;
    assert_eq!(
        block.metadata().attributes().get("toc"),
        Some(AttributeValueRef::Bool(true))
    );
    let value = serde_json::to_value(parsed.document())?;
    assert_eq!(
        value.pointer("/blocks/0/metadata/attributes/toc"),
        Some(&json!(true))
    );
    Ok(())
}

#[rstest::rstest]
#[case("+++<literal> &copy;+++", "<literal> &copy;", vec![])]
#[case("pass:c[<literal> &copy;]", "<literal> &copy;", vec![Substitution::SpecialChars])]
#[case(
    "pass:c,r[<literal>]",
    "<literal>",
    vec![Substitution::SpecialChars, Substitution::Replacements]
)]
fn raw_json_retains_its_independent_substitution_policy(
    #[case] source: &str,
    #[case] text: &str,
    #[case] substitutions: Vec<Substitution>,
) -> Result<(), TestError> {
    let parsed = parse(source, &Options::default())?;
    let block = parsed.document().blocks().next().ok_or("paragraph")?;
    let BlockKind::Paragraph(paragraph) = block.kind() else {
        return Err("paragraph".into());
    };
    let inlines = paragraph.content().inlines().collect::<Vec<_>>();
    let [inline] = inlines.as_slice() else {
        return Err(format!("expected one raw node: {inlines:?}").into());
    };
    let InlineKind::Raw(raw) = inline.kind() else {
        return Err("raw".into());
    };
    assert_eq!(raw.substitutions().collect::<Vec<_>>(), substitutions);
    let native = serde_json::to_value(paragraph.content())?;
    let value = native.get(0).ok_or("raw JSON")?;
    assert_eq!(raw.text(), text);
    assert_eq!(value.get("value"), Some(&json!(text)));
    if substitutions.is_empty() {
        assert!(value.get("substitutions").is_none());
    } else {
        assert_eq!(
            value.get("substitutions"),
            Some(&serde_json::to_value(substitutions)?)
        );
    }
    Ok(())
}
