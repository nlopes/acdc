use acdc_parser::{
    CompatibilityMode::{self, Asciidoctor, Draft},
    ast::{BlockKind, BlockRef, ElementIdRef, InlineKind, StructuralRef},
};

use super::{TestResult, assert_attached_comment, assert_streamed_parity, first_unordered_list};

#[rstest::rstest]
fn a_blank_after_a_comment_breaks_metadata_groups_before_a_child_marker(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for first in ["* One", "1. One", "<1> One"] {
        for gap in ["// note\n", "// note\n// second\n"] {
            let source = format!("{first}\n[[unused]]\n{gap}\n[.green]\n- Next");
            let parsed = assert_streamed_parity(&source, mode)?;
            let second = parsed
                .document()
                .blocks()
                .nth(1)
                .ok_or("missing separate list")?;
            assert!(second.metadata().roles().contains("green"), "{source}");
            assert!(
                !parsed.document().references().contains("unused"),
                "{source}"
            );
        }
    }
    let source = ". One\n[[child]]\n// note\n[.attached]\n* Two";
    let parsed = assert_streamed_parity(source, mode)?;
    let Some(BlockKind::OrderedList(list)) = parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing parent".into());
    };
    let child = list
        .items()
        .next()
        .ok_or("missing item")?
        .blocks()
        .next()
        .ok_or("missing nested list")?;
    assert!(child.metadata().roles().contains("attached"));
    assert_eq!(
        child.metadata().id().map(ElementIdRef::as_str),
        Some("child")
    );
    Ok(())
}

#[rstest::rstest]
fn a_comment_between_continuations_preserves_the_owners_style(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for gap in ["", "\n"] {
        for first in ["* A", ". A", "<1> A", "* A\n+\nMore"] {
            let source = format!(
                "{first}\n[comment]\n+\n{gap}// note\n\n+\n--\nifdef::missing[Private]\nHidden\n--"
            );
            assert_attached_comment(&source, mode)?;
        }
        for child in ["** Child", ". Child"] {
            let source = format!(
                "* A\n{child}\n[comment]\n+\n{gap}// note\n\n+\n--\nifdef::missing[Private]\nVisible\n--"
            );
            let parsed = assert_streamed_parity(&source, mode)?;
            assert!(
                !parsed.preprocessed_source().contains("Private"),
                "{source}"
            );
            let list = first_unordered_list(&parsed)?;
            let item = list.items().next().ok_or("missing first item")?;
            assert!(
                matches!(
                    item.blocks().last().map(BlockRef::kind),
                    Some(BlockKind::DelimitedOpen(_))
                ),
                "{source}"
            );
            let source = format!("* A\n{child}\n[.red]\n+\n{gap}// note\n\n+\n[.blue]\n{child}");
            let parsed = assert_streamed_parity(&source, mode)?;
            let list = first_unordered_list(&parsed)?;
            let item = list.items().next().ok_or("missing first item")?;
            let second = item.blocks().nth(1).ok_or("missing second child list")?;
            assert!(second.metadata().roles().contains("blue"), "{source}");
            assert!(!second.metadata().roles().contains("red"), "{source}");
        }
    }
    Ok(())
}

#[rstest::rstest]
fn a_comment_between_continuations_keeps_attributes_off_a_sibling(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for gap in ["", "\n"] {
        for target in ["* Next", "[.green]\n* Next", ". Child"] {
            let source = format!("* A\n[[child]]\n+\n// note\n{gap}+\n{target}");
            let parsed = assert_streamed_parity(&source, mode)?;
            let list = first_unordered_list(&parsed)?;
            let child = target == ". Child";
            assert_eq!(
                parsed.document().references().contains("child"),
                child,
                "{source}"
            );
            assert_eq!(list.items().count(), if child { 1 } else { 2 }, "{source}");
            assert_eq!(
                list.items().next().ok_or("item")?.blocks().count(),
                usize::from(child),
                "{source}"
            );
        }
    }
    Ok(())
}

