use acdc_parser::{
    CompatibilityMode, FormatKind, Options, ParseResult, Substitution,
    ast::{BlockKind, BlockRef, ContentRef, ElementIdRef, InlineKind, InlineRef},
    parse,
};
use proptest::prelude::*;

type Error = Box<dyn std::error::Error>;

#[rstest::rstest]
#[case("normal", "latexmath", r"\frac{a}{b}", r"\frac{a}{b}")]
#[case("a,q,m", "stem", "{a} +x+ {b}", "{a} x {b}")]
#[case("m,a", "asciimath", "x^{b}", "x^{b}")]
#[case("normal", "stem", "`{b} +x+`", "`{b} x`")]
fn formatted_attributes_protect_stem_references(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values("skip", "drop", "drop-line")] policy: &str,
    #[case] profile: &str,
    #[case] prefix: &str,
    #[case] formula: &str,
    #[case] expected: &str,
) -> Result<(), Error> {
    let source = format!(
        ":attribute-missing: {policy}\n:a: first\n:eq: pass:{profile}[{{a}} {prefix}:[{formula}] {{a}}]\n:a: second\n:b: late\n\nBefore {{eq}} after."
    );
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let value = format!("first {prefix}:[{expected}] first");
    assert_eq!(
        parsed
            .document()
            .attributes()
            .get("eq")
            .and_then(|v| v.text()),
        Some(value.as_str())
    );
    let stem = paragraph_content(&parsed)?
        .inlines()
        .find_map(|node| {
            if let InlineKind::Stem(stem) = node.kind() {
                Some(stem)
            } else {
                None
            }
        })
        .ok_or("missing STEM node")?;
    assert_eq!(stem.text(), expected);
    Ok(())
}

#[rstest::rstest]
#[case("`stem:[{x}]`", "`stem:[{x}]`")]
#[case(r"pass:normal[stem:[{x}\] a\\]b]", r"stem:[{x}] a\]b")]
fn nested_stem_arguments_survive_declaration(
    #[case] body: &str,
    #[case] expected: &str,
) -> Result<(), Error> {
    let source = format!(":attribute-missing: drop-line\n:eq: pass:normal[{body}]\n\n{{eq}}");
    let parsed = parse(&source, &Options::default())?;
    assert_eq!(
        parsed
            .document()
            .attributes()
            .get("eq")
            .and_then(|v| v.text()),
        Some(expected)
    );
    if body.starts_with("pass:") {
        let mut nodes = paragraph_content(&parsed)?.inlines().map(InlineRef::kind);
        assert!(matches!(nodes.next(), Some(InlineKind::Stem(stem)) if stem.text() == "{x}"));
        assert!(matches!(nodes.next(), Some(InlineKind::Raw(text)) if text.text() == r" a\]b"));
    }
    Ok(())
}

#[test]
fn stem_protection_requires_macros_and_ends_at_the_closing_bracket() -> Result<(), Error> {
    let parsed = parse(
        ":attribute-missing: drop-line\n:a: first\n:plain: pass:a,q[stem:[{a}]]\n:eq: pass:normal[stem:[{a}] {missing}]\n\n{plain} / {eq}",
        &Options::default(),
    )?;
    assert_eq!(inline_text(paragraph_content(&parsed)?)?, "stem:[first] / ");
    Ok(())
}

#[rstest::rstest]
#[case("q,a", "{input}", "skip", false)]
#[case("normal", "{input}", "skip", false)]
#[case("q,a", "{missing}{input}", "drop", false)]
#[case("q,a", "{missing} + \\\n{input}", "drop-line", false)]
#[case("a,q", "{input}", "skip", true)]
fn nested_profiles_expand_frozen_references_at_the_declared_stage(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[case] profile: &str,
    #[case] body: &str,
    #[case] policy: &str,
    #[case] bold: bool,
) -> Result<(), Error> {
    let source = format!(
        ":attribute-missing: {policy}\n:input: *Bold* & <B>\n:label: pass:normal[Keep pass:{profile}[{body}] text]\n:input: Changed\n:missing: Late\n\n{{label}}"
    );
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    assert_eq!(
        parsed
            .document()
            .attributes()
            .get("label")
            .and_then(|v| v.text()),
        Some("Keep *Bold* & <B> text")
    );
    let Some(BlockKind::Paragraph(paragraph)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing paragraph".into());
    };
    let content = paragraph.content();
    assert_eq!(active_stage(content, "q"), usize::from(bold));
    if !bold {
        assert_eq!(inline_text(content)?, "Keep *Bold* & <B> text");
    }
    assert!(content.inlines().any(|node| matches!(
        node.kind(), InlineKind::Raw(text) if text.text().contains("& <B>")
            && text.substitutions().eq([Substitution::SpecialChars])
    )));
    Ok(())
}

#[rstest::rstest]
#[case("drop-line", "Keep  text")]
#[case("drop", "Keep Other  text")]
fn nested_attribute_expansion_applies_the_original_policy(
    #[case] policy: &str,
    #[case] expected: &str,
) -> Result<(), Error> {
    let source = format!(
        ":attribute-missing: {policy}\n:label: pass:normal[Keep pass:a[Other {{missing}}] text]\n:attribute-missing: skip\n:missing: Late\n\n{{label}}"
    );
    let parsed = parse(&source, &Options::default())?;
    let label = parsed
        .document()
        .attributes()
        .get("label")
        .ok_or("missing label")?;
    assert_eq!(label.text(), Some(expected));
    let Some(BlockKind::Paragraph(paragraph)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing paragraph".into());
    };
    assert_eq!(inline_text(paragraph.content())?, expected);
    Ok(())
}

#[rstest::rstest]
#[case("`pass:[{missing}]`")]
#[case("`+{missing}+`")]
#[case("``pass:[{missing}]``")]
fn nested_passthroughs_in_monospace_protect_missing_references(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[case] code: &str,
) -> Result<(), Error> {
    let source = format!(
        ":attribute-missing: drop-line\n:label: pass:normal[Keep {code} text]\n:missing: Late\n\n{{label}}"
    );
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let Some(BlockKind::Paragraph(paragraph)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing paragraph".into());
    };
    let Some(InlineKind::Formatted(span)) =
        paragraph.content().inlines().nth(1).map(InlineRef::kind)
    else {
        return Err(format!("missing code span: {:?}", paragraph.content()).into());
    };
    assert_eq!(span.kind(), FormatKind::Monospace);
    assert_eq!(inline_text(span.content())?, "{missing}");
    Ok(())
}

