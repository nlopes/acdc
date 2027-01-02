use std::fs;

use acdc_parser::{
    CompatibilityMode::{self, Asciidoctor, Draft},
    Options, SafeMode, WarningKind,
    ast::{BlockKind, BlockRef},
};

use super::{
    super::{STREAMED_TAIL, assert_streamed_parity_with, out_of_sequence, section_levels},
    TestResult, assert_streamed_parity,
};

#[rstest::rstest]
fn blank_conditional_ends_the_byline(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("", "Jane Doe\n")] author: &str,
    #[values("   ", "\t", " \t ")] gap: &str,
) -> TestResult {
    let source = format!(
        "= Title\n{author}ifndef::skip[{gap}]\nFirst paragraph.\n\nifdef::revdate[Unexpected date]\nifdef::author[Has author]"
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let doc = parsed.document();
    assert_eq!(
        doc.attributes().get("author").and_then(|v| v.text()),
        author.strip_suffix('\n')
    );
    assert!(!doc.attributes().contains("revdate"));
    assert!(!parsed.preprocessed_source().contains("Unexpected date"));
    assert_eq!(
        parsed.preprocessed_source().contains("Has author"),
        mode == Asciidoctor && !author.is_empty()
    );
    assert!(matches!(doc.blocks().next().map(BlockRef::kind),
        Some(BlockKind::Paragraph(p)) if p.source_text() == Some("First paragraph.")));
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn blank_conditional_keeps_body_entries_at_a_boundary(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("", "Jane Doe\n", "Jane Doe\nv1\n")] byline: &str,
    #[values("ifndef::skip[  ]", "ifndef::skip[\t]\nifndef::skip[ ]")] blank: &str,
) -> TestResult {
    let source = format!(
        "= Title\n{byline}{blank}\n:flag: yes\n:leveloffset: -1\n\n=== First\n\nifdef::flag[Used]\nBody."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    assert_eq!(
        parsed.preprocessed_source().contains("Used"),
        mode == Asciidoctor
    );
    let mut levels = Vec::new();
    section_levels(parsed.document().blocks(), &mut levels);
    assert_eq!(levels, [1]);
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn blank_conditional_at_include_end_preserves_the_next_block(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("", "Jane Doe\n")] author: &str,
) -> TestResult {
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join("blank.adoc"), "ifndef::skip[ \t ]\n")?;
    let options = Options::builder()
        .with_safe_mode(SafeMode::Safe)
        .with_compatibility_mode(mode)
        .with_base_dir(dir.path())
        .build()?;
    let source = format!(
        "= Title\n{author}include::blank.adoc[]\n== First\n\nifdef::revdate[Unexpected date]\nBody."
    );
    let parsed = assert_streamed_parity_with(&source, &options)?;
    let doc = parsed.document();
    assert_eq!(
        doc.attributes().get("author").and_then(|v| v.text()),
        author.strip_suffix('\n')
    );
    assert!(!doc.attributes().contains("revdate"));
    assert!(!parsed.preprocessed_source().contains("Unexpected date"));
    assert_eq!(doc.toc_entries().len(), 1);
    assert!(matches!(doc.blocks().next().map(BlockRef::kind),
        Some(BlockKind::Section(section)) if section.level() == 1));
    Ok(())
}

#[rstest::rstest]
fn entry_after_the_title_keeps_both_draft_body_lines(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = include_str!("../../../../fixtures/tests/revision_after_title_entry.adoc");
    let parsed = assert_streamed_parity(source, mode)?;
    let doc = parsed.document();
    assert!(doc.attributes().contains("toc"));
    let implicit = mode == Asciidoctor;
    assert_eq!(
        doc.attributes().get("author").and_then(|v| v.text()),
        implicit.then_some("First paragraph")
    );
    assert_eq!(
        doc.attributes().get("revdate").and_then(|v| v.text()),
        implicit.then_some("Second line")
    );
    let expected = if implicit {
        "Body."
    } else {
        "First paragraph\nSecond line"
    };
    let Some(BlockKind::Paragraph(p)) = doc.blocks().next().map(BlockRef::kind) else {
        return Err("missing paragraph".into());
    };
    assert_eq!(p.source_text(), Some(expected));
    Ok(())
}

#[rstest::rstest]
fn revision_search_stops_at_a_draft_entry(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = include_str!("../../../../fixtures/tests/revision_after_entry.adoc");
    let parsed = assert_streamed_parity(source, mode)?;
    let doc = parsed.document();
    assert!(doc.attributes().contains("toc"));
    let date = doc.attributes().get("revdate").and_then(|v| v.text());
    if mode == Draft {
        assert_eq!(date, None);
        let Some(BlockKind::Section(section)) = doc.blocks().next().map(BlockRef::kind) else {
            return Err("missing first section".into());
        };
        let mut toc = doc.toc_entries();
        assert_eq!(toc.len(), 1);
        assert!(
            toc.next()
                .is_some_and(|entry| entry.records_heading(section))
        );
    } else {
        assert_eq!(date, Some("== First section"));
        assert_eq!(doc.toc_entries().len(), 0);
    }
    Ok(())
}

#[rstest::rstest]
#[case("// note\n", true)]
#[case("////\nnote\n////\n", true)]
#[case("// note\n:flag:\n// note\n", false)]
#[case(":!flag:\n", false)]
fn revision_search_skips_comments_but_respects_draft_entries(
    #[case] gap: &str,
    #[case] comments_only: bool,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("= T\nJane Doe\n{gap}v2.0\n\nBody.");
    let parsed = assert_streamed_parity(&source, mode)?;
    let revision = mode == Asciidoctor || comments_only;
    let doc = parsed.document();
    assert_eq!(
        doc.attributes().get("revnumber").and_then(|v| v.text()),
        revision.then_some("2.0")
    );
    assert!(matches!(doc.blocks().next().map(BlockRef::kind),
        Some(BlockKind::Paragraph(p)) if p.source_text() == Some(if revision { "Body." } else { "v2.0" })));
    Ok(())
}

#[rstest::rstest]
fn empty_metadata_at_the_byline_preserves_the_first_paragraph(
    #[values("", "Jane Doe\n")] author: &str,
    #[values("", "\n")] blank: &str,
) -> TestResult {
    let source = format!("= T\n{author}[]\n{blank}Body.");
    let parsed = assert_streamed_parity(&source, Draft)?;
    let doc = parsed.document();
    assert_eq!(
        doc.attributes().get("author").and_then(|v| v.text()),
        author.strip_suffix('\n')
    );
    assert!(!doc.attributes().contains("revdate"));
    let mut blocks = doc.blocks();
    assert!(matches!(blocks.next().map(BlockRef::kind),
        Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Body.")));
    assert!(blocks.next().is_none());
    Ok(())
}

#[test]
fn empty_byline_metadata_keeps_the_list_separator() -> TestResult {
    let source = "= T\n[]\n\n* First\n\n[]\n* Second";
    let parsed = assert_streamed_parity(source, Draft)?;
    let mut blocks = parsed.document().blocks();
    for _ in 0..2 {
        let Some(BlockKind::UnorderedList(list)) = blocks.next().map(BlockRef::kind) else {
            return Err("expected two separate lists".into());
        };
        assert_eq!(list.items().count(), 1);
    }
    assert!(blocks.next().is_none());
    Ok(())
}

#[rstest::rstest]
fn spaced_brackets_are_not_draft_metadata(
    #[values("[ ]", "[\t]")] line: &str,
    #[values("", "\n")] blank: &str,
) -> TestResult {
    let source = format!("= T\n{line}\n{blank}v2.0\n\nBody.");
    let parsed = assert_streamed_parity(&source, Draft)?;
    let attrs = parsed.document().attributes();
    assert_eq!(attrs.get("author").and_then(|v| v.text()), Some(line));
    assert_eq!(attrs.contains("revnumber"), blank.is_empty());
    Ok(())
}

#[rstest::rstest]
#[case("Jane Doe\nv1.0", "-1", "===", 1)]
#[case("Jane Doe", "+1", "==", 2)]
fn byline_keeps_leveloffset_active(
    #[case] byline: &str,
    #[case] offset: &str,
    #[case] marker: &str,
    #[case] expected: u8,
    #[values("= Title", "Title\n=====")] title: &str,
) -> TestResult {
    for tail in ["", STREAMED_TAIL] {
        let source = format!("{title}\n{byline}\n:leveloffset: {offset}\n\n{marker} First{tail}");
        let parsed = assert_streamed_parity(&source, Asciidoctor)?;
        let mut levels = Vec::new();
        section_levels(parsed.document().blocks(), &mut levels);
        assert_eq!(levels, [expected]);
        assert_eq!(
            out_of_sequence(parsed.warnings()),
            usize::from(expected > 1)
        );
    }
    Ok(())
}

#[rstest::rstest]
#[case("include::part.adoc[]", "include")]
#[case("\\include::part.adoc[]", "include")]
#[case("\\ifdef::missing[text]", "ifdef")]
#[case("\\ifndef::missing[text]", "ifndef")]
fn revision_directives_use_the_emitted_line(
    #[case] line: &str,
    #[case] date: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .with_safe_mode(SafeMode::Safe)
        .with_attribute("max-include-depth", "0")
        .build()?;
    let source = format!(
        "= Doc\nJane Doe\n{line}\n\nifdef::revdate[Defined]\nifeval::[\"{{revdate}}\" == \"{date}\"]\nSelected\nendif::[]"
    );
    let parsed = assert_streamed_parity_with(&source, &options)?;
    let emitted = parsed.preprocessed_source();
    assert_eq!(emitted.lines().nth(2), Some(line.trim_start_matches('\\')));
    assert_eq!(emitted.contains("Defined"), mode == Asciidoctor);
    assert_eq!(emitted.contains("Selected"), mode == Asciidoctor);
    assert_eq!(
        parsed
            .document()
            .attributes()
            .get("revdate")
            .and_then(|v| v.text()),
        Some(date)
    );
    Ok(())
}

#[rstest::rstest]
#[case("include::part.adoc[]")]
#[case("\\include::part.adoc[]")]
#[case("ifndef::skip[include::part.adoc[]]")]
fn retained_author_leaves_the_revision_slot_open(#[case] line: &str) -> TestResult {
    let options = Options::builder()
        .with_safe_mode(SafeMode::Safe)
        .with_attribute("max-include-depth", "0")
        .build()?;
    let source = format!(
        "= Doc\n{line}\nv2, Today\n\nifeval::[\"{{revdate}}\" == \"Today\"]\nSelected\nendif::[]"
    );
    let parsed = assert_streamed_parity_with(&source, &options)?;
    let attrs = parsed.document().attributes();
    assert_eq!(
        attrs.get("author").and_then(|v| v.text()),
        Some("include::part.adoc[]")
    );
    assert_eq!(attrs.get("revdate").and_then(|v| v.text()), Some("Today"));
    assert!(parsed.preprocessed_source().contains("Selected"));
    Ok(())
}

#[rstest::rstest]
#[case("Published   ", "Published")]
#[case("Published\t", "Published")]
#[case("Published\u{a0}", "Published\u{a0}")]
#[case("{revdate}  ", "2026")]
fn inline_revision_remark_trims_trailing_whitespace(
    #[case] remark: &str,
    #[case] expected: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!(
        "= T\nJane Doe\nifndef::skip[v1, 2026: {remark}]\n:after: x{{revremark}}x\n\nifeval::[\"{{revremark}}\" == \"Published\"]\nSelected\nendif::[]"
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let attrs = parsed.document().attributes();
    assert_eq!(
        attrs.get("revremark").and_then(|v| v.text()),
        Some(expected)
    );
    let after = format!("x{expected}x");
    assert_eq!(
        attrs.get("after").and_then(|v| v.text()),
        Some(after.as_str())
    );
    assert_eq!(
        parsed.preprocessed_source().contains("Selected"),
        mode == Asciidoctor && expected == "Published"
    );
    Ok(())
}

#[rstest::rstest]
#[case("2026: {oops}")]
#[case("ifndef::skip[2026: {oops}]")]
#[case("ifndef::skip[{version}: Café {oops}]")]
#[case("ifndef::skip[{version}: Café {oops}  ]")]
#[case("\\include::{oops}.adoc[]")]
fn revision_warning_points_to_the_authored_reference(
    #[case] line: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .with_attribute("attribute-missing", "warn")
        .with_attribute("version", "v2.4, Today")
        .build()?;
    let source = format!("= Doc\nJane Doe\n{line}\n\nBody.");
    let parsed = assert_streamed_parity_with(&source, &options)?;
    let [warning] = parsed.warnings() else {
        return Err(format!("{:?}", parsed.warnings()).into());
    };
    assert!(matches!(&warning.kind, WarningKind::MissingAttribute { name } if name == "oops"));
    let loc = &warning.source_location().ok_or("missing source")?.location;
    let column = u32::try_from(
        line.split_once("{oops}")
            .ok_or("reference")?
            .0
            .chars()
            .count(),
    )? + 1;
    assert_eq!(
        (loc.start.line, loc.start.column, loc.end.column),
        (3, column, column + 5)
    );
    assert_eq!(
        source.get(loc.absolute_start..=loc.absolute_end),
        Some("{oops}")
    );
    Ok(())
}

#[rstest::rstest]
fn repeated_revision_warnings_keep_each_reference_location(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .with_attribute("attribute-missing", "warn")
        .build()?;
    let revision = format!("ifndef::skip[v{{x}}, {{x}}: {}  ]", "é{x}".repeat(64));
    let body = "ifndef::skip[ok]\n".repeat(64);
    let source = format!("= T\nJane Doe\n{revision}\n\n{body}");
    let parsed = assert_streamed_parity_with(&source, &options)?;
    let references = revision.match_indices("{x}");
    assert_eq!(parsed.warnings().len(), references.clone().count());
    for (warning, (byte, _)) in parsed.warnings().iter().zip(references) {
        assert!(matches!(&warning.kind, WarningKind::MissingAttribute { name } if name == "x"));
        let loc = &warning.source_location().ok_or("missing source")?.location;
        let column = u32::try_from(revision[..byte].chars().count())? + 1;
        assert_eq!(
            (loc.start.line, loc.start.column, loc.end.column),
            (3, column, column + 2)
        );
        assert_eq!(
            source.get(loc.absolute_start..=loc.absolute_end),
            Some("{x}")
        );
    }
    Ok(())
}

#[rstest::rstest]
fn revision_warning_keeps_the_included_file_and_indentation(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("part.adoc"),
        "Skip\n  ifndef::skip[2026: Café {oops}]\n",
    )?;
    let options = Options::builder()
        .with_safe_mode(SafeMode::Safe)
        .with_compatibility_mode(mode)
        .with_base_dir(dir.path())
        .with_attribute("attribute-missing", "warn")
        .build()?;
    let source = "= Doc\nJane Doe\ninclude::part.adoc[lines=2,indent=0]\n\nBody.";
    let parsed = assert_streamed_parity_with(source, &options)?;
    let [warning] = parsed.warnings() else {
        return Err(format!("{:?}", parsed.warnings()).into());
    };
    let origin = warning.source_location().ok_or("missing source")?;
    assert!(
        origin
            .file
            .as_ref()
            .is_some_and(|path| path.ends_with("part.adoc"))
    );
    let loc = &origin.location;
    assert_eq!(
        loc.start.file.as_deref().ok_or("include chain")?,
        &["part.adoc"]
    );
    assert_eq!(loc.end.file, loc.start.file);
    assert_eq!(
        (loc.start.line, loc.start.column, loc.end.column),
        (2, 27, 32)
    );
    Ok(())
}

#[rstest::rstest]
fn revision_does_not_repeat_missing_attributes_in_include_fallbacks(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let dir = tempfile::tempdir()?;
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .with_base_dir(dir.path())
        .with_safe_mode(SafeMode::Unsafe)
        .with_attribute("attribute-missing", "warn")
        .build()?;
    let source = "= Doc\nJane Doe\ninclude::{oops}.adoc[]\n\nBody.";
    let parsed = assert_streamed_parity_with(source, &options)?;
    assert!(
        parsed
            .preprocessed_source()
            .contains("Unresolved directive")
    );
    let warnings = parsed.warnings();
    if mode == Asciidoctor {
        assert_eq!(warnings.len(), 2);
        assert!(
            warnings
                .iter()
                .all(|w| matches!(w.kind, WarningKind::ContentRecovery { .. }))
        );
    } else {
        assert!(matches!(warnings, [w] if matches!(w.kind, WarningKind::IncludeSource { .. })));
    }
    Ok(())
}
