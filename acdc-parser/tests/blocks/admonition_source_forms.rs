use acdc_parser::{
    AdmonitionForm, AdmonitionVariant, CompatibilityMode, Location, Options, SafeMode,
    ast::{BlockKind, BlockRef},
    edit::{Admonition, Block},
    parse, parse_file,
};

type Error = Box<dyn std::error::Error>;

#[rstest::rstest]
fn native_admonitions_retain_real_source_forms(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/tests/admonition_source_forms.adoc");
    let parsed = parse_file(
        &source,
        &Options::builder()
            .with_safe_mode(SafeMode::Unsafe)
            .with_compatibility_mode(mode)
            .build()?,
    )?;
    let value = serde_json::to_value(parsed.document())?;
    let blocks = value
        .get("blocks")
        .and_then(serde_json::Value::as_array)
        .ok_or("blocks")?;
    let expected = [
        ("paragraph", None),
        ("paragraph", None),
        ("indented", None),
        ("delimited", Some("======")),
        ("delimited", Some("--")),
        ("delimited", Some("========")),
    ];
    assert!(blocks.len() >= expected.len());
    for (block, (form, delimiter)) in blocks.iter().zip(expected) {
        assert_eq!(block.get("name"), Some(&serde_json::json!("admonition")));
        assert_eq!(block.get("form"), Some(&serde_json::json!(form)));
        assert_eq!(
            block.get("delimiter").and_then(serde_json::Value::as_str),
            delimiter
        );
    }
    Ok(())
}

#[rstest::rstest]
fn admonition_reads_and_prepared_copies_preserve_source_form(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    for (source, expected) in [
        ("NOTE: Text.", AdmonitionForm::Paragraph),
        ("[TIP]\nText.", AdmonitionForm::Paragraph),
        ("[IMPORTANT]\n    Text.", AdmonitionForm::Indented),
        (
            "[WARNING]\n======\nText.\n======",
            AdmonitionForm::Delimited("======"),
        ),
        ("[CAUTION]\n--\nText.\n--", AdmonitionForm::Delimited("--")),
    ] {
        let parsed = parse(
            source,
            &Options::builder().with_compatibility_mode(mode).build()?,
        )?;
        let block = parsed.document().blocks().next().ok_or("admonition")?;
        let BlockKind::Admonition(admonition) = block.kind() else {
            return Err("admonition".into());
        };
        assert_eq!(admonition.form(), expected);
        assert_eq!(
            admonition.simple_paragraph().is_some(),
            matches!(
                expected,
                AdmonitionForm::Paragraph | AdmonitionForm::Indented
            )
        );
        let copied = Block::from(block);
        assert!(matches!(copied, Block::Admonition(_)));
        assert_eq!(
            Some(&serde_json::to_value(&copied)?),
            serde_json::to_value(parsed.document())?.pointer("/blocks/0")
        );
    }
    Ok(())
}

#[test]
fn constructed_admonitions_do_not_invent_source_delimiters() -> Result<(), Error> {
    let owner = Block::Admonition(Admonition::new(
        AdmonitionVariant::Note,
        Vec::new(),
        Location::default(),
    ));
    let BlockKind::Admonition(admonition) = BlockRef::from(&owner).kind() else {
        return Err("constructed admonition".into());
    };
    assert_eq!(admonition.form(), AdmonitionForm::Unspecified);
    let value = serde_json::to_value(&owner)?;
    assert!(value.get("form").is_none());
    assert!(value.get("delimiter").is_none());
    Ok(())
}
