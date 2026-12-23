//! Both modes normalize document entries and look up names without regard to case.
//! Caller names keep punctuation.

use std::collections::BTreeMap;

use acdc_parser::{
    CompatibilityMode, Options, ParseResult, WarningKind,
    ast::{BlockKind, ContentRef, InlineKind, StructuralRef},
    parse,
};

type Error = Box<dyn std::error::Error>;

fn options(mode: CompatibilityMode) -> Result<Options, Error> {
    Ok(Options::builder().with_compatibility_mode(mode).build()?)
}

/// The plain text of each paragraph.
fn paragraphs(parsed: &ParseResult) -> Vec<String> {
    parsed
        .document()
        .descendants()
        .filter_map(|node| {
            if let StructuralRef::Block(block) = node
                && let BlockKind::Paragraph(paragraph) = block.kind()
            {
                Some(
                    paragraph
                        .content()
                        .inlines()
                        .filter_map(|inline| {
                            if let InlineKind::Plain(node) = inline.kind() {
                                Some(node.text())
                            } else {
                                None
                            }
                        })
                        .collect(),
                )
            } else {
                None
            }
        })
        .collect()
}

/// The name warnings as `(name, normalized, applied, line)`.
fn name_warnings(parsed: &ParseResult) -> Vec<(String, Option<String>, bool, Option<u32>)> {
    parsed
        .warnings()
        .iter()
        .filter_map(|warning| {
            if let WarningKind::AttributeNameNotNormalized {
                name,
                normalized,
                applied,
            } = &warning.kind
            {
                assert!(warning.advice().is_some());
                let line = warning
                    .source_location()
                    .map(|source| source.location.start.line);
                Some((name.clone(), normalized.clone(), *applied, line))
            } else {
                None
            }
        })
        .collect()
}

const PROBE: &str = "= Title\n:TOC:\n:First Name: Dan\n:my.attr: dotted\n:Mixed-Case_Name: mixed\n\nupper-ref={TOC}x first={FirstName}|{firstname} dotted={myattr}|{my.attr} mixed={mixed-case_name}|{MIXED-CASE_NAME}\n";

/// The output of Asciidoctor 2.0.26 for `PROBE`.
#[rstest::rstest]
fn entries_normalize_names_like_asciidoctor(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let parsed = parse(PROBE, &options(mode)?)?;
    assert_eq!(
        paragraphs(&parsed),
        ["upper-ref=x first=Dan|Dan dotted=dotted|{my.attr} mixed=mixed|mixed"]
    );
    let attributes = parsed.document().attributes();
    for name in ["toc", "firstname", "myattr", "mixed-case_name"] {
        assert!(attributes.assignment(name).is_some(), "{name}");
    }
    assert!(
        attributes
            .assignments()
            .all(|(name, _)| !name.chars().any(char::is_uppercase))
    );
    Ok(())
}

#[rstest::rstest]
fn entries_whose_names_are_not_normalized_warn(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let source = format!("{PROBE}\n:Body-Attr: body\n:!Body.Attr:\n:ok_name-1: fine\n");
    let parsed = parse(&source, &options(mode)?)?;
    let expected = [
        ("TOC", "toc", 2),
        ("First Name", "firstname", 3),
        ("my.attr", "myattr", 4),
        ("Mixed-Case_Name", "mixed-case_name", 5),
        ("Body-Attr", "body-attr", 9),
        ("Body.Attr", "bodyattr", 10),
    ]
    .map(|(name, normalized, line)| {
        (
            name.to_owned(),
            Some(normalized.to_owned()),
            true,
            Some(line),
        )
    });
    assert_eq!(name_warnings(&parsed), expected);
    Ok(())
}

#[rstest::rstest]
fn built_in_attributes_are_set_by_their_normalized_names(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let written = "= Title\n:TOC: left\n:Description: Upper\n\n== Section\n\nText.\n";
    let normalized = "= Title\n:toc: left\n:description: Upper\n\n== Section\n\nText.\n";
    let effective = |source: &str| -> Result<BTreeMap<String, String>, Error> {
        let parsed = parse(source, &options(mode)?)?;
        Ok(parsed
            .document()
            .attributes()
            .iter()
            .map(|(name, value)| (name.to_owned(), format!("{value:?}")))
            .collect())
    };
    let attributes = effective(written)?;
    assert!(attributes.contains_key("toc"));
    assert!(attributes.contains_key("description"));
    assert_eq!(attributes, effective(normalized)?);
    Ok(())
}

