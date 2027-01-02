use acdc_parser::{
    CompatibilityMode::{self, Asciidoctor, Draft},
    ast::{BlockKind, BlockRef, DescriptionListItemRef},
};

use super::{TestResult, assert_streamed_parity, first_unordered_list};

#[rstest::rstest]
fn paragraph_styles_take_precedence_over_quote_shorthand(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = include_str!("../../../../fixtures/tests/list_styled_quote_paragraphs.adoc");
    let parsed = assert_streamed_parity(source, mode)?;
    let mut blocks = parsed.document().blocks().map(BlockRef::kind);
    assert!(matches!(blocks.next(), Some(BlockKind::DescriptionList(_))));
    assert!(matches!(blocks.next(), Some(BlockKind::Comment(_))));
    let Some(BlockKind::UnorderedList(list)) = blocks.next() else {
        return Err("missing second list".into());
    };
    let item = list.items().next().ok_or("missing item")?;
    assert!(matches!(
        item.blocks().next().map(BlockRef::kind),
        Some(BlockKind::Comment(_))
    ));
    assert!(matches!(blocks.next(), Some(BlockKind::Admonition(_))));
    assert!(matches!(blocks.next(), Some(BlockKind::DelimitedQuote(_))));
    assert!(blocks.next().is_none());
    Ok(())
}

#[rstest::rstest]
fn a_quote_credit_requires_a_space_after_the_title_separator(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for prefix in [
        "\"Text\"",
        "> Text",
        "\"Text\"\n// note",
        "\"One\n\nTwo.\"\n// note",
    ] {
        let source = format!("{prefix}\n-- Doe,Jane, My Book");
        let parsed = assert_streamed_parity(&source, mode)?;
        let Some(BlockKind::DelimitedQuote(quote)) =
            parsed.document().blocks().next().map(BlockRef::kind)
        else {
            return Err("missing quote".into());
        };
        for (field, text) in [
            (quote.attribution(), "Doe,Jane"),
            (quote.citetitle(), "My Book"),
        ] {
            let span = field
                .ok_or("missing field")?
                .inlines()
                .next()
                .ok_or("missing inline")?
                .location();
            assert_eq!(
                source.get(span.absolute_start()..=span.absolute_end()),
                Some(text),
                "{source}"
            );
        }
    }
    Ok(())
}

#[rstest::rstest]
fn a_rejected_quote_ends_before_final_metadata(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let _parsed = assert_streamed_parity(
        include_str!("../../../../fixtures/tests/quote_credit_boundaries.adoc"),
        mode,
    )?;
    for tail in ["[.unused]", "--"] {
        let body = "\"Text\"\n-- Author\ncontinued";
        let source = format!("{body}\n{tail}");
        let parsed = assert_streamed_parity(&source, mode)?;
        let Some(BlockKind::Paragraph(p)) = parsed.document().blocks().next().map(BlockRef::kind)
        else {
            return Err("expected ordinary text".into());
        };
        assert_eq!(p.source_text(), Some(body));
    }
    Ok(())
}

#[rstest::rstest]
fn a_verbatim_definition_drops_unused_metadata_before_its_outer_marker() -> TestResult {
    let source = "* One\nTerm:: Value\n[verse]\n** Child\n[[unused]]\n* Two";
    let parsed = assert_streamed_parity(source, Asciidoctor)?;
    assert!(!parsed.document().references().contains("unused"));
    assert_eq!(first_unordered_list(&parsed)?.items().count(), 2);
    Ok(())
}

#[rstest::rstest]
fn a_styled_paragraph_after_an_indented_child_preserves_the_next_fence(
    #[values("verse", "NOTE")] style: &str,
) -> TestResult {
    let source =
        format!("* One\n+\n  indented\n[normal]\n* Next\n[{style}]\n-- A\n----\ncode\n----");
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let list = first_unordered_list(&parsed)?;
    let item = list.items().next().ok_or("missing parent")?;
    let Some(BlockKind::UnorderedList(sublist)) = item.blocks().nth(1).map(BlockRef::kind) else {
        return Err("missing child list".into());
    };
    assert_eq!(
        sublist
            .items()
            .next()
            .ok_or("missing child")?
            .blocks()
            .count(),
        1,
        "{source}"
    );
    assert!(
        matches!(
            item.blocks().nth(2).map(BlockRef::kind),
            Some(BlockKind::DelimitedListing(_))
        ),
        "{source}"
    );
    Ok(())
}

