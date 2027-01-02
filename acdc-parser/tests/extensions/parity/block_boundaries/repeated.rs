use acdc_parser::{
    CompatibilityMode::{self, Asciidoctor, Draft},
    ast::{BlockKind, BlockRef, InlineKind, StructuralRef},
};

use super::{TestResult, assert_streamed_parity, first_unordered_list};

#[rstest::rstest]
#[case("* One", ". Child")]
#[case("1. One", "+\nMore")]
#[case("Term:: One", "[comment]\n. Child")]
fn a_repeated_continuation_keeps_the_child_after_a_blank_line(
    #[case] first: &str,
    #[case] next: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("{first}\n+\n+\n\n{next}");
    let parsed = assert_streamed_parity(&source, mode)?;
    assert_eq!(parsed.document().blocks().count(), 1, "{source}");
    assert!(StructuralRef::Document(parsed.document()).descendants().any(|node| {
        matches!(node, StructuralRef::Block(block) if matches!(block.kind(), BlockKind::Paragraph(p) if p.source_text() == Some("+")))
    }), "{source}");
    Ok(())
}

#[rstest::rstest]
fn adjacent_continuations_do_not_create_extra_paragraphs(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = "* First\n+\n+\n[.red]\n+\n+\nAfter";
    let parsed = assert_streamed_parity(source, mode)?;
    let list = first_unordered_list(&parsed)?;
    let item = list.items().next().ok_or("missing first item")?;
    assert_eq!(item.blocks().count(), 2);
    Ok(())
}

#[rstest::rstest]
fn metadata_before_repeated_continuations_folds_the_literal_plus(
    #[values(". Child", "+\nAfter", "  literal")] target: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("* First\n[.red]\n+\n+\n\n{target}");
    let parsed = assert_streamed_parity(&source, mode)?;
    let list = first_unordered_list(&parsed)?;
    let item = list.items().next().ok_or("missing item")?;
    let last = item
        .principal()
        .inlines()
        .last()
        .ok_or("missing principal")?;
    assert!(
        matches!(last.kind(), InlineKind::Plain(t) if t.text().ends_with('+')),
        "{source}"
    );
    assert_eq!(item.blocks().count(), 1);
    assert_eq!(parsed.document().blocks().count(), 1);
    Ok(())
}

#[rstest::rstest]
fn repeated_pluses_do_not_reactivate_a_discarded_style(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for metadata in ["", "[.red]\n", "+\n> quote\n[.red]\n", "+\nMore\n[.red]\n"] {
        let source = format!(
            "* First\n{metadata}+\n+\n+\n[comment]\n+\n--\nifdef::missing[Private]\nVisible\n--"
        );
        let parsed = assert_streamed_parity(&source, mode)?;
        assert!(
            !parsed.preprocessed_source().contains("Private"),
            "{source}"
        );
        assert!(
            matches!(
                parsed.document().blocks().nth(1).map(BlockRef::kind),
                Some(BlockKind::DelimitedOpen(_))
            ),
            "{source}"
        );
    }
    let source = ". One\n+\n+\n+\n[NOTE]\n+\n// note\n----\ncode\n----";
    let parsed = assert_streamed_parity(source, mode)?;
    let Some(BlockKind::OrderedList(list)) = parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing outer list".into());
    };
    let first = list.items().next().ok_or("missing item")?;
    assert_eq!(first.blocks().count(), 2, "{source}");
    Ok(())
}

#[rstest::rstest]
#[case("Text", 2)]
#[case("** Child", 3)]
#[case("Text\n. Next", 3)]
fn an_embedded_marker_changes_who_owns_a_repeated_plus(
    #[case] verse: &str,
    #[case] count: usize,
) -> TestResult {
    let source = format!("* One\n+\n  indented\n[verse]\n+\n{verse}\n+\n+\n\nOutside");
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let list = first_unordered_list(&parsed)?;
    let first = list.items().next().ok_or("missing item")?;
    assert_eq!(first.blocks().count(), count, "{source}");
    Ok(())
}