#[rstest::rstest]
fn formatting_spans_a_protected_reference(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let source = ":attribute-missing: drop-line\n:label: pass:normal[*Start pass:[{missing}] end*]\n:missing: Late\n\n{label}";
    let parsed = parse(
        source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let Some(BlockKind::Paragraph(paragraph)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing paragraph".into());
    };
    let Some(InlineKind::Formatted(span)) =
        paragraph.content().inlines().next().map(InlineRef::kind)
    else {
        return Err(format!("missing bold span: {:?}", paragraph.content()).into());
    };
    assert_eq!(span.kind(), FormatKind::Bold);
    assert_eq!(inline_text(span.content())?, "Start {missing} end");
    Ok(())
}

#[rstest::rstest]
#[case("normal", "pass:[{missing}]", "Keep {missing} text")]
#[case("a,m", "pass:c[{missing}]", "Keep {missing} text")]
#[case("m,a", "pass:[{missing}]", "Keep {missing} text")]
#[case("normal", "+{missing}+", "Keep {missing} text")]
#[case("normal", "++{missing}++", "Keep {missing} text")]
#[case("normal", "+++{missing}+++", "Keep {missing} text")]
#[case("normal", "pass:[{known}] {known}", "Keep {known} Early text")]
#[case("normal", "pass:a[{missing}]", "Keep  text")]
fn nested_passthroughs_use_their_own_attribute_profile(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values("drop", "drop-line")] policy: &str,
    #[case] profile: &str,
    #[case] inner: &str,
    #[case] expected: &str,
) -> Result<(), Error> {
    let source = format!(
        ":attribute-missing: {policy}\n:known: Early\n:label: pass:{profile}[Keep {inner} text]\n:missing: Late\n:known: Late\n\nTest {{label}} end."
    );
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let Some(BlockKind::Paragraph(paragraph)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing paragraph".into());
    };
    let label = parsed
        .document()
        .attributes()
        .get("label")
        .ok_or("missing label")?;
    assert_eq!(label.text(), Some(expected));
    assert_eq!(
        inline_text(paragraph.content())?,
        format!("Test {expected} end.")
    );
    Ok(())
}

#[rstest::rstest]
#[case("pass:q,a[Keep pass:[{missing}] text]")]
#[case("pass:normal[Keep pass:[{missing}] {missing} text]")]
#[case("pass:normal[Keep `{missing}` text]")]
#[case("pass:normal[Keep \\pass:[{missing}] text]")]
fn drop_line_applies_to_unprotected_references(#[case] expression: &str) -> Result<(), Error> {
    let source = format!(":attribute-missing: drop-line\n:label: {expression}\n\nBody.");
    let parsed = parse(&source, &Options::default())?;
    let label = parsed
        .document()
        .attributes()
        .get("label")
        .ok_or("missing label")?;
    assert_eq!(label.text(), Some(""));
    Ok(())
}

#[rstest::rstest]
#[case("drop", "{optional}")]
#[case("drop-line", "{optional}")]
#[case("drop", "{optional}{another}")]
#[case("drop-line", "Extra {optional} + \\\n{another}")]
fn missing_final_line_ends_the_continuation(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[case] policy: &str,
    #[case] tail: &str,
) -> Result<(), Error> {
    let source = format!(
        ":attribute-missing: {policy}\n:label: Guide + \\\n{tail}\n\nifeval::[\"{{label}}\" == \"Guide +\"]\nTest {{label}} end.\nendif::[]"
    );
    let source = if mode == CompatibilityMode::Draft {
        format!("def::label[Guide +]\n{source}")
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
            .get("label")
            .and_then(|v| v.text()),
        Some("Guide +")
    );
    let Some(BlockKind::Paragraph(paragraph)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("conditional did not see the trimmed value".into());
    };
    assert_eq!(inline_text(paragraph.content())?, "Test Guide + end.");
    Ok(())
}

#[rstest::rstest]
#[case("pass:q,a[{missing} + \\\n{input}]")]
#[case("{missing}{part}")]
#[case("pass:a[{missing}{part}]")]
#[case("pass:q,a[{missing}{part}]")]
#[case("pass:q,a[{missing}{multiple}]")]
#[case("pass:normal[{missing} + \\\npass:q,a[{missing} + \\\n{input}]]")]
fn retained_lines_preserve_substitution_order_and_escaping(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[case] expression: &str,
) -> Result<(), Error> {
    let source = format!(
        ":attribute-missing: drop-line\n:input: *Bold* & <B>\n:part: pass:q,a[A + \\\n{{input}}]\n:multiple: A + \\\n{{input}}\n:label: {expression}\n:input: Changed\n\n{{label}}"
    );
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let Some(BlockKind::Paragraph(paragraph)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing paragraph".into());
    };
    assert_eq!(inline_text(paragraph.content())?, "*Bold* & <B>");
    for node in paragraph.content().inlines() {
        let InlineKind::Raw(text) = node.kind() else {
            return Err("expected literal text".into());
        };
        assert!(text.substitutions().eq([Substitution::SpecialChars]));
    }
    Ok(())
}

#[rstest::rstest]
#[case("pass:q,a[{input} + \\\n{missing}]", "*Bold* +")]
#[case(
    "pass:q,a[{missing}{part} {retained-0} {part}{missing}]",
    "*Bold* and A +"
)]
fn retained_lines_trim_only_the_discarded_tail(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[case] expression: &str,
    #[case] expected: &str,
) -> Result<(), Error> {
    let source = format!(
        ":attribute-missing: drop-line\n:input: *Bold*\n:part: pass:q,a[A + \\\n{{input}}]\n:retained-0: and\n:label: {expression}\n\n{{label}}"
    );
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    assert_eq!(
        parsed
            .document()
            .attributes()
            .get("label")
            .and_then(|v| v.text()),
        Some(expected)
    );
    assert_text_and_break(
        paragraph_content(&parsed)?,
        expected.strip_suffix(" +").ok_or("missing break marker")?,
    )
}

fn assert_text_and_break(content: ContentRef<'_>, expected: &str) -> Result<(), Error> {
    let mut nodes = content.inlines();
    assert!(matches!(
        nodes.next_back().map(InlineRef::kind),
        Some(InlineKind::LineBreak(_))
    ));
    assert_eq!(text_from_inlines(nodes)?, expected);
    Ok(())
}

