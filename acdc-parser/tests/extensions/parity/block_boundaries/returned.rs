use acdc_parser::{
    CompatibilityMode::{self, Asciidoctor, Draft},
    ast::{BlockKind, BlockRef, DescriptionListItemRef, ElementIdRef, StructuralRef},
};

use super::{
    super::STREAMED_TAIL, TestResult, assert_attached_comment, assert_streamed_parity,
    first_unordered_list,
};

#[rstest::rstest]
fn only_the_last_detached_continuation_returns_to_the_definition(
    #[values("> Quote", "First", "----\ncode\n----", "|===\n|cell\n|===")] body: &str,
    #[values("More", "Term:: Two", "[verse]\nTerm:: Two")] next: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("Term::\n* One\n\n+\n{body}\n\n+\n{next}{STREAMED_TAIL}");
    let parsed = assert_streamed_parity(&source, mode)?;
    let Some(BlockKind::DescriptionList(terms)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing definition list".into());
    };
    let mut items = terms.items();
    let definition = items
        .next()
        .and_then(DescriptionListItemRef::definition)
        .ok_or("missing definition")?;
    let mut blocks = definition.blocks();
    let Some(BlockKind::UnorderedList(list)) = blocks.next().map(BlockRef::kind) else {
        return Err("missing child list".into());
    };
    let item = list.items().next().ok_or("missing child item")?;
    assert_eq!(item.blocks().count(), 1, "{source}");
    if next == "More" {
        assert!(
            matches!(blocks.next().map(BlockRef::kind),
            Some(BlockKind::Paragraph(p)) if p.source_text() == Some("More")),
            "{source}"
        );
    } else {
        assert_eq!(items.count(), 1, "{source}");
    }
    assert!(blocks.next().is_none(), "{source}");
    Ok(())
}

#[rstest::rstest]
fn a_conditional_continuation_can_return_a_block_to_the_definition(
    #[values("ifdef", "ifndef")] directive: &str,
    #[values("> Quote", "----\ncode\n----", "|===\n|cell\n|===")] body: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source =
        format!("Term::\n* One\n\n+\n{body}\n\n{directive}::missing[]\n+\nMore\nendif::[]");
    let parsed = assert_streamed_parity(&source, mode)?;
    let Some(BlockKind::DescriptionList(terms)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing definition list".into());
    };
    let definition = terms
        .items()
        .next()
        .and_then(DescriptionListItemRef::definition)
        .ok_or("missing definition")?;
    let Some(BlockKind::UnorderedList(list)) = definition.blocks().next().map(BlockRef::kind)
    else {
        return Err("missing child list".into());
    };
    let item = list.items().next().ok_or("missing child item")?;
    assert_eq!(
        item.blocks().count(),
        usize::from(directive == "ifndef"),
        "{source}"
    );
    Ok(())
}

#[rstest::rstest]
fn detached_continuations_return_one_level_at_a_time(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source =
        format!("* Parent\n** Child\n*** Leaf\n\n+\nFirst\n\n+\nSecond\n\n+\nThird{STREAMED_TAIL}");
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut list = first_unordered_list(&parsed)?;
    for text in ["Third", "Second", "First"] {
        let item = list.items().next().ok_or("missing list item")?;
        let mut blocks = item.blocks();
        if text != "First" {
            let Some(BlockKind::UnorderedList(child)) = blocks.next().map(BlockRef::kind) else {
                return Err("missing nested list".into());
            };
            list = child;
        }
        assert!(
            matches!(blocks.next().map(BlockRef::kind),
            Some(BlockKind::Paragraph(p)) if p.source_text() == Some(text)),
            "{text}"
        );
        assert!(blocks.next().is_none(), "{text}");
    }
    Ok(())
}

#[rstest::rstest]
fn a_callout_inside_a_definition_preserves_the_outer_continuation(
    #[values("Term::", "Term:: Value")] term: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("* Outer\n{term}\n<1> One\n[.red]\n+\n// note\nMore");
    let parsed = assert_streamed_parity(&source, mode)?;
    let item = first_unordered_list(&parsed)?
        .items()
        .next()
        .ok_or("missing item")?;
    assert!(
        matches!(item.blocks().last().map(BlockRef::kind),
        Some(BlockKind::Paragraph(p)) if p.source_text().is_some_and(|text| text.starts_with('+') && text.ends_with("More"))),
        "{source}"
    );
    Ok(())
}

#[rstest::rstest]
fn a_returned_verbatim_paragraph_can_begin_with_the_child_marker(
    #[values(("** Child", "** Next"), ("Term:: Child", "Term:: Next"))] markers: (&str, &str),
    #[values("verse", "source")] style: &str,
) -> TestResult {
    let (child, next) = markers;
    for middle in ["", "\n\n+\n[comment]\n--\nHidden\n--"] {
        let source = format!("* Parent\n{child}{middle}\n\n+\n[{style}]\n{next}");
        let parsed = assert_streamed_parity(&source, Asciidoctor)?;
        let item = first_unordered_list(&parsed)?
            .items()
            .next()
            .ok_or("missing item")?;
        assert!(
            matches!(item.blocks().nth(1).map(BlockRef::kind),
            Some(BlockKind::Paragraph(p)) if p.source_text() == Some(next)),
            "{source}"
        );
    }
    Ok(())
}

#[rstest::rstest]
fn a_callout_returns_the_active_continuation_to_its_parent(
    #[values("Text", "> Quote", "----\ncode\n----")] body: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("* Parent\n<1> One\n\n+\n{body}\n+\nMore");
    let parsed = assert_streamed_parity(&source, mode)?;
    let item = first_unordered_list(&parsed)?
        .items()
        .next()
        .ok_or("missing item")?;
    assert!(
        matches!(item.blocks().nth(2).map(BlockRef::kind),
        Some(BlockKind::Paragraph(p)) if p.source_text() == Some("More")),
        "{source}"
    );
    Ok(())
}