#[rstest::rstest]
fn a_blank_after_repeated_continuations_ends_the_item_before_prose(
    #[values("Text", "** Child")] text: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("* One\n+\n> Quote\n+\n+\n{text}\n+\n\nOutside");
    let parsed = assert_streamed_parity(&source, mode)?;
    let list = first_unordered_list(&parsed)?;
    let item = list.items().next().ok_or("missing item")?;
    assert_eq!(item.blocks().count(), 2, "{source}");
    let Some(BlockKind::Paragraph(paragraph)) = item.blocks().last().map(BlockRef::kind) else {
        return Err("missing paragraph after quote".into());
    };
    assert_eq!(paragraph.source_text(), Some(format!("+\n{text}").as_str()));
    assert!(
        matches!(
            parsed.document().blocks().nth(1).map(BlockRef::kind),
            Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Outside")
        ),
        "{source}"
    );
    Ok(())
}

#[rstest::rstest]
fn a_plus_after_repeated_continuations_stays_in_the_next_paragraph(
    #[values("More", "  indented", "> Quote")] text: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("* One\n+\n+\nText\n+\n{text}");
    let parsed = assert_streamed_parity(&source, mode)?;
    let list = first_unordered_list(&parsed)?;
    let item = list.items().next().ok_or("missing item")?;
    let mut blocks = item.blocks().map(BlockRef::kind);
    for expected in [String::from("+\nText"), format!("+\n{text}")] {
        let Some(BlockKind::Paragraph(p)) = blocks.next() else {
            return Err("missing continued paragraph".into());
        };
        assert_eq!(p.source_text(), Some(expected.as_str()), "{source}");
    }
    assert!(blocks.next().is_none());
    Ok(())
}

#[rstest::rstest]
fn repeated_continuations_leave_the_next_fence_outside_the_list(
    #[values(
        "+\n+\nText",
        "+\n+\n** Child",
        "[.blue]\n+\n+\n. Child",
        "+\n> Quote\n+\n+\nText"
    )]
    prefix: &str,
    #[values("", "\n")] gap: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let style = if gap.is_empty() { "[comment]\n" } else { "" };
    let source =
        format!("* One\n{prefix}\n+\n{gap}{style}--\nifdef::missing[Private]\nVisible\n--");
    let parsed = assert_streamed_parity(&source, mode)?;
    assert!(
        !parsed.preprocessed_source().contains("Private"),
        "{source}"
    );
    assert!(
        matches!(
            parsed.document().blocks().nth(1).map(BlockRef::kind),
            Some(BlockKind::DelimitedOpen(_))
        ),
        "{source}"
    );
    Ok(())
}

#[rstest::rstest]
fn attributes_between_consecutive_attachments_require_a_target(
    #[values("[[unused]]", "[NOTE]", "[source]")] metadata: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for (after, siblings) in [
        ("", 1),
        ("\n[quote]", 1),
        ("\n\n// note", 1),
        ("\n\n* Two", 2),
        ("\n\n// note\n* Two", 2),
        ("\n\n[quote]\n\n// note\n* Two", 2),
        ("\n+\n* Two", 2),
        ("\n+\n----\ncode\n----", 1),
    ] {
        let source = format!("* One\n[.red]\n+\n{metadata}\n+{after}");
        let parsed = assert_streamed_parity(&source, mode)?;
        let list = first_unordered_list(&parsed)?;
        assert_eq!(list.items().count(), siblings, "{source}");
        let first = list.items().next().ok_or("missing item")?;
        assert_eq!(first.blocks().count(), 0, "{source}");
        assert!(
            !parsed.document().references().contains("unused"),
            "{source}"
        );
        if after.contains("----") {
            assert!(
                matches!(
                    parsed.document().blocks().nth(1).map(BlockRef::kind),
                    Some(BlockKind::DelimitedListing(_))
                ),
                "{source}"
            );
        }
    }
    Ok(())
}

#[rstest::rstest]
fn a_repeated_continuation_after_metadata_keeps_the_paragraph_style(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = "* One\n[quote]\n+\n[.role]\n+\n+\nText\n+\nMore";
    let parsed = assert_streamed_parity(source, mode)?;
    let list = first_unordered_list(&parsed)?;
    let item = list.items().next().ok_or("missing item")?;
    let mut blocks = item.blocks();
    let first = blocks.next().ok_or("missing styled paragraph")?;
    assert!(first.metadata().roles().contains("role"));
    assert!(matches!(first.kind(), BlockKind::Paragraph(p) if p.source_text() == Some("+\nText")));
    assert!(
        matches!(blocks.next().map(BlockRef::kind), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("+\nMore"))
    );
    assert!(blocks.next().is_none());
    Ok(())
}

