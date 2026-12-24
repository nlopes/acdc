use acdc_parser::{
    CompatibilityMode, DocumentAttributeValue, DocumentAttributes, Options, ParseResult,
    Substitution,
    ast::{BlockKind, ContentRef, InlineKind, InlineRef, TextPartRef},
    parse,
};

type Error = Box<dyn std::error::Error>;

fn read_part(part: TextPartRef<'_>) -> (&str, Vec<Substitution>) {
    (part.text(), part.substitutions().collect())
}

fn spans<'a>(value: &'a DocumentAttributeValue<'_>) -> Vec<(&'a str, usize)> {
    value
        .parts()
        .map(|part| {
            let substitutions = part.substitutions().collect::<Vec<_>>();
            assert!(
                substitutions
                    .iter()
                    .all(|stage| *stage == Substitution::SpecialChars)
            );
            (part.text(), substitutions.len())
        })
        .collect()
}

fn paragraph_content(parsed: &ParseResult) -> Result<ContentRef<'_>, Error> {
    let BlockKind::Paragraph(p) = parsed
        .document()
        .blocks()
        .next()
        .ok_or("missing paragraph")?
        .kind()
    else {
        return Err("expected paragraph".into());
    };
    Ok(p.content())
}

fn paragraph_text(parsed: &ParseResult) -> Result<String, Error> {
    paragraph_content(parsed)?
        .inlines()
        .map(|node| {
            if let InlineKind::Raw(text) = node.kind() {
                Ok(text.text())
            } else if let InlineKind::Plain(text) = node.kind() {
                Ok(text.text())
            } else {
                Err(format!("unexpected inline {:?}", node.kind()).into())
            }
        })
        .collect()
}

fn check_hard_break(
    parsed: &ParseResult,
    first: &str,
    last: &str,
    escape: bool,
) -> Result<(), Error> {
    let nodes = paragraph_content(parsed)?
        .inlines()
        .map(InlineRef::kind)
        .collect::<Vec<_>>();
    let [
        InlineKind::Raw(before),
        InlineKind::LineBreak(_),
        InlineKind::Raw(after),
    ] = nodes.as_slice()
    else {
        return Err(format!("expected two lines: {nodes:?}").into());
    };
    for (line, expected) in [(before, first), (after, last)] {
        assert_eq!(line.text(), expected);
        assert!(
            line.substitutions()
                .eq(escape.then_some(Substitution::SpecialChars))
        );
    }
    Ok(())
}

#[rstest::rstest]
#[case(
    ":label: pass:q,a[First + \\\nSecond]\n\n{label}",
    "First",
    "Second",
    false
)]
#[case(
    ":attribute-missing: drop-line\n:input: *Bold* & <B>\n:label: pass:q,a[{input} + \\\n{missing} + \\\n{input}]\n\n{label}",
    "*Bold* & <B>",
    "*Bold* & <B>",
    true
)]
fn formatted_attribute_hard_continuation(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[case] source: &str,
    #[case] first: &str,
    #[case] last: &str,
    #[case] escape: bool,
) -> Result<(), Error> {
    let parsed = parse(
        source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    assert!(parsed.warnings().is_empty(), "{:?}", parsed.warnings());
    check_hard_break(&parsed, first, last, escape)
}

#[rstest::rstest]
#[case("pass:normal[pass:[A + \\\nB]]", "{x}{missing}{x}")]
#[case("pass:normal[pass:[A + \\\nB]]", "pass:q,a[{x}{missing}{x}]")]
#[case("pass:q,a[A + \\\nB]", "{x}{missing}{x}")]
fn repeated_references_keep_the_join_after_line_selection(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[case] value: &str,
    #[case] alias: &str,
) -> Result<(), Error> {
    let source = format!(":attribute-missing: drop-line\n:x: {value}\n:y: {alias}\n\n{{y}}");
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let text = parsed
        .document()
        .attributes()
        .get("y")
        .and_then(|v| v.text());
    assert_eq!(text, Some("A + \\\nB"));
    check_hard_break(&parsed, "A", "B", false)
}

#[rstest::rstest]
fn nested_plus_spans_protect_references(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values("+", "++", "+++")] delimiter: &str,
    #[values("known", "missing")] name: &str,
    #[values("drop", "drop-line")] policy: &str,
) -> Result<(), Error> {
    let source = format!(
        ":attribute-missing: {policy}\n:known: Early\n:x: pass:m[pass:normal[Before {delimiter}{{{name}}}{delimiter} After]]\n:known: Late\n\n{{x}}"
    );
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let expected = format!("Before {{{name}}} After");
    assert_eq!(
        parsed
            .document()
            .attributes()
            .get("x")
            .and_then(|v| v.text()),
        Some(expected.as_str())
    );
    let displayed = paragraph_text(&parsed)?;
    assert_eq!(displayed, expected);
    Ok(())
}

