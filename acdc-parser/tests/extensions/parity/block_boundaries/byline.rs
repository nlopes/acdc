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
#[case(SafeMode::Unsafe, "include::{oops}.adoc[]")]
#[case(SafeMode::Unsafe, "include::café.adoc[lines=2..3]")]
#[case(SafeMode::Secure, "include::part.adoc[]")]
#[case(SafeMode::Secure, "include::café.adoc[lines=2..3]")]
fn include_fallback_ends_the_header_at_the_directive(
    #[case] safe_mode: SafeMode,
    #[case] directive: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("", "\n\nBody.")] tail: &str,
) -> TestResult {
    let dir = tempfile::tempdir()?;
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .with_base_dir(dir.path())
        .with_safe_mode(safe_mode)
        .with_attribute("attribute-missing", "warn")
        .build()?;
    let header = format!("= Doc\nJane Doe\n{directive}");
    let parsed = assert_streamed_parity_with(&format!("{header}{tail}"), &options)?;
    let document = parsed.document();
    let location = document.header_location().ok_or("missing header")?;
    assert!(document.attributes().contains("revdate"));
    assert_eq!(location.end().line(), 3);
    assert_eq!(
        location.end().column(),
        u32::try_from(directive.chars().count())?
    );
    assert_eq!(location.absolute_end(), header.len() - 1);
    if tail.is_empty() {
        assert_eq!(document.location().absolute_end(), location.absolute_end());
        assert_eq!(document.location().end().column(), location.end().column());
    }
    Ok(())
}

#[rstest::rstest]
#[case("", "")]
#[case("ifndef::off[", "]")]
fn include_fallback_maps_the_paragraph_and_inline_to_the_directive(
    #[case] opener: &str,
    #[case] closer: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values(SafeMode::Safe, SafeMode::Secure)] safe_mode: SafeMode,
) -> TestResult {
    let dir = tempfile::tempdir()?;
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .with_base_dir(dir.path())
        .with_safe_mode(safe_mode)
        .build()?;
    let directive = "include::café.adoc[lines=2..3]";
    let source = format!("Before.\n\n{opener}{directive}{closer}\n\nAfter.");
    let parsed = assert_streamed_parity_with(&source, &options)?;
    let mut blocks = parsed.document().blocks();
    let Some(BlockKind::Paragraph(p)) = blocks.nth(1).map(BlockRef::kind) else {
        return Err("missing include paragraph".into());
    };
    let location = p.location();
    let inline = p.content().inlines().next().ok_or("missing include text")?;
    assert_eq!(inline.location(), location);
    assert_eq!(location.start().line(), 3);
    assert_eq!(location.end().line(), 3);
    assert_eq!(location.start().column(), u32::try_from(opener.len())? + 1);
    assert_eq!(
        location.end().column(),
        u32::try_from(opener.len() + directive.chars().count())?
    );
    assert_eq!(
        source.get(location.absolute_start()..=location.absolute_end()),
        Some(directive)
    );
    let next = blocks.next().ok_or("missing paragraph after include")?;
    assert_eq!(next.location().start().line(), 5);
    assert_eq!(
        next.location().absolute_start(),
        source.len() - "After.".len()
    );
    Ok(())
}

#[rstest::rstest]
#[case(Asciidoctor, "include::café.adoc[]")]
#[case(Draft, "include::café.adoc[]")]
#[case(Asciidoctor, "ifndef::off[include::café.adoc[]  ]")]
fn include_fallback_keeps_the_separator_outside_the_link(
    #[case] mode: CompatibilityMode,
    #[case] line: &str,
    #[values("After.", "include::next.adoc[]")] next: &str,
) -> TestResult {
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .with_safe_mode(SafeMode::Secure)
        .build()?;
    let source = format!("{line}\n{next}");
    let parsed = assert_streamed_parity_with(&source, &options)?;
    let Some(BlockKind::Paragraph(p)) = parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing include paragraph".into());
    };
    let mut nodes = p.content().inlines();
    let link = nodes.next().ok_or("missing link")?.location();
    assert_eq!(
        source.get(link.absolute_start()..=link.absolute_end()),
        Some("include::café.adoc[]")
    );
    let text = nodes.next().ok_or("missing line break")?.location();
    let column = u32::try_from(line.chars().count())? + 1;
    assert_eq!((text.start().line(), text.start().column()), (1, column));
    assert_eq!(text.absolute_start(), line.len());
    if next.starts_with("include::") {
        let after = nodes.next().ok_or("missing next link")?;
        assert_eq!(text.end(), text.start());
        assert_eq!(text.absolute_end(), text.absolute_start());
        assert_eq!(after.location().absolute_start(), line.len() + 1);
    } else {
        assert!(nodes.next().is_none());
        assert_eq!(text.absolute_end(), source.len() - 1);
    }
    Ok(())
}