#[rstest::rstest]
fn a_detached_plus_can_introduce_a_child_of_a_callout(
    #[values("", "+\n  code\n")] previous: &str,
    #[values("Term:: Two", "** Two", ". Two")] next: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("* Parent\n<1> One\n{previous}\n+\n{next}");
    let parsed = assert_streamed_parity(&source, mode)?;
    let item = first_unordered_list(&parsed)?
        .items()
        .next()
        .ok_or("missing item")?;
    let Some(BlockKind::CalloutList(callouts)) = item.blocks().next().map(BlockRef::kind) else {
        return Err("missing callout list".into());
    };
    let child = callouts.items().next().ok_or("missing callout")?;
    assert!(
        matches!(
            child.blocks().last().map(BlockRef::kind),
            Some(
                BlockKind::DescriptionList(_)
                    | BlockKind::OrderedList(_)
                    | BlockKind::UnorderedList(_)
            )
        ),
        "{source}"
    );
    assert_eq!(item.blocks().count(), 1);
    Ok(())
}

#[rstest::rstest]
fn a_callout_can_take_back_a_continuation_from_an_ordinary_child(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = "Term::\n<1> One\n\n+\n* Two\n\n+\nMid\n\n+\nLast";
    let parsed = assert_streamed_parity(source, mode)?;
    let Some(BlockKind::DescriptionList(terms)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing definition list".into());
    };
    let definition = terms
        .items()
        .next()
        .and_then(DescriptionListItemRef::definition)
        .ok_or("missing definition")?;
    let Some(BlockKind::CalloutList(callouts)) = definition.blocks().next().map(BlockRef::kind)
    else {
        return Err("missing callout list".into());
    };
    let child = callouts.items().next().ok_or("missing callout")?;
    assert!(matches!(child.blocks().nth(1).map(BlockRef::kind),
        Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Mid")));
    assert!(matches!(definition.blocks().nth(1).map(BlockRef::kind),
        Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Last")));
    Ok(())
}

#[rstest::rstest]
fn a_blank_ends_a_callout_list_inside_another_list(
    #[values("* First", ". First", "Term::")] parent: &str,
    #[values("", "+\nText\n", "+\n--\nText\n--\n", "[.unused]\n")] previous: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!(
        "{parent}\n<1> Child\n{previous}\n<2> Next\n[comment]\n+\n\n--\nifdef::missing[Private]\nVisible\n--"
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut blocks = parsed.document().blocks().skip(1);
    let Some(BlockKind::CalloutList(callouts)) = blocks.next().map(BlockRef::kind) else {
        return Err(format!("missing separate callout list in {source}").into());
    };
    assert!(blocks.next().is_none(), "{source}");
    let item = callouts.items().next().ok_or("missing callout")?;
    assert!(
        matches!(
            item.blocks().next().map(BlockRef::kind),
            Some(BlockKind::DelimitedComment(_))
        ),
        "{source}"
    );
    assert_eq!(
        parsed.preprocessed_source().contains("Private"),
        mode == Asciidoctor,
        "{source}"
    );
    Ok(())
}

#[rstest::rstest]
fn callout_lists_keep_siblings_across_a_continuation(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for source in [
        "<1> First\n\n<2> Next",
        "* Outer\n<1> First\n<2> Next",
        "* Outer\n<1> First\n+\n\n<2> Next",
    ] {
        let parsed = assert_streamed_parity(source, mode)?;
        assert_eq!(parsed.document().blocks().count(), 1, "{source}");
        let mut nodes = StructuralRef::Document(parsed.document()).descendants();
        assert!(
            nodes.any(|node| matches!(node, StructuralRef::Block(block)
            if matches!(block.kind(), BlockKind::CalloutList(list) if list.items().count() == 2))),
            "{source}"
        );
    }
    Ok(())
}

#[rstest::rstest]
fn a_blank_after_a_callout_continuation_can_return_text_to_the_parent(
    #[values("", "+\nText\n", "+\n  indented\n")] previous: &str,
    #[values("", "[comment]\n", "[.red]\n")] metadata: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("* First\n<1> Child\n{previous}{metadata}+\n\nMore");
    let parsed = assert_streamed_parity(&source, mode)?;
    let list = first_unordered_list(&parsed)?;
    let item = list.items().next().ok_or("missing item")?;
    let block = item.blocks().nth(1).ok_or("missing returned paragraph")?;
    assert!(
        matches!(block.kind(), BlockKind::Paragraph(p) if p.source_text() == Some("More")),
        "{source}"
    );
    assert!(!block.metadata().roles().contains("red"));
    Ok(())
}

#[rstest::rstest]
fn a_callout_in_a_definition_returns_the_next_block_after_a_blank(
    #[values("", "+\nWord\n", "+\n> Quote\n", "+\n----\nText\n----\n")] previous: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for (tail, returned) in [
        ("// note\n* Second", true),
        ("More", true),
        ("* Second", false),
    ] {
        let source = format!("Term::\n<1> One\n{previous}+\n\n{tail}");
        let parsed = assert_streamed_parity(&source, mode)?;
        let Some(BlockKind::DescriptionList(list)) =
            parsed.document().blocks().next().map(BlockRef::kind)
        else {
            return Err("missing definition list".into());
        };
        let definition = list
            .items()
            .next()
            .ok_or("missing term")?
            .definition()
            .ok_or("missing definition")?;
        let mut blocks = definition.blocks().map(BlockRef::kind);
        assert!(matches!(blocks.next(), Some(BlockKind::CalloutList(_))));
        let next = blocks.next();
        assert_eq!(next.is_some(), returned, "{source}");
        if tail == "More" {
            assert!(
                matches!(next, Some(BlockKind::Paragraph(p)) if p.source_text() == Some("More")),
                "{source}"
            );
        }
    }
    Ok(())
}

#[rstest::rstest]
fn a_callout_in_a_definition_releases_its_style_on_a_returned_block(
    #[values("Term::", "Term:: Val")] term: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("{term}\n<1> One\n+\n  text\n[comment]\n+\n\n--\nVisible\n--");
    let parsed = assert_streamed_parity(&source, mode)?;
    let Some(BlockKind::DescriptionList(list)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing definition list".into());
    };
    let definition = list
        .items()
        .next()
        .ok_or("missing term")?
        .definition()
        .ok_or("missing definition")?;
    assert!(
        matches!(
            definition.blocks().nth(1).map(BlockRef::kind),
            Some(BlockKind::DelimitedOpen(_))
        ),
        "{source}"
    );
    Ok(())
}

#[rstest::rstest]
fn adjacent_line_comments_preserve_the_callout_parent(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for middle in [
        "+",
        "Term:: Val\n[comment]\n+",
        "Term::\n* One\n[comment]\n+",
    ] {
        for marker in ["* Second", "<2> Next"] {
            let source = format!("<1> Outer\n{middle}\n\n// note\n// n\n{marker}");
            let parsed = assert_streamed_parity(&source, mode)?;
            assert_eq!(parsed.document().blocks().count(), 1, "{source}");
        }
    }
    let source = "Term::\n<1> One\n* Child\n+\n\n[.r]\n// note\n<2> Next";
    let parsed = assert_streamed_parity(source, mode)?;
    let mut nodes = StructuralRef::Document(parsed.document()).descendants();
    assert!(nodes.any(|node| matches!(node, StructuralRef::Block(block)
        if matches!(block.kind(), BlockKind::CalloutList(list) if list.items().count() == 2))));
    Ok(())
}

#[rstest::rstest]
fn a_comment_after_a_child_uses_the_outermost_list_context(
    #[values("", "\n")] gap: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for (prefix, hidden) in [
        ("Term::\n* One", true),
        ("Term::\n. One", true),
        ("Term::\n<1> One", true),
        ("Term::\n* One\n** Two", true),
        ("Term::\n* One\nWord::: Value", true),
        ("* Outer\nTerm::\n. One", false),
        ("<1> Outer\nTerm:: Value", false),
    ] {
        let source = format!(
            "{prefix}\n+\n{gap}// note\n[comment]\n--\nifdef::missing[Private]\nVisible\n--"
        );
        let parsed = assert_streamed_parity(&source, mode)?;
        let block = parsed
            .document()
            .blocks()
            .nth(1)
            .ok_or("missing detached block")?;
        assert_eq!(
            matches!(block.kind(), BlockKind::DelimitedComment(_)),
            hidden,
            "{source}"
        );
        assert_eq!(
            parsed.preprocessed_source().contains("Private"),
            hidden && mode == Asciidoctor,
            "{source}"
        );
    }
    Ok(())
}

#[rstest::rstest]
fn a_nested_callout_releases_the_next_fence_after_a_blank(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = "* First\n<1> Child\n[comment]\n+\n\n--\nifdef::missing[Private]\nVisible\n--";
    let parsed = assert_streamed_parity(source, mode)?;
    assert!(!parsed.preprocessed_source().contains("Private"));
    let list = first_unordered_list(&parsed)?;
    let item = list.items().next().ok_or("missing item")?;
    assert!(matches!(
        item.blocks().nth(1).map(BlockRef::kind),
        Some(BlockKind::DelimitedOpen(_))
    ));
    for text in ["  indented", ". Child"] {
        let source = format!("* First\n<1> Child\n+\nText\n[.red]\n+\n\n{text}");
        let parsed = assert_streamed_parity(&source, mode)?;
        let list = first_unordered_list(&parsed)?;
        let item = list.items().next().ok_or("missing item")?;
        assert_eq!(item.blocks().count(), 1, "{source}");
        let Some(BlockKind::CalloutList(callouts)) = item.blocks().next().map(BlockRef::kind)
        else {
            return Err("missing child".into());
        };
        assert_eq!(
            callouts
                .items()
                .next()
                .ok_or("missing callout")?
                .blocks()
                .count(),
            2
        );
    }
    Ok(())
}

#[rstest::rstest]
fn repeated_pluses_do_not_attach_detached_prose_via_metadata(
    #[values("* One", "<1> One")] first: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("{first}\n+\n+\nText\n[.r]\n+\n\nMore");
    let parsed = assert_streamed_parity(&source, mode)?;
    assert!(
        matches!(parsed.document().blocks().nth(1).map(BlockRef::kind), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("More"))
    );
    assert!(!StructuralRef::Document(parsed.document()).descendants().any(|node| {
        matches!(node, StructuralRef::Block(block) if matches!(block.kind(), BlockKind::Paragraph(p) if p.source_text() == Some("+")))
    }), "{source}");
    Ok(())
}

#[rstest::rstest]
fn metadata_after_a_definition_does_not_add_a_plus_before_the_next_callout(
    #[values("Word::", "Word:: Value", "+\nText\nWord:: Value")] child: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("<1> One\n{child}\n[.red]\n+\n<2> Next");
    let parsed = assert_streamed_parity(&source, mode)?;
    let Some(BlockKind::CalloutList(list)) = parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing callout list".into());
    };
    assert_eq!(list.items().count(), 2);
    let item = list.items().next().ok_or("missing item")?;
    assert_eq!(item.blocks().count(), 1, "{source}");
    Ok(())
}

#[rstest::rstest]
fn a_nested_term_releases_the_comment_style_of_its_parent_before_a_blank(
    #[values(". Child", "<1> Child")] child: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for term in ["Term::", "Term:: Value"] {
        let source = format!(
            "* First\n{child}\n{term}\n[comment]\n\n+\n--\nifdef::missing[Private]\nVisible\n--"
        );
        let parsed = assert_streamed_parity(&source, mode)?;
        assert!(
            !parsed.preprocessed_source().contains("Private"),
            "{source}"
        );
        let list = first_unordered_list(&parsed)?;
        let first = list.items().next().ok_or("missing item")?;
        assert!(
            matches!(
                first.blocks().last().map(BlockRef::kind),
                Some(BlockKind::DelimitedOpen(_))
            ),
            "{source}"
        );
    }
    Ok(())
}

