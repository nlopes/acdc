use acdc_parser::{
    CompatibilityMode, Options, StemNotation, WarningKind,
    ast::{BlockKind, ContentRef, InlineKind},
    parse,
};

type Error = Box<dyn std::error::Error>;

fn paragraph(parsed: &acdc_parser::ParseResult) -> Result<ContentRef<'_>, Error> {
    parsed
        .document()
        .blocks()
        .find_map(|block| {
            if let BlockKind::Paragraph(block) = block.kind() {
                Some(block.content())
            } else {
                None
            }
        })
        .ok_or_else(|| "missing paragraph".into())
}

#[rstest::rstest]
fn unsupported_inline_substitutions_preserve_the_complete_source(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values("stem", "asciimath", "latexmath")] prefix: &str,
    #[values("attributes", "quotes", "+attributes", "quotes,attributes")] controls: &str,
) -> Result<(), Error> {
    let authored =
        format!("{prefix}:{controls}[{{value}} *x* footnote:note[Discarded.] pass:q[*Raw*]]");
    let source = format!(":value: expanded\n\nπ Before {authored} after {{value}}.");
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let mut text = String::new();
    for node in paragraph(&parsed)?.inlines() {
        if let InlineKind::Plain(plain) = node.kind() {
            text.push_str(plain.text());
        } else if let InlineKind::Raw(raw) = node.kind() {
            text.push_str(raw.text());
        } else {
            return Err(format!("unsupported source produced an inline node: {node:?}").into());
        }
    }
    assert_eq!(text, format!("π Before {authored} after expanded."));
    assert_eq!(parsed.document().footnotes().count(), 0);
    let [warning] = parsed.warnings() else {
        return Err("expected one STEM recovery warning".into());
    };
    assert!(matches!(warning.kind, WarningKind::ContentRecovery { .. }));
    let location = &warning
        .location
        .as_ref()
        .ok_or("missing warning source")?
        .location;
    let start = source.find(&authored).ok_or("missing authored source")?;
    assert_eq!(
        (location.absolute_start, location.absolute_end),
        (start, start + authored.len() - 1)
    );
    Ok(())
}