#[rstest::rstest]
fn empty_continuations_keep_the_next_sibling(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for tail in [
        "+\n\nNext:: Two",
        "+\n\n[.green]\nNext:: Two",
        "[.r]\n+\n\n* Next",
    ] {
        let source = format!("* A\nTerm:: Value\n{tail}");
        let parsed = assert_streamed_parity(&source, mode)?;
        let list = first_unordered_list(&parsed)?;
        let item = list.items().next().ok_or("missing first item")?;
        let Some(BlockKind::DescriptionList(terms)) = item.blocks().next().map(BlockRef::kind)
        else {
            return Err("missing description".into());
        };
        assert_eq!(item.blocks().count(), 1, "{source}");
        let later_term = tail.contains("Next::");
        assert_eq!(
            list.items().count(),
            if later_term { 1 } else { 2 },
            "{source}"
        );
        assert_eq!(
            terms.items().count(),
            if later_term { 2 } else { 1 },
            "{source}"
        );
    }
    Ok(())
}

#[rstest::rstest]
fn a_style_after_the_first_line_applies_before_the_next_continuation(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for style in ["verse", "source", "comment", "quote", "NOTE"] {
        let source = format!("* First\n[{style}]\nText\n[.blue]\n+\nAfter");
        let parsed = assert_streamed_parity(&source, mode)?;
        let list = first_unordered_list(&parsed)?;
        let first = list.items().next().ok_or("missing item")?;
        let text = first
            .principal()
            .inlines()
            .next()
            .ok_or("missing principal")?;
        assert!(
            matches!(text.kind(), InlineKind::Plain(t) if t.text().trim() == "First"),
            "{source}"
        );
        let styled = first.blocks().next().ok_or("missing first block")?;
        if style == "comment" {
            assert!(matches!(styled.kind(), BlockKind::Comment(_)));
        } else {
            let last = first.blocks().last().ok_or("missing last block")?;
            assert!(
                matches!(last.kind(), BlockKind::Paragraph(p) if p.source_text() == Some("After")),
                "{source}"
            );
            let verbatim = mode == Asciidoctor && matches!(style, "verse" | "source");
            assert_eq!(
                last.metadata().roles().contains("blue"),
                !verbatim,
                "{source}"
            );
        }
    }
    Ok(())
}

