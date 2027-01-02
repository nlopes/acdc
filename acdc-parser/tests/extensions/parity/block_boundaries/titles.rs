use acdc_parser::{
    CompatibilityMode::{self, Asciidoctor, Draft},
    ast::{BlockKind, BlockRef, InlineKind, InlineRef, ListItemRef, StructuralRef},
};

use super::{TestResult, assert_streamed_parity, first_unordered_list};

#[rstest::rstest]
fn metadata_after_a_multiline_principal_starts_a_separate_paragraph(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = "* One\nsecond\n[#target.blue]\nMore\n[comment]\n.First\n.Second\n--\nifdef::missing[Private]\nVisible\n--";
    let parsed = assert_streamed_parity(source, mode)?;
    let item = first_unordered_list(&parsed)?
        .items()
        .next()
        .ok_or("missing item")?;
    let block = item.blocks().next().ok_or("missing paragraph")?;
    assert!(matches!(block.kind(), BlockKind::Paragraph(p) if p.source_text() == Some("More")));
    assert!(block.metadata().roles().contains("blue"));
    assert!(parsed.document().references().contains("target"));
    assert!(!parsed.preprocessed_source().contains("Private"));
    assert!(matches!(
        parsed.document().blocks().nth(1).map(BlockRef::kind),
        Some(BlockKind::DelimitedOpen(_))
    ));
    Ok(())
}

#[rstest::rstest]
fn a_title_after_multiline_item_text_requires_a_target(
    #[values("[verse]", "[quote]", "[.red]")] metadata: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let start = format!("* One\nsecond\n{metadata}\n.Title");
    for end in [
        "----\ncode\n----",
        "|===\n|One\n|===",
        "\nOutside",
        "* Next",
    ] {
        let source = format!("{start}\n{end}");
        let parsed = assert_streamed_parity(&source, mode)?;
        let list = first_unordered_list(&parsed)?;
        let item = list.items().next().ok_or("missing item")?;
        assert_eq!(item.blocks().count(), 0, "{source}");
        let text = item.principal().inlines().next().map(InlineRef::kind);
        assert!(
            matches!(text, Some(InlineKind::Plain(t)) if t.text() == "One\nsecond"),
            "{source}"
        );
    }
    for gap in ["", "+\n"] {
        let source = format!("{start}\n{gap}More");
        let parsed = assert_streamed_parity(&source, mode)?;
        let item = first_unordered_list(&parsed)?
            .items()
            .next()
            .ok_or("missing item")?;
        let block = item.blocks().next().ok_or("missing titled block")?;
        assert!(block.metadata().title().is_some(), "{source}");
        assert!(
            matches!(block.kind(), BlockKind::Paragraph(p) if p.source_text() == Some("More")),
            "{source}"
        );
    }
    Ok(())
}

#[rstest::rstest]
fn callout_titles_preserve_the_style_after_an_attachment(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for attached in ["Text", "----\nx\n----", "> Quote"] {
        let source = format!("<1> A\n+\n{attached}\n[comment]\n.Title\n+\nHidden\n\nOutside");
        let parsed = assert_streamed_parity(&source, mode)?;
        let Some(BlockKind::CalloutList(list)) =
            parsed.document().blocks().next().map(BlockRef::kind)
        else {
            return Err("missing callout".into());
        };
        let item = list.items().next().ok_or("missing callout")?;
        assert!(
            matches!(
                item.blocks().last().map(BlockRef::kind),
                Some(BlockKind::Comment(_))
            ),
            "{source}"
        );
        assert_eq!(parsed.document().blocks().count(), 2);
    }
    Ok(())
}

