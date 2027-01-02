use acdc_parser::{
    CompatibilityMode::{self, Asciidoctor, Draft},
    ast::{BlockKind, BlockRef, ElementIdRef, StructuralRef},
};

use super::{TestResult, assert_attached_comment, assert_streamed_parity, first_unordered_list};

#[rstest::rstest]
#[case("  hello", true)]
#[case("\thello\nmore", true)]
#[case("  hello\n// note", true)]
#[case("  hello\n[.child]", true)]
#[case("  hello\n", false)]
#[case("// note\n  hello", false)]
#[case("hello", false)]
fn indented_fold_controls_the_next_marker(
    #[case] text: &str,
    #[case] nested: bool,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for marker in ["*", "-", ".", "1."] {
        let source = format!("{marker} One\n[.red]\n+\n{text}\n{marker} Two");
        let parsed = assert_streamed_parity(&source, mode)?;
        let mut blocks = parsed.document().blocks();
        let count = match blocks.next().map(BlockRef::kind) {
            Some(BlockKind::UnorderedList(list)) => list.items().count(),
            Some(BlockKind::OrderedList(list)) => list.items().count(),
            _ => return Err("missing outer list".into()),
        };
        assert_eq!(count, if nested { 1 } else { 2 }, "{source}");
        assert!(blocks.next().is_none(), "{source}");
        let lists = StructuralRef::Document(parsed.document()).descendants().filter(|node| {
            matches!(node, StructuralRef::Block(b) if matches!(b.kind(), BlockKind::UnorderedList(_) | BlockKind::OrderedList(_)))
        }).count();
        assert_eq!(lists, 1 + usize::from(nested), "{source}");
    }
    Ok(())
}

#[rstest::rstest]
fn indented_children_return_to_the_nearest_matching_marker(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for metadata in ["", "[.nested]\n"] {
        let source = format!("* A\n[.r]\n+\n  fold\n. B\n{metadata}* C\n. D\n* E\n\n* Returned");
        let parsed = assert_streamed_parity(&source, mode)?;
        let list = first_unordered_list(&parsed)?;
        assert_eq!(list.items().count(), 2, "{source}");
        let first = list.items().next().ok_or("missing first item")?;
        let Some(BlockKind::OrderedList(children)) = first.blocks().next().map(BlockRef::kind)
        else {
            return Err("missing ordered children".into());
        };
        assert_eq!(children.items().count(), 2, "{source}");
        for item in children.items() {
            assert!(
                matches!(
                    item.blocks().next().map(BlockRef::kind),
                    Some(BlockKind::UnorderedList(_))
                ),
                "{source}"
            );
        }
        let source = format!("<1> A\n[.r]\n+\n  fold\n* B\n{metadata}----\ncode\n----");
        let parsed = assert_streamed_parity(&source, mode)?;
        assert_eq!(parsed.document().blocks().count(), 1, "{source}");
    }
    Ok(())
}

#[rstest::rstest]
#[case("", Asciidoctor)]
#[case("", Draft)]
#[case("+\nMore", Asciidoctor)]
#[case("+\n----\nexample\n----", Draft)]
fn an_indented_child_stops_capturing_ancestors_after_a_gap(
    #[case] gap: &str,
    #[case] mode: CompatibilityMode,
) -> TestResult {
    let source = format!(". One\n[.r]\n+\n  text\n* Two\n{gap}\n* C\n. D\n* E");
    let parsed = assert_streamed_parity(&source, mode)?;
    let Some(BlockKind::OrderedList(outer)) = parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing outer list".into());
    };
    assert_eq!(outer.items().count(), 2, "{source}");
    for (item, expected) in outer.items().zip([2, 1]) {
        let Some(BlockKind::UnorderedList(inner)) = item.blocks().next().map(BlockRef::kind) else {
            return Err("missing child list".into());
        };
        assert_eq!(inner.items().count(), expected, "{source}");
    }
    Ok(())
}