#[rstest::rstest]
#[case("{missing}{part}")]
#[case("pass:a[{missing}{part}]")]
#[case("pass:q,a[{missing}{part}]")]
fn drop_line_preserves_expanded_formatting(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[case] expression: &str,
) -> Result<(), Error> {
    let source = format!(
        ":attribute-missing: drop-line\n:name: Guía\n:part: pass:q,a[A + \\\n*{{name}}*]\n:label: {expression}\n:name: Later\n\n{{label}}"
    );
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let Some(BlockKind::Paragraph(paragraph)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing paragraph".into());
    };
    let Some(InlineKind::Formatted(span)) =
        paragraph.content().inlines().next().map(InlineRef::kind)
    else {
        return Err(format!("missing bold span: {:?}", paragraph.content()).into());
    };
    assert_eq!(span.kind(), FormatKind::Bold);
    assert_eq!(inline_text(span.content())?, "Guía");
    Ok(())
}

#[rstest::rstest]
#[case(":optional: Early\n", "Early")]
#[case("", "")]
fn formatted_references_freeze_the_normalized_name(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[case] initial: &str,
    #[case] expected: &str,
) -> Result<(), Error> {
    let source = format!(
        ":attribute-missing: drop\n{initial}:label: pass:q,a[{{OPTIONAL}}]\n:optional: Late\n\nifeval::[\"{{label}}\" == \"{expected}\"]\nValue: {{label}}.\nendif::[]"
    );
    let source = if mode == CompatibilityMode::Draft {
        format!("def::label[{expected}]\n{source}")
    } else {
        source
    };
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let Some(BlockKind::Paragraph(paragraph)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("conditional did not see the original value".into());
    };
    let text = inline_text(paragraph.content())?;
    assert_eq!(text, format!("Value: {expected}."));
    Ok(())
}

#[rstest::rstest]
#[case("missing", "{future}")]
#[case("escaped", "{name}")]
#[case("alias", "{future}")]
fn formatted_values_keep_missing_and_escaped_references_literal(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[case] name: &str,
    #[case] expected: &str,
) -> Result<(), Error> {
    let source = format!(
        "= T\n:name: Early\n:missing: pass:q,a[*{{future}}*]\n:escaped: pass:q,a[*\\{{name}}*]\n:alias: {{missing}}\n\n:future: Later\n:name: Later\n\n{{{name}}}\n"
    );
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let Some(BlockKind::Paragraph(paragraph)) =
        parsed.document().blocks().last().map(BlockRef::kind)
    else {
        return Err("missing paragraph".into());
    };
    let [InlineKind::Formatted(bold)] = &*paragraph
        .content()
        .inlines()
        .map(InlineRef::kind)
        .collect::<Vec<_>>()
    else {
        return Err(format!("missing bold span: {:?}", paragraph.content()).into());
    };
    assert_eq!(bold.kind(), FormatKind::Bold);
    assert_eq!(inline_text(bold.content())?, expected);
    assert_eq!(
        source.get(bold.location().absolute_start()..=bold.location().absolute_end()),
        Some(format!("{{{name}}}").as_str())
    );
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

fn paragraph_content(parsed: &ParseResult) -> Result<ContentRef<'_>, Error> {
    let Some(BlockKind::Paragraph(paragraph)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing paragraph".into());
    };
    Ok(paragraph.content())
}

fn inline_text(content: ContentRef<'_>) -> Result<String, Error> {
    text_from_inlines(content.inlines())
}

fn text_from_inlines<'a>(nodes: impl Iterator<Item = InlineRef<'a>>) -> Result<String, Error> {
    nodes
        .map(|node| {
            if let InlineKind::Raw(text) = node.kind() {
                Ok(text.text())
            } else if let InlineKind::Plain(text) = node.kind() {
                Ok(text.text())
            } else {
                Err("unexpected inline".into())
            }
        })
        .collect()
}

#[rstest::rstest]
#[case(r"_\++code++_", "", FormatKind::Italic, "+code+", "")]
#[case(r"_\+++code+++_", "", FormatKind::Italic, "++code++", "")]
#[case(
    "pass:normal[a pass:q[*A*] b]",
    "a pass:q[",
    FormatKind::Bold,
    "A",
    " b]"
)]
fn nested_pass_preserves_text_around_emphasis(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[case] body: &str,
    #[case] before: &str,
    #[case] kind: FormatKind,
    #[case] text: &str,
    #[case] after: &str,
) -> Result<(), Error> {
    let source = format!(":x: pass:q,m[{body}]\n\n{{x}}");
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let mut nodes = paragraph_content(&parsed)?.inlines().map(InlineRef::kind);
    if !before.is_empty() {
        assert!(matches!(nodes.next(), Some(InlineKind::Raw(raw)) if raw.text() == before));
    }
    let Some(InlineKind::Formatted(span)) = nodes.next() else {
        return Err(format!("missing span in {source}").into());
    };
    assert_eq!(span.kind(), kind);
    assert_eq!(inline_text(span.content())?, text);
    if !after.is_empty() {
        assert!(matches!(nodes.next(), Some(InlineKind::Raw(raw)) if raw.text() == after));
    }
    assert!(nodes.next().is_none());
    Ok(())
}

#[rstest::rstest]
#[case("{lit} +B+ +C+", "Site B +C+")]
#[case("{lit} +é+ +漢+", "Site é +漢+")]
#[case("{lit} pass:[é] +C+", "Site é +C+")]
#[case("+A+", "+A+")]
#[case(r"\++code++", "+code+")]
#[case(r"\+++code+++", "++code++")]
#[case(r"{lit} \+A+ +B+ end", "Site +A+ B end")]
fn nested_formatting_keeps_the_original_passthrough_boundaries(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values("a,q,m", "normal")] profile: &str,
    #[case] body: &str,
    #[case] expected: &str,
) -> Result<(), Error> {
    check_nested_formatting(mode, profile, body, expected)
}

proptest! {
    #[test]
    fn nested_passthroughs_keep_their_text_and_reference_location(
        tokens in prop::collection::vec((0_u8..=4, "[a-z0-9é中א][a-z0-9é中😀א]{0,7}"), 1..=15),
        tail in "[a-z0-9é中😀א]{1,8}",
    ) {
        let mut input = String::from("{lit}");
        let mut expected = String::from("Site");
        for (kind, word) in tokens {
            let (authored, shown) = match kind {
                0 => (format!("+{word}+"), word),
                1 => (format!("pass:[{word}]"), word),
                2 => (format!(r"\++{word}++"), format!("+{word}+")),
                3 => (format!(r"\+++{word}+++"), format!("++{word}++")),
                _ => ("{lit}".to_owned(), "Site".to_owned()),
            };
            input.push(' ');
            input.push_str(&authored);
            expected.push(' ');
            expected.push_str(&shown);
        }
        // The following underscore prevents this single plus from closing a passthrough.
        let last = format!(" +{tail}+");
        input.push_str(&last);
        expected.push_str(&last);
        for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
            for profile in ["a,q,m", "q,a,m", "normal"] {
                check_nested_formatting(mode, profile, &input, &expected)
                    .map_err(|error| TestCaseError::fail(error.to_string()))?;
            }
        }
    }
}