#[rstest::rstest]
fn body_entries_set_their_normalized_names(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let parsed = parse(
        "= Title\n\n:Body-Attr: body\n{body-attr}|{BODY-ATTR}\n\n{Body-Attr}|{body-attr}\n",
        &options(mode)?,
    )?;
    let name = parsed
        .document()
        .blocks()
        .find_map(|block| {
            if let BlockKind::DocumentAttribute(attribute) = block.kind() {
                Some(attribute.name())
            } else {
                None
            }
        })
        .ok_or("attribute entry")?;
    assert_eq!(name, "body-attr");
    assert_eq!(paragraphs(&parsed), ["body|body", "body|body"]);
    Ok(())
}

#[rstest::rstest]
#[case::asciidoctor(CompatibilityMode::Asciidoctor, &["upper", "lower", "either", "eval"])]
#[case::draft(CompatibilityMode::Draft, &["not"])]
fn only_asciidoctor_directives_read_document_entries(
    #[case] mode: CompatibilityMode,
    #[case] expected: &[&str],
) -> Result<(), Error> {
    let source = "= Title\n:Lower-Me: yes\n\nifdef::LOWER-ME[]\nupper\nendif::[]\n\nifdef::lower-me[]\nlower\nendif::[]\n\nifndef::LOWER-ME[]\nnot\nendif::[]\n\nifdef::MISSING,LOWER-ME[]\neither\nendif::[]\n\nifeval::[\"{LOWER-ME}\" == \"yes\"]\neval\nendif::[]\n";
    let parsed = parse(source, &options(mode)?)?;
    assert_eq!(paragraphs(&parsed), expected);
    Ok(())
}

#[rstest::rstest]
fn unset_entries_unset_their_normalized_names(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let source = "= Title\n:Some-Attr: x\n:Other-Attr: y\n\n{some-attr}\n\n:!SOME-ATTR:\n{some-attr}\n\n:OTHER-ATTR!:\n{other-attr}\n";
    let parsed = parse(source, &options(mode)?)?;
    assert_eq!(paragraphs(&parsed), ["x", "{some-attr}", "{other-attr}"]);
    Ok(())
}

#[rstest::rstest]
#[case::soft(false, "reader", "document")]
#[case::locked(true, "caller", "caller")]
fn draft_directives_and_prose_share_caller_rules_but_keep_separate_values(
    #[case] locked: bool,
    #[case] directive: &str,
    #[case] document: &str,
) -> Result<(), Error> {
    let builder = Options::builder().with_compatibility_mode(CompatibilityMode::Draft);
    let options = if locked {
        builder.with_attribute("Flag", "caller")
    } else {
        builder.with_default_attribute("Flag", "caller")
    }
    .build()?;
    let source = format!(
        "= Title\n:FLAG: document\n\ndef::flag[reader]\nifeval::[\"{{FLAG}}\" == \"{directive}\"]\nValue {{fLag}}.\nendif::[]\n"
    );
    let parsed = parse(&source, &options)?;
    assert_eq!(paragraphs(&parsed), [format!("Value {document}.")]);
    Ok(())
}

#[rstest::rstest]
fn caller_names_are_lowercased_without_removing_characters(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .with_attribute("My-Attr", "v")
        .with_attribute("First Name", "Dan")
        .build()?;
    let parsed = parse(
        "{my-attr}|{MY-ATTR}|{firstname}\n\nifdef::my-attr[]\ndefined\nendif::[]\n",
        &options,
    )?;
    assert_eq!(paragraphs(&parsed), ["v|v|{firstname}", "defined"]);
    assert_eq!(
        parsed
            .document()
            .attributes()
            .get("FIRST NAME")
            .and_then(|v| v.text()),
        Some("Dan")
    );
    assert_eq!(name_warnings(&parsed), []);
    Ok(())
}

#[rstest::rstest]
fn names_must_start_with_a_word_character(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let parsed = parse(":.x: dot\n:-x: dash\n", &options(mode)?)?;
    assert_eq!(paragraphs(&parsed), [":.x: dot\n:-x: dash"]);
    assert_eq!(name_warnings(&parsed), []);
    Ok(())
}