#[rstest::rstest]
fn an_indented_continuation_or_repeated_plus_keeps_the_child_style(
    #[values(". Child", "<1> Child")] child: &str,
    #[values("  text", "+\ntext")] after: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("* First\n{child}\nTerm:: Value\n[comment]\n\n+\n{after}");
    let parsed = assert_streamed_parity(&source, mode)?;
    let list = first_unordered_list(&parsed)?;
    let first = list.items().next().ok_or("missing item")?;
    assert_eq!(first.blocks().count(), 1, "{source}");
    assert!(StructuralRef::Document(parsed.document()).descendants().any(|node| {
        matches!(node, StructuralRef::Block(block) if matches!(block.kind(), BlockKind::Comment(_)))
    }), "{source}");
    Ok(())
}

#[rstest::rstest]
fn a_child_list_after_a_detached_plus_stays_in_the_definition(
    #[values("* One", "<1> One")] parent: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("{parent}\nTerm:: Value\n\n+\n. Child");
    let parsed = assert_streamed_parity(&source, mode)?;
    let terms = StructuralRef::Document(parsed.document())
        .descendants()
        .find_map(|node| {
            let StructuralRef::Block(block) = node else {
                return None;
            };
            let BlockKind::DescriptionList(terms) = block.kind() else {
                return None;
            };
            Some(terms)
        })
        .ok_or("missing description list")?;
    let def = terms
        .items()
        .next()
        .ok_or("missing term")?
        .definition()
        .ok_or("missing definition")?;
    assert!(
        matches!(
            def.blocks().next().map(BlockRef::kind),
            Some(BlockKind::OrderedList(_))
        ),
        "{source}"
    );
    Ok(())
}