fn check_nested_formatting(
    mode: CompatibilityMode,
    profile: &str,
    body: &str,
    expected: &str,
) -> Result<(), Error> {
    let source = format!(":lit: Site\n:x: pass:{profile}[*_{body}_*]\n\n{{x}}");
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let mut content = paragraph_content(&parsed)?;
    for kind in [FormatKind::Bold, FormatKind::Italic] {
        let [node] = &*content.inlines().collect::<Vec<_>>() else {
            return Err(format!("split {kind:?} span in {source}").into());
        };
        let InlineKind::Formatted(span) = node.kind() else {
            return Err(format!("missing {kind:?} span in {source}").into());
        };
        assert_eq!(span.kind(), kind);
        content = span.content();
    }
    assert_eq!(inline_text(content)?, expected, "{source}");
    for node in content.inlines() {
        let location = node.location();
        assert_eq!(
            source.get(location.absolute_start()..=location.absolute_end()),
            Some("{x}")
        );
    }
    Ok(())
}

#[rstest::rstest]
#[case("*", "**", FormatKind::Bold)]
#[case("**", "**", FormatKind::Bold)]
#[case("_", "__", FormatKind::Italic)]
#[case("__", "__", FormatKind::Italic)]
#[case("#", "##", FormatKind::Highlight)]
#[case("##", "##", FormatKind::Highlight)]
#[case("`", "``", FormatKind::Monospace)]
#[case("``", "``", FormatKind::Monospace)]
fn resolved_delimiters_cannot_close_an_outer_span(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values("a,q", "a,q,m")] profile: &str,
    #[case] outer: &str,
    #[case] inner: &str,
    #[case] kind: FormatKind,
) -> Result<(), Error> {
    let source = format!(
        ":label: pass:q[{inner}Hi{inner}]\n:x: pass:{profile}[{outer}a {{label}} b{outer}]\n\n{{x}}"
    );
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let content = paragraph_content(&parsed)?;
    let Some(InlineKind::Formatted(span)) = content.inlines().next().map(InlineRef::kind) else {
        return Err(format!("missing outer span in {source}").into());
    };
    assert_eq!(span.kind(), kind);
    let Some(InlineKind::Formatted(label)) = span.content().inlines().nth(1).map(InlineRef::kind)
    else {
        return Err(format!("missing inner span in {source}").into());
    };
    assert_eq!(label.kind(), kind);
    assert_eq!(inline_text(label.content())?, "Hi");
    Ok(())
}

#[rstest::rstest]
#[case("*", FormatKind::Bold)]
#[case("_", FormatKind::Italic)]
#[case("#", FormatKind::Highlight)]
#[case("`", FormatKind::Monospace)]
fn adjacent_delimiters_keep_their_own_boundaries(
    #[values("a,q", "a,q,m", "normal")] profile: &str,
    #[case] mark: &str,
    #[case] kind: FormatKind,
) -> Result<(), Error> {
    let source = format!(
        ":label: pass:q[{mark}中{mark}]\n:x: pass:{profile}[{mark}a{mark}{{label}}]\n\n{{x}}"
    );
    let parsed = parse(&source, &Options::default())?;
    let content = paragraph_content(&parsed)?;
    let mut spans = content.inlines();
    for text in ["a", "中"] {
        let Some(InlineKind::Formatted(span)) = spans.next().map(InlineRef::kind) else {
            return Err(format!("missing adjacent span in {source}").into());
        };
        assert_eq!(span.kind(), kind);
        assert_eq!(inline_text(span.content())?, text);
    }
    assert!(spans.next().is_none());

    let pair = mark.repeat(2);
    let source = format!(
        ":label: pass:q[{pair}中{pair}]\n:x: pass:{profile}[{pair}a{mark}{{label}} b{pair}]\n\n{{x}}"
    );
    let parsed = parse(&source, &Options::default())?;
    let content = paragraph_content(&parsed)?;
    let [outer] = &*content.inlines().collect::<Vec<_>>() else {
        return Err(format!("split outer span in {source}").into());
    };
    let InlineKind::Formatted(span) = outer.kind() else {
        return Err(format!("missing outer span in {source}").into());
    };
    assert_eq!(span.kind(), kind);
    let content = span.content();
    let [left, label, right] = &*content.inlines().collect::<Vec<_>>() else {
        return Err(format!("split label in {source}").into());
    };
    assert!(matches!(left.kind(), InlineKind::Raw(raw) if raw.text() == format!("a{mark}")));
    assert!(matches!(label.kind(), InlineKind::Formatted(inner) if inner.kind() == kind));
    assert!(matches!(right.kind(), InlineKind::Raw(raw) if raw.text() == " b"));
    Ok(())
}

#[rstest::rstest]
fn formatted_references_preserve_adjacent_and_nested_spans(
    #[values("a,q", "a,q,m")] profile: &str,
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let source = format!(
        ":i: pass:q[_A_]\n:b: pass:q[**B**]\n:x: pass:{profile}[{{i}}*a**{{b}}**b*]\n\n{{x}}"
    );
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let content = paragraph_content(&parsed)?;
    let [first, second] = &*content.inlines().collect::<Vec<_>>() else {
        return Err(format!("missing adjacent spans in {source}").into());
    };
    assert!(
        matches!(first.kind(), InlineKind::Formatted(span) if span.kind() == FormatKind::Italic)
    );
    let InlineKind::Formatted(outer) = second.kind() else {
        return Err(format!("missing outer span in {source}").into());
    };
    assert_eq!(outer.kind(), FormatKind::Bold);
    let Some(InlineKind::Formatted(inner)) = outer.content().inlines().nth(1).map(InlineRef::kind)
    else {
        return Err(format!("missing inner span in {source}").into());
    };
    assert_eq!(inner.kind(), FormatKind::Bold);
    assert_eq!(active_stage(inner.content(), "q"), 1);
    Ok(())
}