#[rstest::rstest]
fn a_title_after_a_listing_stays_on_the_attached_block(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for text in ["> Quote", "Text", "** Child"] {
        let source = format!("* A\n+\n----\nx\n----\n.Title\n{text}\n\nOutside");
        let parsed = assert_streamed_parity(&source, mode)?;
        let list = first_unordered_list(&parsed)?;
        let item = list.items().next().ok_or("missing item")?;
        let titled = item.blocks().nth(1).ok_or("missing titled block")?;
        assert!(titled.metadata().title().is_some(), "{source}");
        assert_eq!(parsed.document().blocks().count(), 2);
    }
    let source = "* A\n+\n----\nx\n----\n.Title\n* Next";
    let parsed = assert_streamed_parity(source, mode)?;
    let list = first_unordered_list(&parsed)?;
    assert_eq!(list.items().count(), 2);
    Ok(())
}

#[rstest::rstest]
fn a_title_in_the_child_principal_does_not_create_a_returned_plus(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = "* Parent\n** One\n.Title\n+\n\n[normal]\n* Two\n* Three";
    let parsed = assert_streamed_parity(source, mode)?;
    let list = first_unordered_list(&parsed)?;
    assert_eq!(list.items().count(), 3);
    assert_eq!(
        list.items()
            .next()
            .ok_or("missing parent")?
            .blocks()
            .count(),
        1
    );
    Ok(())
}

#[rstest::rstest]
fn a_title_returned_through_a_definition_requires_a_target(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = "* One\nTerm:: Value\n\n. Child\n[verse]\n.Title";
    let parsed = assert_streamed_parity(source, mode)?;
    let list = first_unordered_list(&parsed)?;
    assert_eq!(
        list.items().next().ok_or("missing item")?.blocks().count(),
        1
    );
    let with_body = format!("{source}\nMore");
    let parsed = assert_streamed_parity(&with_body, mode)?;
    let list = first_unordered_list(&parsed)?;
    let item = list.items().next().ok_or("missing item")?;
    let verse = item.blocks().nth(1).ok_or("missing verse")?;
    assert!(verse.metadata().title().is_some());
    Ok(())
}

#[rstest::rstest]
fn list_titles_do_not_cross_a_definition_or_a_detached_block(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = "Term::\n* One\n[normal]\n.Title\n* Two\n+\nThree";
    let parsed = assert_streamed_parity(source, mode)?;
    let second = parsed
        .document()
        .blocks()
        .nth(1)
        .ok_or("missing separate list")?;
    assert!(matches!(second.kind(), BlockKind::UnorderedList(_)));
    assert!(second.metadata().title().is_some());
    for tail in ["\nText", "[.r]\n----\ny\n----"] {
        let source = format!("* A\n+\n----\nx\n----\n.Title\n{tail}");
        let parsed = assert_streamed_parity(&source, mode)?;
        let outside = parsed
            .document()
            .blocks()
            .nth(1)
            .ok_or("missing separate block")?;
        assert!(outside.metadata().title().is_none(), "{source}");
        assert!(!outside.metadata().roles().contains("r"), "{source}");
    }
    Ok(())
}

#[rstest::rstest]
fn a_title_after_attached_text_belongs_to_the_next_list_block(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for prefix in ["", "[.red]\n"] {
        let source = format!("* First\n{prefix}+\nhello\n[.role]\n.Title\n+\n* Next");
        let parsed = assert_streamed_parity(&source, mode)?;
        let list = first_unordered_list(&parsed)?;
        assert_eq!(list.items().count(), 2, "{source}");
        assert!(
            list.items()
                .flat_map(ListItemRef::blocks)
                .all(|block| block.metadata().title().is_none())
        );
        let source = format!("* First\n{prefix}+\nhello\n[.role]\n.Title\nText");
        let parsed = assert_streamed_parity(&source, mode)?;
        assert_eq!(parsed.document().blocks().count(), 1, "{source}");
        let list = first_unordered_list(&parsed)?;
        let item = list.items().next().ok_or("missing first item")?;
        let block = item.blocks().last().ok_or("missing titled block")?;
        assert!(block.metadata().title().is_some(), "{source}");
        assert!(matches!(block.kind(), BlockKind::Paragraph(p) if p.source_text() == Some("Text")));
    }
    Ok(())
}