#[rstest::rstest]
fn nested_bracket_escapes_have_one_scalar_value(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values("a", "c", "")] profile: &str,
) -> Result<(), Error> {
    let path = if profile == "a" { "{site}" } else { "docs" };
    let source = format!(
        ":site: docs\n:dest: pass:normal[pass:{profile}[{path}/a\\]b]]\n:site: later\n\nifeval::[\"{{dest}}\" == \"docs/a]b\"]\nlink:{{dest}}[Go]\nendif::[]"
    );
    let source = if mode == CompatibilityMode::Draft {
        format!("def::dest[docs/a]b]\n{source}")
    } else {
        source
    };
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    assert_eq!(
        parsed
            .document()
            .attributes()
            .get("dest")
            .and_then(|v| v.text()),
        Some("docs/a]b")
    );
    let BlockKind::Paragraph(p) = parsed
        .document()
        .blocks()
        .next()
        .ok_or("missing conditional output")?
        .kind()
    else {
        return Err("expected paragraph".into());
    };
    let InlineKind::Link(link) = p.content().inlines().next().ok_or("missing link")?.kind() else {
        return Err("expected link".into());
    };
    assert_eq!(link.target().to_string(), "docs/a]b");
    Ok(())
}

#[rstest::rstest]
#[case("drop", "{optional}", "Guide +")]
#[case("drop-line", "{optional}", "Guide +")]
#[case("drop", "{optional}Last", "Guide + \\\nLast")]
#[case("drop-line", "{optional} + \\\nLast", "Guide + \\\nLast")]
fn missing_reference_only_ends_a_dangling_continuation(
    #[case] policy: &str,
    #[case] tail: &str,
    #[case] expected: &str,
) -> Result<(), Error> {
    let source =
        format!(":attribute-missing: {policy}\n:label: pass:a,c[Guide + \\\n{tail}]\n\nBody.");
    let parsed = parse(&source, &Options::default())?;
    let label = parsed
        .document()
        .attributes()
        .get("label")
        .ok_or("missing label")?;
    let parts = spans(label);
    assert!(parts.iter().all(|(_, escapes)| *escapes == 1));
    assert_eq!(
        parts.iter().map(|(text, _)| *text).collect::<String>(),
        expected
    );
    Ok(())
}

#[rstest::rstest]
#[case("{missing}{part}", 0)]
#[case("pass:a,c[{missing}{part}]", 1)]
#[case("pass:c,a[{missing}{part}]", 0)]
fn drop_line_preserves_expanded_parts(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[case] expression: &str,
    #[case] escapes: usize,
) -> Result<(), Error> {
    let source = format!(
        ":attribute-missing: drop-line\n:part: pass:[A + \\\nGuía &]\n:label: {expression}\n\nifeval::[\"{{label}}\" == \"Guía &\"]\nVisible.\nendif::[]"
    );
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let label = parsed
        .document()
        .attributes()
        .get("label")
        .ok_or("missing label")?;
    assert_eq!(spans(label), [("Guía &", escapes)]);
    assert_eq!(
        parsed.preprocessed_source().contains("Visible."),
        mode == CompatibilityMode::Asciidoctor
    );
    Ok(())
}