#[rstest::rstest]
fn an_embedded_list_leaves_a_literal_plus_before_a_separate_listing(
    #[values("* One", "<1> One")] parent: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for text in ["Text\nWord:: Value", "> Quote\n. Child"] {
        let source = format!("{parent}\n+\n{text}\n+\n+\n----\nx\n----");
        let parsed = assert_streamed_parity(&source, mode)?;
        assert_eq!(parsed.document().blocks().count(), 2, "{source}");
        assert!(StructuralRef::Document(parsed.document()).descendants().any(|node| {
            matches!(node, StructuralRef::Block(block) if matches!(block.kind(), BlockKind::Paragraph(p) if p.source_text() == Some("+")))
        }), "{source}");
    }
    Ok(())
}

#[rstest::rstest]
fn a_nested_term_returns_a_literal_plus_to_the_callout(
    #[values("Term::", "Term:: Value", "+\nTerm:: Value")] term: &str,
    #[values("More", "  indented")] text: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("<1> One\n{term}\n[.red]\n+\n{text}\n<2> Next");
    let parsed = assert_streamed_parity(&source, mode)?;
    let Some(BlockKind::CalloutList(list)) = parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing callout list".into());
    };
    let indented = text.starts_with(' ');
    assert_eq!(
        list.items().count(),
        if indented { 1 } else { 2 },
        "{source}"
    );
    let first = list.items().next().ok_or("missing callout")?;
    let mut blocks = first.blocks();
    assert!(matches!(
        blocks.next().map(BlockRef::kind),
        Some(BlockKind::DescriptionList(_))
    ));
    let last = blocks.next().ok_or("missing returned paragraph")?;
    assert!(last.metadata().roles().contains("red"));
    let BlockKind::Paragraph(p) = last.kind() else {
        return Err("missing paragraph".into());
    };
    // SDR-8 keeps a nested marker in the attached Draft paragraph.
    let nested_text = if indented && mode == Draft {
        "\n<2> Next"
    } else {
        ""
    };
    assert_eq!(
        p.source_text(),
        Some(format!("+\n{text}{nested_text}").as_str()),
        "{source}"
    );
    if indented && mode == Asciidoctor {
        assert!(
            matches!(
                blocks.next().map(BlockRef::kind),
                Some(BlockKind::CalloutList(_))
            ),
            "{source}"
        );
    }
    assert!(blocks.next().is_none());
    Ok(())
}

#[rstest::rstest]
fn a_comment_returned_to_a_callout_does_not_hide_the_following_open_block(
    #[values("Term::", "Term:: Value")] term: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("<1> One\n{term}\n[comment]\n+\n--\nifdef::missing[Private]\nVisible\n--");
    let parsed = assert_streamed_parity(&source, mode)?;
    let Some(BlockKind::CalloutList(list)) = parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing callout list".into());
    };
    let first = list.items().next().ok_or("missing callout")?;
    assert!(
        !parsed.preprocessed_source().contains("Private"),
        "{source}"
    );
    assert!(
        matches!(
            first.blocks().last().map(BlockRef::kind),
            Some(BlockKind::DelimitedOpen(_))
        ),
        "{source}"
    );
    Ok(())
}

#[rstest::rstest]
fn nested_callout_continuations_keep_their_own_comment_style(
    #[values("Text", "  indented", "Text\nWord:: value", "> Quote\n* Child")] body: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!(
        "* Outer\n<1> One\n+\n{body}\n+\n[comment]\n--\nifdef::missing[Private]\nVisible\n--"
    );
    assert_attached_comment(&source, mode)
}

