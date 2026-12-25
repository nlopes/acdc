use acdc_parser::{
    CompatibilityMode::{self, Asciidoctor, Draft},
    ast::{BlockKind, BlockRef, InlineKind},
};

use super::{TestResult, assert_streamed_parity};

#[rstest::rstest]
#[case("Term::\n// ignored\n\ndefinition\nOther:: next", 4)]
#[case("Term::\n\n// ignored\n\ndefinition\nOther:: next", 5)]
fn a_blank_after_a_line_comment_leaves_the_term_undefined(
    #[case] source: &str,
    #[case] line: u32,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let parsed = assert_streamed_parity(source, mode)?;
    let mut blocks = parsed.document().blocks().map(BlockRef::kind);
    let (Some(BlockKind::DescriptionList(list)), Some(BlockKind::Paragraph(body))) =
        (blocks.next(), blocks.next())
    else {
        return Err("expected a description list and a paragraph".into());
    };
    assert_eq!(list.location().end().line(), 1);
    assert!(list.items().next().ok_or("term")?.definition().is_none());
    assert_eq!(body.location().start().line(), line);
    assert_eq!(body.source_text(), Some("definition\nOther:: next"));
    Ok(())
}

#[rstest::rstest]
#[case("\n  ")]
#[case("\n\n\t")]
fn indented_definitions_survive_a_gap_after_a_comment(
    #[case] gap: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("Term::\n// note\n{gap}definition\nOther:: next");
    let parsed = assert_streamed_parity(&source, mode)?;
    let Some(BlockKind::DescriptionList(list)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("expected description list".into());
    };
    let mut items = list.items();
    for expected in ["definition", "next"] {
        let span = items
            .next()
            .ok_or("missing item")?
            .definition()
            .ok_or("missing definition")?
            .location();
        assert_eq!(
            source.get(span.absolute_start()..=span.absolute_end()),
            Some(expected)
        );
    }
    assert!(items.next().is_none());
    assert_eq!(parsed.document().blocks().count(), 1);
    Ok(())
}

#[rstest::rstest]
#[case("\n// ignored\n")]
#[case("\n\n// ignored\n")]
#[case("\n\n// ignored\n// second\n")]
fn a_definition_can_immediately_follow_a_comment(
    #[case] gap: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("Term::{gap}definition");
    let parsed = assert_streamed_parity(&source, mode)?;
    let Some(BlockKind::DescriptionList(list)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("expected a description list".into());
    };
    let definition = list
        .items()
        .next()
        .ok_or("term")?
        .definition()
        .ok_or("definition")?;
    let span = definition.location();
    assert_eq!(
        source.get(span.absolute_start()..=span.absolute_end()),
        Some("definition")
    );
    Ok(())
}

#[rstest::rstest]
#[case::compact("v1.0, 2025-01-01 1000", "2025-01-01 1000", None)]
#[case::stamp("v1.0, {stamp}", "2025-01-01 10:00", None)]
#[case::prefix("Version 1.0, {stamp}", "2025-01-01 10:00", None)]
#[case::remark("v{version}, {stamp}: Released", "2025-01-01 10:00", Some("Released"))]
fn revision_fields_expand_after_the_remark_is_separated(
    #[case] revision: &str,
    #[case] date: &str,
    #[case] remark: Option<&str>,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!(
        "= Doc\n:version: 1.0\n:stamp: 2025-01-01 10:00\nJane Doe\n{revision}\n:published: {{revdate}}\n\nBody."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let attrs = parsed.document().attributes();
    for (name, value) in [
        ("revnumber", Some("1.0")),
        ("revdate", Some(date)),
        ("published", Some(date)),
        ("revremark", remark),
    ] {
        assert_eq!(attrs.get(name).and_then(|v| v.text()), value, "{name}");
    }
    Ok(())
}

#[rstest::rstest]
#[case("{revinfo}", "Keep {name}")]
#[case("{revdated}: By {name}", "By example")]
#[case("{revinfo}, by {name}", "Keep {name}, by example")]
fn revision_fields_expand_only_authored_references(
    #[case] line: &str,
    #[case] remark: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!(
        "= Doc\n:revinfo: v1.2, 2025-01-01 \\{{name}}: Keep \\{{name}}\n:revdated: v1.2, 2025-01-01 \\{{name}}\n:name: example\nJane Doe\n{line}\n\nBody."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let attrs = parsed.document().attributes();
    assert_eq!(
        attrs.get("revdate").and_then(|v| v.text()),
        Some("2025-01-01 {name}")
    );
    assert_eq!(attrs.get("revremark").and_then(|v| v.text()), Some(remark));
    Ok(())
}

#[rstest::rstest]
#[case::unquoted("v1.0, 2025-01-01 10:00", "2025-01-01 10", "00")]
#[case::quoted_line(r#""v1.0, 2025-01-01 10:00""#, "2025-01-01 10", "00\"")]
#[case::quoted_date(r#"v1.0, "2025-01-01 10:00""#, "\"2025-01-01 10", "00\"")]
fn the_first_colon_in_a_revision_date_starts_the_remark(
    #[case] revision: &str,
    #[case] date: &str,
    #[case] remark: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!(
        "= Doc\nJane Doe\n{revision}\n:kind: verse\n\n[{{kind}}]\n____\nA.\n// Hidden\nB.\n____"
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let attrs = parsed.document().attributes();
    for (name, value) in [
        ("revnumber", "1.0"),
        ("revdate", date),
        ("revremark", remark),
        ("kind", "verse"),
    ] {
        assert_eq!(
            attrs.get(name).and_then(|v| v.text()),
            Some(value),
            "{name}"
        );
    }
    let Some(BlockKind::DelimitedVerse(verse)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("expected a verse".into());
    };
    let body = "A.\n// Hidden\nB.\n";
    assert_eq!(verse.source_text(), Some(body));
    let text = verse
        .content()
        .inlines()
        .next()
        .ok_or("missing verse text")?;
    assert!(matches!(text.kind(), InlineKind::Plain(t) if t.text().trim_end() == body.trim_end()));
    assert_eq!(verse.location().start().line(), 6);
    assert_eq!(verse.location().end().line(), 11);
    Ok(())
}

#[rstest::rstest]
#[case("2026:Published", None, Some("2026"))]
#[case("2026 : Published", None, Some("2026"))]
#[case("2026-01-02:Published", None, Some("2026-01-02"))]
#[case("1.2:Published", None, Some("1.2"))]
#[case("v2026:Published", Some("2026"), None)]
#[case("2026, 2025:Published", Some("2026"), Some("2025"))]
#[case("v1.2,  2026 :Published", Some("1.2"), Some("2026"))]
fn revision_number_requires_a_prefix_or_date(
    #[case] revision: &str,
    #[case] number: Option<&str>,
    #[case] date: Option<&str>,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source =
        format!("= Doc\nJane Doe\n{revision}\n\nifdef::revnumber[Version {{revnumber}}]\nBody");
    let parsed = assert_streamed_parity(&source, mode)?;
    let attrs = parsed.document().attributes();
    for (name, value) in [
        ("revnumber", number),
        ("revdate", date),
        ("revremark", Some("Published")),
    ] {
        assert_eq!(attrs.get(name).and_then(|v| v.text()), value, "{name}");
    }
    if mode == Asciidoctor {
        assert_eq!(
            parsed.preprocessed_source().contains("Version"),
            number.is_some()
        );
    }
    Ok(())
}