#[rstest::rstest]
fn a_verbatim_style_after_list_text_takes_precedence_over_a_heading(
    #[values(
        "second",
        "+\nMore",
        "+\n> Quote",
        "[quote]\n-- A",
        "+\n----\ncode\n----"
    )]
    before: &str,
    #[values("verse", "source")] style: &str,
    #[values("code", "\tText", "== Section")] text: &str,
) -> TestResult {
    let source = format!("* First\n{before}\n[{style}]\n{text}\n----\ncode\n----");
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let parent = first_unordered_list(&parsed)?
        .items()
        .next()
        .ok_or("missing item")?;
    assert!(
        matches!(parent.blocks().last().map(BlockRef::kind),
        Some(BlockKind::Paragraph(p)) if p.source_text() == Some(text)),
        "{source}"
    );
    assert!(
        matches!(
            parsed.document().blocks().nth(1).map(BlockRef::kind),
            Some(BlockKind::DelimitedListing(_))
        ),
        "{source}"
    );
    Ok(())
}

#[rstest::rstest]
fn a_multiline_principal_can_precede_a_verbatim_child_marker(
    #[values("verse", "source")] style: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("* First\nsecond\n[{style}]\n** Child");
    let parsed = assert_streamed_parity(&source, mode)?;
    let parent = first_unordered_list(&parsed)?
        .items()
        .next()
        .ok_or("missing item")?;
    let block = parent.blocks().next().ok_or("missing styled child")?;
    if mode == Asciidoctor {
        assert!(
            matches!(block.kind(), BlockKind::Paragraph(p) if p.source_text() == Some("** Child")),
            "{source}"
        );
    } else {
        assert!(
            matches!(block.kind(), BlockKind::UnorderedList(_)),
            "{source}"
        );
    }
    Ok(())
}

#[rstest::rstest]
fn a_quote_after_a_verbatim_paragraph_leaves_a_child_marker(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for (first, child) in [
        ("[source]\ncode\n+", true),
        ("[verse]\nline\n+", true),
        ("[literal]\n  text\n+", true),
        ("[source]\ncode\n\n+", false),
        ("[source]\ncode\n+\n", false),
        ("[source]\n----\ncode\n----\n+", false),
        ("[.red]\nText\n+", false),
    ] {
        for body in ["> Quote", "Text", "\"Text\"\n-- Author"] {
            let source = format!("* First\n+\n{first}\n{body}\nTerm:: Value");
            let parsed = assert_streamed_parity(&source, mode)?;
            let list = first_unordered_list(&parsed)?;
            let item = list.items().next().ok_or("missing item")?;
            assert_eq!(
                matches!(
                    item.blocks().last().map(BlockRef::kind),
                    Some(BlockKind::DescriptionList(_))
                ),
                child && mode == Asciidoctor,
                "{source}"
            );

            let source = format!("Term:: Value\n+\n{first}\n{body}\n* Child");
            let parsed = assert_streamed_parity(&source, mode)?;
            let Some(BlockKind::DescriptionList(terms)) =
                parsed.document().blocks().next().map(BlockRef::kind)
            else {
                return Err("missing description list".into());
            };
            let definition = terms
                .items()
                .next()
                .ok_or("missing term")?
                .definition()
                .ok_or("missing definition")?;
            assert_eq!(
                matches!(
                    definition.blocks().last().map(BlockRef::kind),
                    Some(BlockKind::UnorderedList(_))
                ),
                child && mode == Asciidoctor,
                "{source}"
            );
            assert_eq!(parsed.document().blocks().count(), 1, "{source}");
        }
    }
    Ok(())
}