#[rstest::rstest]
fn a_blank_before_a_spaced_dash_supplies_its_leading_space(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = "* One\n+\n\n-- A\n// note\n<2> Two";
    let parsed = assert_streamed_parity(source, mode)?;
    let list = first_unordered_list(&parsed)?;
    let item = list.items().next().ok_or("missing item")?;
    let Some(BlockKind::Paragraph(p)) = item.blocks().next().map(BlockRef::kind) else {
        return Err("missing paragraph".into());
    };
    let dash = p.content().inlines().next().ok_or("missing symbol")?;
    assert!(matches!(dash.kind(), InlineKind::Symbol(_)));
    let span = dash.location();
    assert_eq!(
        source.get(span.absolute_start()..=span.absolute_end()),
        Some("\n-- ")
    );
    Ok(())
}

#[rstest::rstest]
fn separated_continuations_start_at_the_first_line_of_text(
    #[values("* One", "1. One", "<1> One", "Term:: Value")] first: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("{first}\n+\n\n+\n\nMore");
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut nodes = StructuralRef::Document(parsed.document()).descendants();
    assert!(
        nodes.any(|node| matches!(node, StructuralRef::Block(block)
        if matches!(block.kind(), BlockKind::Paragraph(p) if p.source_text() == Some("More")))),
        "{source}"
    );
    Ok(())
}

#[rstest::rstest]
fn separated_continuations_need_a_target(
    #[values("* One", "1. One", "<1> One")] first: &str,
    #[values("", "[.red]\n", "[comment]\n")] metadata: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for tail in [
        "",
        "\n// note",
        "\n\n// note",
        "\n\n+\n// note",
        "\n\n\nOutside",
    ] {
        let source = format!("{first}\n{metadata}+\n\n+{tail}");
        let parsed = assert_streamed_parity(&source, mode)?;
        let mut blocks = parsed
            .document()
            .blocks()
            .skip(1)
            .filter(|block| !matches!(block.kind(), BlockKind::Comment(_)));
        if tail.ends_with("Outside") {
            assert!(
                matches!(blocks.next().map(BlockRef::kind), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Outside")),
                "{source}"
            );
        }
        assert!(blocks.next().is_none(), "{source}");
        assert!(!StructuralRef::Document(parsed.document()).descendants().any(|node| {
            matches!(node, StructuralRef::Block(block) if matches!(block.kind(), BlockKind::Paragraph(p) if p.source_text() == Some("+")))
        }), "{source}");
    }
    Ok(())
}

#[rstest::rstest]
fn repeated_continuations_keep_only_one_plus_before_a_blank(
    #[values("", "[.blue]\n")] metadata: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("* One\n{metadata}+\n+\nText\n+\n\n+\nMore");
    let parsed = assert_streamed_parity(&source, mode)?;
    let list = first_unordered_list(&parsed)?;
    let item = list.items().next().ok_or("missing item")?;
    let mut blocks = item
        .blocks()
        .skip(usize::from(metadata.is_empty()))
        .map(BlockRef::kind);
    for expected in ["+", "More"] {
        assert!(
            matches!(blocks.next(), Some(BlockKind::Paragraph(p)) if p.source_text() == Some(expected)),
            "{source}"
        );
    }
    assert!(blocks.next().is_none());
    Ok(())
}

#[rstest::rstest]
fn a_second_run_of_pluses_ends_before_a_child_marker() -> TestResult {
    let source = "* One\n+\n+\nText\n+\n+\n** Child";
    let parsed = assert_streamed_parity(source, Asciidoctor)?;
    let list = first_unordered_list(&parsed)?;
    let item = list.items().next().ok_or("missing item")?;
    let mut blocks = item.blocks().skip(1).map(BlockRef::kind);
    assert!(matches!(blocks.next(), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("+")));
    assert!(matches!(blocks.next(), Some(BlockKind::UnorderedList(_))));
    Ok(())
}

