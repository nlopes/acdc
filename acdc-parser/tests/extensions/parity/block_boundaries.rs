use acdc_parser::{
    CompatibilityMode::{self, Asciidoctor, Draft},
    ParseResult, WarningKind,
    ast::{BlockKind, BlockRef, ElementIdRef, InlineKind, InlineRef, TableCellRef, TableRowRef},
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
fn a_run_of_attributes_and_comments_can_continue_the_principal(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!(
        "* First\n{}More text.",
        "[.style]\n// comment\n".repeat(128)
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let Some(BlockKind::UnorderedList(list)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing list".into());
    };
    let item = list.items().next().ok_or("first item")?;
    let expected = format!("First\n{}More text.", "[.style]\n".repeat(128));
    let text = item.principal().inlines().next().map(InlineRef::kind);
    assert!(matches!(text, Some(InlineKind::Plain(t)) if t.text() == expected));
    Ok(())
}

#[rstest::rstest]
fn principal_attribute_runs_stop_before_nested_list_metadata(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = "* First\n[.style]\n// comment\n[[child]]\n// note\n** Nested";
    let parsed = assert_streamed_parity(source, mode)?;
    let Some(BlockKind::UnorderedList(list)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing list".into());
    };
    let item = list.items().next().ok_or("first item")?;
    let child = item.blocks().next().ok_or("missing nested list")?;
    assert_eq!(
        child.metadata().id().map(ElementIdRef::as_str),
        Some("child")
    );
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
#[case::markdown("> Hello", "Hello\n:kind: source")]
#[case::continued("> Hello\n// Hidden\nNext", "Hello\nNext\n:kind: source")]
#[case::middle_attribution("> Hello\n> -- Author", "Hello\n-- Author\n:kind: source")]
#[case::shorthand("\"Hello\"\n-- Author", "\"Hello\"\n-- Author\n:kind: source")]
fn an_entry_in_a_quote_paragraph_stays_text(
    #[case] prefix: &str,
    #[case] expected: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!(
        "{prefix}\n:kind: source\n\n[{{kind}}]\n--\nA.\n// Hidden\nB.\n--\n\nifdef::kind[Unexpected]"
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut blocks = parsed.document().blocks().map(BlockRef::kind);
    let paragraph = match blocks.next() {
        Some(BlockKind::DelimitedQuote(quote)) if prefix.starts_with('>') => {
            let Some(BlockKind::Paragraph(p)) = quote.blocks().next().map(BlockRef::kind) else {
                return Err("missing quoted paragraph".into());
            };
            assert!(quote.attribution().is_none());
            p
        }
        Some(BlockKind::Paragraph(p)) if prefix.starts_with('"') => p,
        _ => return Err("wrong quote form".into()),
    };
    assert_eq!(paragraph.source_text(), Some(expected));
    let end = paragraph.location().absolute_end();
    assert_eq!(
        source.get(..=end),
        Some(format!("{prefix}\n:kind: source").as_str())
    );
    let (Some(BlockKind::DelimitedOpen(open)), None) = (blocks.next(), blocks.next()) else {
        return Err("expected only an ordinary open block after the paragraph".into());
    };
    assert_eq!(open.metadata().style(), Some("{kind}"));
    let Some(BlockKind::Paragraph(body)) = open.blocks().next().map(BlockRef::kind) else {
        return Err("missing open block paragraph".into());
    };
    assert_eq!(body.source_text(), Some("A.\nB."));
    assert!(!parsed.preprocessed_source().contains("Unexpected"));
    Ok(())
}

#[rstest::rstest]
#[case("> Hello\nlazy text\n>\n> -- Bob", &["Hello\nlazy text"], Some("Bob"))]
#[case("> Hello\n> lazy text\n> \n> -- Éva", &["Hello\nlazy text"], Some("Éva"))]
#[case("> Hello\n>\n> Next\n>\n>\n> -- Bob", &["Hello", "Next"], Some("Bob"))]
#[case("> Hello\n>", &["Hello"], None)]
#[case("> Hello\n> -- Bob\n>", &["Hello\n-- Bob"], None)]
fn trailing_blank_quote_lines_preserve_the_body(
    #[case] source: &str,
    #[case] expected: &[&str],
    #[case] attribution: Option<&str>,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let parsed = assert_streamed_parity(source, mode)?;
    assert_eq!(parsed.warnings(), []);
    let mut blocks = parsed.document().blocks().map(BlockRef::kind);
    let (Some(BlockKind::DelimitedQuote(quote)), None) = (blocks.next(), blocks.next()) else {
        return Err("expected one quote".into());
    };
    let mut body = quote.blocks().map(BlockRef::kind);
    for &text in expected {
        let Some(BlockKind::Paragraph(p)) = body.next() else {
            return Err("missing quoted paragraph".into());
        };
        assert_eq!(p.source_text(), Some(text));
    }
    assert!(body.next().is_none());
    if let Some(expected) = attribution {
        let author = quote.attribution().ok_or("missing attribution")?;
        let name = author.inlines().next().ok_or("missing author")?;
        assert!(matches!(name.kind(), InlineKind::Plain(t) if t.text() == expected));
        let span = name.location();
        assert_eq!(
            parsed
                .preprocessed_source()
                .get(span.absolute_start()..=span.absolute_end()),
            Some(expected)
        );
    } else {
        assert!(quote.attribution().is_none());
    }
    Ok(())
}

#[rstest::rstest]
#[case("> quote", "quote")]
#[case("> quote\n> -- Bob", "quote")]
#[case("> quote\n// ignored", "quote")]
#[case("\"quote\"\n-- Bob\n// ignored", "quote")]
#[case("> quote\n* Two", "quote\n* Two")]
fn a_quote_leaves_the_next_continuation_in_the_list(
    #[case] source: &str,
    #[case] draft_body: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("* One\n+\n{source}\n+\nMore");
    let parsed = assert_streamed_parity(&source, mode)?;
    assert_eq!(parsed.warnings(), []);
    let mut blocks = parsed.document().blocks().map(BlockRef::kind);
    let (Some(BlockKind::UnorderedList(list)), None) = (blocks.next(), blocks.next()) else {
        return Err("expected one list".into());
    };
    let first = list.items().next().ok_or("missing first item")?;
    let Some(BlockKind::DelimitedQuote(quote)) = first.blocks().next().map(BlockRef::kind) else {
        return Err("missing attached quote".into());
    };
    let Some(BlockKind::Paragraph(body)) = quote.blocks().next().map(BlockRef::kind) else {
        return Err("missing quote body".into());
    };
    let expected = if mode == Draft { draft_body } else { "quote" };
    assert_eq!(body.source_text(), Some(expected));
    let has_sibling = mode == Asciidoctor && source.contains("* Two");
    assert_eq!(list.items().count(), if has_sibling { 2 } else { 1 });
    let last = list.items().last().ok_or("missing last item")?;
    let Some(BlockKind::Paragraph(more)) = last.blocks().last().map(BlockRef::kind) else {
        return Err("missing second attachment".into());
    };
    assert_eq!(more.source_text(), Some("More"));
    Ok(())
}

#[rstest::rstest]
fn a_blank_after_an_attached_quote_returns_to_the_parent_item(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = "* First\n** Child\n+\n> quote\n\n+\nMore";
    let parsed = assert_streamed_parity(source, mode)?;
    let Some(BlockKind::UnorderedList(list)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing list".into());
    };
    let first = list.items().next().ok_or("missing parent")?;
    let Some(BlockKind::Paragraph(more)) = first.blocks().nth(1).map(BlockRef::kind) else {
        return Err("missing parent attachment".into());
    };
    assert_eq!(more.source_text(), Some("More"));
    Ok(())
}

#[rstest::rstest]
#[case("\"Hello\"\n-- Alice")]
#[case("> Hello\n> -- Alice")]
fn a_quote_ends_before_final_metadata_or_an_open_block(
    #[case] quote: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for tail in ["[.note]", "--"] {
        let source = format!("{quote}\n{tail}");
        let parsed = assert_streamed_parity(&source, mode)?;
        let mut blocks = parsed.document().blocks().map(BlockRef::kind);
        let Some(BlockKind::DelimitedQuote(quoted)) = blocks.next() else {
            return Err("missing quote".into());
        };
        assert!(quoted.attribution().is_some());
        if tail == "--" {
            assert!(matches!(blocks.next(), Some(BlockKind::DelimitedOpen(_))));
            assert!(parsed.warnings().iter().any(|w| matches!(
                &w.kind,
                WarningKind::UnterminatedDelimitedBlock { kind: "open", delimiter } if delimiter == "--"
            )));
        } else {
            assert_eq!(parsed.warnings(), []);
        }
        assert!(blocks.next().is_none());
    }
    Ok(())
}

#[rstest::rstest]
fn shorthand_credits_still_close_a_multi_paragraph_quote(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = "\"First.\n\nSecond.\"\n-- Author\n\n:kind: source\n\n[{kind}]\n--\nBody\n--";
    let parsed = assert_streamed_parity(source, mode)?;
    let mut blocks = parsed.document().blocks().map(BlockRef::kind);
    let Some(BlockKind::DelimitedQuote(quote)) = blocks.next() else {
        return Err("missing quoted paragraphs".into());
    };
    assert!(quote.attribution().is_some());
    assert_eq!(quote.blocks().count(), 2);
    assert!(matches!(
        blocks.last(),
        Some(BlockKind::DelimitedListing(_))
    ));
    Ok(())
}

#[rstest::rstest]
#[case("> Hello\n:kind: source")]
#[case("\"Hello\"\n-- Author")]
fn an_attached_quote_follows_the_modes_list_interruption_rule(
    #[case] quote: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("* First\n+\n{quote}\n* Second");
    let parsed = assert_streamed_parity(&source, mode)?;
    let Some(BlockKind::UnorderedList(list)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing list".into());
    };
    let first = list.items().next().ok_or("first item")?;
    let attached = first.blocks().next().ok_or("missing attachment")?;
    if mode == Draft {
        assert_eq!(list.items().count(), 1);
        let paragraph = if let BlockKind::DelimitedQuote(quoted) = attached.kind() {
            quoted.blocks().next().ok_or("quote body")?
        } else {
            attached
        };
        let BlockKind::Paragraph(p) = paragraph.kind() else {
            return Err("expected attached paragraph".into());
        };
        assert_eq!(
            p.source_text(),
            Some(format!("{}\n* Second", quote.trim_start_matches("> ")).as_str())
        );
    } else {
        assert!(matches!(attached.kind(), BlockKind::DelimitedQuote(_)));
        assert_eq!(list.items().count(), 2);
    }
    Ok(())
}

#[test]
fn tilde_blocks_end_unfinished_verse_but_do_not_override_setext() -> TestResult {
    let source = "~~~~\n[verse]\n____\nA.\n~~~~\n\nAfter\n// Hidden\nEnd";
    for mode in [Asciidoctor, Draft] {
        let parsed = assert_streamed_parity(source, mode)?;
        let mut blocks = parsed.document().blocks().map(BlockRef::kind);
        let (Some(BlockKind::DelimitedOpen(open)), Some(BlockKind::Paragraph(after))) =
            (blocks.next(), blocks.next())
        else {
            return Err("expected an open block and a paragraph".into());
        };
        assert_eq!(open.location().end().line(), 5);
        let Some(BlockKind::DelimitedVerse(verse)) = open.blocks().next().map(BlockRef::kind)
        else {
            return Err("missing verse".into());
        };
        assert_eq!(verse.location().end().line(), 4);
        assert_eq!(after.source_text(), Some("After\nEnd"));
    }
    let heading = assert_streamed_parity("Title\n~~~~~\n\nBody.", Asciidoctor)?;
    assert!(
        matches!(heading.document().blocks().next().map(BlockRef::kind), Some(BlockKind::Section(section)) if section.level() == 2)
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

fn first_cell(parsed: &ParseResult) -> Result<TableCellRef<'_>, Box<dyn std::error::Error>> {
    let Some(BlockKind::DelimitedTable(table)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("expected table".into());
    };
    table
        .rows()
        .next()
        .ok_or("row")?
        .cells()
        .next()
        .ok_or_else(|| "cell".into())
}

#[rstest::rstest]
#[case("//-")]
#[case("// ignored")]
#[case("ifndef::missing[//-]")]
#[case("// ignored | not a cell")]
fn a_standalone_cell_comment_does_not_separate_lists(
    #[case] comment: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("[cols=\"a\"]\n|===\n|* One\n* Two\n\n{comment}\n\n. Three\n|===");
    let parsed = assert_streamed_parity(&source, mode)?;
    let cell = first_cell(&parsed)?;
    let Some(BlockKind::UnorderedList(list)) = cell.blocks().next().map(BlockRef::kind) else {
        return Err("missing unordered list".into());
    };
    let parent = list.items().nth(1).ok_or("second item")?;
    let Some(BlockKind::OrderedList(child)) = parent.blocks().next().map(BlockRef::kind) else {
        return Err("missing nested ordered list".into());
    };
    assert_eq!(cell.blocks().count(), 1);
    assert_eq!(parent.location().start().line(), 4);
    assert_eq!(parent.location().end().line(), 8);
    assert_eq!(child.location().start().line(), 8);
    assert_eq!(
        source.get(child.location().absolute_start()..=child.location().absolute_end()),
        Some(". Three")
    );
    let expanded = source.replace("ifndef::missing[//-]", "//-");
    if mode == Draft {
        assert_eq!(parsed.preprocessed_source(), expanded);
    } else {
        assert!(!parsed.preprocessed_source().contains("//"));
    }
    Ok(())
}

#[rstest::rstest]
fn table_comments_exposed_by_removing_quote_markers_are_filtered(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = "> |===\n|content\n> // bogus | wrong\n> |===";
    let parsed = assert_streamed_parity(source, mode)?;
    let Some(BlockKind::DelimitedQuote(quote)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing quote".into());
    };
    let Some(BlockKind::DelimitedTable(table)) = quote.blocks().next().map(BlockRef::kind) else {
        return Err("missing quoted table".into());
    };
    let mut cells = table.rows().flat_map(TableRowRef::cells);
    let cell = cells.next().ok_or("missing cell")?;
    assert!(cells.next().is_none());
    let span = cell.blocks().next().ok_or("missing paragraph")?.location();
    assert_eq!(
        source.get(span.absolute_start()..=span.absolute_end()),
        Some("content")
    );
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case("|===\n|a\\|b\n// skip\nÄ\n|===", 4, 1)]
#[case("|===\n|a\\|b\\|c\n// first\n// second\nÄ\n|===", 5, 1)]
#[case("> |===\n|a\\|b\n> // skip\n> Ä\n> |===", 4, 3)]
#[case("|===\n|a\\|b\n// skip\nx\\|y\n// skip\nÄ\n|===", 6, 1)]
#[case("|===\n|a\\|b\n// skip\n\\|Ä\n|===", 4, 3)]
fn table_cell_offsets_include_escapes_and_omitted_comments(
    #[case] source: &str,
    #[case] end_line: u32,
    #[case] end_column: u32,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let parsed = assert_streamed_parity(source, mode)?;
    let cell = if let Some(BlockKind::DelimitedQuote(quote)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    {
        let Some(BlockKind::DelimitedTable(table)) = quote.blocks().next().map(BlockRef::kind)
        else {
            return Err("missing quoted table".into());
        };
        table
            .rows()
            .next()
            .ok_or("row")?
            .cells()
            .next()
            .ok_or("cell")?
    } else {
        first_cell(&parsed)?
    };
    let Some(BlockKind::Paragraph(body)) = cell.blocks().next().map(BlockRef::kind) else {
        return Err("missing paragraph".into());
    };
    let inline = body.content().inlines().last().ok_or("text")?;
    for span in [body.location(), inline.location()] {
        assert_eq!(span.end().line(), end_line);
        assert_eq!(span.end().column(), end_column);
        assert_eq!(span.absolute_end(), source.find('Ä').ok_or("end")?);
    }
    Ok(())
}

#[rstest::rstest]
fn table_comments_preserve_later_cell_and_paragraph_spans(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = "[cols=\"1,1\"]\n|===\n// ignored |\n|First\n\n// one\n// two\nLast\n|Other\n|===";
    let parsed = assert_streamed_parity(source, mode)?;
    let Some(BlockKind::DelimitedTable(table)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("expected table".into());
    };
    assert_eq!(table.rows().count(), 1);
    let mut cells = table.rows().next().ok_or("missing row")?.cells();
    let first = cells.next().ok_or("first cell")?;
    let second = cells.next().ok_or("second cell")?;
    assert_eq!(first.blocks().count(), 2);
    for (block, text, line) in [
        (first.blocks().next(), "First", 4),
        (first.blocks().nth(1), "Last", 8),
        (second.blocks().next(), "Other", 9),
    ] {
        let Some(BlockKind::Paragraph(body)) = block.map(BlockRef::kind) else {
            return Err("expected cell paragraph".into());
        };
        let span = body.location();
        assert_eq!(span.start().line(), line);
        assert_eq!(
            source.get(span.absolute_start()..=span.absolute_end()),
            Some(text)
        );
        let inline = body.content().inlines().next().ok_or("missing text")?;
        assert!(matches!(inline.kind(), InlineKind::Plain(t) if t.text() == text));
    }
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn a_table_fence_inside_verse_keeps_the_comment(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = "[verse]\n____\n|===\nFirst\n// Visible\n|===\n____";
    let parsed = assert_streamed_parity(source, mode)?;
    let Some(BlockKind::DelimitedVerse(verse)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("expected verse".into());
    };
    let body = "|===\nFirst\n// Visible\n|===\n";
    assert_eq!(verse.source_text(), Some(body));
    let text = verse
        .content()
        .inlines()
        .next()
        .ok_or("missing verse text")?;
    assert!(matches!(text.kind(), InlineKind::Plain(t) if t.text().trim_end() == body.trim_end()));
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

#[rstest::rstest]
fn trimmed_quote_credits_keep_their_source_positions(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for prefix in ["> Hello\n", "> Hello\n> ", "\"Hello\"\n"] {
        let source = format!("{prefix}--   *Ánna*,   _Book_");
        let parsed = assert_streamed_parity(&source, mode)?;
        let Some(BlockKind::DelimitedQuote(quote)) =
            parsed.document().blocks().next().map(BlockRef::kind)
        else {
            return Err("missing quote".into());
        };
        for (content, text) in [
            (quote.attribution(), "*Ánna*"),
            (quote.citetitle(), "_Book_"),
        ] {
            let span = content
                .ok_or("credit")?
                .inlines()
                .next()
                .ok_or("span")?
                .location();
            assert_eq!(
                source.get(span.absolute_start()..=span.absolute_end()),
                Some(text)
            );
        }
    }
    Ok(())
}

#[rstest::rstest]
fn multiline_csv_positions_include_doubled_quotes_and_comments(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = include_str!("../../../fixtures/tests/table_quoted_field_comments.adoc");
    let parsed = assert_streamed_parity(source, mode)?;
    let cell = first_cell(&parsed)?;
    let Some(BlockKind::Paragraph(body)) = cell.blocks().next().map(BlockRef::kind) else {
        return Err("missing cell".into());
    };
    let span = body.content().inlines().last().ok_or("text")?.location();
    assert_eq!(
        source.get(span.absolute_start()..=span.absolute_end()),
        Some("*End*")
    );
    Ok(())
}