#[rstest::rstest]
fn a_nested_item_keeps_a_child_marker_but_returns_prose_across_a_blank(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let prefix = "* A\n. B\n[[child]]\n+\n// note\n\n+";
    for next in ["- Next", "Term:: Value", "[.blue]\nAfter"] {
        let source = format!("{prefix}\n{next}");
        let parsed = assert_streamed_parity(&source, mode)?;
        let list = first_unordered_list(&parsed)?;
        let parent = list.items().next().ok_or("missing item")?;
        if next.starts_with('[') {
            let second = parent.blocks().nth(1).ok_or("missing parent attachment")?;
            assert!(second.metadata().roles().contains("blue"));
            assert!(!parsed.document().references().contains("child"));
        } else {
            let Some(BlockKind::OrderedList(child)) = parent.blocks().next().map(BlockRef::kind)
            else {
                return Err("missing ordered list".into());
            };
            let next = child
                .items()
                .next()
                .ok_or("item")?
                .blocks()
                .next()
                .ok_or("missing nested list")?;
            assert_eq!(
                next.metadata().id().map(ElementIdRef::as_str),
                Some("child"),
                "{source}"
            );
        }
    }
    Ok(())
}

#[rstest::rstest]
#[case("* One", "* Two")]
#[case(". One", ". Two")]
#[case("<1> One", "<2> Two")]
fn a_line_comment_before_unused_metadata_does_not_detach_a_sibling(
    #[case] first: &str,
    #[case] next: &str,
    #[values("", "Term:: Value\n", "Term::\n- Child\n")] child: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("{first}\n{child}[.red]\n+\n\n// note\n[.unused]\n{next}");
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut blocks = parsed.document().blocks();
    let list = blocks.next().ok_or("missing list")?;
    let items = list.children().filter(|node| {
        matches!(
            node,
            StructuralRef::ListItem(_) | StructuralRef::CalloutListItem(_)
        )
    });
    assert_eq!(items.count(), 2, "{source}");
    assert!(blocks.next().is_none(), "{source}");
    let mut nodes = StructuralRef::Document(parsed.document()).descendants();
    assert!(
        !nodes.any(|node| matches!(node, StructuralRef::Block(block)
        if block.metadata().roles().contains("unused"))),
        "{source}"
    );
    Ok(())
}

#[rstest::rstest]
fn unused_metadata_after_a_returned_plus_stays_off_the_next_sibling(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = "* First\nTerm:: Value\n[.red]\n+\n\n[[unused]]\n* Next";
    let parsed = assert_streamed_parity(source, mode)?;
    let list = first_unordered_list(&parsed)?;
    assert_eq!(list.items().count(), 2);
    let text = list
        .items()
        .next()
        .ok_or("item")?
        .blocks()
        .last()
        .ok_or("missing literal plus")?;
    assert!(matches!(text.kind(), BlockKind::Paragraph(p) if p.source_text() == Some("+")));
    assert!(text.metadata().roles().contains("red"));
    assert!(!parsed.document().references().contains("unused"));
    let source = "* Parent\n** One\n// note\n\n+\n\n[.next]\n** Child\n* Two";
    let parsed = assert_streamed_parity(source, mode)?;
    let list = first_unordered_list(&parsed)?;
    let second = list
        .items()
        .next()
        .ok_or("item")?
        .blocks()
        .nth(1)
        .ok_or("missing child list")?;
    assert!(matches!(second.kind(), BlockKind::UnorderedList(_)));
    assert!(second.metadata().roles().contains("next"));
    Ok(())
}

#[rstest::rstest]
fn a_returned_plus_after_a_child_keeps_its_paragraph(
    #[values("", "\n")] gap: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for (tail, expected) in [("More", "+\nMore"), ("// note\n--\nVisible\n--", "+")] {
        let source = format!("* Parent\n** One\n\n+\n[.red]\n{gap}+\n{tail}");
        let parsed = assert_streamed_parity(&source, mode)?;
        let list = first_unordered_list(&parsed)?;
        let item = list.items().next().ok_or("missing item")?;
        let last = item.blocks().nth(1).ok_or("missing returned paragraph")?;
        assert!(last.metadata().roles().contains("red"), "{source}");
        assert!(
            matches!(last.kind(), BlockKind::Paragraph(p) if p.source_text() == Some(expected)),
            "{source}"
        );
    }
    Ok(())
}

#[rstest::rstest]
fn a_term_inside_a_child_does_not_transfer_its_style_across_a_blank(
    #[values("** One", "<1> One")] child: &str,
    #[values("Word::", "Word:: Value")] term: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let prefix = format!("* Outer\n{child}\n{term}");
    let source =
        format!("{prefix}\n[verse]\n\n+\n[comment]\n--\nifdef::missing[Private]\nVisible\n--");
    assert_attached_comment(&source, mode)?;
    let source = format!("{prefix}\n[.red]\n\n+\nMore");
    let parsed = assert_streamed_parity(&source, mode)?;
    let list = first_unordered_list(&parsed)?;
    let item = list.items().next().ok_or("missing item")?;
    let paragraph = item.blocks().nth(1).ok_or("missing parent paragraph")?;
    assert!(matches!(paragraph.kind(), BlockKind::Paragraph(p) if p.source_text() == Some("More")));
    assert!(!paragraph.metadata().roles().contains("red"));
    Ok(())
}

#[rstest::rstest]
fn a_comment_between_attribute_groups_releases_the_next_block_from_a_definition(
    #[values("// note", "//-")] comment: &str,
    #[values("[normal]", "[.red]")] first: &str,
) -> TestResult {
    let start = format!("* One\nTerm:: Value\n+\n{first}\n{comment}");
    for (after, text) in [
        ("[.blue]\nMore", "More"),
        ("[.blue]\n+\nMore", "+\nMore"),
        ("[verse]\n+\nTerm:: Two", "+\nTerm:: Two"),
        ("[verse]\n+\n[comment]", "+\n[comment]"),
        (
            "[verse]\n+\n[comment]\nTerm:: Two",
            "+\n[comment]\nTerm:: Two",
        ),
    ] {
        let source = format!("{start}\n{after}");
        let parsed = assert_streamed_parity(&source, Asciidoctor)?;
        let parent = first_unordered_list(&parsed)?
            .items()
            .next()
            .ok_or("missing item")?;
        let block = parent
            .blocks()
            .nth(1)
            .ok_or("missing paragraph after definition")?;
        assert!(
            matches!(block.kind(), BlockKind::Paragraph(p) if p.source_text() == Some(text)),
            "{source}"
        );
        assert_eq!(
            block.metadata().roles().contains("blue"),
            after.starts_with("[.blue]"),
            "{source}"
        );
        assert!(!block.metadata().roles().contains("red"), "{source}");
    }
    Ok(())
}