#[rstest::rstest]
#[case("q,a,m", false)]
#[case("a,q,m", false)]
#[case("c,a,q,m", true)]
#[case("normal", true)]
fn shorthand_references_require_escaped_angles_in_asciidoctor_passthroughs(
    #[case] profile: &str,
    #[case] linked: bool,
) -> Result<(), Error> {
    let source = format!(":label: pass:q[*A B*]\n:x: pass:{profile}[<<x,{{label}}>>]\n\n{{x}}");
    let parsed = parse(&source, &Options::default())?;
    let content = paragraph_content(&parsed)?;
    if linked {
        let Some(InlineKind::CrossReference(reference)) =
            content.inlines().next().map(InlineRef::kind)
        else {
            return Err(format!("missing shorthand reference in {source}").into());
        };
        assert_eq!(active_stage(reference.text(), "q"), 1);
    } else {
        let [left, label, right] = &*content.inlines().collect::<Vec<_>>() else {
            return Err(format!("missing literal angles in {source}").into());
        };
        assert!(matches!(left.kind(), InlineKind::Raw(text) if text.text() == "<<x,"));
        assert!(
            matches!(label.kind(), InlineKind::Formatted(span) if span.kind() == FormatKind::Bold)
        );
        assert!(matches!(right.kind(), InlineKind::Raw(text) if text.text() == ">>"));
    }
    Ok(())
}

#[test]
fn escaped_sibling_does_not_enable_shorthand_references() -> Result<(), Error> {
    let source = ":v: pass:c[<A>]\n:x: pass:a,q,m[{v} <<x,Note>>]\n\n{x}";
    let parsed = parse(source, &Options::default())?;
    assert_eq!(inline_text(paragraph_content(&parsed)?)?, "<A> <<x,Note>>");
    Ok(())
}

#[rstest::rstest]
#[case("~", FormatKind::Subscript)]
#[case("^", FormatKind::Superscript)]
fn script_delimiters_check_the_expanded_value(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values("a,q", "a,q,m")] profile: &str,
    #[case] mark: &str,
    #[case] kind: FormatKind,
) -> Result<(), Error> {
    for (value, valid) in [("*A B*", false), ("*A\tB*", false), ("*AB*", true)] {
        let source =
            format!(":label: pass:q[{value}]\n:x: pass:{profile}[{mark}{{label}}{mark}]\n\n{{x}}");
        let parsed = parse(
            &source,
            &Options::builder().with_compatibility_mode(mode).build()?,
        )?;
        let content = paragraph_content(&parsed)?;
        if valid {
            assert!(matches!(content.inlines().next().map(InlineRef::kind),
                Some(InlineKind::Formatted(span)) if span.kind() == kind && active_stage(span.content(), "q") == 1));
        } else {
            let [left, _, right] = &*content.inlines().collect::<Vec<_>>() else {
                return Err(format!("expected literal delimiters in {source}").into());
            };
            for node in [left, right] {
                assert!(matches!(node.kind(), InlineKind::Raw(text) if text.text() == mark));
            }
            assert_eq!(active_stage(content, "q"), 1);
        }
    }
    Ok(())
}

fn active_stage(nodes: ContentRef<'_>, stage: &str) -> usize {
    nodes.inlines().filter(|node| match stage {
        "q" => matches!(node.kind(), InlineKind::Formatted(span) if span.kind() == FormatKind::Bold),
        "m" => matches!(node.kind(), InlineKind::UrlMacro(_) | InlineKind::Link(_) | InlineKind::Autolink(_)),
        "r" => matches!(node.kind(), InlineKind::Symbol(symbol) if symbol.kind() == acdc_parser::SymbolKind::Copyright),
        "p" => matches!(node.kind(), InlineKind::LineBreak(_)),
        _ => false,
    }).count()
}