#[rstest::rstest]
fn a_quote_returned_to_a_definition_keeps_the_next_plus_after_an_ordinary_child(
    #[values("* One", ". One", "<1> One")] child: &str,
    #[values("> Quote", "Text", "----\ncode\n----")] body: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("Term::\n{child}\n\n+\n{body}\n+\nMore");
    let parsed = assert_streamed_parity(&source, mode)?;
    let Some(BlockKind::DescriptionList(terms)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing definition list".into());
    };
    let definition = terms
        .items()
        .next()
        .ok_or("missing term")?
        .definition()
        .ok_or("missing definition")?;
    let mut blocks = definition.blocks().skip(1);
    let returned = blocks.next().ok_or("missing returned block")?;
    if body.starts_with('>') {
        assert!(
            matches!(returned.kind(), BlockKind::DelimitedQuote(_)),
            "{source}"
        );
    }
    let expected = if child.starts_with('<') {
        "More"
    } else {
        "+\nMore"
    };
    assert!(
        matches!(blocks.next().map(BlockRef::kind), Some(BlockKind::Paragraph(p)) if p.source_text() == Some(expected)),
        "{source}"
    );
    assert!(blocks.next().is_none());
    Ok(())
}

#[rstest::rstest]
fn a_quote_returned_to_a_definition_can_precede_a_second_list(
    #[values("", "// note\n")] comment: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("Term::\n* One\n\n+\n> Quote\n+\n\n{comment}* Second");
    let parsed = assert_streamed_parity(&source, mode)?;
    let Some(BlockKind::DescriptionList(terms)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing definition list".into());
    };
    let definition = terms
        .items()
        .next()
        .ok_or("missing term")?
        .definition()
        .ok_or("missing definition")?;
    let mut blocks = definition
        .blocks()
        .map(BlockRef::kind)
        .filter(|kind| !matches!(kind, BlockKind::Comment(_)));
    assert!(matches!(blocks.next(), Some(BlockKind::UnorderedList(_))));
    assert!(matches!(blocks.next(), Some(BlockKind::DelimitedQuote(_))));
    assert!(matches!(blocks.next(), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("+")));
    assert!(matches!(blocks.next(), Some(BlockKind::UnorderedList(_))));
    Ok(())
}

#[rstest::rstest]
fn a_quote_attached_to_the_definition_keeps_the_following_verbatim_marker(
    #[values("Term:: Value\n", "Term::\n* One\n\n", "Term::\n<1> One\n\n")] prefix: &str,
    #[values("verse", "source")] style: &str,
    #[values("", "\n")] gap: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("{prefix}+\n> Quote\n[{style}]\n{gap}* Text");
    let parsed = assert_streamed_parity(&source, mode)?;
    let Some(BlockKind::DescriptionList(terms)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing definition list".into());
    };
    let definition = terms
        .items()
        .next()
        .ok_or("missing term")?
        .definition()
        .ok_or("missing definition")?;
    let last = definition.blocks().last().ok_or("missing styled block")?;
    if mode == Asciidoctor {
        assert!(
            matches!(last.kind(), BlockKind::Paragraph(p) if p.source_text() == Some("* Text")),
            "{source}"
        );
    } else {
        assert!(
            matches!(last.kind(), BlockKind::UnorderedList(_)),
            "{source}"
        );
    }
    Ok(())
}

#[rstest::rstest]
fn a_verbatim_definition_leaves_metadata_on_the_following_fence(
    #[values(
        "Term:: Value\n",
        "Term:: Value\n+\n",
        "Term::\n* One\n+\n",
        "Term::\n+\n> Quote\n\n"
    )]
    prefix: &str,
    #[values("verse", "source")] style: &str,
) -> TestResult {
    let source =
        format!("{prefix}[{style}]\n* Text\n[comment]\n--\nifdef::missing[Private]\nHidden\n--");
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    let block = parsed
        .document()
        .blocks()
        .nth(1)
        .ok_or("missing detached comment")?;
    assert!(
        matches!(block.kind(), BlockKind::DelimitedComment(_)),
        "{source}"
    );
    assert!(parsed.preprocessed_source().contains("Private"), "{source}");
    Ok(())
}

#[rstest::rstest]
fn a_blank_after_a_definition_style_still_allows_a_verbatim_marker(
    #[values("verse", "source")] style: &str,
    #[values("\n", "\n\n")] gap: &str,
) -> TestResult {
    let source = format!(
        "Term::\n[{style}]\n{gap}* Text\n[comment]\n--\nifdef::missing[Private]\nHidden\n--"
    );
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    assert!(
        matches!(
            parsed.document().blocks().nth(1).map(BlockRef::kind),
            Some(BlockKind::DelimitedComment(_))
        ),
        "{source}"
    );
    assert!(parsed.preprocessed_source().contains("Private"), "{source}");
    Ok(())
}