#[rstest::rstest]
fn indented_children_release_discarded_comment_metadata(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for prefix in ["* A\n[.r]\n+\n  fold", "* A\n+\n  literal\n[.r]"] {
        for marker in ["*", "**", ".", "<1>"] {
            let source = format!(
                "{prefix}\n{marker} B\n[comment]\n--\nifdef::missing[Private]\nVisible\n--"
            );
            let parsed = assert_streamed_parity(&source, mode)?;
            assert!(
                !parsed.preprocessed_source().contains("Private"),
                "{source}"
            );
            let mut blocks = parsed.document().blocks();
            let Some(BlockKind::UnorderedList(list)) = blocks.next().map(BlockRef::kind) else {
                return Err("missing outer list".into());
            };
            assert!(blocks.next().is_none(), "{source}");
            let item = list.items().next().ok_or("missing first item")?;
            assert!(
                matches!(
                    item.blocks().last().map(BlockRef::kind),
                    Some(BlockKind::DelimitedOpen(_))
                ),
                "{source}"
            );
        }
    }
    Ok(())
}

#[rstest::rstest]
fn a_term_ends_an_indented_child_even_after_unused_metadata(
    #[values("* One", ". One", "<1> One")] child: &str,
    #[values("[comment]", "[[id]]", "[.red]")] metadata: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("Term::\n{child}\n+\n  text\n{metadata}\nNext:: Visible");
    let parsed = assert_streamed_parity(&source, mode)?;
    let Some(BlockKind::DescriptionList(terms)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing definition list".into());
    };
    assert_eq!(terms.items().count(), 2, "{source}");
    assert!(!parsed.document().references().contains("id"));
    Ok(())
}

#[rstest::rstest]
fn a_nested_term_after_indented_text_can_follow_a_blank(
    #[values(". One", "<1> One")] child: &str,
    #[values("", "\n")] gap: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("* Outer\nTerm:: Value\n{child}\n+\n  text\n[verse]\n{gap}Next:: Visible");
    let parsed = assert_streamed_parity(&source, mode)?;
    let list = first_unordered_list(&parsed)?;
    let item = list.items().next().ok_or("missing item")?;
    let Some(BlockKind::DescriptionList(terms)) = item.blocks().next().map(BlockRef::kind) else {
        return Err("missing definition list".into());
    };
    assert_eq!(terms.items().count(), 2, "{source}");
    Ok(())
}

#[rstest::rstest]
fn indented_text_after_a_multiline_principal_keeps_its_anchor(
    #[values("", "\n", "\n\n")] gap: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("* One\nsecond\n[[id]]\n{gap}  hello\n* Child");
    let parsed = assert_streamed_parity(&source, mode)?;
    let list = first_unordered_list(&parsed)?;
    let item = list.items().next().ok_or("missing item")?;
    let literal = item.blocks().next().ok_or("missing literal")?;
    assert_eq!(
        literal.metadata().id().map(ElementIdRef::as_str),
        Some("id")
    );
    if mode == Asciidoctor {
        assert_eq!(list.items().count(), if gap.is_empty() { 2 } else { 1 });
    }
    let source = format!("* One\n[[id]]\n{gap}  hello\n* Child");
    let parsed = assert_streamed_parity(&source, mode)?;
    assert!(!parsed.document().references().contains("id"));
    let list = first_unordered_list(&parsed)?;
    assert_eq!(list.items().count(), if gap.is_empty() { 2 } else { 1 });
    Ok(())
}

#[rstest::rstest]
fn a_nested_term_can_cross_a_blank_for_indented_text(
    #[values("* A\n[.r]\n+\n  fold", "* A\n+\n  literal\n[[id]]")] prefix: &str,
    #[values("", "// note\n", "// note\n+\n")] previous: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("{prefix}\nTerm::\n{previous}\n  text\n** Two");
    let parsed = assert_streamed_parity(&source, mode)?;
    let list = first_unordered_list(&parsed)?;
    let item = list.items().next().ok_or("missing item")?;
    let Some(BlockKind::DescriptionList(terms)) = item.blocks().last().map(BlockRef::kind) else {
        return Err(format!("missing definition in {source}").into());
    };
    let term = terms.items().next().ok_or("missing term")?;
    let definition = term.definition().ok_or("missing definition")?;
    let span = definition.location();
    assert_eq!(
        source.get(span.absolute_start()..=span.absolute_end()),
        Some("text\n** Two")
    );
    assert!(matches!(
        definition.blocks().next().map(BlockRef::kind),
        Some(BlockKind::UnorderedList(_))
    ));
    Ok(())
}