#[rstest::rstest]
#[case(Asciidoctor, "", "")]
#[case(Draft, "", "")]
#[case(Asciidoctor, "ifndef::off[", "  ]")]
fn include_fallback_maps_the_author_warning_to_the_directive(
    #[case] mode: CompatibilityMode,
    #[case] opener: &str,
    #[case] closer: &str,
    #[values(SafeMode::Safe, SafeMode::Secure)] safe_mode: SafeMode,
) -> TestResult {
    let dir = tempfile::tempdir()?;
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .with_base_dir(dir.path())
        .with_safe_mode(safe_mode)
        .build()?;
    let directive = "include::café.adoc[]";
    let source = format!("= Title\n{opener}{directive}{closer}\n\nBody.");
    let parsed = assert_streamed_parity_with(&source, &options)?;
    let warnings = parsed.warnings();
    let location = &warnings
        .iter()
        .find(|w| matches!(w.kind, WarningKind::NonStandardAuthorLine { .. }))
        .and_then(|w| w.source_location())
        .ok_or("missing author warning")?
        .location;
    assert_eq!(
        source.get(location.absolute_start..=location.absolute_end),
        Some(directive)
    );
    let end = parsed
        .document()
        .header_location()
        .ok_or("missing header")?
        .end();
    assert_eq!(
        (location.end.line, location.end.column),
        (end.line(), end.column())
    );
    Ok(())
}

#[rstest::rstest]
fn include_fallback_maps_the_body_in_a_selected_file(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let dir = tempfile::tempdir()?;
    let directive = "include::café.adoc[]";
    let content = format!("// Skip\n{directive}");
    fs::write(dir.path().join("part.adoc"), &content)?;
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .with_base_dir(dir.path())
        .with_safe_mode(SafeMode::Safe)
        .build()?;
    let source = "Before.\n\ninclude::part.adoc[lines=2]\n\nAfter.";
    let parsed = assert_streamed_parity_with(source, &options)?;
    let block = parsed
        .document()
        .blocks()
        .nth(1)
        .ok_or("missing paragraph")?;
    let location = block.location();
    let end = location.end();
    assert_eq!(
        end.include_chain()
            .ok_or("missing include")?
            .collect::<Vec<_>>(),
        ["part.adoc"]
    );
    assert_eq!(
        (end.line(), end.column()),
        (2, u32::try_from(directive.chars().count())?)
    );
    assert_eq!(
        content.get(location.absolute_start()..=location.absolute_end()),
        Some(directive)
    );
    Ok(())
}

#[rstest::rstest]
fn include_fallback_ends_the_header_in_the_included_file(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let dir = tempfile::tempdir()?;
    let directive = "include::café.adoc[]";
    let content = format!("// Skip\n{directive}");
    fs::write(dir.path().join("part.adoc"), &content)?;
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .with_base_dir(dir.path())
        .with_safe_mode(SafeMode::Safe)
        .build()?;
    let source = "= Doc\nJane Doe\ninclude::part.adoc[lines=2]\n\nBody.";
    let parsed = assert_streamed_parity_with(source, &options)?;
    let doc = parsed.document();
    let location = doc.header_location().ok_or("missing header")?;
    assert!(doc.attributes().contains("revdate"));
    let end = location.end();
    assert_eq!(
        end.include_chain()
            .ok_or("missing include")?
            .collect::<Vec<_>>(),
        ["part.adoc"]
    );
    assert_eq!(end.line(), 2);
    assert_eq!(end.column(), u32::try_from(directive.chars().count())?);
    assert_eq!(location.absolute_end(), content.len() - 1);
    Ok(())
}

