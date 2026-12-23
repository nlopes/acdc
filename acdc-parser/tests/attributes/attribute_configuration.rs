use std::error::Error as _;

use acdc_parser::{
    AttributeValue, CompatibilityMode, DocumentAttributeValue, DocumentAttributes, ErrorKind,
    Options, OptionsError, SafeMode, parse,
};

type Error = Box<dyn std::error::Error>;

#[test]
fn builder_owns_temporary_attribute_inputs() -> Result<(), Error> {
    let builder = {
        let name = String::from("audience");
        let value = String::from("editors");
        Options::builder()
            .with_attribute(name.as_str(), value.as_str())
            .with_default_attribute("team", value.as_str())
    };
    let options = builder.build()?;
    for name in ["audience", "team"] {
        assert_eq!(
            options
                .document_attributes()
                .get(name)
                .and_then(DocumentAttributeValue::text),
            Some("editors")
        );
    }
    Ok(())
}

#[test]
fn reopening_options_can_disable_flags_and_clear_the_registry() -> Result<(), Error> {
    let enabled = Options::builder()
        .with_strict(true)
        .with_unknown_block_macro_warnings(true)
        .with_force_local_file_xrefs(true)
        .with_extension_registry(acdc_parser::extensions::Registry::default())
        .with_attribute("team", "editors")
        .build()?;
    assert!(enabled.strict());
    assert!(enabled.unknown_block_macro_warnings());
    assert!(enabled.force_local_file_xrefs());
    assert!(enabled.extension_registry().is_some());
    let disabled = enabled
        .into_builder()
        .with_strict(false)
        .with_unknown_block_macro_warnings(false)
        .with_force_local_file_xrefs(false)
        .with_extension_registry(None)
        .build()?;
    assert!(!disabled.strict());
    assert!(!disabled.unknown_block_macro_warnings());
    assert!(!disabled.force_local_file_xrefs());
    assert!(disabled.extension_registry().is_none());
    assert_eq!(
        disabled
            .document_attributes()
            .get("team")
            .and_then(DocumentAttributeValue::text),
        Some("editors")
    );
    Ok(())
}

#[rstest::rstest]
fn processor_convenience_flags_use_final_defaults(
    #[values(false, true)] bulk_defaults: bool,
) -> Result<(), Error> {
    let defaults = [
        ("backend", "html5"),
        ("basebackend", "html"),
        ("filetype", "html"),
        ("doctype", "book"),
        ("backend-old", ""),
        ("backend-html5-doctype-article", ""),
        ("basebackend-old", ""),
        ("basebackend-html-doctype-article", ""),
        ("filetype-old", ""),
        ("doctype-article", ""),
    ];
    let builder = Options::builder()
        .with_attribute("backend-forged", "")
        .with_attribute("outfilesuffix", ".custom");
    let options = if bulk_defaults {
        builder.with_defaults(defaults)
    } else {
        defaults
            .into_iter()
            .fold(builder, |builder, (name, value)| {
                builder.with_default_attribute(name, value)
            })
    }
    .build()?;
    let attributes = options.document_attributes();
    for name in [
        "backend-html5",
        "backend-html5-doctype-book",
        "basebackend-html",
        "basebackend-html-doctype-book",
        "filetype-html",
        "doctype-book",
    ] {
        assert!(attributes.contains_key(name), "missing {name}");
    }
    for name in [
        "backend-old",
        "backend-forged",
        "backend-html5-doctype-article",
        "basebackend-old",
        "basebackend-html-doctype-article",
        "filetype-old",
        "doctype-article",
    ] {
        assert!(!attributes.contains_key(name), "stale {name}");
    }
    assert_eq!(
        attributes
            .get("outfilesuffix")
            .and_then(|value| value.text()),
        Some(".custom")
    );
    Ok(())
}