#[rstest::rstest]
fn attribute_parts_preserves_definition_order_and_aliases(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let parsed = parse(
        ":raw: pass:[<raw> &]\n:ordinary: <value> &\n:ac: pass:a,c[{raw}]\n:ca: pass:c,a[{raw}]\n:double: pass:a,c[{ordinary}]\n:alias: before {ac} / {ca} after\n:raw: Late\n\nBody.",
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let attributes = parsed.document().attributes();
    for (name, expected) in [
        ("ordinary", vec![("<value> &", 1)]),
        ("ac", vec![("<raw> &", 1)]),
        ("ca", vec![("<raw> &", 0)]),
        ("double", vec![("<value> &", 2)]),
        (
            "alias",
            vec![
                ("before ", 1),
                ("<raw> &", 1),
                (" / ", 1),
                ("<raw> &", 0),
                (" after", 1),
            ],
        ),
    ] {
        let value = attributes.get(name).ok_or("missing attribute")?;
        assert_eq!(spans(value), expected, "{name}");
        assert_eq!(
            value.text(),
            Some(
                expected
                    .iter()
                    .map(|(text, _)| *text)
                    .collect::<String>()
                    .as_str()
            )
        );
    }
    Ok(())
}

#[rstest::rstest]
fn attribute_parts_survives_snapshot_reuse(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let options = Options::builder().with_compatibility_mode(mode).build()?;
    let parsed = parse(
        ":label: pass:c[Literal &amp; and &#169;]\n\n{label}",
        &options,
    )?;
    let snapshot = DocumentAttributes::from(parsed.document().attributes()).to_static();
    let value = snapshot.get("label").ok_or("missing label")?;
    assert_eq!(value.text(), Some("Literal &amp; and &#169;"));
    assert_eq!(spans(value), [("Literal &amp; and &#169;", 1)]);
    assert_eq!(spans(&value.clone().into_static()), spans(value));
    let reparsed = parse(
        "{label}",
        &options
            .into_builder()
            .build_with_document_attributes(snapshot),
    )?;
    for document in [parsed.document(), reparsed.document()] {
        let references = document
            .content_occurrences()
            .flat_map(|field| field.content().inlines())
            .filter_map(|node| {
                if let InlineKind::CharacterReference(reference) = node.kind() {
                    Some(reference.kind().to_string())
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        assert_eq!(references, ["&amp;", "&#169;"]);
    }
    Ok(())
}

#[test]
fn attribute_parts_keeps_caller_overrides_literal() -> Result<(), Error> {
    let options = Options::builder()
        .with_attribute("toc-title", "Caller &amp; <title>")
        .build()?;
    let parsed = parse(":toc-title: pass:c[Document]\n\nBody.", &options)?;
    let value = parsed
        .document()
        .attributes()
        .get("toc-title")
        .ok_or("missing title")?;
    assert_eq!(value.text(), Some("Caller &amp; <title>"));
    assert_eq!(spans(value), [("Caller &amp; <title>", 1)]);
    Ok(())
}

#[test]
fn attribute_parts_uses_neutral_text_for_conditions_and_paths() -> Result<(), Error> {
    let directory = tempfile::tempdir()?;
    std::fs::write(directory.path().join("A & B.adoc"), "Included.\n")?;
    let options = Options::builder()
        .with_base_dir(directory.path())
        .with_safe_mode(acdc_parser::SafeMode::Unsafe)
        .build()?;
    let parsed = parse(
        ":label: pass:c[A & <B>]\n:expected: A & <B>\n:chapter: pass:c[A & B]\n\nifeval::[\"{label}\" == \"{expected}\"]\nMatched.\nendif::[]\n\ninclude::{chapter}.adoc[]\n",
        &options,
    )?;
    assert!(parsed.preprocessed_source().contains("Matched."));
    assert!(parsed.preprocessed_source().contains("Included."));
    assert!(!parsed.preprocessed_source().contains("include::"));
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case("pass:[<é> &]", vec![])]
#[case("pass:c[<é> &]", vec![Substitution::SpecialChars])]
fn attributes_and_inline_passthroughs_share_a_text_piece_view(
    #[case] source: &str,
    #[case] substitutions: Vec<Substitution>,
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let parsed = parse(
        &format!(":value: {source}\n\n{source}"),
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let document = parsed.document();
    let value = document
        .attributes()
        .get("value")
        .ok_or("missing attribute")?;
    let parts = value.parts().map(read_part).collect::<Vec<_>>();
    assert_eq!(parts, [("<é> &", substitutions)]);
    let BlockKind::Paragraph(paragraph) =
        document.blocks().next().ok_or("missing paragraph")?.kind()
    else {
        return Err("expected paragraph".into());
    };
    let raw_parts = paragraph
        .content()
        .inlines()
        .map(|inline| {
            let InlineKind::Raw(raw) = inline.kind() else {
                return Err("expected lowered passthrough");
            };
            Ok(read_part(raw.text_part()))
        })
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(raw_parts, parts);
    Ok(())
}

#[test]
fn attribute_parts_preserve_empty_values_and_integer_spelling() -> Result<(), Error> {
    let options = Options::builder()
        .with_attribute("max-include-depth", "0003")
        .build()?;
    let parsed = parse(":present:\n:empty: pass:[]\n\nBody.", &options)?;
    let attributes = parsed.document().attributes();
    let presence = attributes.get("present").ok_or("missing presence")?;
    assert!(presence.is_presence());
    assert_eq!(presence.text(), None);
    assert_eq!(presence.parts().count(), 0);
    let empty = attributes.get("empty").ok_or("missing empty value")?;
    assert_eq!(empty.text(), Some(""));
    assert_eq!(empty.parts().count(), 0);
    let integer = attributes
        .get("max-include-depth")
        .ok_or("missing integer")?;
    assert_eq!(integer.as_integer(), Some(3));
    assert_eq!(
        integer.parts().map(read_part).collect::<Vec<_>>(),
        [("0003", vec![Substitution::SpecialChars])]
    );
    Ok(())
}