#[rstest::rstest]
fn repeated_pluses_keep_only_the_first_literal_before_unused_attributes(
    #[values("Text", "** Child")] first: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("* One\n+\n+\n{first}\n+\n[.red]\n+\n--\nVisible\n--");
    let parsed = assert_streamed_parity(&source, mode)?;
    let list = first_unordered_list(&parsed)?;
    let item = list.items().next().ok_or("missing item")?;
    let mut tail = item.blocks().skip(1);
    let last = tail.next().ok_or("missing literal plus")?;
    assert!(matches!(last.kind(), BlockKind::Paragraph(p) if p.source_text() == Some("+")));
    assert!(!last.metadata().roles().contains("red"));
    assert!(tail.next().is_none(), "{source}");
    assert!(matches!(
        parsed.document().blocks().nth(1).map(BlockRef::kind),
        Some(BlockKind::DelimitedOpen(_))
    ));
    Ok(())
}

#[rstest::rstest]
fn a_second_run_of_pluses_keeps_one_marker_before_a_blank(
    #[values("Text", "[normal]\nText")] first: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("* One\n+\n+\n{first}\n+\n\n+\n* Two");
    let parsed = assert_streamed_parity(&source, mode)?;
    let list = first_unordered_list(&parsed)?;
    assert_eq!(list.items().count(), 2);
    let item = list.items().next().ok_or("missing item")?;
    assert!(
        matches!(item.blocks().last().map(BlockRef::kind), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("+"))
    );
    Ok(())
}

#[rstest::rstest]
#[case("* One\n[quote]\n+\n[.role]\n+\n+\n+\n[normal]\nText", vec!["+", "Text"])]
#[case("* One\n[.blue]\n+\n+\n. Child\n+\n+\nText", vec!["Text"])]
fn a_second_run_of_pluses_counts_a_literal_marker_only_once(
    #[case] source: &str,
    #[case] expected: Vec<&str>,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let parsed = assert_streamed_parity(source, mode)?;
    let paragraphs = StructuralRef::Document(parsed.document())
        .descendants()
        .filter_map(|node| {
            let StructuralRef::Block(block) = node else {
                return None;
            };
            let BlockKind::Paragraph(p) = block.kind() else {
                return None;
            };
            p.source_text()
        });
    assert!(paragraphs.eq(expected), "{source}");
    Ok(())
}

#[rstest::rstest]
fn metadata_between_pluses_has_no_target_before_the_next_term(
    #[values("Term:: Value", "Term::\n* One", "Term::\n<1> One")] prefix: &str,
    #[values("[verse]", "[source]\n")] metadata: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let start = format!("{prefix}\n+\n{metadata}\n+\n");
    let source = format!("{start}[#unused.green]\nTerm:: Two");
    let parsed = assert_streamed_parity(&source, mode)?;
    let Some(BlockKind::DescriptionList(terms)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing definition list".into());
    };
    assert_eq!(terms.items().count(), 2, "{source}");
    assert!(
        !parsed.document().references().contains("unused"),
        "{source}"
    );
    let source = format!("{start}[comment]\n// note\n--\nifdef::missing[Private]\nVisible\n--");
    let parsed = assert_streamed_parity(&source, mode)?;
    assert!(
        !parsed.preprocessed_source().contains("Private"),
        "{source}"
    );
    assert!(
        matches!(
            parsed.document().blocks().nth(1).map(BlockRef::kind),
            Some(BlockKind::DelimitedOpen(_))
        ),
        "{source}"
    );
    Ok(())
}

#[rstest::rstest]
fn a_term_inside_repeated_continuation_text_does_not_open_a_definition(
    #[values("* One", "<1> One", "* Parent\n** One")] prefix: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!(
        "{prefix}\n+\n+\nTerm:: Value\n\n+\n[comment]\n--\nifdef::missing[Private]\nVisible\n--"
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    assert!(
        !parsed.preprocessed_source().contains("Private"),
        "{source}"
    );
    assert!(
        matches!(
            parsed.document().blocks().nth(1).map(BlockRef::kind),
            Some(BlockKind::DelimitedOpen(_))
        ),
        "{source}"
    );
    Ok(())
}