#[test]
fn mixed_case_backend_flags_keep_asciidoctor_conditional_output() -> Result<(), Error> {
    let input = "ifdef::backend-MyBackend[MIXED]\nifdef::backend-mybackend[LOWER]\n";
    for (backend, expected) in [("MyBackend", ""), ("mybackend", "MIXED\nLOWER")] {
        let options = Options::builder()
            .with_compatibility_mode(CompatibilityMode::Asciidoctor)
            .with_default_attribute("backend", backend)
            .build()?;
        let parsed = parse(input, &options)?;
        assert_eq!(parsed.preprocessed_source(), expected);
        let attrs = parsed.document().attributes();
        assert_eq!(
            attrs.get("backend").and_then(DocumentAttributeValue::text),
            Some(backend)
        );
        assert_eq!(
            attrs.substitute_attributes("{backend-MyBackend}|{backend-mybackend}"),
            if backend == "MyBackend" {
                "{backend-MyBackend}|{backend-mybackend}"
            } else {
                "|"
            }
        );
    }
    Ok(())
}

#[rstest::rstest]
fn generated_assignments_are_readable_by_their_stored_names(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .with_defaults([
            ("backend", "MyBackend"),
            ("basebackend", "MyBase"),
            ("doctype", "MyDoc"),
            ("filetype", "MyType"),
        ])
        .build()?;
    let configured = options.document_attributes();
    assert!(
        configured
            .assignments()
            .any(|(name, _)| name == "filetype-MyType")
    );
    for (name, value) in configured.assignments() {
        assert_eq!(configured.assignment(name), Some(value), "{name}");
        assert!(configured.is_explicit(name), "{name}");
    }
    let parsed = parse("Text", &options)?;
    let header = parsed.document().attributes();
    for name in [
        "backend-MyBackend",
        "basebackend-MyBase",
        "doctype-MyDoc",
        "backend-MyBackend-doctype-MyDoc",
        "basebackend-MyBase-doctype-MyDoc",
    ] {
        assert!(header.assignment(name).is_some(), "{name}");
        assert!(header.is_explicit(name), "{name}");
    }
    Ok(())
}

#[test]
fn reopening_options_preserves_defaults_overrides_and_parse_settings() -> Result<(), Error> {
    let options = Options::builder()
        .with_safe_mode(acdc_parser::SafeMode::Safe)
        .with_strict(true)
        .with_defaults([("name", "default")])
        .with_attributes([("locked", "caller"), ("max-include-depth", "064")])
        .build()?;
    let options = options
        .into_builder()
        .with_attribute("locked", "replacement")
        .build()?;
    assert_eq!(options.safe_mode(), acdc_parser::SafeMode::Safe);
    assert!(options.strict());
    let parsed = parse(":name: document\n:locked: document\n\nContent.\n", &options)?;
    let attributes = parsed.document().attributes();
    assert_eq!(
        attributes
            .get("name")
            .and_then(DocumentAttributeValue::as_str),
        Some("document")
    );
    assert_eq!(
        attributes
            .get("locked")
            .and_then(DocumentAttributeValue::as_str),
        Some("replacement")
    );
    assert_eq!(
        attributes
            .get("max-include-depth")
            .and_then(DocumentAttributeValue::text),
        Some("064")
    );
    Ok(())
}

#[test]
fn configuration_is_validated_before_parsing() -> Result<(), Error> {
    let builder = Options::builder().with_attribute("max-include-depth", "invalid");
    let expected = OptionsError::InvalidAttribute {
        name: "max-include-depth".into(),
        value: "invalid".into(),
        expected: "a complete non-negative integer",
    };
    assert_eq!(builder.clone().build().err().as_ref(), Some(&expected));
    let error = Options::from_attributes([("max-include-depth", "invalid")])
        .err()
        .ok_or("accepted an invalid attribute")?;
    assert_eq!(error, expected);

    let error = acdc_parser::Error::from(error);
    assert_eq!(error.kind(), ErrorKind::InvalidAttribute);
    assert!(error.location().is_none());
    assert_eq!(
        error.advice(),
        Some("Use a value in the attribute's documented domain")
    );
    assert_eq!(error.to_string(), "Invalid parser options");
    assert_eq!(
        error
            .source()
            .and_then(|cause| cause.downcast_ref::<OptionsError>()),
        Some(&expected)
    );

    let options = builder.with_attribute("max-include-depth", "064").build()?;
    assert_eq!(
        options
            .document_attributes()
            .get("max-include-depth")
            .and_then(|value| value.text()),
        Some("064")
    );
    assert_eq!(
        options
            .document_attributes()
            .get("max-include-depth")
            .and_then(DocumentAttributeValue::as_integer),
        Some(64)
    );
    Ok(())
}