#[rstest::rstest]
#[case("stem:[]", "", StemNotation::Asciimath)]
#[case("latexmath:[]", "", StemNotation::Latexmath)]
#[case(r"stem:[\[x\]]", "[x]", StemNotation::Asciimath)]
#[case(r"latexmath:[a\\]", "a\\", StemNotation::Latexmath)]
#[case("latexmath:[$x$]", "x", StemNotation::Latexmath)]
#[case("latexmath:[$$x$$]", "$x$", StemNotation::Latexmath)]
#[case("asciimath:[$x$]", "$x$", StemNotation::Asciimath)]
#[case("stem:[{value} *x* --]", "{value} *x* --", StemNotation::Asciimath)]
#[case("stem:[x pass:[y]]", "x y", StemNotation::Asciimath)]
fn literal_formula_contract_is_shared_between_modes(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[case] authored: &str,
    #[case] expected: &str,
    #[case] notation: StemNotation,
) -> Result<(), Error> {
    let source = format!(":value: expanded\n\nπ {authored} ω.");
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let stem = paragraph(&parsed)?
        .inlines()
        .find_map(|node| {
            if let InlineKind::Stem(stem) = node.kind() {
                Some(stem)
            } else {
                None
            }
        })
        .ok_or("missing STEM macro")?;
    assert_eq!(stem.text(), expected);
    assert_eq!(stem.notation(), notation);
    assert_eq!(
        source.get(stem.location().absolute_start()..=stem.location().absolute_end()),
        Some(authored)
    );
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn unsupported_lists_do_not_warn_when_macros_are_disabled(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let source = ":value: expanded\n\n[subs=attributes]\nstem:attributes[{value}]";
    let parsed = parse(
        source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    assert_eq!(parsed.warnings(), []);
    assert!(paragraph(&parsed)?.inlines().any(
        |node| matches!(node.kind(), InlineKind::Plain(plain) if plain.text().contains("expanded"))
    ));
    Ok(())
}

#[rstest::rstest]
#[case("attributes", "expanded", 0)]
#[case("+attributes", "expanded", 0)]
#[case("none", "{value}", 0)]
#[case("-attributes", "{value}", 0)]
#[case("quotes,attributes", "expanded", 1)]
fn block_formula_substitutions_are_shared_and_keep_the_authored_body(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[case] substitutions: &str,
    #[case] expected: &str,
    #[case] warnings: usize,
) -> Result<(), Error> {
    let source =
        format!(":value: expanded\n\n[stem,subs=\"{substitutions}\"]\n++++\n{{value}} *x*\n++++\n");
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let block = parsed
        .document()
        .blocks()
        .find_map(|block| {
            if let BlockKind::DelimitedStem(block) = block.kind() {
                Some(block)
            } else {
                None
            }
        })
        .ok_or("missing STEM block")?;
    let formula = block;
    assert_eq!(formula.text(), format!("{expected} *x*"));
    assert_eq!(block.source_text(), Some("{value} *x*\n"));
    assert_eq!(parsed.warnings().len(), warnings);
    Ok(())
}

#[rstest::rstest]
#[case("x pass:a[{v}]", "x expanded")]
#[case("x pass:q[*z*]", "x *z*")]
#[case("`+x+`", "`x`")]
#[case("`pass:[{v}]`", "`{v}`")]
#[case("x=+a+pass:[{v}]", "x=a{v}")]
#[case(r"\+x++y+", "+x++y+")]
#[case(r"\+x+ +y+", "+x+ y")]
#[case("+x++y+", "x+y+")]
#[case("{v} pass:attributes[{v}] pass:[{v}]", "{v} expanded {v}")]
#[case("x=+a+pass:[+b+]", "x=a+b+")]
#[case("x=+a+pass:incomplete", "x=+a+pass:incomplete")]
fn nested_stem_passthroughs(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values("stem", "asciimath", "latexmath")] prefix: &str,
    #[case] body: &str,
    #[case] expected: &str,
) -> Result<(), Error> {
    let options = Options::builder().with_compatibility_mode(mode).build()?;
    let formula = format!("{prefix}:[{body}]");
    for profile in ["direct", "m", "normal", "q,m", "a,q,m", "q,a,m", "m,a"] {
        let (entry, call) = if profile == "direct" {
            (String::new(), formula.as_str())
        } else {
            (format!(":eq: pass:{profile}[{formula}]\n"), "{eq}")
        };
        let source = format!(":stem:\n:v: expanded\n{entry}\nπ {{v}} {call} after {{v}}.");
        let parsed = parse(&source, &options)?;
        let stem = paragraph(&parsed)?
            .inlines()
            .find_map(|node| {
                if let InlineKind::Stem(stem) = node.kind() {
                    Some(stem)
                } else {
                    None
                }
            })
            .ok_or_else(|| format!("missing formula in {source}"))?;
        assert_eq!(stem.text(), expected, "{source}");
        assert_eq!(parsed.warnings(), [], "{source}");
        if profile == "direct" {
            assert_eq!(
                source.get(stem.location().absolute_start()..=stem.location().absolute_end()),
                Some(call),
                "{source}"
            );
        }
    }
    Ok(())
}

#[rstest::rstest]
#[case("skip", "expanded {missing}")]
#[case("drop", "expanded ")]
#[case("drop-line", "")]
fn stem_attribute_policy_stays_inside_the_explicit_pass(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[case] policy: &str,
    #[case] inner: &str,
) -> Result<(), Error> {
    let source = format!(
        r":attribute-missing: {policy}
:v: expanded
:eq: pass:normal[stem:[{{v}} pass:a[{{v}} {{missing}}] after]]

{{eq}} and stem:[{{v}} pass:a[{{v}} {{missing}}] after] and stem:[pass:a[{{v}} \] \{{v}}]]"
    );
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let formulas = paragraph(&parsed)?
        .inlines()
        .filter_map(|node| {
            if let InlineKind::Stem(stem) = node.kind() {
                Some(stem.text())
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    let expected = format!("{{v}} {inner} after");
    assert_eq!(
        formulas,
        [expected.as_str(), expected.as_str(), "expanded ] {v}"]
    );
    assert_eq!(parsed.warnings(), []);
    Ok(())
}