#[rstest::rstest]
fn a_repeated_plus_releases_the_next_fence_to_the_outermost_list(
    #[values(
        "Term::\n* One",
        "Term::\n. One",
        "Term::\n<1> One",
        "* Parent\nTerm:: Value",
        "* Parent\n** One"
    )]
    prefix: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source =
        format!("{prefix}\n+\n+\nText\n\n+\n[comment]\n--\nifdef::missing[Private]\nVisible\n--");
    let parsed = assert_streamed_parity(&source, mode)?;
    let block = parsed
        .document()
        .blocks()
        .nth(1)
        .ok_or("missing detached block")?;
    let comment = prefix.starts_with("Term");
    assert_eq!(
        matches!(block.kind(), BlockKind::DelimitedComment(_)),
        comment,
        "{source}"
    );
    assert_eq!(
        parsed.preprocessed_source().contains("Private"),
        comment && mode == Asciidoctor,
        "{source}"
    );
    Ok(())
}

#[rstest::rstest]
fn a_repeated_plus_keeps_unused_metadata_off_the_parent(
    #[values("[NOTE]", "[.red]")] metadata: &str,
    #[values("", "// note\n")] comment: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("* Parent\n** One\n\n+\n+\n{metadata}\n\n+\n{comment}More");
    let parsed = assert_streamed_parity(&source, mode)?;
    let parent = first_unordered_list(&parsed)?
        .items()
        .next()
        .ok_or("missing item")?;
    let mut blocks = parent.blocks();
    let Some(BlockKind::UnorderedList(list)) = blocks.next().map(BlockRef::kind) else {
        return Err("missing child list".into());
    };
    let item = list.items().next().ok_or("missing child item")?;
    assert!(
        matches!(item.blocks().next().map(BlockRef::kind),
        Some(BlockKind::Paragraph(p)) if p.source_text() == Some("+")),
        "{source}"
    );
    let more = blocks.next().ok_or("missing parent continuation")?;
    assert!(
        matches!(more.kind(), BlockKind::Paragraph(p) if p.source_text() == Some("More")),
        "{source}"
    );
    assert!(!more.metadata().roles().contains("red"));
    Ok(())
}

#[rstest::rstest]
fn a_plus_waiting_for_content_does_not_detach_the_next_continuation(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = "* A\n** B\n\n+\nText\n+\n[.green]\n\n+\n* Next";
    let parsed = assert_streamed_parity(source, mode)?;
    let list = first_unordered_list(&parsed)?;
    let item = list.items().next().ok_or("missing first item")?;
    assert!(matches!(item.blocks().nth(1).map(BlockRef::kind),
        Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Text")));
    assert_eq!(list.items().count(), 2);
    Ok(())
}

#[rstest::rstest]
fn a_blank_before_a_second_continuation_returns_prose_to_the_enclosing_item(
    #[values(". Child", "** Child")] child: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("* One\n[.blue]\n+\n+\n{child}\n+\n\n+\nText");
    let parsed = assert_streamed_parity(&source, mode)?;
    let list = first_unordered_list(&parsed)?;
    let item = list.items().next().ok_or("missing item")?;
    assert!(
        matches!(item.blocks().nth(1).map(BlockRef::kind),
        Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Text")),
        "{source}"
    );
    Ok(())
}

#[rstest::rstest]
fn a_continuation_before_a_blank_preserves_the_child_list(
    #[values("", "[.blue]\n+\n+\n")] prefix: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("* One\n{prefix}** First\n+\n\n** Second");
    let parsed = assert_streamed_parity(&source, mode)?;
    let list = first_unordered_list(&parsed)?;
    let item = list.items().next().ok_or("missing item")?;
    let Some(BlockKind::UnorderedList(nested)) = item.blocks().next().map(BlockRef::kind) else {
        return Err("missing child list".into());
    };
    assert_eq!(nested.items().count(), 2, "{source}");
    assert_eq!(item.blocks().count(), 1);
    Ok(())
}

#[rstest::rstest]
fn a_repeated_plus_after_a_nested_term_releases_the_next_fence(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for before in ["", "[.r]\nText\n", "[normal]\n> Quote\n"] {
        let source = format!(
            "* A\nTerm:: value\n{before}[verse]\n+\n+\n[comment]\n--\nifdef::missing[Private]\nVisible\n--"
        );
        let parsed = assert_streamed_parity(&source, mode)?;
        assert!(
            !parsed.preprocessed_source().contains("Private"),
            "{source}"
        );
        assert!(
            matches!(
                parsed.document().blocks().last().map(BlockRef::kind),
                Some(BlockKind::DelimitedOpen(_))
            ),
            "{source}"
        );
    }
    Ok(())
}