#[rstest::rstest]
fn indented_description_terms_stop_before_unindented_text(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for prefix in ["* A\n[.r]\n+\n  fold", "* A\n+\n  literal\n[quote]"] {
        for gap in ["", "[.r]\n", "// note\n"] {
            let source = format!("{prefix}\nTerm::\n\n{gap}Outside");
            let parsed = assert_streamed_parity(&source, mode)?;
            assert!(
                matches!(
                    parsed.document().blocks().last().map(BlockRef::kind),
                    Some(BlockKind::Paragraph(_))
                ),
                "{source}"
            );
        }
        let source = format!("{prefix}\nTerm::\n[comment]\n--\nHidden\n--");
        let parsed = assert_streamed_parity(&source, mode)?;
        assert_eq!(parsed.document().blocks().count(), 1, "{source}");
    }
    Ok(())
}

#[rstest::rstest]
fn an_indented_definition_stops_at_its_next_term(
    #[values("", "\n")] gap: &str,
    #[values("Term:: One", "Term::", "Term::\n// note")] first: &str,
) -> TestResult {
    let source = format!("{first}\n+\n{gap}  literal\nNext:: Two");
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let Some(BlockKind::DescriptionList(list)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing description list".into());
    };
    assert_eq!(list.items().count(), 2, "{source}");
    if first.ends_with("note") {
        let definition = list
            .items()
            .next()
            .ok_or("missing term")?
            .definition()
            .ok_or("missing definition")?;
        let span = definition.location();
        assert_eq!(
            source.get(span.absolute_start()..=span.absolute_end()),
            Some("literal")
        );
    }
    Ok(())
}

#[rstest::rstest]
fn indented_verbatim_text_keeps_comment_syntax_literal_after_a_gap(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for gap in ["\n", "// note\n\n\n"] {
        for style in ["verse", "source"] {
            let source = format!(
                "* A\n. B\n[{style}]\n{gap}  Text\n[comment]\n--\nifdef::missing[Private]\nVisible\n--"
            );
            let parsed = assert_streamed_parity(&source, mode)?;
            assert!(
                !parsed.preprocessed_source().contains("Private"),
                "{source}"
            );
            assert_eq!(parsed.conditionals().count(), 1);
        }
    }
    Ok(())
}

#[rstest::rstest]
fn nested_callout_markers_return_after_a_blank_or_an_attachment(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for (gap, outer_count) in [
        ("", 1),
        ("[.red]\n", 1),
        ("// note\n", 1),
        ("\n", 2),
        ("+\nText\n", 2),
        ("+\n> Quote\n", 2),
        ("+\n----\ncode\n----\n", 2),
        ("+\n* Child\n", 2),
    ] {
        let source = format!("<1> One\n+\n  raw\n[.r]\n<1> Two\n{gap}<2> Next");
        let parsed = assert_streamed_parity(&source, mode)?;
        let Some(BlockKind::CalloutList(list)) =
            parsed.document().blocks().next().map(BlockRef::kind)
        else {
            return Err("missing outer callout".into());
        };
        assert_eq!(list.items().count(), outer_count, "{source}");
        let item = list.items().next().ok_or("missing callout")?;
        let Some(BlockKind::CalloutList(inner)) = item.blocks().last().map(BlockRef::kind) else {
            return Err("missing inner callout".into());
        };
        assert_eq!(inner.items().count(), 3 - outer_count, "{source}");
    }
    Ok(())
}

#[rstest::rstest]
fn indented_text_after_a_gap_belongs_to_the_child(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for child in ["<1> One\n<2> Two", "** One", ". One", "Term:: Value"] {
        for (body, count) in [
            ("  text", 1),
            ("\n  text", 1),
            ("Text", 2),
            ("[.r]\n  text", 2),
        ] {
            let source = format!("* A\n{child}\n\n+\n{body}");
            let parsed = assert_streamed_parity(&source, mode)?;
            let list = first_unordered_list(&parsed)?;
            let item = list.items().next().ok_or("missing item")?;
            assert_eq!(item.blocks().count(), count, "{source}");
            if count == 1 {
                let nested = item.blocks().next().ok_or("missing nested list")?;
                assert_eq!(
                    nested.location().end().line(),
                    u32::try_from(source.lines().count())?,
                    "{source}"
                );
            }
        }
    }
    Ok(())
}