#[rstest::rstest]
fn a_returned_plus_keeps_its_role_before_a_trailing_comment(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = "* One\n+\n  indented\n+\n-- A\n** Child\n+\n[.red]\n+\n// note";
    let parsed = assert_streamed_parity(source, mode)?;
    let list = first_unordered_list(&parsed)?;
    let item = list.items().next().ok_or("missing item")?;
    let block = item
        .blocks()
        .find(|block| block.metadata().roles().contains("red"))
        .ok_or("missing red paragraph")?;
    assert!(matches!(block.kind(), BlockKind::Paragraph(p) if p.source_text() == Some("+")));
    Ok(())
}

#[rstest::rstest]
fn returned_pluses_keep_both_roles_before_a_line_comment(
    #[values("", "[comment]\n")] metadata: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source =
        format!("* A\nTerm:: Value\n[.red]\n+\n[.green]\n+\n{metadata}// note\n--\nVisible\n--");
    let parsed = assert_streamed_parity(&source, mode)?;
    let item = first_unordered_list(&parsed)?
        .items()
        .next()
        .ok_or("missing item")?;
    let mut blocks = item.blocks().skip(1);
    for role in ["red", "green"] {
        let block = blocks.next().ok_or("missing returned plus")?;
        assert!(block.metadata().roles().contains(role), "{source}");
        assert!(
            matches!(block.kind(), BlockKind::Paragraph(p) if p.source_text() == Some("+")),
            "{source}"
        );
    }
    assert!(matches!(
        parsed.document().blocks().nth(1).map(BlockRef::kind),
        Some(BlockKind::DelimitedOpen(_))
    ));
    Ok(())
}

#[rstest::rstest]
fn a_verbatim_style_on_a_returned_plus_keeps_the_child_marker_literal(
    #[values("Term::\n* One", "Term::\n* One\n\n+\n> Quote")] prefix: &str,
    #[values("[verse]", "[source]\n")] style: &str,
) -> TestResult {
    let text = "+\n[.red]\n* Two";
    let source = format!("{prefix}\n\n+\n{style}\n{text}{STREAMED_TAIL}");
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    assert!(
        StructuralRef::Document(parsed.document())
            .descendants()
            .any(|entry| matches!(entry,
        StructuralRef::Block(block) if matches!(block.kind(), BlockKind::Paragraph(p)
            if p.source_text() == Some(text)))),
        "{source}"
    );
    Ok(())
}

#[rstest::rstest]
fn a_verbatim_style_on_a_returned_plus_keeps_the_following_fence_literal(
    #[values(
        "Term::\n* One",
        "Term::\n* One\n\n+\n> Quote",
        "* Parent\n** One",
        "<1> Parent\n* One"
    )]
    prefix: &str,
    #[values("[verse]", "[source]\n")] style: &str,
) -> TestResult {
    let source =
        format!("{prefix}\n\n+\n{style}\n+\n[comment]\n--\nifdef::missing[Private]\nVisible\n--");
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    assert!(
        !parsed.preprocessed_source().contains("Private"),
        "{source}"
    );
    assert!(
        StructuralRef::Document(parsed.document())
            .descendants()
            .any(|entry| matches!(entry,
        StructuralRef::Block(block) if matches!(block.kind(), BlockKind::Paragraph(p)
            if p.source_text() == Some("+\n[comment]\n--\nVisible\n--")))),
        "{source}"
    );
    Ok(())
}

#[rstest::rstest]
fn a_returned_plus_keeps_each_paragraphs_own_role(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for gap in ["[.green]\n+", "// note\n----\ncode\n----"] {
        let source = format!("* A\nTerm:: Value\n[.red]\n+\n\n{gap}\nAfter");
        let parsed = assert_streamed_parity(&source, mode)?;
        let list = first_unordered_list(&parsed)?;
        let mut blocks = list.items().next().ok_or("missing item")?.blocks().skip(1);
        let first = blocks.next().ok_or("missing first returned plus")?;
        assert!(first.metadata().roles().contains("red"));
        assert!(matches!(first.kind(), BlockKind::Paragraph(p) if p.source_text() == Some("+")));
        if gap.starts_with('[') {
            let second = blocks.next().ok_or("missing second returned plus")?;
            assert!(second.metadata().roles().contains("green"));
            assert!(
                matches!(second.kind(), BlockKind::Paragraph(p) if p.source_text() == Some("+\nAfter"))
            );
        } else {
            assert!(blocks.next().is_none());
            assert!(parsed.document().blocks().nth(1).is_some());
        }
    }
    Ok(())
}

#[rstest::rstest]
fn returned_attributes_follow_the_block_after_a_second_group(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let prefix = "* A\nTerm:: Value\n[.red]\n+\n[.blue]\n\n[.green]";
    let detached = "* A\nTerm:: Value\n[comment]\n+\n[.blue]\n\n// note\n----\ncode\n----";
    let parsed = assert_streamed_parity(detached, mode)?;
    assert!(matches!(
        parsed.document().blocks().last().map(BlockRef::kind),
        Some(BlockKind::DelimitedListing(_))
    ));
    for tail in ["Text", "--\nVisible\n--"] {
        let source = format!("{prefix}\n{tail}");
        let parsed = assert_streamed_parity(&source, mode)?;
        let list = first_unordered_list(&parsed)?;
        let item = list.items().next().ok_or("missing item")?;
        let block = item.blocks().nth(2).ok_or("missing attachment")?;
        assert!(block.metadata().roles().contains("blue"));
        assert!(block.metadata().roles().contains("green"));
    }
    let source = format!("{prefix}\n* Next");
    let parsed = assert_streamed_parity(&source, mode)?;
    let list = first_unordered_list(&parsed)?;
    assert_eq!(list.items().count(), 2);
    Ok(())
}