#[test]
fn replacing_inputs_discards_invalid_values() -> Result<(), Error> {
    let inputs = [("name", "caller")];
    let options = Options::builder()
        .with_attribute("max-include-depth", "invalid")
        .with_attributes(inputs)
        .build()?;
    let parsed = parse(":name: document\n\n{name}\n", &options)?;
    assert_eq!(
        parsed
            .document()
            .attributes()
            .get("name")
            .and_then(|value| value.text()),
        Some("caller")
    );
    assert!(
        !options
            .document_attributes()
            .is_explicit("max-include-depth")
    );
    Ok(())
}

#[test]
fn defaults_have_the_same_precedence_in_either_builder_order() -> Result<(), Error> {
    let defaults = [
        ("name", "default"),
        ("other", "default"),
        ("backend", "pdf"),
    ];
    let options = [
        Options::builder()
            .with_defaults(defaults)
            .with_attribute("name", "caller")
            .with_attribute("backend", "spoofed")
            .build()?,
        Options::builder()
            .with_attribute("name", "caller")
            .with_attribute("backend", "spoofed")
            .with_defaults(defaults)
            .build()?,
    ];
    for options in options {
        let parsed = parse(
            ":name: document\n:other: document\n:backend: spoofed\n\nContent.\n",
            &options,
        )?;
        assert_eq!(
            parsed
                .document()
                .attributes()
                .get("name")
                .and_then(|value| value.text()),
            Some("caller")
        );
        assert_eq!(
            parsed
                .document()
                .attributes()
                .get("other")
                .and_then(|value| value.text()),
            Some("document")
        );
        assert_eq!(
            parsed
                .document()
                .attributes()
                .get("backend")
                .and_then(|value| value.text()),
            Some("pdf")
        );
    }
    Ok(())
}

#[rstest::rstest]
fn explicit_overrides_and_defaults_resolve_before_document_entries(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let names = ["project", "figure-caption", "user-home"];
    for hard in [
        None,
        Some(AttributeValue::None),
        Some(AttributeValue::from("hard")),
    ] {
        for soft in [
            None,
            Some(AttributeValue::Bool(false)),
            Some(AttributeValue::from("soft")),
        ] {
            let overrides = names
                .into_iter()
                .filter_map(|name| hard.clone().map(|value| (name.to_uppercase(), value)))
                .collect::<Vec<_>>();
            let defaults = names
                .into_iter()
                .filter_map(|name| soft.clone().map(|value| (name, value)))
                .collect::<Vec<_>>();
            let (initial, assigned) = match (&hard, &soft) {
                (Some(AttributeValue::None), _) => {
                    ([None, None, Some(".")], [None, None, Some(".")])
                }
                (Some(_), _) => ([Some("hard"); 3], [Some("hard"); 3]),
                (None, Some(AttributeValue::Bool(false))) => (
                    [None, None, Some(".")],
                    [Some("doc"), Some("doc"), Some(".")],
                ),
                (None, Some(_)) => ([Some("soft"); 3], [Some("doc"); 3]),
                (None, None) => (
                    [None, Some("Figure"), Some(".")],
                    [Some("doc"), Some("doc"), Some(".")],
                ),
            };
            for builder in [
                Options::builder()
                    .with_attributes(overrides.clone())
                    .with_defaults(defaults.clone()),
                Options::builder()
                    .with_defaults(defaults)
                    .with_attributes(overrides),
            ] {
                let options = builder
                    .with_compatibility_mode(mode)
                    .with_safe_mode(SafeMode::Server)
                    .build()?;
                for (input, expected) in [
                    ("= Title\n\nContent.", initial),
                    (
                        "= Title\n:project: doc\n:figure-caption: doc\n:user-home: doc\n\nContent.",
                        assigned,
                    ),
                ] {
                    let result = parse(input, &options)?;
                    let header = result.document().attributes();
                    let actual =
                        names.map(|name| header.get(name).and_then(DocumentAttributeValue::text));
                    assert_eq!(actual, expected, "{hard:?} {soft:?} {input}");
                }
            }
        }
    }
    Ok(())
}