#[rstest::rstest]
fn a_blank_before_indented_text_preserves_the_list_attributes(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for gap in ["\n", "\n\n", "// note\n\n"] {
        for style in ["comment", "quote", "verse", "NOTE"] {
            let source = format!("* Item\n[{style}]\n[[id]]\n{gap}  text\n* Next");
            let parsed = assert_streamed_parity(&source, mode)?;
            let list = first_unordered_list(&parsed)?;
            let item = list.items().next().ok_or("missing item")?;
            let block = item.blocks().next().ok_or("missing styled paragraph")?;
            assert_eq!(
                block.location().end().line(),
                u32::try_from(source.lines().count())?,
                "{source}"
            );
            if style == "comment" {
                assert!(matches!(block.kind(), BlockKind::Comment(_)));
            } else {
                assert_eq!(block.metadata().id().map(ElementIdRef::as_str), Some("id"));
            }
        }
        let source = format!("* Item\n[.red]\n{gap}  text\n* Next");
        let parsed = assert_streamed_parity(&source, mode)?;
        let list = first_unordered_list(&parsed)?;
        let item = list.items().next().ok_or("missing item")?;
        assert!(
            matches!(
                item.blocks().next().map(BlockRef::kind),
                Some(BlockKind::UnorderedList(_))
            ),
            "{source}"
        );
    }
    Ok(())
}

#[rstest::rstest]
fn an_indented_continuation_across_a_blank_stays_on_the_child(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = "* A\n** First\n[.red]\n\n+\n  fold\n+\nNext";
    let parsed = assert_streamed_parity(source, mode)?;
    let outer = first_unordered_list(&parsed)?;
    let item = outer.items().next().ok_or("missing item")?;
    let Some(BlockKind::UnorderedList(list)) = item.blocks().next().map(BlockRef::kind) else {
        return Err("missing child list".into());
    };
    assert_eq!(item.blocks().count(), 1);
    let last = list
        .items()
        .next()
        .ok_or("child")?
        .blocks()
        .last()
        .ok_or("missing paragraph")?;
    assert!(matches!(last.kind(), BlockKind::Paragraph(p) if p.source_text() == Some("Next")));
    Ok(())
}

#[rstest::rstest]
fn a_term_inside_an_indented_run_returns_metadata_to_its_parent(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for first in ["* One", "<1> One"] {
        for marker in ["", "+\n"] {
            let source = format!("{first}\n[.red]\n+\n  fold\nTerm::\n[.green]\n{marker}More");
            let parsed = assert_streamed_parity(&source, mode)?;
            let mut blocks = StructuralRef::Document(parsed.document())
                .descendants()
                .filter_map(|node| {
                    let StructuralRef::Block(block) = node else {
                        return None;
                    };
                    Some(block)
                });
            let Some(BlockKind::DescriptionList(terms)) = blocks.nth(1).map(BlockRef::kind) else {
                return Err("missing nested definition".into());
            };
            assert!(
                terms.items().next().ok_or("term")?.definition().is_none(),
                "{source}"
            );
            let last = blocks.next().ok_or("missing attachment")?;
            assert!(
                matches!(last.kind(), BlockKind::Paragraph(p) if p.source_text() == Some("More")),
                "{source}"
            );
            assert!(last.metadata().roles().contains("green"), "{source}");
        }
    }
    Ok(())
}

#[rstest::rstest]
fn metadata_after_an_indented_definition_belongs_to_the_next_attachment(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for body in ["> Quote", "Text"] {
        for marker in ["* Child", "Next:: Two"] {
            let source = format!("Term:: Value\n+\n  hello\n[.blue]\n{body}\n{marker}");
            let parsed = assert_streamed_parity(&source, mode)?;
            let Some(BlockKind::DescriptionList(list)) =
                parsed.document().blocks().next().map(BlockRef::kind)
            else {
                return Err("missing definition list".into());
            };
            assert_eq!(parsed.document().blocks().count(), 1, "{source}");
            let definition = list
                .items()
                .next()
                .ok_or("term")?
                .definition()
                .ok_or("definition")?;
            let block = definition.blocks().nth(1).ok_or("missing attachment")?;
            assert!(block.metadata().roles().contains("blue"));
            assert_eq!(
                matches!(block.kind(), BlockKind::DelimitedQuote(_)),
                body.starts_with('>')
            );
            if mode == Asciidoctor {
                assert_eq!(block.location().end().line(), 5);
                assert_eq!(
                    list.items().count(),
                    if marker.starts_with('*') { 1 } else { 2 }
                );
                assert_eq!(
                    definition.blocks().count(),
                    if marker.starts_with('*') { 3 } else { 2 }
                );
            }
        }
    }
    Ok(())
}