#[rstest::rstest]
fn attributes_before_and_after_a_returned_plus_stay_on_separate_blocks(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for blanks in ["", "\n", "\n\n"] {
        let source = format!("* A\nTerm:: Value\n[.red]\n+\n[.blue]\n{blanks}  Text\n* Next");
        let parsed = assert_streamed_parity(&source, mode)?;
        let list = first_unordered_list(&parsed)?;
        let item = list.items().next().ok_or("missing item")?;
        let mut blocks = item.blocks().skip(1);
        let plus = blocks.next().ok_or("missing plus")?;
        assert!(plus.metadata().roles().contains("red"));
        let text = blocks.next().ok_or("missing text")?;
        assert!(text.metadata().roles().contains("blue"));
        assert_eq!(
            matches!(
                blocks.next().map(BlockRef::kind),
                Some(BlockKind::UnorderedList(_))
            ),
            mode == Asciidoctor,
            "{source}"
        );
    }
    Ok(())
}

#[rstest::rstest]
fn a_returned_plus_before_a_blank_and_a_fence_is_text(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = "* A\nTerm:: Value\n[.r]\nText\n+\n\n+\n--\nifdef::missing[Private]\nVisible\n--";
    let parsed = assert_streamed_parity(source, mode)?;
    let list = first_unordered_list(&parsed)?;
    let item = list.items().next().ok_or("missing item")?;
    let mut blocks = item.blocks().skip(2);
    for _ in 0..2 {
        let plus = blocks.next().ok_or("missing plus")?;
        assert!(matches!(plus.kind(), BlockKind::Paragraph(p) if p.source_text() == Some("+")));
    }
    assert!(matches!(
        blocks.next().map(BlockRef::kind),
        Some(BlockKind::DelimitedOpen(_))
    ));
    assert!(!parsed.preprocessed_source().contains("Private"));
    Ok(())
}

#[rstest::rstest]
fn indented_text_follows_a_returned_plus_across_blank_lines(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for blanks in ["\n", "\n\n", "\n\n\n"] {
        for style in [".red", "verse", "source"] {
            let source = format!("* A\nTerm:: Value\n[{style}]\n+\n{blanks}  Text\n* Next");
            let parsed = assert_streamed_parity(&source, mode)?;
            let list = first_unordered_list(&parsed)?;
            let item = list.items().next().ok_or("missing item")?;
            let mut blocks = item.blocks().skip(1);
            let plus = blocks.next().ok_or("missing returned plus")?;
            assert!(
                matches!(plus.kind(), BlockKind::Paragraph(p) if p.source_text() == Some("+")),
                "{source}"
            );
            assert_eq!(plus.metadata().roles().contains("red"), style == ".red");
            let text = blocks.next().ok_or("missing indented text")?;
            let nested = style != ".red" && mode == Asciidoctor;
            assert_eq!(
                text.location().end().line(),
                u32::try_from(source.lines().count())? - u32::from(nested),
                "{source}"
            );
            assert_eq!(
                matches!(
                    blocks.next().map(BlockRef::kind),
                    Some(BlockKind::UnorderedList(_))
                ),
                nested,
                "{source}"
            );
        }
    }
    Ok(())
}

#[rstest::rstest]
fn a_returned_plus_survives_before_a_callout_or_unused_metadata(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for tail in ["<1> Next", "\n<1> Next", "\n[[unused]]\n* Next"] {
        let source = format!("* A\nTerm:: Value\n[.r]\nText\n+\n{tail}");
        let parsed = assert_streamed_parity(&source, mode)?;
        let list = first_unordered_list(&parsed)?;
        let item = list.items().next().ok_or("missing item")?;
        let plus = item.blocks().nth(2).ok_or("missing returned plus")?;
        let text = if mode == Draft && tail == "<1> Next" {
            // SDR-8 keeps an adjacent marker in the attached paragraph.
            "+\n<1> Next"
        } else {
            "+"
        };
        assert!(
            matches!(plus.kind(), BlockKind::Paragraph(p) if p.source_text() == Some(text)),
            "{source}"
        );
        assert!(!parsed.document().references().contains("unused"));
    }
    Ok(())
}

#[rstest::rstest]
fn a_returned_plus_needs_a_target(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for tail in ["[source]", "[normal]\n// note", "[comment]\n// note"] {
        let source = format!("* First\nTerm:: Value\n+\n{tail}");
        let parsed = assert_streamed_parity(&source, mode)?;
        let list = first_unordered_list(&parsed)?;
        let item = list.items().next().ok_or("missing first item")?;
        assert_eq!(item.blocks().count(), 1, "{source}");
    }
    let source = "* First\nTerm:: Value\n[.r]\nText\n+\n  raw\n[comment]\n--\nifdef::missing[Private]\nHidden\n--";
    assert_attached_comment(source, mode)?;
    Ok(())
}

#[rstest::rstest]
fn a_plus_after_returning_to_the_parent_can_be_paragraph_text(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for prefix in [
        "** Child\n\n+\nParent",
        "Term:: Value\n[.role]\n+\n  text",
        "Term:: Value\n[verse]\n+\n  text",
        "Term:: Value\n[.role]\nText",
        "Term::\n[.role]\nText",
        "Term:: Value\n\n+\n> Quote",
        "+\nMore\n** Child",
    ] {
        let source = format!("* First\n{prefix}\n+\nAfter");
        let parsed = assert_streamed_parity(&source, mode)?;
        let list = first_unordered_list(&parsed)?;
        let item = list.items().next().ok_or("missing first item")?;
        assert!(
            matches!(item.blocks().last().map(BlockRef::kind), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("+\nAfter")),
            "{source}"
        );
    }
    Ok(())
}