#[rstest::rstest]
#[case("q", "*Bold*")]
#[case("m", "https://example.org")]
#[case("r", "(C)")]
#[case("p", "first +\nsecond")]
fn formatted_values_apply_stages_in_declared_order(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[case] stage: &str,
    #[case] input: &str,
) -> Result<(), Error> {
    let source = format!(
        "= T\n:first: pass:{stage},a[{{input}}]\n:second: pass:a,{stage}[{{input}}]\n\n:input: Changed\n\n{{first}}\n\n{{second}}\n"
    );
    let parsed = parse(
        &source,
        &Options::builder()
            .with_compatibility_mode(mode)
            .with_default_attribute("input", input)
            .build()?,
    )?;
    let paragraphs: Vec<_> = parsed
        .document()
        .blocks()
        .filter_map(|block| {
            let BlockKind::Paragraph(paragraph) = block.kind() else {
                return None;
            };
            Some(paragraph)
        })
        .collect();
    assert_eq!(paragraphs.len(), 2);
    assert_eq!(
        active_stage(
            paragraphs
                .first()
                .ok_or("missing first paragraph")?
                .content(),
            stage
        ),
        0
    );
    assert_eq!(
        active_stage(
            paragraphs
                .last()
                .ok_or("missing second paragraph")?
                .content(),
            stage
        ),
        1
    );
    assert_eq!(
        parsed
            .document()
            .attributes()
            .get("first")
            .and_then(acdc_parser::DocumentAttributeValue::text),
        Some(input)
    );
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn formatted_values_preserve_macro_stage_bodies_without_unused_registrations(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let parsed = parse(
        include_str!("../../fixtures/tests/compatibility_formatted_attribute_snapshots.adoc"),
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let [note] = &*parsed.document().footnotes().collect::<Vec<_>>() else {
        return Err("expected only the used named note".into());
    };
    let text = note
        .content()
        .inlines()
        .filter_map(|node| {
            if let InlineKind::Plain(text) = node.kind() {
                Some(text.text())
            } else if let InlineKind::Raw(text) = node.kind() {
                Some(text.text())
            } else {
                None
            }
        })
        .collect::<String>();
    assert_eq!(text, "{name}");
    assert!(!parsed.document().references().contains("unused"));
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn formatted_alias_preserves_nested_escaping(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let source = ":inner: pass:normal[pass:c[<b>example</b>]]\n:outer: pass:a,m[{inner}]\n:inner: Changed\n\n{outer}";
    let parsed = parse(
        source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let Some(BlockKind::Paragraph(paragraph)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing paragraph".into());
    };
    assert_eq!(inline_text(paragraph.content())?, "<b>example</b>");
    for node in paragraph.content().inlines() {
        assert!(
            matches!(node.kind(), InlineKind::Raw(text) if text.substitutions().eq([Substitution::SpecialChars]))
        );
    }
    Ok(())
}

#[rstest::rstest]
fn formatted_image_preserves_base64_pluses(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let target = "data:image/png;base64,++ab++cd";
    let source = format!(":logo: pass:normal[See image:{target}[dot]]\n\n{{logo}}");
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let Some(BlockKind::Paragraph(paragraph)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing paragraph".into());
    };
    let Some(InlineKind::Image(image)) = paragraph.content().inlines().last().map(InlineRef::kind)
    else {
        return Err("missing image".into());
    };
    assert_eq!(image.source().to_string(), target);
    Ok(())
}

#[rstest::rstest]
fn nested_passthroughs_keep_macro_targets_and_labels(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let source = r":a: pass:normal[anchor:pass:[token][]]
:i: pass:normal[image:pass:[token].png[dot]]
:f: pass:normal[image:pass:[token.png][dot]]
:m: pass:normal[mailto:pass:[user@example.org][Go]]
:key: Early
:x: pass:normal[pass:normal[link:https://example.org[+{key}+]]]
:e: pass:normal[link:pass:[https://example.org/a\]b][Go]]
:key: Late

{a}{i}{f}{m}{x}{e}";
    let parsed = parse(
        source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    assert!(parsed.warnings().is_empty(), "{:?}", parsed.warnings());
    let nodes = paragraph_content(&parsed)?
        .inlines()
        .map(InlineRef::kind)
        .collect::<Vec<_>>();
    let [
        InlineKind::Anchor(anchor),
        InlineKind::Image(partial),
        InlineKind::Image(full),
        InlineKind::Mailto(mail),
        InlineKind::Link(link),
        InlineKind::Link(escaped),
    ] = nodes.as_slice()
    else {
        return Err(format!("unexpected macros: {nodes:?}").into());
    };
    assert_eq!(anchor.id(), "token");
    assert!(parsed.document().references().contains("token"));
    for image in [partial, full] {
        assert_eq!(image.source().to_string(), "token.png");
        assert_eq!(inline_text(image.alt().ok_or("missing alt text")?)?, "dot");
    }
    assert_eq!(mail.target().to_string(), "mailto:user@example.org");
    assert_eq!(inline_text(mail.text())?, "Go");
    assert_eq!(link.target().to_string(), "https://example.org");
    assert_eq!(inline_text(link.text())?, "{key}");
    assert_eq!(escaped.target().to_string(), "https://example.org/a]b");
    assert_eq!(inline_text(escaped.text())?, "Go");
    Ok(())
}

#[rstest::rstest]
#[case("1bad")]
#[case("a b")]
fn nested_passthroughs_cannot_supply_an_invalid_anchor_id(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[case] id: &str,
) -> Result<(), Error> {
    let source = format!(":value: pass:normal[anchor:pass:[{id}][]]\n\n{{value}}");
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    assert_eq!(
        inline_text(paragraph_content(&parsed)?)?,
        format!("anchor:{id}[]")
    );
    assert!(!parsed.document().references().contains(id));
    Ok(())
}

#[rstest::rstest]
#[case("See [a] {key}", "See [a Early]")]
#[case("stem:[{key}]", "stem:[Early]")]
fn nested_pass_keeps_the_first_close_without_a_macro_target(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[case] body: &str,
    #[case] expected: &str,
) -> Result<(), Error> {
    let source = format!(":key: Early\n:x: pass:normal[pass:normal[{body}]]\n:key: Late\n\n{{x}}");
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    assert_eq!(inline_text(paragraph_content(&parsed)?)?, expected);
    Ok(())
}

#[test]
fn nested_macro_unescapes_brackets_before_expanding_frozen_references() -> Result<(), Error> {
    let source = ":name: Early\n:label: pass:normal[pass:a[a\\]b {name}]]\n:name: Late\n\n{label}";
    let parsed = parse(source, &Options::default())?;
    let Some(BlockKind::Paragraph(paragraph)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing paragraph".into());
    };
    assert_eq!(inline_text(paragraph.content())?, "a]b Early");
    Ok(())
}

#[rstest::rstest]
fn nested_link_target_uses_the_frozen_value(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let source = ":url: https://example.org\n:label: pass:normal[link:pass:a[{url}][Open]]\n:url: later\n\n{label}";
    let parsed = parse(
        source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let Some(BlockKind::Paragraph(paragraph)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing paragraph".into());
    };
    let Some(InlineKind::Link(link)) = paragraph.content().inlines().next().map(InlineRef::kind)
    else {
        return Err("missing link".into());
    };
    assert_eq!(link.target().to_string(), "https://example.org");
    Ok(())
}

#[rstest::rstest]
#[case(
    "drop",
    "pass:normal[pass:a[Guide + \\\n{missing}]]",
    "{part}",
    "Guide +"
)]
#[case(
    "drop-line",
    "pass:normal[pass:[A + \\\n*B*]]",
    "{missing}{part}",
    "*B*"
)]
#[case(
    "drop-line",
    "pass:normal[pass:q,a[A + \\\n{input}]]",
    "{missing}{part}",
    "*B*"
)]
#[case(
    "drop-line",
    "pass:normal[pass:[*A* + \\\nB]]",
    "{part}{missing}",
    "*A* +"
)]
fn nested_continuations_keep_the_retained_profile(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[case] policy: &str,
    #[case] part: &str,
    #[case] alias: &str,
    #[case] expected: &str,
) -> Result<(), Error> {
    let source = format!(
        ":attribute-missing: {policy}\n:input: *B*\n:part: {part}\n:label: {alias}\n:input: Changed\n:missing: Late\n:attribute-missing: skip\n\n{{label}}"
    );
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    assert_eq!(
        parsed
            .document()
            .attributes()
            .get("label")
            .and_then(|v| v.text()),
        Some(expected)
    );
    let content = paragraph_content(&parsed)?;
    if let Some(prefix) = expected.strip_suffix(" +") {
        return assert_text_and_break(content, prefix);
    }
    assert_eq!(inline_text(content)?, expected);
    Ok(())
}

fn xref_label(parsed: &ParseResult) -> Result<ContentRef<'_>, Error> {
    let content = paragraph_content(parsed)?;
    let [xref] = &*content.inlines().collect::<Vec<_>>() else {
        return Err(format!("expected one cross-reference: {content:?}").into());
    };
    let InlineKind::CrossReference(reference) = xref.kind() else {
        return Err(format!("missing cross-reference: {xref:?}").into());
    };
    Ok(reference.text())
}

#[rstest::rstest]
#[case(r"\+x+pass:[A]", "+x+A")]
#[case(r"\+x+Xpass:m[+😀+]", r"\+x+X😀")]
#[case(r"\+x+pass:m[+😀+] +C+", "+x+😀 C")]
#[case(r"\+x+Xpass:m[+😀+] +C+", "+x+X😀 +C+")]
#[case(r"\+x+pass:a[ß]pass:m[+{label}+] +C+", "+x+ß{label} C")]
fn escaped_plus_keeps_later_pass_macros_intact(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values("m", "m,a,q", "a,q,m")] profile: &str,
    #[case] body: &str,
    #[case] expected: &str,
) -> Result<(), Error> {
    let source = format!(":label: Site\n:x: pass:{profile}[xref:dest[{body}]]\n\n{{x}}");
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    assert_eq!(inline_text(xref_label(&parsed)?)?, expected, "{source}");
    Ok(())
}