#[rstest::rstest]
#[case::asciidoctor(CompatibilityMode::Asciidoctor, &["normalized-dotted", "normalized-spaced"])]
#[case::draft(CompatibilityMode::Draft, &["ifdef::my.attr[]\nexact-dotted"])]
fn only_asciidoctor_directives_read_normalized_entries(
    #[case] mode: CompatibilityMode,
    #[case] expected: &[&str],
) -> Result<(), Error> {
    let source = ":my.attr: x\n:First Name: Dan\n\nifdef::my.attr[]\nexact-dotted\nendif::[]\n\nifdef::myattr[]\nnormalized-dotted\nendif::[]\n\nifdef::firstname[]\nnormalized-spaced\nendif::[]\n";
    let parsed = parse(source, &options(mode)?)?;
    assert_eq!(paragraphs(&parsed), expected);
    Ok(())
}

#[rstest::rstest]
fn reference_names_follow_asciidoctor(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .with_attribute("-x", "dash")
        .with_attribute("x²", "sup")
        .build()?;
    let parsed = parse(
        ":café: latte\n:cafe\u{301}d: nfd\n:_u: _\n:b: bee\n\n{café}|{CAFÉ}|{cafe\u{301}d}|{_u}|{-x}|{x²}|{a b}|{a {b}\n",
        &options,
    )?;
    assert_eq!(
        paragraphs(&parsed),
        ["latte|latte|nfd|_|{-x}|{x²}|{a b}|{a bee"]
    );
    Ok(())
}

#[rstest::rstest]
fn unicode_names_use_the_same_lowercase_mapping_for_entries_and_callers(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .with_attribute("ǅabc", "titlecase")
        .with_default_attribute("ΟΣΑΟΣ", "caller")
        .build()?;
    assert_eq!(
        options
            .document_attributes()
            .get("ǅABC")
            .and_then(|v| v.text()),
        Some("titlecase")
    );
    let parsed = parse(
        ":ΟΣ: entry\n\n{ΟΣ}|{οσ}|{ος}|{ΟΣΑΟΣ}|{οσαοσ}|{ǅabc}|{ǆabc}",
        &options,
    )?;
    assert_eq!(
        paragraphs(&parsed),
        ["entry|entry|{ος}|caller|caller|titlecase|titlecase"]
    );
    Ok(())
}

/// The text of plain, raw, and verbatim inlines.
fn text(content: ContentRef<'_>) -> String {
    content
        .inlines()
        .filter_map(|inline| {
            if let InlineKind::Plain(node) = inline.kind() {
                Some(node.text())
            } else if let InlineKind::Raw(node) = inline.kind() {
                Some(node.text())
            } else if let InlineKind::Verbatim(node) = inline.kind() {
                Some(node.text())
            } else {
                None
            }
        })
        .collect()
}

/// Paragraphs, escaped passthroughs, `pass:a` entry values, block titles,
/// block attribute lists, and verbatim blocks with `subs=attributes` read the
/// same reference names, as in Asciidoctor.
#[rstest::rstest]
fn every_reference_context_reads_the_same_names(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .with_attribute("-x", "dash")
        .build()?;
    let source = ":café: latte\n:b: bee\n:v: pass:a[{café} {a b} {-x} \\{café}]\n\n{v}\n\n\\+{café} {-x} {a {b}+\n\n.Title {café} {-x}\n[source,role={café},subs=attributes+]\n----\nraw {café} {-x} {a {b}\n----\n";
    let parsed = parse(source, &options)?;
    assert_eq!(
        paragraphs(&parsed),
        ["latte {a b} {-x} {café}", "+latte {-x} {a bee+"]
    );
    let listing = parsed
        .document()
        .blocks()
        .find_map(|block| {
            if let BlockKind::DelimitedListing(listing) = block.kind() {
                Some(listing)
            } else {
                None
            }
        })
        .ok_or("listing")?;
    assert_eq!(
        text(listing.metadata().title().ok_or("title")?),
        "Title latte {-x}"
    );
    assert!(listing.metadata().roles().contains("latte"));
    assert_eq!(text(listing.content()), "raw latte {-x} {a bee");
    Ok(())
}