#[rstest::rstest]
fn an_indented_target_after_a_comment_gap_can_fold_or_attach(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for prefix in ["", "+\nMore\n", "+\n> Quote\n"] {
        let source = format!("* A\n{prefix}[[id]]\n+\n// note\n\n  hello\n* Child");
        let parsed = assert_streamed_parity(&source, mode)?;
        let list = first_unordered_list(&parsed)?;
        assert_eq!(list.items().count(), 1, "{source}");
        let item = list.items().next().ok_or("missing first item")?;
        assert_eq!(
            parsed.document().references().contains("id"),
            !prefix.is_empty(),
            "{source}"
        );
        if prefix.is_empty() || mode == Asciidoctor {
            assert!(
                matches!(
                    item.blocks().last().map(BlockRef::kind),
                    Some(BlockKind::UnorderedList(_))
                ),
                "{source}"
            );
        }
    }
    Ok(())
}

#[rstest::rstest]
fn an_indented_child_can_own_metadata_on_a_repeated_marker(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for child in ["Term::", "<1> B"] {
        let source =
            format!("* First\n[.r]\n+\n  text\n{child}\n[#child.blue]\n* Nested\n\n* Returned");
        let parsed = assert_streamed_parity(&source, mode)?;
        let list = first_unordered_list(&parsed)?;
        assert_eq!(list.items().count(), 2, "{source}");
        assert!(StructuralRef::Document(parsed.document()).descendants().any(|node| {
            matches!(node, StructuralRef::Block(block) if matches!(block.kind(), BlockKind::UnorderedList(_))
                && block.metadata().id().map(ElementIdRef::as_str) == Some("child") && block.metadata().roles().contains("blue"))
        }), "{source}");
    }
    Ok(())
}

#[rstest::rstest]
fn an_indented_run_can_include_a_comment_after_a_fence(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for fence in ["----\ncode\n----", "|===\n|c\n|===", "====\nexample\n===="] {
        let source = format!(
            "* First\n+\n  text\n{fence}\n// note\n[comment]\n--\nifdef::missing[Private]\nHidden\n--"
        );
        assert_attached_comment(&source, mode)?;
    }
    Ok(())
}

#[rstest::rstest]
fn an_indented_definition_keeps_its_anchor_and_role_off_its_child(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for marker in ["*", "."] {
        let source = format!("* First\n[.red]\n+\n  hello\n[#terms.blue]\nTerm::\n{marker} Nested");
        let parsed = assert_streamed_parity(&source, mode)?;
        let mut owners = StructuralRef::Document(parsed.document())
            .descendants()
            .filter_map(|node| {
                let StructuralRef::Block(block) = node else {
                    return None;
                };
                let metadata = block.metadata();
                (metadata.id().map(ElementIdRef::as_str) == Some("terms")
                    || metadata.roles().contains("blue"))
                .then_some(block)
            });
        assert!(matches!(
            owners.next().map(BlockRef::kind),
            Some(BlockKind::DescriptionList(_))
        ));
        assert!(owners.next().is_none(), "{source}");
    }
    Ok(())
}

#[rstest::rstest]
fn an_indented_childs_definition_can_repeat_the_outer_marker(
    #[values("Term::", "Term:: Value")] term: &str,
    #[values("", "[.red]\n")] metadata: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("* One\n+\n  indented\n[NOTE]\n. Child\n{term}\n{metadata}* Two");
    let parsed = assert_streamed_parity(&source, mode)?;
    let list = first_unordered_list(&parsed)?;
    assert_eq!(list.items().count(), 1, "{source}");
    let mut nodes = StructuralRef::Document(parsed.document()).descendants();
    assert!(
        nodes.any(|node| matches!(node, StructuralRef::Block(block)
        if matches!(block.kind(), BlockKind::UnorderedList(_))
            && block.location().start().line() > 5
            && block.metadata().roles().contains("red") != metadata.is_empty())),
        "{source}"
    );
    Ok(())
}