#[rstest::rstest]
fn include_fallback_ends_the_header_and_revision_warnings_together(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values(SafeMode::Unsafe, SafeMode::Secure)] safe_mode: SafeMode,
) -> TestResult {
    let dir = tempfile::tempdir()?;
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .with_base_dir(dir.path())
        .with_safe_mode(safe_mode)
        .build()?;
    let directive = "include::café.adoc[lines=2..3]";
    let prefix = ":revdate: existing\n:revremark: literal\n= Doc\nJane Doe\n";
    let header = format!("{prefix}{directive}");
    let parsed = assert_streamed_parity_with(&format!("{header}\n\nBody."), &options)?;
    let warnings: Vec<_> = parsed
        .warnings()
        .iter()
        .filter(
            |w| matches!(&w.kind, WarningKind::Other(message) if message.starts_with("Revision ")),
        )
        .collect();
    assert_eq!(warnings.len(), 2, "{:?}", parsed.warnings());
    for warning in warnings {
        let loc = &warning.source_location().ok_or("missing source")?.location;
        assert_eq!((loc.start.line, loc.end.line), (5, 5));
        assert_eq!(
            (loc.start.column, loc.end.column),
            (1, u32::try_from(directive.chars().count())?)
        );
        assert_eq!(loc.absolute_start, prefix.len());
        assert_eq!(loc.absolute_end, header.len() - 1);
    }
    Ok(())
}

#[rstest::rstest]
fn conditional_include_keeps_missing_attribute_warnings_at_the_source(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values("", "= Doc\nJane\n")] prefix: &str,
) -> TestResult {
    let dir = tempfile::tempdir()?;
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .with_base_dir(dir.path())
        .with_safe_mode(SafeMode::Unsafe)
        .with_attribute("attribute-missing", "warn")
        .build()?;
    let source = format!("{prefix}ifndef::off[include::{{oops}}.adoc[]]\n\nBody.");
    let parsed = assert_streamed_parity_with(&source, &options)?;
    let warnings = parsed.warnings();
    if mode == Asciidoctor {
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert!(
            warnings
                .iter()
                .all(|w| matches!(w.kind, WarningKind::ContentRecovery { .. }))
        );
    } else {
        // Draft emits the conditional text without running its include.
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        let loc = &warnings
            .first()
            .ok_or("missing warning")?
            .source_location()
            .ok_or("missing source")?
            .location;
        assert_eq!((loc.start.column, loc.end.column), (22, 27));
    }
    let doc = parsed.document();
    if prefix.is_empty() {
        assert!(doc.header_location().is_none());
    } else {
        let header = doc.header_location().ok_or("missing header")?;
        assert_eq!((header.end().line(), header.end().column()), (3, 34));
        assert_eq!(
            header.absolute_end(),
            source.find("]]").ok_or("missing end")?
        );
    }
    Ok(())
}

#[rstest::rstest]
fn conditional_include_maps_the_header_and_warnings_to_the_inner_bracket(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
    #[values(SafeMode::Unsafe, SafeMode::Secure)] safe_mode: SafeMode,
    #[values("", "  ")] spaces: &str,
) -> TestResult {
    let dir = tempfile::tempdir()?;
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .with_base_dir(dir.path())
        .with_safe_mode(safe_mode)
        .build()?;
    let prefix = ":revdate: existing\n:revremark: literal\n= Doc\nJane\n";
    let opener = "ifndef::flag[";
    let directive = "include::café.adoc[lines=2..3]";
    let source = format!("{prefix}{opener}{directive}{spaces}]\n\nBody.");
    let parsed = assert_streamed_parity_with(&source, &options)?;
    let trailing = if mode == Draft { spaces } else { "" };
    let content = format!("{opener}{directive}{trailing}");
    let end = u32::try_from(content.chars().count())?;
    let absolute_end = prefix.len() + content.len() - 1;
    let doc = parsed.document();
    let header = doc.header_location().ok_or("missing header")?;
    assert_eq!((header.end().line(), header.end().column()), (5, end));
    assert_eq!(header.absolute_end(), absolute_end);
    let mut count = 0;
    for warning in parsed.warnings() {
        if matches!(&warning.kind, WarningKind::Other(message) if message.starts_with("Revision "))
        {
            let loc = &warning.source_location().ok_or("missing source")?.location;
            assert_eq!((loc.start.column, loc.end.column), (14, end));
            assert_eq!(loc.absolute_start, prefix.len() + opener.len());
            assert_eq!(loc.absolute_end, absolute_end);
            count += 1;
        }
    }
    assert_eq!(count, 2);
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