#[rstest::rstest]
fn list_metadata_before_a_heading_still_belongs_to_the_attachment(
    #[values(
        "[.red]\n+\nhello",
        "second",
        "+\nMore",
        "+\n> Quote",
        "+\n----\ncode\n----"
    )]
    before: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for text in [
        "== Heading\n\nBody",
        "text\n----\ncode\n----",
        "text\n++++\nraw\n++++",
    ] {
        let source = format!("* First\n{before}\n[#target.role]\n{text}");
        let parsed = assert_streamed_parity(&source, mode)?;
        let list = first_unordered_list(&parsed)?;
        let first = list.items().next().ok_or("missing item")?;
        let block = first
            .blocks()
            .last()
            .ok_or_else(|| format!("missing block in {source}"))?;
        let BlockKind::Paragraph(p) = block.kind() else {
            return Err(format!("missing attachment in {source}").into());
        };
        assert!(block.metadata().roles().contains("role"), "{source}");
        assert!(
            parsed.document().references().contains("target"),
            "{source}"
        );
        assert_eq!(p.source_text(), text.lines().next(), "{source}");
    }
    Ok(())
}

#[rstest::rstest]
fn a_blank_after_list_metadata_releases_the_next_heading(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = "* First\n+\nMore\n[[unused]]\n\n== Heading\n\nBody.";
    let parsed = assert_streamed_parity(source, mode)?;
    assert!(matches!(
        parsed.document().blocks().nth(1).map(BlockRef::kind),
        Some(BlockKind::Section(_))
    ));
    Ok(())
}

#[rstest::rstest]
fn a_title_in_a_verbatim_paragraph_keeps_comment_syntax_literal(
    #[values("[source]\n+", "[.red]\n+\n[verse]")] prefix: &str,
) -> TestResult {
    let source =
        format!("* First\n{prefix}\n.Title\n[comment]\n--\nifdef::missing[Private]\nVisible\n--");
    let parsed = assert_streamed_parity(&source, Asciidoctor)?;
    assert!(
        !parsed.preprocessed_source().contains("Private"),
        "{source}"
    );
    let list = first_unordered_list(&parsed)?;
    let item = list.items().next().ok_or("missing item")?;
    assert!(
        matches!(item.blocks().next().map(BlockRef::kind),
        Some(BlockKind::Paragraph(p)) if p.source_text() == Some(".Title\n[comment]\n--\nVisible\n--")),
        "{source}"
    );
    Ok(())
}

#[rstest::rstest]
fn a_title_before_indented_text_preserves_the_continuation(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for metadata in ["[.red]", "[comment]", "[quote]"] {
        let source = format!("* One\n{metadata}\n+\n.Title\n  text\n* Two");
        let parsed = assert_streamed_parity(&source, mode)?;
        let list = first_unordered_list(&parsed)?;
        assert_eq!(list.items().count(), 1, "{source}");
        let item = list.items().next().ok_or("missing item")?;
        let child = item.blocks().next().ok_or("missing attachment")?;
        assert_eq!(
            matches!(child.kind(), BlockKind::UnorderedList(_)),
            metadata == "[.red]",
            "{source}"
        );
    }
    Ok(())
}

#[rstest::rstest]
fn a_comment_between_title_groups_leaves_the_following_fence_separate(
    #[values("* One", "<1> One")] first: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for metadata in ["", "[comment]\n+\n// note\n"] {
        let source =
            format!("{first}\n+\nattached\n{metadata}+\n.Title\n+\n// note\n----\nx\n----");
        let parsed = assert_streamed_parity(&source, mode)?;
        assert_eq!(parsed.document().blocks().count(), 2, "{source}");
        assert!(!StructuralRef::Document(parsed.document()).descendants().any(|node| {
            matches!(node, StructuralRef::Block(block) if matches!(block.kind(), BlockKind::Paragraph(p) if p.source_text() == Some("+")))
        }), "{source}");
    }
    Ok(())
}