#[rstest::rstest]
fn entries_preserve_join_controls(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values('\u{200C}', '\u{200D}')] join: char,
) -> Result<(), Error> {
    let source = format!(
        ":نا{join}م: joined\n:نام: plain\n:{join}x: leading\n\n{{نا{join}م}}|{{نام}}|{{{join}x}}\n\n:!نا{join}م:\n\n{{نا{join}م}}|{{نام}}\n"
    );
    let parsed = parse(&source, &options(mode)?)?;
    assert_eq!(
        paragraphs(&parsed),
        [
            "joined|plain|leading".to_owned(),
            format!("{{نا{join}م}}|plain")
        ]
    );
    assert_eq!(name_warnings(&parsed), []);
    Ok(())
}

#[rstest::rstest]
#[case::asciidoctor(CompatibilityMode::Asciidoctor, &["nonjoiner|plain|joiner", "defined"])]
#[case::draft(CompatibilityMode::Draft, &["nonjoiner|plain|joiner", "ifdef::a\u{200C}b[]\ndefined"])]
fn join_controls_in_document_names_do_not_change_draft_directive_syntax(
    #[case] mode: CompatibilityMode,
    #[case] expected: &[&str],
) -> Result<(), Error> {
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .with_attribute("\u{200D}x", "joiner")
        .build()?;
    let parsed = parse(
        ":a\u{200C}b: nonjoiner\n:ab: plain\n\n{a\u{200C}b}|{ab}|{\u{200D}x}\n\nifdef::a\u{200C}b[]\ndefined\nendif::[]\n",
        &options,
    )?;
    assert_eq!(paragraphs(&parsed), expected);
    assert_eq!(name_warnings(&parsed), []);
    assert_eq!(parsed.document().attributes().compatibility_mode(), mode);
    Ok(())
}

/// Every reference context reads join controls by the same rule.
#[rstest::rstest]
fn every_reference_context_reads_join_controls(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let value = "v";
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .with_attribute("a\u{200C}b", "v")
        .build()?;
    let source = ":p: pass:a[{a\u{200C}b}]\n\n{p}\n\n\\+{a\u{200C}b}+\n\n.Title {a\u{200C}b}\n[source,role={a\u{200C}b},subs=attributes+]\n----\nraw {a\u{200C}b}\n----\n";
    let parsed = parse(source, &options)?;
    assert_eq!(
        paragraphs(&parsed),
        [value.to_owned(), format!("+{value}+")]
    );
    let listing = parsed
        .document()
        .blocks()
        .find_map(|block| {
            if let BlockKind::DelimitedListing(listing) = block.kind() {
                Some(listing)
            } else {
                None
            }
        })
        .ok_or("listing")?;
    assert_eq!(
        text(listing.metadata().title().ok_or("title")?),
        format!("Title {value}")
    );
    assert!(listing.metadata().roles().contains(value));
    assert_eq!(text(listing.content()), format!("raw {value}"));
    Ok(())
}

/// Snapshot and fallible expansion recognize the same names.
#[rstest::rstest]
fn documents_expand_join_controls_in_references(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .with_attribute("a\u{200C}b", "v")
        .with_attribute("ab", "plain")
        .with_attribute("-x", "dash")
        .build()?;
    let parsed = parse("Text.\n", &options)?;
    let attributes = parsed.document().attributes();
    let input = "{a\u{200C}b}|{ab}|{-x}|{missing}";
    assert_eq!(
        attributes.substitute_attributes(input),
        "v|plain|{-x}|{missing}"
    );
    let mut names = Vec::new();
    let strict = format!("{input}|{{later}}");
    let result = mode.try_substitute_attributes(&strict, |name| {
        names.push(name.to_owned());
        attributes.get(name).ok_or(name)
    });
    assert_eq!(result, Err("missing"));
    let expected_names = ["a\u{200C}b", "ab", "missing"];
    assert_eq!(names, expected_names);
    let source = format!(r"π \{{literal}} {input}");
    let references: Vec<_> = mode
        .attribute_references(&source)
        .map(|(range, name)| {
            assert_eq!(&source[range], format!("{{{name}}}"));
            name
        })
        .collect();
    assert_eq!(references, expected_names);
    Ok(())
}