#[test]
fn last_caller_assignment_wins_regardless_of_case() -> Result<(), Error> {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder()
            .with_attribute("project", "first")
            .with_attribute("PROJECT", "second")
            .with_attribute("project", "last")
            .with_default_attribute("team", "first")
            .with_default_attribute("TEAM", "second")
            .with_compatibility_mode(mode);
        for (name, expected) in [
            ("project", "last"),
            ("PROJECT", "last"),
            ("team", "second"),
            ("TEAM", "second"),
        ] {
            assert_eq!(options.attribute(name), Some(&expected.into()));
        }
        let options = options.build()?;
        let parsed = parse("{project} {PROJECT} {team} {TEAM}", &options)?;
        let attrs = parsed.document().attributes();
        let actual = attrs.substitute_attributes("{project} {PROJECT} {team} {TEAM}");
        assert_eq!(actual, "last last second second");
    }
    Ok(())
}

#[test]
fn input_removal_restores_defaults_but_unset_masks_them() -> Result<(), Error> {
    let mut inputs = std::collections::HashMap::from([("figure-caption", AttributeValue::None)]);
    assert!(inputs.contains_key("figure-caption"));
    assert_eq!(
        Options::builder()
            .with_attributes(inputs.clone())
            .with_defaults([("figure-caption", "Custom")])
            .build()?
            .document_attributes()
            .get("figure-caption"),
        None
    );

    assert_eq!(inputs.remove("figure-caption"), Some(AttributeValue::None));
    assert_eq!(
        Options::from_attributes(inputs)?
            .document_attributes()
            .get("figure-caption")
            .and_then(|value| value.text()),
        Some("Figure")
    );
    Ok(())
}

#[test]
fn rebuilding_inputs_keeps_values_but_not_previous_assignment_policy() -> Result<(), Error> {
    let parsed = parse(
        ":name: document\n:figure-caption!:\n\nContent.\n",
        &Options::default(),
    )?;
    let inputs = DocumentAttributes::from(parsed.document().attributes())
        .into_static()
        .into_inputs();
    let options = Options::from_attributes(inputs)?;
    let reparsed = parse(
        ":name: replacement\n:figure-caption: Replacement\n\nContent.\n",
        &options,
    )?;
    assert_eq!(
        reparsed
            .document()
            .attributes()
            .get("name")
            .and_then(|value| value.text()),
        Some("document")
    );
    assert_eq!(reparsed.document().attributes().get("figure-caption"), None);
    Ok(())
}

#[test]
fn reusing_a_snapshot_does_not_turn_universal_defaults_into_overrides() -> Result<(), Error> {
    let parsed = parse("", &Options::default())?;
    let inputs = DocumentAttributes::from(parsed.document().attributes())
        .into_static()
        .into_inputs();
    let options = Options::from_attributes(inputs)?;
    assert!(!options.document_attributes().is_explicit("figure-caption"));
    let parsed = parse(":figure-caption: Custom\n\nContent.\n", &options)?;
    assert_eq!(
        parsed
            .document()
            .attributes()
            .get("figure-caption")
            .and_then(|value| value.text()),
        Some("Custom")
    );
    Ok(())
}

#[test]
fn building_inputs_retains_owned_text_allocations() -> Result<(), Error> {
    let name = String::from("custom-name");
    let value = String::from("custom-value");
    let name_address = name.as_ptr();
    let value_address = value.as_ptr();
    let options = Options::from_attributes([(name, value)])?;
    let (name, value) = options
        .document_attributes()
        .iter()
        .find(|(name, _)| *name == "custom-name")
        .ok_or("missing input")?;
    let value = value.as_str().ok_or("expected text")?;
    assert_eq!(name.as_ptr(), name_address);
    assert_eq!(value.as_ptr(), value_address);
    Ok(())
}

#[test]
fn document_empty_expansion_stays_distinct_from_presence() -> Result<(), Error> {
    let options = Options::builder()
        .with_attribute("empty-source", "")
        .build()?;
    let parsed = parse(
        "= T\n:present:\n:expanded: {empty-source}\n\nContent.\n",
        &options,
    )?;
    let attributes = parsed.document().attributes();
    assert!(
        attributes
            .get("present")
            .is_some_and(DocumentAttributeValue::is_presence)
    );
    assert_eq!(
        attributes
            .get("expanded")
            .and_then(DocumentAttributeValue::text),
        Some("")
    );
    assert!(
        !attributes
            .get("expanded")
            .is_some_and(DocumentAttributeValue::is_presence)
    );
    Ok(())
}