#[rstest::rstest]
fn a_child_of_an_indented_term_or_callout_can_repeat_the_parent_marker(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for child in ["Term::", "<1> First", "<1> First\n<2> Second"] {
        let source = format!("* A\n[.r]\n+\n  fold\n{child}\n* Nested\n\n* Returned");
        let parsed = assert_streamed_parity(&source, mode)?;
        let list = first_unordered_list(&parsed)?;
        assert_eq!(list.items().count(), 2, "{source}");
        let first = list.items().next().ok_or("missing first item")?;
        assert_eq!(first.blocks().count(), 1, "{source}");
    }
    Ok(())
}

#[rstest::rstest]
fn indented_list_text_retains_comment_metadata(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let titled =
        "* A\n+\n  text\n[.red]\n.Title\n[comment]\n--\nifdef::missing[Private]\nHidden\n--";
    assert_attached_comment(titled, mode)?;
    for literal in ["  text", "\ttext"] {
        let source = format!(
            "* First\n+\n\n{literal}\n[normal]\n.Title\n{literal}\n[comment]\n--\nifdef::missing[Private]\nHidden\n--"
        );
        assert_attached_comment(&source, mode)?;
    }
    assert_attached_comment(
        "<1> One\n+\n  literal\n<2> Two\n[comment]\n--\nifdef::missing[Private]\nHidden\n--",
        mode,
    )?;
    for prefix in [
        "* One\n+",
        ". One\n[.role]\n+",
        "<1> One\n+",
        "* One\n+\nattached\n+",
    ] {
        for gap in ["", "// note\n"] {
            let source = format!(
                "{prefix}\n  literal\n[comment]\n{gap}--\nifdef::missing[Private]\nHidden\n--"
            );
            assert_attached_comment(&source, mode)?;
        }
    }
    Ok(())
}

#[rstest::rstest]
fn blank_after_a_continuation_comment_starts_an_indented_run(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for lines in ["// note\n.Title", "[.blue]\n// note"] {
        let source = format!("* First\n+\n{lines}\n\n  literal\n* Text");
        let parsed = assert_streamed_parity(&source, mode)?;
        let list = first_unordered_list(&parsed)?;
        assert_eq!(list.items().count(), 1);
    }
    Ok(())
}

#[rstest::rstest]
fn a_repeated_marker_returns_after_the_child_continuation(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for child in [
        "* Child\n* Second",
        "* Child\n+\n----\ncode\n----",
        ". Child\n* Nested",
    ] {
        let source = format!("* One\n[.red]\n+\n  text\n{child}\n\n* Returned");
        let parsed = assert_streamed_parity(&source, mode)?;
        let list = first_unordered_list(&parsed)?;
        assert_eq!(list.items().count(), 2, "{source}");
        let mut items = list.items();
        let outer = items.next().ok_or("missing outer item")?;
        assert_eq!(outer.blocks().count(), 1);
        assert_eq!(
            items
                .next()
                .ok_or("missing sibling")?
                .location()
                .start()
                .line(),
            u32::try_from(source.lines().count())?
        );
    }
    Ok(())
}

#[rstest::rstest]
#[case("[[children]]\n", 1)]
#[case("----\ncode\n----\n", 2)]
#[case("====\ntext\n====\n", 2)]
#[case("|===\n|cell\n|===\n", 2)]
#[case("* Child\n[.unused]\n----\ncode\n----\n", 3)]
fn an_indented_run_keeps_the_whole_child_list(
    #[case] prefix: &str,
    #[case] block_count: usize,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("* One\n[.red]\n+\n  text\n{prefix}* First\n* Second\n\n* Returned");
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut blocks = parsed.document().blocks();
    let Some(BlockKind::UnorderedList(list)) = blocks.next().map(BlockRef::kind) else {
        return Err("missing outer list".into());
    };
    assert!(blocks.next().is_none(), "{source}");
    assert_eq!(list.items().count(), 2, "{source}");
    let outer = list.items().next().ok_or("missing first item")?;
    assert_eq!(outer.blocks().count(), block_count, "{source}");
    let Some(BlockKind::UnorderedList(child)) = outer.blocks().last().map(BlockRef::kind) else {
        return Err("missing child list".into());
    };
    assert_eq!(child.items().count(), 2, "{source}");
    Ok(())
}