#[rstest::rstest]
fn a_verbatim_list_paragraph_keeps_comment_attributes_literal(
    #[values("verse", "source")] style: &str,
) -> TestResult {
    let source =
        format!("* One\n+\n[{style}]\nText\n[comment]\n--\nifdef::missing[Private]\nVisible\n--");
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    assert!(
        matches!(
            parsed.document().blocks().nth(1).map(BlockRef::kind),
            Some(BlockKind::DelimitedOpen(_))
        ),
        "{source}"
    );
    assert!(
        !parsed.preprocessed_source().contains("Private"),
        "{source}"
    );
    Ok(())
}

#[rstest::rstest]
fn metadata_gaps_do_not_reopen_a_definition_in_verbatim_text(
    #[values(
        "Term:: One\n[source]\n\n\nTerm::",
        "Text\n\n+\n[source]\n\nTerm:: Text",
        "Term::\n[verse]\n.Title\n* Next\nTerm::\n* Next"
    )]
    prefix: &str,
) -> TestResult {
    let source = format!("{prefix}\n[comment]\n--\nifdef::missing[Private]\nVisible\n--");
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    assert!(
        !parsed.preprocessed_source().contains("Private"),
        "{source}"
    );
    Ok(())
}

#[rstest::rstest]
fn a_detached_verbatim_paragraph_keeps_comment_attributes_literal(
    #[values("Term:: Value", "Term::\n* One")] prefix: &str,
    #[values("verse", "source")] style: &str,
) -> TestResult {
    for text in ["+", "Text", "Term:: Next"] {
        let source = format!(
            "{prefix}\n[{style}]\n{text}\n[comment]\n--\nifdef::missing[Private]\nVisible\n--"
        );
        let parsed = assert_streamed_parity(&source, Asciidoctor)?;
        assert!(
            !parsed.preprocessed_source().contains("Private"),
            "{source}"
        );
        assert!(
            matches!(parsed.document().blocks().nth(1).map(BlockRef::kind),
            Some(BlockKind::Paragraph(p)) if p.source_text().is_some_and(|s| s.contains("[comment]") && s.contains("Visible"))),
            "{source}"
        );
    }
    Ok(())
}

#[rstest::rstest]
fn attributes_after_verbatim_definition_text_belong_to_the_next_block(
    #[values("Term:: Value\n", "Term::\n+\n> Quote\n\n")] prefix: &str,
    #[values("verse", "source")] style: &str,
) -> TestResult {
    let start = format!("{prefix}[{style}]\n* Text");
    for next in ["Text", "Term:: Two", "  Indented", "+\nText"] {
        let source = format!("{start}\n[#target.blue]\n{next}");
        let parsed = assert_streamed_parity(&source, Asciidoctor)?;
        let block = parsed
            .document()
            .blocks()
            .nth(1)
            .ok_or("missing detached block")?;
        assert!(block.metadata().roles().contains("blue"), "{source}");
        assert!(
            parsed.document().references().contains("target"),
            "{source}"
        );
    }
    let source = format!("{start}\n[comment]\nHidden");
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    assert!(
        matches!(
            parsed.document().blocks().nth(1).map(BlockRef::kind),
            Some(BlockKind::Comment(_))
        ),
        "{source}"
    );
    for child in ["* Child", ". Child", "<1> Child", "Sub::: Child"] {
        let text = format!("* Text\n[.red]\n[.blue]\n{child}");
        let source = format!("{prefix}[{style}]\n{text}");
        let parsed = assert_streamed_parity(&source, Asciidoctor)?;
        let Some(BlockKind::DescriptionList(terms)) =
            parsed.document().blocks().next().map(BlockRef::kind)
        else {
            return Err("missing definition list".into());
        };
        let last = terms
            .items()
            .next()
            .and_then(DescriptionListItemRef::definition)
            .and_then(|definition| definition.blocks().last())
            .ok_or("missing verbatim paragraph")?;
        assert!(
            matches!(last.kind(), BlockKind::Paragraph(p) if p.source_text() == Some(text.as_str())),
            "{source}"
        );
    }
    Ok(())
}