#[rstest::rstest]
#[case("footnote:[First] _footnote:[Second]_")]
#[case("_footnote:[First]_ footnote:[Second]")]
#[case("footnote:n[First] _footnote:n[]_ footnote:[Second]")]
#[case("_footnote:n[First]_ footnote:n[] footnote:[Second]")]
#[case("icon:x[_footnote:n[+Unused+]_] footnote:n[First] footnote:[Second]")]
#[case("indexterm:[_footnote:[+First+]_] footnote:[Second]")]
fn formatted_footnotes_register_only_kept_notes_in_source_order(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values("q,a,m", "normal")] profile: &str,
    #[case] body: &str,
) -> Result<(), Error> {
    let source = format!(":x: pass:{profile}[{body}]\n\n{{x}}");
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let notes = parsed
        .document()
        .footnotes()
        .map(|note| inline_text(note.content()))
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(notes, ["First", "Second"], "{source}");
    assert_eq!(parsed.warnings(), [], "{source}");
    Ok(())
}

#[rstest::rstest]
#[case("_footnote:[+A+]_", FormatKind::Italic)]
#[case("[.red]*footnote:[pass:[A]]*", FormatKind::Bold)]
fn resolved_footnote_brackets_stay_inside_the_xref(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values("q,a,m", "normal")] profile: &str,
    #[case] label: &str,
    #[case] expected: FormatKind,
) -> Result<(), Error> {
    let source = format!(":x: pass:{profile}[xref:dest[{label}]]\n\n{{x}}");
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let Some(InlineKind::Formatted(span)) =
        xref_label(&parsed)?.inlines().next().map(InlineRef::kind)
    else {
        return Err(format!("missing formatted label in {source}").into());
    };
    assert_eq!(span.kind(), expected);
    assert!(matches!(
        span.content().inlines().next().map(InlineRef::kind),
        Some(InlineKind::Footnote(_))
    ));
    let [note] = &*parsed.document().footnotes().collect::<Vec<_>>() else {
        return Err("expected one footnote".into());
    };
    assert_eq!(inline_text(note.content())?, "A");
    Ok(())
}

#[rstest::rstest]
fn brackets_in_formatted_references_cannot_close_a_label(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values("a,q,m", "q,a,m", "normal", "a,m")] profile: &str,
) -> Result<(), Error> {
    let source =
        format!(":label: pass:q[**[A]**]\n:x: pass:{profile}[xref:dest[{{label}}]]\n\n{{x}}");
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let Some(InlineKind::Formatted(span)) =
        xref_label(&parsed)?.inlines().next().map(InlineRef::kind)
    else {
        return Err(format!("missing bold label in {source}").into());
    };
    assert_eq!(span.kind(), FormatKind::Bold);
    assert_eq!(inline_text(span.content())?, "[A]");
    Ok(())
}

#[rstest::rstest]
#[case("a,m", "link:https://example.org[{label}]")]
#[case("a,q,m", "https://example.org[{label}]")]
#[case("normal", "mailto:a@example.org[{label}]")]
#[case("q,a,m", "xref:chapter.adoc[{label}]")]
#[case("a,q", "_A {label} B_")]
#[case("a,q,m", "footnote:[{label}]")]
#[case("a,m", "image:abc.png[{label}]")]
#[case("a,m", "btn:[{label}]")]
#[case("a,m", "kbd:[{label}]")]
#[case("a,m", "menu:File[{label}]")]
fn formatted_labels_preserve_enclosing_syntax(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[case] profile: &str,
    #[case] body: &str,
) -> Result<(), Error> {
    let source = format!(
        ":experimental:\n:label: pass:q[*Site*]\n:value: pass:{profile}[{body}]\n:label: Later\n\n{{value}}"
    );
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let Some(BlockKind::Paragraph(paragraph)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing paragraph".into());
    };
    let [outer] = &*paragraph.content().inlines().collect::<Vec<_>>() else {
        return Err(format!("split syntax: {:?}", paragraph.content()).into());
    };
    let label = match (body, outer.kind()) {
        ("link:https://example.org[{label}]", InlineKind::Link(link)) => {
            assert_eq!(link.target().to_string(), "https://example.org");
            link.text()
        }
        ("https://example.org[{label}]", InlineKind::UrlMacro(url)) => url.text(),
        ("mailto:a@example.org[{label}]", InlineKind::Mailto(mail)) => mail.text(),
        ("xref:chapter.adoc[{label}]", InlineKind::CrossReference(reference)) => reference.text(),
        ("_A {label} B_", InlineKind::Formatted(span)) => {
            assert_eq!(span.kind(), FormatKind::Italic);
            span.content()
        }
        ("footnote:[{label}]", InlineKind::Footnote(_)) => {
            let [note] = &*parsed.document().footnotes().collect::<Vec<_>>() else {
                return Err("expected one footnote".into());
            };
            note.content()
        }
        ("image:abc.png[{label}]", InlineKind::Image(image)) => {
            image.alt().ok_or("missing alt text")?
        }
        ("btn:[{label}]", InlineKind::Button(button)) => button.label(),
        ("kbd:[{label}]", InlineKind::KeyboardShortcut(keyboard)) => {
            keyboard.keys().next().ok_or("missing key")?
        }
        ("menu:File[{label}]", InlineKind::MenuPath(menu)) => {
            menu.items().next().ok_or("missing menu item")?
        }
        _ => return Err(format!("missing enclosing syntax for {body}: {outer:?}").into()),
    };
    let bold = label
        .inlines()
        .find_map(|node| {
            if let InlineKind::Formatted(span) = node.kind()
                && span.kind() == FormatKind::Bold
            {
                Some(span.content())
            } else {
                None
            }
        })
        .ok_or_else(|| format!("missing bold label: {label:?}"))?;
    assert_eq!(inline_text(bold)?, "Site");
    Ok(())
}

