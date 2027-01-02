use std::fs;

use acdc_parser::{
    CompatibilityMode::{self, Asciidoctor, Draft},
    Options, SafeMode,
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