#[rstest::rstest]
fn a_blank_before_verse_after_a_quote_stays_in_the_definition(
    #[values("Term::", "Term::\n* One")] prefix: &str,
    #[values("[verse]", "[normal]\n[verse]")] style: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("{prefix}\n+\n> Quote\n\tText\n\n{style}\n* Two\n* Three");
    let parsed = assert_streamed_parity(&source, mode)?;
    let Some(BlockKind::DescriptionList(terms)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing definition list".into());
    };
    let definition = terms
        .items()
        .next()
        .ok_or("missing term")?
        .definition()
        .ok_or("missing definition")?;
    let last = definition.blocks().last().ok_or("missing paragraph")?;
    if mode == Asciidoctor {
        assert!(
            matches!(last.kind(), BlockKind::Paragraph(p) if p.source_text() == Some("* Two\n* Three")),
            "{source}"
        );
    } else {
        assert!(
            matches!(last.kind(), BlockKind::UnorderedList(_)),
            "{source}"
        );
    }
    Ok(())
}

#[rstest::rstest]
fn a_final_plus_after_a_quote_needs_a_target(
    #[values("Term:: Value", "Term::\n* One\n")] prefix: &str,
    #[values("", "\n", "\n[.unused]")] suffix: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("{prefix}\n+\n> Quote\n+{suffix}");
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut blocks = parsed.document().blocks();
    let Some(BlockKind::DescriptionList(terms)) = blocks.next().map(BlockRef::kind) else {
        return Err("missing definition list".into());
    };
    assert!(blocks.next().is_none(), "{source}");
    let definition = terms
        .items()
        .next()
        .ok_or("missing term")?
        .definition()
        .ok_or("missing definition")?;
    let last = definition.blocks().last().ok_or("missing quote")?;
    if prefix.ends_with('\n') && suffix.contains('[') {
        assert!(
            matches!(last.kind(), BlockKind::Paragraph(p) if p.source_text() == Some("+")),
            "{source}"
        );
    } else {
        assert!(
            matches!(last.kind(), BlockKind::DelimitedQuote(_)),
            "{source}"
        );
    }
    Ok(())
}

#[rstest::rstest]
fn a_quote_inside_a_definition_preserves_the_next_paragraph_style(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for style in ["source", "verse"] {
        for gap in ["", "\n"] {
            let source = format!("Term::\n* First\n+\n> Quote\n[{style}]\n{gap}** Child");
            let parsed = assert_streamed_parity(&source, mode)?;
            let Some(BlockKind::DescriptionList(terms)) =
                parsed.document().blocks().next().map(BlockRef::kind)
            else {
                return Err("missing definition list".into());
            };
            let definition = terms
                .items()
                .next()
                .ok_or("missing term")?
                .definition()
                .ok_or("missing definition")?;
            let Some(BlockKind::UnorderedList(list)) =
                definition.blocks().next().map(BlockRef::kind)
            else {
                return Err("missing child list".into());
            };
            let last = list
                .items()
                .next()
                .ok_or("missing item")?
                .blocks()
                .last()
                .ok_or("missing attachment")?;
            if mode == Asciidoctor {
                assert!(
                    matches!(last.kind(), BlockKind::Paragraph(p) if p.source_text() == Some("** Child")),
                    "{source}"
                );
            } else {
                assert!(
                    matches!(last.kind(), BlockKind::UnorderedList(_)),
                    "{source}"
                );
            }
        }
    }
    let source = "Term::\n* First\n+\n> Quote\n[source]\n\n<1> Next";
    let parsed = assert_streamed_parity(source, mode)?;
    assert!(matches!(
        parsed.document().blocks().nth(1).map(BlockRef::kind),
        Some(BlockKind::CalloutList(_))
    ));
    Ok(())
}

