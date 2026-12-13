use acdc_parser::{
    CompatibilityMode, Options, Substitution, SubstitutionOp, SubstitutionSpec,
    ast::{AttributeValueRef, BlockKind, BlockRef, InlineKind, InlineRef, SubstitutionSpecRef},
    parse,
};
use serde_json::json;

type Error = Box<dyn std::error::Error>;

#[test]
fn substitution_metadata_preserves_absent_empty_and_populated_values() -> Result<(), Error> {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        let parsed = parse("Text.", &options)?;
        let value = serde_json::to_value(parsed.document())?;
        assert_eq!(value.pointer("/blocks/0/metadata"), None);

        for (source, expected) in [
            ("[subs=none]\nText.", json!([])),
            ("[subs=\"\"]\nText.", json!([])),
            (
                "[subs=\"n,-macros,q\"]\nText.",
                json!(["n", "-macros", "q"]),
            ),
            (
                "[subs=\"attributes+,-callouts,+quotes\"]\nText.",
                json!(["attributes+", "-callouts", "+quotes"]),
            ),
        ] {
            let parsed = parse(source, &options)?;
            let value = serde_json::to_value(parsed.document())?;
            assert_eq!(
                value.pointer("/blocks/0/metadata"),
                Some(&json!({"substitutions": expected})),
                "{source}"
            );
        }
    }

    for (spec, expected) in [
        (SubstitutionSpec::Explicit(Vec::new()), json!([])),
        (SubstitutionSpec::Source(Vec::new()), json!([])),
        (SubstitutionSpec::Modifiers(Vec::new()), json!([])),
        (
            SubstitutionSpec::Source(vec!["n".into(), "-macros".into(), "q".into()]),
            json!(["n", "-macros", "q"]),
        ),
        (
            SubstitutionSpec::Explicit(vec![Substitution::SpecialChars, Substitution::Quotes]),
            json!(["special_chars", "quotes"]),
        ),
        (
            SubstitutionSpec::Modifiers(vec![
                SubstitutionOp::Prepend(Substitution::Attributes),
                SubstitutionOp::Remove(Substitution::Callouts),
                SubstitutionOp::Append(Substitution::Quotes),
            ]),
            json!(["attributes+", "-callouts", "+quotes"]),
        ),
    ] {
        assert_eq!(spec, spec.clone());
        assert_eq!(serde_json::to_value(&spec)?, expected);
    }
    Ok(())
}

#[test]
fn public_substitution_resolution_is_available_in_every_build() {
    let operations = vec![
        SubstitutionOp::Remove(Substitution::Callouts),
        SubstitutionOp::Prepend(Substitution::Attributes),
        SubstitutionOp::Append(Substitution::Quotes),
    ];
    let expected = vec![
        Substitution::Attributes,
        Substitution::SpecialChars,
        Substitution::Quotes,
    ];
    assert_eq!(
        SubstitutionSpec::apply_modifiers(&operations, Substitution::VERBATIM),
        expected
    );
    assert_eq!(
        SubstitutionSpec::Modifiers(operations).resolve(Substitution::VERBATIM),
        expected
    );
    assert_eq!(
        SubstitutionSpec::Source(vec![
            "verbatim".into(),
            "-callouts".into(),
            "attributes+".into(),
            "q".into()
        ])
        .resolve(Substitution::NORMAL),
        expected
    );
    assert_eq!(
        SubstitutionSpec::Explicit(Vec::new()).resolve(Substitution::NORMAL),
        []
    );
    assert_eq!(
        SubstitutionSpec::Modifiers(Vec::new()).resolve(Substitution::NORMAL),
        Substitution::NORMAL
    );
}

#[test]
fn block_substitutions_are_available_in_both_modes_and_every_build() -> Result<(), Error> {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let parsed = parse(
            "[subs=none]\n*Bold*",
            &Options::builder().with_compatibility_mode(mode).build()?,
        )?;
        let [BlockKind::Paragraph(block)] = &*parsed
            .document()
            .blocks()
            .map(BlockRef::kind)
            .collect::<Vec<_>>()
        else {
            return Err("expected a paragraph".into());
        };
        assert!(
            matches!(&*block.content().inlines().map(InlineRef::kind).collect::<Vec<_>>(), [InlineKind::Plain(text)] if text.text() == "*Bold*")
        );
        assert_eq!(
            block.metadata().attributes().get("subs"),
            Some(AttributeValueRef::Substitutions(SubstitutionSpecRef::from(
                &SubstitutionSpec::Explicit(Vec::new())
            )))
        );
        assert_eq!(parsed.warnings(), []);
        assert!(parsed.source_recovery().is_none());
    }
    Ok(())
}