#[rstest::rstest]
fn a_title_line_after_initial_attributes_can_be_item_text(
    #[values("[.red]\n", "[.red]\n+\n")] prefix: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for tail in [
        "Text",
        "  Text",
        "> Quote",
        ". Child",
        "* Next",
        "+\nMore",
        "----\nx\n----",
        "\nOutside",
    ] {
        let source = format!("* First\n{prefix}.Title\n{tail}");
        let parsed = assert_streamed_parity(&source, mode)?;
        let list = first_unordered_list(&parsed)?;
        let item = list.items().next().ok_or("missing item")?;
        assert!(
            item.principal()
                .inlines()
                .any(|i| matches!(i.kind(), InlineKind::Plain(t) if t.text().contains(".Title"))),
            "{source}"
        );
        assert!(
            item.blocks()
                .all(|block| block.metadata().title().is_none()),
            "{source}"
        );
        if matches!(tail, "----\nx\n----" | "\nOutside") {
            assert_eq!(
                parsed.document().blocks().count(),
                if prefix.ends_with("+\n") { 1 } else { 2 },
                "{source}"
            );
        }
    }
    Ok(())
}

#[rstest::rstest]
fn a_title_inside_a_styled_first_paragraph_keeps_its_dot(
    #[values("", "+\n")] marker: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for tail in ["Text", "> Quote", "+\nMore", "----\nx\n----"] {
        let source = format!("* First\n[quote]\n[.red]\n{marker}.Title\n{tail}");
        let parsed = assert_streamed_parity(&source, mode)?;
        let list = first_unordered_list(&parsed)?;
        let item = list.items().next().ok_or("missing item")?;
        let block = item.blocks().next().ok_or("missing quote")?;
        assert_eq!(block.metadata().style(), Some("quote"), "{source}");
        assert!(block.metadata().roles().contains("red"));
        assert!(block.metadata().title().is_none());
        let BlockKind::Paragraph(p) = block.kind() else {
            return Err("missing paragraph".into());
        };
        let expected = if tail.starts_with(['+', '-']) {
            ".Title".to_owned()
        } else {
            format!(".Title\n{tail}")
        };
        assert_eq!(p.source_text(), Some(expected.as_str()), "{source}");
    }
    Ok(())
}

#[rstest::rstest]
fn a_title_in_an_initial_comment_does_not_expose_a_child_list(
    #[values("* Next", "** Child", ". Child", "Term:: Value")] child: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("<1> First\n[comment]\n+\n.Title\n{child}");
    let parsed = assert_streamed_parity(&source, mode)?;
    let Some(BlockKind::CalloutList(list)) = parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing callout list".into());
    };
    let item = list.items().next().ok_or("missing item")?;
    assert_eq!(parsed.document().blocks().count(), 1);
    assert_eq!(item.blocks().count(), 1);
    assert!(
        matches!(
            item.blocks().next().map(BlockRef::kind),
            Some(BlockKind::Comment(_))
        ),
        "{source}"
    );
    Ok(())
}

#[rstest::rstest]
fn a_title_after_an_active_continuation_belongs_to_the_block(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = "* First\n+\n[.red]\n.Title\nBody";
    let parsed = assert_streamed_parity(source, mode)?;
    let list = first_unordered_list(&parsed)?;
    let item = list.items().next().ok_or("missing item")?;
    let block = item.blocks().next().ok_or("missing paragraph")?;
    assert!(block.metadata().title().is_some());
    assert!(block.metadata().roles().contains("red"));
    assert!(matches!(block.kind(), BlockKind::Paragraph(p) if p.source_text() == Some("Body")));
    Ok(())
}

#[rstest::rstest]
fn a_line_comment_after_a_listing_keeps_the_following_title_with_the_child(
    #[values("", "\n")] gap: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("* First\n+\n----\nx\n----\n// note\n[.red]\n.Title\n{gap}. Child");
    let parsed = assert_streamed_parity(&source, mode)?;
    let list = first_unordered_list(&parsed)?;
    let item = list.items().next().ok_or("missing item")?;
    let child = item.blocks().last().ok_or("missing child")?;
    assert!(
        matches!(child.kind(), BlockKind::OrderedList(_)),
        "{source}"
    );
    assert!(child.metadata().title().is_some());
    assert!(child.metadata().roles().contains("red"));
    Ok(())
}