#[rstest::rstest]
fn returned_quotes_stop_at_a_new_child_in_asciidoctor_mode(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for text in [
        "> Quote",
        "Text",
        "\"Text\"\n-- Author",
        "\n> Quote",
        "\nText",
    ] {
        let source = format!("* A\nTerm:: Value\n[.red]\n+\n[.blue]\n{text}\n** Child\n* Next");
        let parsed = assert_streamed_parity(&source, mode)?;
        let list = first_unordered_list(&parsed)?;
        let item = list.items().next().ok_or("missing item")?;
        let mut blocks = item.blocks().skip(2);
        assert!(
            blocks
                .next()
                .ok_or("missing text")?
                .metadata()
                .roles()
                .contains("blue")
        );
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
fn a_quote_after_a_multiline_callout_keeps_its_child_list(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for line in ["continued", "-- Author", "-word", ".Title"] {
        let source = format!("<1> First\n{line}\n[.red]\n> Quote\n1. Child");
        let parsed = assert_streamed_parity(&source, mode)?;
        assert_eq!(parsed.document().blocks().count(), 1, "{source}");
        let Some(BlockKind::CalloutList(list)) =
            parsed.document().blocks().next().map(BlockRef::kind)
        else {
            return Err("missing callouts".into());
        };
        let item = list.items().next().ok_or("missing callout")?;
        let mut blocks = item.blocks();
        let quote = blocks.next().ok_or("missing quote")?;
        assert!(
            matches!(quote.kind(), BlockKind::DelimitedQuote(_)),
            "{source}"
        );
        assert!(quote.metadata().roles().contains("red"), "{source}");
        assert!(quote.metadata().title().is_none(), "{source}");
        assert_eq!(
            matches!(
                blocks.next().map(BlockRef::kind),
                Some(BlockKind::OrderedList(_))
            ),
            mode == Asciidoctor,
            "{source}"
        );
    }
    Ok(())
}

#[rstest::rstest]
fn quote_syntax_after_callout_attributes_stays_in_the_principal(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for body in [
        "> Quote",
        "\"Text\"\n-- Author",
        "\"Text\"\n// note\n-- Author",
        "  indented",
    ] {
        let source = format!("<1> One\n[.red]\n{body}\n<2> Next");
        let parsed = assert_streamed_parity(&source, mode)?;
        let Some(BlockKind::CalloutList(list)) =
            parsed.document().blocks().next().map(BlockRef::kind)
        else {
            return Err("missing callouts".into());
        };
        assert_eq!(list.items().count(), 2, "{source}");
        let first = list.items().next().ok_or("missing callout")?;
        assert!(first.blocks().next().is_none(), "{source}");
        assert_eq!(
            first.location().end().line(),
            u32::try_from(source.lines().count())? - 1
        );
    }
    Ok(())
}

#[rstest::rstest]
fn metadata_before_a_quote_can_leave_a_marker_for_a_child_list(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for (prefix, has_child) in [
        ("+\n[.blue]", false),
        ("+\n\n[.blue]", false),
        ("+\n// note\n[.blue]", false),
        ("+\nMore\n[.blue]", true),
        ("+\nMore\n[.blue]\n+", true),
        ("+\n  literal\n[[id]]", true),
        ("Term:: Value\n[.blue]", true),
    ] {
        for body in ["Text", "> Quote", "\"Text\"\n-- Author"] {
            let source = format!("* First\n{prefix}\n{body}\n. Child");
            let parsed = assert_streamed_parity(&source, mode)?;
            let Some(BlockKind::UnorderedList(list)) =
                parsed.document().blocks().next().map(BlockRef::kind)
            else {
                return Err("missing outer list".into());
            };
            let first = list.items().next().ok_or("missing item")?;
            let last = first.blocks().last().ok_or("missing attachment")?;
            assert_eq!(
                matches!(last.kind(), BlockKind::OrderedList(_)),
                has_child && mode == Asciidoctor,
                "{source}"
            );
        }
    }
    Ok(())
}

#[rstest::rstest]
fn a_comment_after_a_quote_only_separates_lists_after_a_blank(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for quote in ["> Body", "\"Body\""] {
        for (gap, lists) in [("// note\n", 1), ("\n// note", 2)] {
            let source = format!("* First\n+\n{quote}\n-- Writer\n{gap}\n* Second");
            let parsed = assert_streamed_parity(&source, mode)?;
            assert_eq!(
                parsed
                    .document()
                    .blocks()
                    .filter(|block| matches!(block.kind(), BlockKind::UnorderedList(_)))
                    .count(),
                lists,
                "{source}"
            );
        }
    }
    Ok(())
}