#[rstest::rstest]
#[case("+one+ \\+{name}+", false)]
#[case("+one+ first + \\\n{name}", true)]
fn post_replacements_use_the_complete_attribute_line(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[case] body: &str,
    #[case] hard_break: bool,
) -> Result<(), Error> {
    let source = format!(":name: X\n:label: pass:normal[{body}]\n\n{{label}}");
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let Some(BlockKind::Paragraph(paragraph)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing paragraph".into());
    };
    assert_eq!(
        active_stage(paragraph.content(), "p"),
        usize::from(hard_break)
    );
    if !hard_break {
        assert_eq!(inline_text(paragraph.content())?, "one +X+");
    }
    Ok(())
}

#[rstest::rstest]
#[case("_++A++_", FormatKind::Italic, "A")]
#[case("_pass:[A] pass:[B]_", FormatKind::Italic, "A B")]
#[case("*{name}*", FormatKind::Bold, "Early")]
#[case("{script}", FormatKind::Superscript, "X")]
fn earlier_formatting_stays_in_the_macro_label(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values("a,q,m", "q,a,m", "normal")] profile: &str,
    #[case] label: &str,
    #[case] expected: FormatKind,
    #[case] text: &str,
) -> Result<(), Error> {
    let source = format!(
        ":script: pass:q[^X^]\n:name: Early\n:x: pass:{profile}[https://example.org[{label}]]\n:name: Late\n\n{{x}}"
    );
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let content = paragraph_content(&parsed)?;
    let Some(InlineKind::UrlMacro(url)) = content.inlines().next().map(InlineRef::kind) else {
        return Err(format!("missing URL macro in {source}").into());
    };
    let Some(InlineKind::Formatted(span)) = url.text().inlines().next().map(InlineRef::kind) else {
        return Err(format!("missing formatted label in {source}").into());
    };
    assert_eq!(span.kind(), expected);
    assert_eq!(inline_text(span.content())?, text);
    Ok(())
}

#[rstest::rstest]
#[case("[#id-++part++.pass:[blue]]*Text*", "id-part")]
#[case("[.++blue++#pass:[part]]*Text*", "part")]
fn formatted_attribute_restores_span_metadata(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values("q,m", "normal")] profile: &str,
    #[case] body: &str,
    #[case] id: &str,
) -> Result<(), Error> {
    let source = format!(":x: pass:{profile}[{body}]\n\n{{x}}");
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let content = paragraph_content(&parsed)?;
    let Some(InlineKind::Formatted(span)) = content.inlines().next().map(InlineRef::kind) else {
        return Err(format!("missing span in {source}").into());
    };
    assert_eq!(span.id().map(ElementIdRef::as_str), Some(id));
    assert!(span.roles().iter().eq(["blue"]));
    assert_eq!(inline_text(span.content())?, "Text");
    Ok(())
}

#[rstest::rstest]
fn escaped_macro_separates_the_attribute_from_following_text(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values("{name}", "{revremark}")] reference: &str,
) -> Result<(), Error> {
    let source = format!(
        ":name: pass:q[&]\n= Doc\nJane\n:revremark: {{name}}\n\nSee \\link:doc[{reference}<Enter>]."
    );
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let content = paragraph_content(&parsed)?;
    let [_, prefix, value, suffix, _] = &*content.inlines().collect::<Vec<_>>() else {
        return Err(format!("unexpected escaped link in {source}").into());
    };
    assert!(matches!(value.kind(), InlineKind::Raw(text) if text.text() == "&"));
    assert!(matches!(suffix.kind(), InlineKind::Plain(text) if text.text() == "<Enter>]"));
    for (node, expected) in [
        (prefix, r"\link:doc["),
        (value, reference),
        (suffix, "<Enter>]"),
    ] {
        let location = node.location();
        assert_eq!(
            source.get(location.absolute_start()..=location.absolute_end()),
            Some(expected)
        );
    }
    Ok(())
}

#[rstest::rstest]
fn rejected_link_target_keeps_the_formatted_value(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values("a,m", "a,q,m", "q,a,m", "normal")] profile: &str,
) -> Result<(), Error> {
    let source = format!(
        ":part: pass:q[*A* *B*]\n:x: pass:{profile}[link:https://example.org/{{part}}[{{part}}]]\n\n{{x}}"
    );
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let content = paragraph_content(&parsed)?;
    let mut text = String::new();
    for node in content.inlines() {
        if let InlineKind::Raw(raw) = node.kind() {
            text.push_str(raw.text());
        } else if let InlineKind::Formatted(span) = node.kind() {
            assert_eq!(span.kind(), FormatKind::Bold);
            text.push_str(&inline_text(span.content())?);
        } else {
            return Err(format!("unexpected inline in {source}").into());
        }
    }
    assert_eq!(text, "link:https://example.org/A B[A B]");
    assert_eq!(active_stage(content, "q"), 4);
    Ok(())
}

#[rstest::rstest]
fn macro_target_uses_text_after_quote_escapes_are_removed(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values("a,m", "q,a,m", "normal")] profile: &str,
) -> Result<(), Error> {
    let source = format!(
        ":part: pass:q[\\*A*]\n:x: pass:{profile}[link:https://example.org/{{part}}[{{part}}]]\n\n{{x}}"
    );
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let content = paragraph_content(&parsed)?;
    let Some(InlineKind::Link(link)) = content.inlines().next().map(InlineRef::kind) else {
        return Err("missing link".into());
    };
    assert_eq!(link.target().to_string(), "https://example.org/*A*");
    assert_eq!(inline_text(link.text())?, "*A*");
    Ok(())
}

#[rstest::rstest]
fn multi_part_label_has_one_scalar_target(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values("a,m", "a,q,m")] profile: &str,
) -> Result<(), Error> {
    let source = format!(
        ":path: pass:q[a**b**c]\n:target: pass:{profile}[link:https://example.org/{{path}}[{{path}}]]\n\n{{target}}"
    );
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let content = paragraph_content(&parsed)?;
    let Some(InlineKind::Link(link)) = content.inlines().next().map(InlineRef::kind) else {
        return Err("missing link".into());
    };
    assert_eq!(link.target().to_string(), "https://example.org/a**b**c");
    assert_eq!(link.text().inlines().count(), 3);
    assert_eq!(active_stage(link.text(), "q"), 1);
    Ok(())
}