#[rstest::rstest]
fn detached_metadata_runs_leave_the_open_block_visible(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for first in [
        "* A\nTerm:: Value\n+\n  text\n[comment]\n+\n// note",
        "* A\n[NOTE]\ntext\n[.red]\n.Title\n[comment]",
        "* A\n+\ntext\n[.red]\n.Title\n[comment]",
    ] {
        let source = format!("{first}\n--\nifdef::missing[Private]\nVisible\n--");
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
    Ok(())
}

#[rstest::rstest]
fn a_bare_plus_after_a_gap_can_start_a_new_paragraph(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for first in ["[.red]\n+", "[NOTE]\n+", "[comment]\n+"] {
        for text in ["After", ". Child", "  hello\n* Next"] {
            let source = format!("* A\nTerm:: Value\n{first}\n\n+\n{text}");
            let parsed = assert_streamed_parity(&source, mode)?;
            let list = first_unordered_list(&parsed)?;
            let last = list
                .items()
                .next()
                .ok_or("missing item")?
                .blocks()
                .last()
                .ok_or("missing paragraph")?;
            let expected = format!("+\n{text}");
            assert!(
                matches!(last.kind(), BlockKind::Paragraph(p) if p.source_text() == Some(expected.as_str())),
                "{source}"
            );
        }
    }
    for first in ["[verse]\n+", "[verse]\n+\n[.blue]"] {
        let source = format!("* A\nTerm:: Value\n{first}\n\n+\nAfter");
        let parsed = assert_streamed_parity(&source, mode)?;
        let list = first_unordered_list(&parsed)?;
        let last = list
            .items()
            .next()
            .ok_or("item")?
            .blocks()
            .last()
            .ok_or("missing paragraph")?;
        assert!(
            matches!(last.kind(), BlockKind::Paragraph(p) if p.source_text() == Some("+\nAfter")),
            "{source}"
        );
        assert_eq!(
            last.metadata().roles().contains("blue"),
            mode == Draft && first.ends_with("[.blue]")
        );
    }
    Ok(())
}

#[rstest::rstest]
fn a_new_list_in_a_definition_takes_only_its_own_metadata(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for next in ["* Next", ". Next"] {
        let source = format!("Term::\n* A\n[.red]\n\n[.green]\n{next}");
        let parsed = assert_streamed_parity(&source, mode)?;
        let Some(BlockKind::DescriptionList(list)) =
            parsed.document().blocks().next().map(BlockRef::kind)
        else {
            return Err("missing definition list".into());
        };
        let definition = list
            .items()
            .next()
            .ok_or("missing item")?
            .definition()
            .ok_or("missing definition")?;
        let second = definition
            .blocks()
            .nth(1)
            .ok_or("missing second child list")?;
        assert!(second.metadata().roles().contains("green"), "{source}");
        assert!(!second.metadata().roles().contains("red"), "{source}");
    }
    Ok(())
}

#[rstest::rstest]
fn a_comment_without_a_target_does_not_leave_a_lone_plus(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = "* First\n[.red]\n+\n//-\n+\n// comment";
    let parsed = assert_streamed_parity(source, mode)?;
    let list = first_unordered_list(&parsed)?;
    let first = list.items().next().ok_or("missing item")?;
    assert!(
        first
            .blocks()
            .all(|block| matches!(block.kind(), BlockKind::Comment(_)))
    );
    assert_eq!(parsed.document().blocks().count(), 1);
    Ok(())
}

#[rstest::rstest]
fn a_nested_description_keeps_its_continued_comment(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for term in [
        "Term::\n// note\n+\n  definition",
        "Term::\n// note\n+\n\n  definition",
        "Term:: Value\n+\n[.green]\n+",
        "Term:: Value\n+\n[.green]\n\n+",
    ] {
        let source = format!("* A\n{term}\n[comment]\n--\nifdef::missing[Private]\nHidden\n--");
        assert_attached_comment(&source, mode)?;
    }
    for prefix in ["", "* A\n"] {
        for term in [
            "Term::\n// note\n+\n  hello",
            "Term:: Value\n// note\n+\n  hello",
            "Term:: Value\n+\n\n+\n  hello\n[.red]",
        ] {
            let source = format!(
                "{prefix}{term}\n* Text\n[comment]\n--\nifdef::missing[Private]\nVisible\n--"
            );
            let parsed = assert_streamed_parity(&source, mode)?;
            assert!(
                !parsed.preprocessed_source().contains("Private"),
                "{source}"
            );
            assert!(StructuralRef::Document(parsed.document()).descendants().any(|node| {
                matches!(node, StructuralRef::Block(block) if matches!(block.kind(), BlockKind::DelimitedOpen(_)))
            }), "{source}");
        }
    }
    Ok(())
}

#[rstest::rstest]
fn a_blank_separates_active_continuations(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for metadata in ["", "[.red]\n"] {
        for marker in ["", "+\n"] {
            let source = format!(
                "* First\n{metadata}+\n\n+\n[comment]\n{marker}--\nifdef::missing[Private]\nHidden\n--"
            );
            assert_attached_comment(&source, mode)?;
        }
    }
    let source = "* First\n[.r]\n+\n\n+\n  hello\n* Second";
    let parsed = assert_streamed_parity(source, mode)?;
    let list = first_unordered_list(&parsed)?;
    assert_eq!(list.items().count(), 1);
    let first = list.items().next().ok_or("missing item")?;
    assert_eq!(first.blocks().count(), 1);
    Ok(())
}

#[rstest::rstest]
fn a_definition_drops_a_plus_without_an_attachable_target(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for (tail, separate) in [("\n\n<1> Next", true), ("\n[.unused]\n* Next", false)] {
        let source = format!("* A\nTerm:: Value\n+\n{tail}");
        let parsed = assert_streamed_parity(&source, mode)?;
        let list = first_unordered_list(&parsed)?;
        let item = list.items().next().ok_or("missing item")?;
        assert_eq!(item.blocks().count(), 1);
        assert_eq!(list.items().count(), if separate { 1 } else { 2 });
        assert_eq!(
            matches!(
                parsed.document().blocks().nth(1).map(BlockRef::kind),
                Some(BlockKind::CalloutList(_))
            ),
            separate,
            "{source}"
        );
    }
    Ok(())
}

#[rstest::rstest]
fn a_comment_in_a_nested_definition_releases_the_next_list() -> TestResult {
    for marker in ["*", "**", "."] {
        let source = format!("Term::\n* One\n[#child.blue]\n// note\n{marker} Two");
        let parsed = assert_streamed_parity(&source, Asciidoctor)?;
        let block = parsed
            .document()
            .blocks()
            .nth(1)
            .ok_or("missing second list")?;
        assert!(block.metadata().roles().contains("blue"), "{source}");
        assert!(parsed.document().references().contains("child"), "{source}");
    }
    let source = "Term::\n* One\n[source]\n//-\n** Child\n[comment]\n--\nifdef::missing[Private]\nVisible\n--";
    let parsed = assert_streamed_parity(source, Asciidoctor)?;
    assert!(!parsed.preprocessed_source().contains("Private"));
    let block = parsed.document().blocks().nth(1).ok_or("missing listing")?;
    assert!(
        matches!(block.kind(), BlockKind::Paragraph(p) if p.source_text().is_some_and(|text| text.contains("Visible")))
    );
    Ok(())
}

#[rstest::rstest]
#[case("second", "  text", "* Next", true)]
#[case("second", "text", ". Next", false)]
#[case("+\nMore", "  text", "* Next", true)]
#[case("+\nMore", "text", ". Next", false)]
fn metadata_before_a_later_continuation_preserves_child_markers(
    #[case] prefix: &str,
    #[case] text: &str,
    #[case] next: &str,
    #[case] same_marker: bool,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("* A\n{prefix}\n[.r]\n+\n[normal]\n{text}\n{next}");
    let parsed = assert_streamed_parity(&source, mode)?;
    let list = first_unordered_list(&parsed)?;
    assert_eq!(list.items().count(), 1);
    let item = list.items().next().ok_or("missing first item")?;
    let last = item.blocks().last().ok_or("missing attachment")?;
    match (mode, same_marker) {
        (Asciidoctor, true) => assert!(matches!(last.kind(), BlockKind::UnorderedList(_))),
        (Asciidoctor, false) => assert!(matches!(last.kind(), BlockKind::OrderedList(_))),
        _ => assert!(matches!(last.kind(), BlockKind::Paragraph(_))),
    }
    Ok(())
}

#[rstest::rstest]
fn attributes_after_the_first_plus_do_not_turn_text_into_a_child(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for next in ["  text\n. Child", "-- A\nTerm:: Two", "+\n. Child"] {
        let source = format!("* First\n+\n[normal]\n+\n{next}");
        let parsed = assert_streamed_parity(&source, mode)?;
        let list = first_unordered_list(&parsed)?;
        let first = list.items().next().ok_or("missing item")?;
        assert_eq!(first.blocks().count(), 1, "{source}");
        assert!(matches!(
            first.blocks().next().map(BlockRef::kind),
            Some(BlockKind::Paragraph(_))
        ));
    }
    Ok(())
}

#[rstest::rstest]
fn metadata_after_an_attachment_stays_with_its_target(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for (prefix, target) in [
        ("<1> First\n[comment]\n+\nhidden", "\n* Next"),
        ("<1> First\n[comment]\n+\nhidden", "\n  text"),
        ("* First\n+\n--\ntext\n--", "\n  text"),
        ("* First\n+\n--\ntext\n--", "Text"),
    ] {
        let source = format!("{prefix}\n[#child.blue]\n{target}");
        let parsed = assert_streamed_parity(&source, mode)?;
        assert_eq!(parsed.document().blocks().count(), 1, "{source}");
        assert!(parsed.document().references().contains("child"), "{source}");
    }
    Ok(())
}

#[rstest::rstest]
#[case("* First\n+\n// used\n  literal")]
#[case("* First\n+\n[.blue]\n// used\n  literal")]
#[case("* First\n+\n> Quote\n[.blue]\nMore")]
#[case("* First\n+\nText\n[[more]]\n  More")]
#[case("* First\nTerm::\n\ndefinition")]
#[case("* First\nTerm::\n\n// note\ndefinition")]
#[case("* First\n[.r]\n+\n+\n+")]
#[case("* First\n[normal]\n+\n+\n+\n+")]
#[case("* First\n[verse]\n+\n+\n+")]
#[case("* First\n+\n+\n+")]
fn a_detached_comment_style_does_not_disable_directives(
    #[case] prefix: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("{prefix}\n[comment]\n--\nifdef::missing[Private]\nVisible\n--");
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
    Ok(())
}

#[rstest::rstest]
fn verbatim_styles_cross_a_blank_before_a_child_marker(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for prefix in ["* A", "* A\n+\n> Quote", "* A\n+\nMore"] {
        for metadata in ["[source]", "[verse]\n// note", "[literal]\n[.red]"] {
            let source = format!("{prefix}\n{metadata}\n\n** Child");
            let parsed = assert_streamed_parity(&source, mode)?;
            let list = first_unordered_list(&parsed)?;
            let item = list.items().next().ok_or("missing item")?;
            let block = item.blocks().last().ok_or("missing attachment")?;
            assert_eq!(
                matches!(block.kind(), BlockKind::UnorderedList(_)),
                mode == Draft,
                "{source}"
            );
            if mode == Asciidoctor {
                assert!(
                    matches!(block.kind(), BlockKind::Paragraph(p) if p.source_text() == Some("** Child")),
                    "{source}"
                );
            }
            let source = format!("{prefix}\n{metadata}\n\n<1> Next");
            let parsed = assert_streamed_parity(&source, mode)?;
            assert!(
                matches!(
                    parsed.document().blocks().nth(1).map(BlockRef::kind),
                    Some(BlockKind::CalloutList(_))
                ),
                "{source}"
            );
        }
    }
    Ok(())
}

#[rstest::rstest]
fn a_fence_ends_an_attached_source_paragraph(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for marker in ["*", ".", "<1>"] {
        let source = format!("{marker} One\n[source]\n+\ntext\n----\ncode\n----");
        let parsed = assert_streamed_parity(&source, mode)?;
        assert_eq!(parsed.document().blocks().count(), 2, "{source}");
    }
    Ok(())
}

#[rstest::rstest]
#[case("[comment]\n+\nhidden", true)]
#[case("[.red]\n+\n[comment]\nhidden", true)]
#[case("[comment]\n+\n--\nhidden\n--", true)]
#[case("// note\n[comment]\n+\nhidden", true)]
#[case("[comment]\n+\nhidden\n+\n[comment]\nagain", true)]
#[case("+\n[comment]\nhidden", false)]
#[case("text\n[comment]\n+\nhidden", false)]
fn the_first_visible_paragraph_can_fold_after_a_comment(
    #[case] prefix: &str,
    #[case] folded: bool,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("* First\n{prefix}\n+\nVisible");
    let parsed = assert_streamed_parity(&source, mode)?;
    let list = first_unordered_list(&parsed)?;
    let item = list.items().next().ok_or("missing item")?;
    assert!(
        matches!(
            item.blocks().next().map(BlockRef::kind),
            Some(BlockKind::Comment(_) | BlockKind::DelimitedComment(_))
        ),
        "{source}"
    );
    let last = item
        .principal()
        .inlines()
        .next_back()
        .ok_or("missing principal")?;
    assert_eq!(
        matches!(last.kind(), InlineKind::Plain(t) if t.text().ends_with("Visible")),
        folded,
        "{source}"
    );
    assert_eq!(
        item.blocks()
            .any(|b| matches!(b.kind(), BlockKind::Paragraph(_))),
        !folded,
        "{source}"
    );
    if folded {
        assert_eq!(
            last.location().end().line(),
            u32::try_from(source.lines().count())?
        );
    }
    Ok(())
}