#[rstest::rstest]
fn returning_to_a_parent_allows_a_new_child_after_prose(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for (parent, child) in [
        ("* Parent", ". Child"),
        ("* Parent", "<1> Child"),
        ("* Parent", "Term:: Value"),
        ("<1> Parent", "* Child"),
        ("<1> Parent", "Term:: Value"),
        ("<1> Parent\n+\n  raw\n[.r]", "* Child"),
        ("<1> Parent\n+\n  raw\n[.r]", "<1> Child"),
        ("<1> Parent\n+\n  raw\n[.r]", "<2> Child\n<3> More"),
    ] {
        for text in ["Text", "[.red]\nText", "> Quote"] {
            let source = format!("{parent}\n{child}\n\n+\n{text}\n- Next");
            let parsed = assert_streamed_parity(&source, mode)?;
            let first = parsed.document().blocks().next().ok_or("missing list")?;
            assert_eq!(parsed.document().blocks().count(), 1, "{source}");
            let last = if let BlockKind::UnorderedList(list) = first.kind() {
                list.items().next().ok_or("missing item")?.blocks().last()
            } else if let BlockKind::CalloutList(list) = first.kind() {
                list.items()
                    .next()
                    .ok_or("missing callout")?
                    .blocks()
                    .last()
            } else {
                return Err("unexpected parent list".into());
            };
            assert_eq!(
                matches!(last.map(BlockRef::kind), Some(BlockKind::UnorderedList(_))),
                mode == Asciidoctor,
                "{source}"
            );
        }
    }
    Ok(())
}

#[rstest::rstest]
fn returned_paragraphs_preserve_nested_markers(
    #[values("  text\n* Nested", "text\n. Nested")] text: &str,
) -> TestResult {
    let source = format!("* First\nTerm:: Value\n[.red]\n+\n{text}");
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let list = first_unordered_list(&parsed)?;
    let first = list.items().next().ok_or("missing first item")?;
    assert!(
        matches!(
            first.blocks().last().map(BlockRef::kind),
            Some(BlockKind::OrderedList(_) | BlockKind::UnorderedList(_))
        ),
        "{source}"
    );
    Ok(())
}

#[rstest::rstest]
fn indented_text_after_a_returned_plus_keeps_styled_markers(
    #[values("comment", "quote", "NOTE")] style: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("* First\nTerm:: Value\n[{style}]\n+\n  text\n* Hidden");
    let parsed = assert_streamed_parity(&source, mode)?;
    let list = first_unordered_list(&parsed)?;
    let block = list
        .items()
        .next()
        .ok_or("missing item")?
        .blocks()
        .last()
        .ok_or("missing paragraph")?;
    assert_eq!(block.location().end().line(), 6);
    assert!(!matches!(block.kind(), BlockKind::UnorderedList(_)));
    assert_eq!(list.items().count(), 1);
    Ok(())
}

#[rstest::rstest]
fn a_blank_after_a_returned_plus_keeps_both_paragraphs(
    #[values("", "[.blue]\n")] metadata: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("* First\nTerm:: Value\n[.red]\n+\n{metadata}\n+\nAfter");
    let parsed = assert_streamed_parity(&source, mode)?;
    let list = first_unordered_list(&parsed)?;
    let item = list.items().next().ok_or("missing item")?;
    let mut paragraphs = item.blocks().skip(1);
    for text in ["+", "+\nAfter"] {
        let block = paragraphs.next().ok_or("missing paragraph")?;
        assert!(
            matches!(block.kind(), BlockKind::Paragraph(p) if p.source_text() == Some(text)),
            "{source}"
        );
        if text != "+" && !metadata.is_empty() {
            assert!(block.metadata().roles().contains("blue"));
        }
    }
    assert!(paragraphs.next().is_none());
    Ok(())
}

#[rstest::rstest]
fn returned_continuations_discard_earlier_comment_styles(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for nested in [
        ". B\n[.r]\n",
        "** B\n[.r]\n",
        "Term:: Value\n[.r]",
        "Term:: Value\n[.r]\n",
        "Term:: Value\n[comment]\n",
    ] {
        let source =
            format!("* A\n{nested}\n+\n[comment]\n+\n--\nifdef::missing[Private]\nVisible\n--");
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
    }
    let source = "* A\nTerm:: Value\n[.red]\n\n+\n[.blue]\n+\n[[target]]\n--\nVisible\n--";
    let parsed = assert_streamed_parity(source, mode)?;
    let list = first_unordered_list(&parsed)?;
    let item = list.items().next().ok_or("missing first item")?;
    let paragraph = item.blocks().nth(1).ok_or("missing returned plus")?;
    assert!(matches!(paragraph.kind(), BlockKind::Paragraph(p) if p.source_text() == Some("+")));
    assert!(paragraph.metadata().roles().contains("red"));
    assert!(paragraph.metadata().roles().contains("blue"));
    assert!(parsed.document().references().contains("target"));
    Ok(())
}

#[rstest::rstest]
fn a_nested_term_returns_metadata_to_its_ordinary_parent(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let _parsed = assert_streamed_parity(
        include_str!("../../../../fixtures/tests/list_pending_term_metadata.adoc"),
        mode,
    )?;
    for gap in ["", "\n", "// note\n", "\n// note\n", "\n\n// note\n"] {
        let source = format!("* First\nTerm::\n{gap}[[target]]\nText");
        let parsed = assert_streamed_parity(&source, mode)?;
        let mut blocks = parsed.document().blocks();
        let Some(BlockKind::UnorderedList(list)) = blocks.next().map(BlockRef::kind) else {
            return Err("missing list".into());
        };
        assert!(blocks.next().is_none(), "{source}");
        assert_eq!(
            list.items().next().ok_or("item")?.blocks().count(),
            2,
            "{source}"
        );
        assert!(
            parsed.document().references().contains("target"),
            "{source}"
        );

        let source =
            format!("* First\nTerm::\n{gap}[comment]\n--\nifdef::missing[Private]\nVisible\n--");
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
