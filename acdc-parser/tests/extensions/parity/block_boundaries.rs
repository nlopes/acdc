use acdc_parser::{
    CompatibilityMode::{self, Asciidoctor, Draft},
    ParseResult, WarningKind,
    ast::{
        BlockKind, BlockRef, ElementIdRef, InlineKind, InlineRef, StructuralRef, TableCellRef,
        TableRowRef, UnorderedListRef,
    },
};

use super::{TestResult, assert_streamed_parity};

mod byline;
mod continuations;
mod headings;
mod indented;
mod quotes;
mod repeated;
mod returned;
mod revision;
mod tables;
mod titles;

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
#[case("> quote\n[.style]\n", "quote")]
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
    assert_eq!(
        more.metadata().roles().contains("style"),
        source.contains("[.style]")
    );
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
#[case("> words\n> --\n>")]
#[case(include_str!("../../../fixtures/tests/quote_lazy_open_end.adoc"))]
fn final_quote_line_keeps_the_open_delimiter(
    #[case] source: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let parsed = assert_streamed_parity(source, mode)?;
    let Some(BlockKind::DelimitedQuote(quote)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing quote".into());
    };
    assert!(matches!(
        quote.blocks().nth(1).map(BlockRef::kind),
        Some(BlockKind::DelimitedOpen(_))
    ));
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
#[case::separator("Version 1.0, 2025-01-01,:Published", "2025-01-01", Some("Published"))]
#[case::date_comma("v1.0, July 1, 2025 ,: Published", "July 1, 2025", Some("Published"))]
#[case::trailing("v1.0, 2025,", "2025,", None)]
#[case::space("v1.0, 2025, : Published", "2025,", Some("Published"))]
#[case::doubled("v1.0, 2025,,:Published", "2025,", Some("Published"))]
#[case::timestamp("v1.0, {stamp},:Published", "2025-01-01 10:00", Some("Published"))]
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
        ":version: 1.0\n:stamp: 2025-01-01 10:00\n= Doc\nJane Doe\n{revision}\n:published: {{revdate}}\n\nBody."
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
        ":revinfo: v1.2, 2025-01-01 \\{{name}}: Keep \\{{name}}\n:revdated: v1.2, 2025-01-01 \\{{name}}\n:name: example\n= Doc\nJane Doe\n{line}\n\nBody."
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
#[case("v1.2,:Published", Some("1.2"), None)]
#[case("v1.2, :Published", Some("1.2"), None)]
#[case("Version 1.2 , 2025,:Published", Some("1.2"), Some("2025"))]
#[case("2026-01-02,:Published", None, Some("2026-01-02"))]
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
fn revision_number_from_a_reference_keeps_its_prefix(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = include_str!("../../../fixtures/tests/revision_number_reference.adoc");
    let parsed = assert_streamed_parity(source, mode)?;
    assert_eq!(
        parsed
            .document()
            .attributes()
            .get("revnumber")
            .and_then(|v| v.text()),
        Some("v2.5")
    );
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

#[rstest::rstest]
fn table_comments_do_not_expose_a_header_inside_a_quoted_field(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = include_str!("../../../fixtures/tests/table_quoted_blank_after_comment.adoc");
    for format in ["csv", "tsv"] {
        for (contents, header) in [
            (source.to_owned(), false),
            (
                source
                    .replace("\"first", "first")
                    .replace("second\"", "second"),
                true,
            ),
            (source.replace("\"first", "\"a\"\"b"), false),
        ] {
            let input = format!("[format={format}]\n{}", contents.replace(",===", "|==="));
            let parsed = assert_streamed_parity(&input, mode)?;
            let Some(BlockKind::DelimitedTable(table)) =
                parsed.document().blocks().next().map(BlockRef::kind)
            else {
                return Err("missing table".into());
            };
            assert_eq!(table.header().is_some(), header, "{input}");
        }
    }
    Ok(())
}

#[rstest::rstest]
fn quoted_record_after_header(#[values(Asciidoctor, Draft)] mode: CompatibilityMode) -> TestResult {
    let source = include_str!("../../../fixtures/tests/table_quoted_record_after_header.adoc");
    let parsed = assert_streamed_parity(source, mode)?;
    let Some(BlockKind::DelimitedTable(table)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing table".into());
    };
    let row = table.rows().last().ok_or("row")?;
    assert_eq!(row.cells().count(), 2);
    for (cell, text) in row.cells().zip(["*End*", "B"]) {
        let Some(BlockKind::Paragraph(body)) = cell.blocks().next().map(BlockRef::kind) else {
            return Err("missing cell".into());
        };
        let span = body.content().inlines().last().ok_or("text")?.location();
        assert_eq!(
            source.get(span.absolute_start()..=span.absolute_end()),
            Some(text)
        );
    }
    Ok(())
}

fn first_unordered_list(parsed: &ParseResult) -> Result<UnorderedListRef<'_>, &'static str> {
    let Some(BlockKind::UnorderedList(list)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing outer list");
    };
    Ok(list)
}

#[rstest::rstest]
fn unused_attributes_after_an_attachment_do_not_style_the_following_block(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = "* First\n+\nMore\n* Second\n[verse]\n\n____\nA.\n// Hidden\nB.\n____";
    let parsed = assert_streamed_parity(source, mode)?;
    let mut blocks = parsed.document().blocks().map(BlockRef::kind);
    let (Some(BlockKind::UnorderedList(list)), Some(BlockKind::DelimitedQuote(quote)), None) =
        (blocks.next(), blocks.next(), blocks.next())
    else {
        return Err("expected a list and a separate quote".into());
    };
    let mut items = list.items();
    let first = items.next().ok_or("first item")?;
    let Some(BlockKind::Paragraph(more)) = first.blocks().next().map(BlockRef::kind) else {
        return Err("missing attached paragraph".into());
    };
    if mode == Draft {
        // SDR-8 keeps an apparent sibling in an attached paragraph.
        assert_eq!(more.source_text(), Some("More\n* Second"));
        assert!(items.next().is_none());
    } else {
        assert_eq!(more.source_text(), Some("More"));
        let second = items.next().ok_or("second item")?;
        let text = second
            .principal()
            .inlines()
            .next()
            .ok_or("second principal")?;
        assert!(matches!(text.kind(), InlineKind::Plain(t) if t.text() == "Second"));
        assert_eq!(second.location().end().line(), 4);
    }
    assert_eq!(quote.location().start().line(), 7);
    let Some(BlockKind::Paragraph(body)) = quote.blocks().next().map(BlockRef::kind) else {
        return Err("missing quote body".into());
    };
    assert_eq!(body.source_text(), Some("A.\nB."));
    Ok(())
}

#[rstest::rstest]
fn a_nested_description_cannot_style_the_block_after_the_list(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = "* Item\nTerm:: Entry\n[verse]\n--\nA.\n// Hidden\nB.\n--";
    let parsed = assert_streamed_parity(source, mode)?;
    let mut blocks = parsed.document().blocks().map(BlockRef::kind);
    let (Some(BlockKind::UnorderedList(list)), Some(BlockKind::DelimitedOpen(open))) =
        (blocks.next(), blocks.next())
    else {
        return Err("expected a list and an open block".into());
    };
    let item = list.items().next().ok_or("parent")?;
    let Some(BlockKind::DescriptionList(child)) = item.blocks().next().map(BlockRef::kind) else {
        return Err("missing description child".into());
    };
    assert_eq!(child.location().end().line(), 2);
    assert_eq!(item.location().end().line(), 2);
    assert_eq!(open.location().start().line(), 4);
    let Some(BlockKind::Paragraph(body)) = open.blocks().next().map(BlockRef::kind) else {
        return Err("missing open block paragraph".into());
    };
    assert_eq!(body.source_text(), Some("A.\nB."));
    let standalone = assert_streamed_parity(source.trim_start_matches("* Item\n"), mode)?;
    assert!(matches!(
        standalone.document().blocks().nth(1).map(BlockRef::kind),
        Some(BlockKind::DelimitedVerse(_))
    ));
    Ok(())
}

#[rstest::rstest]
#[case("[source]", "----")]
#[case(".Title", "====")]
fn a_comment_after_metadata_ends_the_attachment(
    #[case] metadata: &str,
    #[case] fence: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source =
        format!("* First\n+\n{metadata}\n// ignored\n{fence}\nA.\n// retained\n{fence}\n* Second");
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut blocks = parsed.document().blocks();
    let first = blocks.next().ok_or("first list")?;
    assert!(matches!(first.kind(), BlockKind::UnorderedList(_)));
    assert_eq!(first.location().end().line(), 1);
    let block = blocks.next().ok_or("separate block")?;
    assert_eq!(block.location().start().line(), 5);
    assert!(block.metadata().title().is_none());
    match (fence, block.kind()) {
        ("----", BlockKind::DelimitedListing(listing)) => {
            assert_eq!(listing.source_text(), Some("A.\n// retained\n"));
            assert_ne!(block.metadata().style(), Some("source"));
        }
        ("====", BlockKind::DelimitedExample(example)) => {
            let Some(BlockKind::Paragraph(body)) = example.blocks().next().map(BlockRef::kind)
            else {
                return Err("missing example body".into());
            };
            assert_eq!(body.source_text(), Some("A."));
        }
        _ => return Err("wrong detached block".into()),
    }
    let last = blocks.next().ok_or("second list")?;
    assert!(matches!(last.kind(), BlockKind::UnorderedList(_)));
    assert_eq!(last.location().start().line(), 9);
    assert!(blocks.next().is_none());
    Ok(())
}

#[rstest::rstest]
#[case("[comment]\n// note")]
#[case("[comment]\n\n// note")]
#[case("// note\n[comment]")]
#[case("[comment]\n// note\n[comment]\n\n")]
fn detached_open_blocks_process_directives(
    #[case] metadata: &str,
    #[values("ifdef::missing[Hidden]", "ifdef::missing[]\nHidden\nendif::[]")] directive: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("* First\n+\n{metadata}\n--\n{directive}\n--");
    let parsed = assert_streamed_parity(&source, mode)?;
    let Some(BlockKind::DelimitedOpen(open)) =
        parsed.document().blocks().nth(1).map(BlockRef::kind)
    else {
        return Err("missing detached open block".into());
    };
    assert!(open.blocks().next().is_none());
    assert!(!parsed.preprocessed_source().contains("Hidden"));
    Ok(())
}

#[rstest::rstest]
#[case("* First\n[comment]")]
#[case(". First\n[comment]\n")]
#[case("* First\nTerm:: Entry\n[comment]")]
#[case("* First\n+\n----\ncode\n----\n[comment]")]
#[case("* First\n+\nMore\n[comment]")]
#[case("* First\n+\nimage::cat[]\n[comment]")]
#[case("* First\n[comment]\n\n[[id]]")]
#[case("* First\n+\nText\n[comment]\n\n[[id]]")]
#[case("* First\n+\n> quote\n[comment]\n\n[.role]")]
#[case("* First\n+\n----\nCode\n----\n[comment]\n\n// note\n[[id]]")]
#[case("* First\n** Second\n\n+\n[comment]\n// note")]
#[case("* First\n+\n\n[[id]]\n// note\n[comment]")]
#[case("* First\n[.role]\n+\n\n// note\n[comment]")]
#[case("* First\nTerm:: Value\n[comment]\n+\n\n// note")]
fn unused_styles_cannot_hide_a_conditional(
    #[case] prefix: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("{prefix}\n--\nifdef::internal[]\nPrivate\nendif::[]\nVisible\n--");
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut following = parsed
        .document()
        .blocks()
        .skip(1)
        .filter(|b| !matches!(b.kind(), BlockKind::Comment(_)));
    let (Some(BlockKind::DelimitedOpen(open)), None) =
        (following.next().map(BlockRef::kind), following.next())
    else {
        return Err("missing ordinary open block".into());
    };
    let Some(BlockKind::Paragraph(body)) = open.blocks().next().map(BlockRef::kind) else {
        return Err("missing visible text".into());
    };
    assert_eq!(body.source_text(), Some("Visible"));
    Ok(())
}

#[test]
fn retained_comment_styles_still_suppress_directives() -> TestResult {
    for prefix in [
        "* First\n+\n[comment]",
        "* First\n[source]\n+\ncode\n+\n[comment]",
        "* First\n+\n[source]\ncode\n+\n[comment]",
        "* First\n+\n[comment]\n",
        "* First\n\n[comment]",
        "* First\n[comment]\n+",
        "* First\n[comment]\n\n+",
        "* First\n\n** Second\n[comment]\n+",
        "* First\n** Second\n+\nMore\n[comment]\n+",
        "* First\n** Second\n\n+\n[comment]",
        "* First\n\n//-\n\n. One\n[comment]\n\n+",
        "* First\n[comment]\n\n[comment]\n[[id]]",
        "* First\n+\n----\ncode\n----\n\n[comment]",
        "Term:: desc\n+\n// note\n[comment]",
        "[comment]\n// note",
    ] {
        let source = format!("{prefix}\n--\nifdef::missing[Hidden]\n--");
        let parsed = assert_streamed_parity(&source, Asciidoctor)?;
        assert!(
            parsed
                .preprocessed_source()
                .contains("ifdef::missing[Hidden]"),
            "{prefix:?}"
        );
    }
    Ok(())
}

#[rstest::rstest]
fn metadata_after_a_description_continuation_comment_styles_the_separate_block(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = "Term:: desc\n+\n// note\n[source]\n--\nText\n--";
    let parsed = assert_streamed_parity(source, mode)?;
    let mut blocks = parsed.document().blocks();
    assert!(matches!(
        blocks.next().map(BlockRef::kind),
        Some(BlockKind::DescriptionList(_))
    ));
    assert!(matches!(
        blocks.next().map(BlockRef::kind),
        Some(BlockKind::DelimitedListing(_))
    ));
    Ok(())
}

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
#[case("[verse]\n", 3)]
#[case("[source]\n\n", 4)]
#[case("[[unused]]\n// ignored\n[source]\n\n\n", 7)]
fn unused_attributes_do_not_interrupt_siblings(
    #[case] gap: &str,
    #[case] line: u32,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for marker in ["*", "."] {
        let source = format!("{marker} Item\n{gap}{marker} Second");
        let parsed = assert_streamed_parity(&source, mode)?;
        let mut blocks = parsed.document().blocks().map(BlockRef::kind);
        let items: Vec<_> = match blocks.next() {
            Some(BlockKind::UnorderedList(list)) => list.items().collect(),
            Some(BlockKind::OrderedList(list)) => list.items().collect(),
            _ => return Err("missing list".into()),
        };
        let [first, second] = items.as_slice() else {
            return Err("expected two siblings".into());
        };
        assert_eq!(first.location().end().line(), 1);
        assert_eq!(second.location().start().line(), line);
        assert!(blocks.next().is_none());
    }
    Ok(())
}

#[rstest::rstest]
#[case("+\nMore")]
#[case("+\n> More")]
#[case("+\n----\nMore\n----")]
#[case("Term:: More")]
fn metadata_after_a_child_does_not_restart_the_parent_list(
    #[case] child: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for marker in ["*", "."] {
        let source = format!("{marker} First\n{child}\n[[discarded]]\n\n{marker} Last");
        let parsed = assert_streamed_parity(&source, mode)?;
        let mut blocks = parsed.document().blocks();
        let count = match blocks.next().map(BlockRef::kind) {
            Some(BlockKind::UnorderedList(list)) => list.items().count(),
            Some(BlockKind::OrderedList(list)) => list.items().count(),
            _ => return Err("expected ordinary list".into()),
        };
        assert_eq!(count, 2, "{source}");
        assert!(blocks.next().is_none());
        assert!(!parsed.document().references().contains("discarded"));
    }
    Ok(())
}

#[rstest::rstest]
fn unused_attributes_do_not_hide_list_separators(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for separator in ["[]", "// separate"] {
        let source = format!(". First\n[source]\n\n{separator}\n\n. Second");
        let parsed = assert_streamed_parity(&source, mode)?;
        assert_eq!(
            parsed
                .document()
                .blocks()
                .filter(|b| matches!(b.kind(), BlockKind::OrderedList(_)))
                .count(),
            2
        );
    }
    Ok(())
}

#[rstest::rstest]
#[case("* First\n** Second", "\n\n")]
#[case("* First\n[]\n** Second", "\n\n")]
#[case("* First\n[]\n. Second", "\n\n")]
#[case("* First\n\n** Second", "\n\n")]
#[case("* First\n\n. Second", "\n\n")]
#[case("* First\n+\nText\n\n** Second", "\n\n")]
#[case("* First\n+\n----\nCode\n----\n** Second", "\n\n")]
#[case("* First\n** Second\n+\nText", "\n\n")]
#[case("* First\n** Second\n+\n> quote", "\n\n")]
#[case("* First\n** Second\n+\n----\nCode\n----", "\n\n")]
#[case("* First\n** Second\n+\nimage::cat[]", "\n\n")]
#[case("* First\n<1> Second", "\n\n")]
#[case("* First\n\nTerm:: Entry", "\n")]
#[case("* First\nTerm:: Entry\n+\nText", "\n")]
#[case("* First\n. Second", "\n\n")]
#[case("* First\nTerm:: Entry", "\n")]
fn child_metadata_cannot_style_a_parent_continuation(
    #[case] items: &str,
    #[case] gap: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("{items}\n[comment]{gap}+\n--\nifdef::missing[Private]\nVisible\n--");
    let parsed = assert_streamed_parity(&source, mode)?;
    let Some(BlockKind::UnorderedList(list)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing list".into());
    };
    let parent = list.items().next().ok_or("parent")?;
    let mut attachments = parent
        .blocks()
        .filter(|b| !matches!(b.kind(), BlockKind::Comment(_)));
    let expected_children = if items.starts_with("* First\n+\n") {
        2
    } else {
        1
    };
    let (Some(BlockKind::DelimitedOpen(open)), None) = (
        attachments.nth(expected_children).map(BlockRef::kind),
        attachments.next(),
    ) else {
        return Err("expected ordinary parent attachment".into());
    };
    let Some(BlockKind::Paragraph(body)) = open.blocks().next().map(BlockRef::kind) else {
        return Err("missing paragraph".into());
    };
    assert_eq!(body.source_text(), Some("Visible"));
    Ok(())
}

#[rstest::rstest]
#[case("[[code]]\n+\n")]
#[case("[[code]]\n\n+\n")]
#[case("[[code]]\n\n+\n[source,rust]\n")]
#[case("[source,rust]\n\n\n+\n[[code]]\n")]
fn metadata_before_a_continuation_belongs_to_the_listing(
    #[case] gap: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for marker in ["*", "."] {
        let source = format!("{marker} First\n{gap}----\ncode\n----");
        let parsed = assert_streamed_parity(&source, mode)?;
        let mut blocks = parsed.document().blocks().map(BlockRef::kind);
        let first = match blocks.next() {
            Some(BlockKind::UnorderedList(list)) => list.items().next(),
            Some(BlockKind::OrderedList(list)) => list.items().next(),
            _ => return Err("missing list".into()),
        }
        .ok_or("missing item")?;
        assert!(blocks.next().is_none());
        assert_eq!(first.principal().inlines().count(), 1);
        let listing = first.blocks().next().ok_or("missing attached listing")?;
        assert!(matches!(listing.kind(), BlockKind::DelimitedListing(_)));
        assert_eq!(
            listing.metadata().id().map(ElementIdRef::as_str),
            Some("code")
        );
        if gap.contains("[source") {
            assert_eq!(listing.metadata().style(), Some("source"));
        }
        assert_eq!(parsed.warnings(), []);
    }
    Ok(())
}

#[rstest::rstest]
fn metadata_before_a_dropped_continuation_is_unused(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for (tail, items, blocks) in [
        ("", 1, 1),
        ("\n* Next", 2, 1),
        ("\n[comment]\n// note\n--\nifdef::missing[Hidden]\n--", 1, 2),
    ] {
        let source = format!("* First\n[[unused]]\n\n+{tail}");
        let parsed = assert_streamed_parity(&source, mode)?;
        assert_eq!(parsed.document().blocks().count(), blocks);
        assert!(!parsed.document().references().contains("unused"));
        let Some(BlockKind::UnorderedList(list)) =
            parsed.document().blocks().next().map(BlockRef::kind)
        else {
            return Err("missing list".into());
        };
        assert_eq!(list.items().count(), items);
        assert_eq!(
            list.items()
                .next()
                .ok_or("missing item")?
                .location()
                .end()
                .line(),
            1
        );
        assert!(!parsed.preprocessed_source().contains("Hidden"));
    }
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
#[case("// ignored\n", 4)]
#[case("// ignored\n[source]\n", 5)]
#[case("[source]\n// ignored\n.Title\n", 6)]
fn a_line_comment_before_a_delimiter_ends_the_list(
    #[case] gap: &str,
    #[case] line: u32,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!(". Item\n+\n{gap}----\nText\n----");
    let parsed = assert_streamed_parity(&source, mode)?;
    let mut blocks = parsed.document().blocks().map(BlockRef::kind);
    let (Some(BlockKind::OrderedList(list)), Some(BlockKind::DelimitedListing(listing))) =
        (blocks.next(), blocks.next())
    else {
        return Err("expected detached listing".into());
    };
    assert_eq!(list.location().end().line(), 1);
    assert_eq!(listing.location().start().line(), line);
    assert!(listing.metadata().title().is_none());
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
fn separate_metadata_keeps_its_anchor(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for gap in ["\n", "\n\n", "\n// note\n"] {
        for tail in ["Other:: Second", "// note\n----\nText\n----"] {
            let source = format!("Term:: First\n[[target]]{gap}+\n{tail}\n\nSee <<target>>.");
            let parsed = assert_streamed_parity(&source, mode)?;
            assert!(
                parsed.document().references().contains("target"),
                "{source}"
            );
            assert!(parsed.warnings().is_empty(), "{:?}", parsed.warnings());
        }
    }
    Ok(())
}

#[rstest::rstest]
fn a_separator_after_list_metadata_ends_the_entire_list(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for attachment in ["> quote", "\"quote\"\n-- Anna", "Text", "----\nCode\n----"] {
        for marker in ["*", "."] {
            let next = if marker == "*" { ". One" } else { "* One" };
            for gap in ["\n// note\n", "\n\n//-\n\n", "\n// note\n\n//-\n"] {
                let source = format!("{marker} A\n+\n{attachment}\n[.role]{gap}{next}");
                let parsed = assert_streamed_parity(&source, mode)?;
                let lists = parsed
                    .document()
                    .blocks()
                    .filter(|b| {
                        matches!(
                            b.kind(),
                            BlockKind::OrderedList(_) | BlockKind::UnorderedList(_)
                        )
                    })
                    .count();
                assert_eq!(lists, if gap.contains("\n\n") { 2 } else { 1 }, "{source}");
            }
        }
    }
    for next in ["* Next", "** Next", ". Next", "Term:: Next"] {
        let source = format!("* A\n** B\n[.role]\n\n//-\n{next}");
        let parsed = assert_streamed_parity(&source, mode)?;
        assert_eq!(
            parsed
                .document()
                .blocks()
                .filter(|block| !matches!(block.kind(), BlockKind::Comment(_)))
                .count(),
            2,
            "{source}"
        );
    }
    Ok(())
}

#[rstest::rstest]
fn a_list_separator_discards_pending_styles(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for prefix in ["* A", "* A\n+\nText", "* A\n** B", "* A\n+\n> quote"] {
        let source =
            format!("{prefix}\n[comment]\n\n//-\n\n+\n--\nifdef::missing[Private]\nVisible\n--");
        let parsed = assert_streamed_parity(&source, mode)?;
        assert!(
            !parsed.preprocessed_source().contains("Private"),
            "{source}"
        );
    }
    Ok(())
}

#[rstest::rstest]
fn a_returned_continuation_only_applies_its_own_style(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for prefix in [
        "* A\n** B\n\n+\nParent",
        "* A\n** B\n\n+\n----\nCode\n----",
        "* A\n+\nText\n** B",
        "* A\n+\nText\nTerm:: Value",
        "* A\n+\n> quote\n. B",
        "* A\n+\n> quote\nTerm:: Value",
        "* A\nTerm:: Value\n** B",
        "Term:: Entry\n+\nText",
        "Term:: Entry\n+\n> quote",
        "Term:: Entry\n+\nimage::cat[]",
        "Term:: Entry\n+\n----\nCode\n----",
    ] {
        let source =
            format!("{prefix}\n[comment]\n+\n[[target]]\n--\nifdef::missing[Private]\nVisible\n--");
        let parsed = assert_streamed_parity(&source, mode)?;
        assert!(
            !parsed.preprocessed_source().contains("Private"),
            "{source}"
        );
        assert!(
            parsed.document().references().contains("target"),
            "{source}"
        );
        assert!(StructuralRef::Document(parsed.document()).descendants().any(|node| {
            matches!(node, StructuralRef::Block(b) if matches!(b.kind(), BlockKind::DelimitedOpen(_)))
        }), "{source}");
    }
    Ok(())
}

#[rstest::rstest]
fn list_markers_preserve_the_owner_of_a_comment_style(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for (prefix, gap, visible) in [
        ("* A\n<1> B", "\n", false),
        ("* A\n+\nText\n* Next", "\n", false),
        ("* A\n** B\n+\nText\n** Next", "\n", false),
        ("* A\n** B\n+\nText\n** Next", "\n\n", true),
        ("* A", "\n.Title\n", true),
        ("* A\nTerm:: Entry", "\n.Title\n", true),
        ("* A\n** B\n\n+\nParent", "\n.Title\n", true),
        ("* A\n<1> B", "\n.Title\n", true),
        ("* A\n+\n> quote", "\n.Title\n", false),
        ("* A\n+\n> quote\n> . B", "\n", false),
        ("* A\n+\n> quote\n. B", "\n", true),
        ("* A\n+\n> quote\n. B", "\n\n", false),
        ("* A\n+\nText\nTerm:: Value", "\n", true),
        ("* A\n+\nText\nTerm:: Value", "\n\n", false),
    ] {
        let source = format!("{prefix}\n[comment]{gap}+\n--\nifdef::missing[Private]\nVisible\n--");
        let parsed = assert_streamed_parity(&source, mode)?;
        let open = StructuralRef::Document(parsed.document()).descendants().any(|node| {
            matches!(node, StructuralRef::Block(b) if matches!(b.kind(), BlockKind::DelimitedOpen(_)))
        });
        assert_eq!(open, visible, "{source}");
        if visible {
            assert!(
                !parsed.preprocessed_source().contains("Private"),
                "{source}"
            );
        }
    }
    Ok(())
}

#[rstest::rstest]
fn returned_metadata_retains_its_own_anchor(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for prefix in [
        "* A\nTerm:: Entry",
        "* A\n** B\n\n+\nParent",
        "* A\n+\nText\n** B",
    ] {
        for tail in [
            "----\nCode\n----",
            "Text",
            "Other:: Second",
            "// note\n----\nCode\n----",
        ] {
            let source = format!("{prefix}\n[[target]]\n+\n{tail}\n\nSee <<target>>.");
            let parsed = assert_streamed_parity(&source, mode)?;
            assert!(
                parsed.document().references().contains("target"),
                "{source}"
            );
            assert!(parsed.warnings().is_empty(), "{:?}", parsed.warnings());
        }
    }
    Ok(())
}

#[rstest::rstest]
fn attached_metadata_crosses_comments_before_a_child_list(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for prefix in ["* A", "* A\n+\nText", "* A\n+\n> quote", "* A\n** B"] {
        for child in [". One", "Term:: Entry"] {
            let source = format!("{prefix}\n[[target]]\n+\n// note\n{child}\n\nSee <<target>>.");
            let parsed = assert_streamed_parity(&source, mode)?;
            assert!(
                parsed.document().references().contains("target"),
                "{source}"
            );
            assert!(parsed.warnings().is_empty(), "{:?}", parsed.warnings());
        }
    }
    Ok(())
}

#[rstest::rstest]
fn a_comment_after_a_plus_cannot_turn_a_sibling_into_a_child(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for prefix in ["* A", "* A\n+\nText", "* A\n+\n> quote"] {
        let source = format!("{prefix}\n[[discarded]]\n+\n// note\n* Next");
        let parsed = assert_streamed_parity(&source, mode)?;
        let Some(BlockKind::UnorderedList(list)) =
            parsed.document().blocks().next().map(BlockRef::kind)
        else {
            return Err("missing list".into());
        };
        assert_eq!(list.items().count(), 2, "{source}");
        assert!(!parsed.document().references().contains("discarded"));
    }
    Ok(())
}

#[rstest::rstest]
fn a_new_metadata_group_after_a_gap_starts_a_separate_list(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for gap in ["\n", "// note\n", "// note\n\n"] {
        let source = format!("* A\n+\n> quote\n[.role]\n{gap}[[id]]\n. One");
        let parsed = assert_streamed_parity(&source, mode)?;
        let mut blocks = parsed.document().blocks();
        let Some(BlockKind::UnorderedList(list)) = blocks.next().map(BlockRef::kind) else {
            return Err("missing outer list".into());
        };
        let next = if gap == "// note\n" {
            list.items().next().ok_or("item")?.blocks().nth(1)
        } else {
            blocks.next()
        }
        .ok_or("missing ordered list")?;
        assert!(matches!(next.kind(), BlockKind::OrderedList(_)), "{source}");
        assert_eq!(next.metadata().id().map(ElementIdRef::as_str), Some("id"));
        assert!(blocks.next().is_none());
    }
    Ok(())
}

#[rstest::rstest]
fn ordinary_children_return_metadata_to_the_description_list(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for child in ["* A", "\n. A", "* A\n** B", ". A\n+\nText"] {
        for tail in ["+\nOther:: Body", "+\n* Sibling", "+", "Text"] {
            let source = format!("Term:: First\n{child}\n[[target]]\n{tail}");
            let parsed = assert_streamed_parity(&source, mode)?;
            let mut blocks = parsed.document().blocks();
            assert!(matches!(
                blocks.next().map(BlockRef::kind),
                Some(BlockKind::DescriptionList(_))
            ));
            let paragraph = blocks
                .next()
                .ok_or_else(|| format!("missing paragraph in {source}"))?;
            assert!(
                matches!(paragraph.kind(), BlockKind::Paragraph(_)),
                "{source}"
            );
            assert_eq!(
                paragraph.metadata().id().map(ElementIdRef::as_str),
                Some("target"),
                "{source}"
            );
        }
        for (gap, visible) in [
            ("", false),
            ("\n[[new]]\n", false),
            ("+\n", true),
            ("\n+\n", true),
        ] {
            let source = format!(
                "Term:: First\n{child}\n[comment]\n{gap}--\nifdef::missing[Private]\nVisible\n--"
            );
            let parsed = assert_streamed_parity(&source, mode)?;
            let open = parsed
                .document()
                .blocks()
                .any(|b| matches!(b.kind(), BlockKind::DelimitedOpen(_)));
            assert_eq!(open, visible, "{source}");
            if open {
                assert!(
                    !parsed.preprocessed_source().contains("Private"),
                    "{source}"
                );
            }
        }
    }
    Ok(())
}

#[rstest::rstest]
fn discarded_list_titles_leave_detached_blocks_visible(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for prefix in [
        "* A",
        "* A\n+\nText",
        "* A\n+\n> quote\n. B",
        ". A\n+\nText\nTerm:: Value",
    ] {
        for gap in ["", "\n", "\n[[new]]\n", "\n//-\n"] {
            let source = format!(
                "{prefix}\n[comment]\n.Title\n{gap}--\nifdef::missing[Private]\nVisible\n--"
            );
            let parsed = assert_streamed_parity(&source, mode)?;
            let block = parsed
                .document()
                .blocks()
                .last()
                .ok_or_else(|| format!("missing open block in {source}"))?;
            assert!(
                matches!(block.kind(), BlockKind::DelimitedOpen(_)),
                "{source}"
            );
            assert!(block.metadata().title().is_none(), "{source}");
            assert_eq!(
                parsed.document().references().contains("new"),
                gap.contains("[[new]]")
            );
            assert!(
                !parsed.preprocessed_source().contains("Private"),
                "{source}"
            );
        }
    }
    Ok(())
}

#[rstest::rstest]
fn callout_lists_discard_only_unattached_attributes(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let list = "----\nx <1>\n----\n<1> A";
    for gap in ["", "\n", ".Title\n", "\n[[new]]\n"] {
        let source = format!("{list}\n[comment]\n{gap}--\nifdef::missing[Private]\nVisible\n--");
        let parsed = assert_streamed_parity(&source, mode)?;
        assert!(
            !parsed.preprocessed_source().contains("Private"),
            "{source}"
        );
        let block = parsed.document().blocks().last().ok_or("open block")?;
        assert!(
            matches!(block.kind(), BlockKind::DelimitedOpen(_)),
            "{source}"
        );
        assert_eq!(
            parsed.document().references().contains("new"),
            gap.contains("[[new]]")
        );
    }
    for gap in ["", "+\n"] {
        let source = format!("----\nx <1>\ny <2>\n----\n<1> A\n[[unused]]\n{gap}<2> B");
        let parsed = assert_streamed_parity(&source, mode)?;
        let Some(BlockKind::CalloutList(items)) =
            parsed.document().blocks().nth(1).map(BlockRef::kind)
        else {
            return Err("missing callouts".into());
        };
        assert_eq!(items.items().count(), 2, "{source}");
        assert!(
            !parsed.document().references().contains("unused"),
            "{source}"
        );
    }
    let source = format!("{list}\n[[attached]]\n+\n--\nVisible\n--");
    let parsed = assert_streamed_parity(&source, mode)?;
    assert!(parsed.document().references().contains("attached"));
    Ok(())
}

#[rstest::rstest]
fn list_principal_metadata_is_unused_for_adjacent_text(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for gap in [
        "[#unused]\n+",
        "[[unused]]\n+\n// note",
        "[.red]\n\n+",
        "[.red]\n+\n[.blue]",
        "[role=red]\n+",
        "[.red]\n+\n",
        "[normal]\n+",
    ] {
        for marker in ["*", "."] {
            let source = format!("{marker} One\n{gap}\ncontinued\nnext\n+\nMore");
            let parsed = assert_streamed_parity(&source, mode)?;
            let item = match parsed.document().blocks().next().map(BlockRef::kind) {
                Some(BlockKind::UnorderedList(list)) => list.items().next(),
                Some(BlockKind::OrderedList(list)) => list.items().next(),
                _ => None,
            }
            .ok_or("missing item")?;
            assert!(
                !parsed.document().references().contains("unused"),
                "{source}"
            );
            assert_eq!(item.blocks().count(), 1, "{source}");
            let text = item.principal().inlines().next().map(InlineRef::kind);
            assert!(
                matches!(text, Some(InlineKind::Plain(t)) if t.text() == "One\ncontinued\nnext"),
                "{source}"
            );
        }
    }
    Ok(())
}

#[rstest::rstest]
fn list_metadata_fixture_parity(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for source in [
        include_str!("../../../fixtures/tests/list_principal_metadata.adoc"),
        include_str!("../../../fixtures/tests/list_attachment_metadata_groups.adoc"),
        include_str!("../../../fixtures/tests/list_comment_after_attachment.adoc"),
        include_str!("../../../fixtures/tests/list_blank_before_metadata.adoc"),
        include_str!("../../../fixtures/tests/list_detached_metadata_after_plus.adoc"),
        include_str!("../../../fixtures/tests/list_styled_continuation_metadata.adoc"),
        include_str!("../../../fixtures/tests/list_metadata_comment_boundaries.adoc"),
        "* One\n[.red]\n+\nimage::cat.png[]",
        "* One\n[.red]\n+\nNOTE: text",
        "* One\n[.red]\n+\n> text",
        "* One\n[.red]\n+\n  indented\n  text",
        "* One\n** Child\n[.red]\n\n+\nParent",
        "* One\n[.red]\n+\n[source]\ncode",
        "* One\n+\n> quote\n[.red]\nMore",
    ] {
        let _parsed = assert_streamed_parity(source, mode)?;
    }
    Ok(())
}

#[rstest::rstest]
#[case("[comment]\n+")]
#[case("[comment]\n+\n[.blue]")]
#[case("[.red]\n+\n[comment]")]
fn list_metadata_stops_at_two_blank_lines(
    #[case] metadata: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for prefix in ["* One", "* One\n+\n> quote", ". First", "<1> First"] {
        let source = format!("{prefix}\n{metadata}\n\n\n--\nifdef::missing[Private]\nVisible\n--");
        let parsed = assert_streamed_parity(&source, mode)?;
        assert!(
            !parsed.preprocessed_source().contains("Private"),
            "{source}"
        );
        let mut blocks = parsed.document().blocks();
        assert!(blocks.next().is_some());
        assert!(
            matches!(
                blocks.next().map(BlockRef::kind),
                Some(BlockKind::DelimitedOpen(_))
            ),
            "{source}"
        );
    }
    Ok(())
}

#[rstest::rstest]
fn list_metadata_does_not_change_later_media_into_text(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for prefix in ["* One\n+\nextra", "* One\nsecond"] {
        let source = format!("{prefix}\n[comment]\n+\nimage::x.png[]");
        let parsed = assert_streamed_parity(&source, mode)?;
        let Some(BlockKind::UnorderedList(list)) =
            parsed.document().blocks().next().map(BlockRef::kind)
        else {
            return Err("missing list".into());
        };
        let item = list.items().next().ok_or("missing item")?;
        assert!(
            matches!(
                item.blocks().last().map(BlockRef::kind),
                Some(BlockKind::Image(_))
            ),
            "{source}"
        );
    }
    Ok(())
}

#[rstest::rstest]
fn list_metadata_before_a_child_survives_a_comment_gap(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for gap in ["// note\n\n", "\n\n"] {
        for child in ["** Child", "Term:: Definition"] {
            let source = format!("* First\n[[child]]\n+\n{gap}{child}");
            let parsed = assert_streamed_parity(&source, mode)?;
            let Some(BlockKind::UnorderedList(list)) =
                parsed.document().blocks().next().map(BlockRef::kind)
            else {
                return Err("missing list".into());
            };
            let parent = list.items().next().ok_or("missing item")?;
            let attached = parent.blocks().next().ok_or("missing child")?;
            assert_eq!(
                attached.metadata().id().map(ElementIdRef::as_str),
                Some("child"),
                "{source}"
            );
        }
    }
    Ok(())
}

#[rstest::rstest]
fn folded_list_comments_need_content(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for marker in ["*", ".", "<1>", "* Parent\n**"] {
        for tail in ["", "\n// more", "\n\nOutside", "\n----\ncode\n----"] {
            let source = format!("{marker} First\n[.red]\n+\n[.blue]\n\n// comment{tail}");
            let parsed = assert_streamed_parity(&source, mode)?;
            let mut visible = parsed
                .document()
                .blocks()
                .filter(|b| !matches!(b.kind(), BlockKind::Comment(_)));
            assert!(visible.next().is_some(), "{source}");
            assert_eq!(
                visible.count(),
                usize::from(tail.contains("Outside") || tail.contains("code")),
                "{source}"
            );
        }
    }
    Ok(())
}

#[rstest::rstest]
fn folded_list_paragraph_stops_at_fences(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for marker in ["*", ".", "<1>", "* Parent\n**"] {
        for fence in [
            "----", "|===", "====", "****", "....", "____", "++++", "--", "~~~~", "```",
        ] {
            let source =
                format!("{marker} First\n[.red]\n+\ntext\n// note\nmore\n{fence}\n|body\n{fence}");
            let parsed = assert_streamed_parity(&source, mode)?;
            let second = parsed
                .document()
                .blocks()
                .nth(1)
                .ok_or_else(|| format!("missing block in {source}"))?;
            assert!(
                matches!(
                    (fence, second.kind()),
                    ("----" | "```", BlockKind::DelimitedListing(_))
                        | ("|===", BlockKind::DelimitedTable(_))
                        | ("====", BlockKind::DelimitedExample(_))
                        | ("****", BlockKind::DelimitedSidebar(_))
                        | ("....", BlockKind::DelimitedLiteral(_))
                        | ("____", BlockKind::DelimitedQuote(_))
                        | ("++++", BlockKind::DelimitedPassthrough(_))
                        | ("--" | "~~~~", BlockKind::DelimitedOpen(_))
                ),
                "{source}"
            );
        }
    }
    Ok(())
}

#[rstest::rstest]
fn folded_list_fixture_parity(#[values(Asciidoctor, Draft)] mode: CompatibilityMode) -> TestResult {
    for source in [
        include_str!("../../../fixtures/tests/list_indented_fold.adoc"),
        include_str!("../../../fixtures/tests/list_indented_run.adoc"),
        include_str!("../../../fixtures/tests/list_indented_child_context.adoc"),
        include_str!("../../../fixtures/tests/list_fold_after_comment.adoc"),
        include_str!("../../../fixtures/tests/list_continuation_block_context.adoc"),
        include_str!("../../../fixtures/tests/list_indented_metadata.adoc"),
        include_str!("../../../fixtures/tests/list_nested_metadata_boundaries.adoc"),
        include_str!("../../../fixtures/tests/list_quote_description_return.adoc"),
        include_str!("../../../fixtures/tests/list_folded_boundaries.adoc"),
        include_str!("../../../fixtures/tests/list_folded_comments.adoc"),
        include_str!("../../../fixtures/tests/list_folded_metadata.adoc"),
        include_str!("../../../fixtures/tests/list_folded_gaps.adoc"),
        include_str!("../../../fixtures/tests/list_folded_source.adoc"),
        include_str!("../../../fixtures/tests/list_returned_styled_text.adoc"),
        include_str!("../../../fixtures/tests/list_styled_gaps.adoc"),
        include_str!("../../../fixtures/tests/list_folded_markers.adoc"),
        include_str!("../../../fixtures/tests/list_folded_targets.adoc"),
        include_str!("../../../fixtures/tests/list_continuation_sequences.adoc"),
    ] {
        let _parsed = assert_streamed_parity(source, mode)?;
    }
    Ok(())
}

fn assert_attached_comment(source: &str, mode: CompatibilityMode) -> TestResult {
    let parsed = assert_streamed_parity(source, mode)?;
    assert_eq!(parsed.document().blocks().count(), 1, "{source}");
    let mut nodes = StructuralRef::Document(parsed.document()).descendants();
    assert!(nodes.any(|node| {
        matches!(node, StructuralRef::Block(block) if matches!(block.kind(), BlockKind::DelimitedComment(_)))
    }), "{source}");
    assert_eq!(
        parsed.preprocessed_source().contains("Private"),
        mode == Asciidoctor,
        "{source}"
    );
    Ok(())
}

#[rstest::rstest]
fn list_comment_after_attachment(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for prefix in ["* A", ". A", "* A\n** Child", "<1> A"] {
        for attachment in [
            "----\nx\n----",
            "|===\n|x\n|===",
            "> quote",
            "image::x.png[]",
        ] {
            let source = format!(
                "{prefix}\n+\n{attachment}\n// note\n[comment]\n+\n--\nifdef::missing[Private]\nVisible\n--"
            );
            assert_attached_comment(&source, mode)?;
        }
    }
    Ok(())
}

#[rstest::rstest]
fn list_blank_before_metadata(#[values(Asciidoctor, Draft)] mode: CompatibilityMode) -> TestResult {
    for prefix in ["* A", ". A", "* A\n** Child", "<1> A", "* A\nTerm:: B"] {
        let source = format!("{prefix}\n+\n\n[comment]\n--\nifdef::missing[Private]\nVisible\n--");
        assert_attached_comment(&source, mode)?;
    }
    Ok(())
}

#[rstest::rstest]
fn separate_metadata_after_child_attributes(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for child in ["** Child", ". Child"] {
        for tail in ["", "+\n"] {
            let source = format!(
                "* Parent\n{child}\n[[unused]]\n\n[comment]\n{tail}--\nifdef::missing[Private]\nVisible\n--"
            );
            let parsed = assert_streamed_parity(&source, mode)?;
            let last = parsed
                .document()
                .blocks()
                .last()
                .ok_or("missing separate block")?;
            if tail.is_empty() {
                assert!(
                    matches!(last.kind(), BlockKind::DelimitedComment(_)),
                    "{source}"
                );
            } else {
                assert!(
                    matches!(last.kind(), BlockKind::DelimitedOpen(_)),
                    "{source}"
                );
                assert!(
                    !parsed.preprocessed_source().contains("Private"),
                    "{source}"
                );
            }
        }
    }
    Ok(())
}

#[rstest::rstest]
fn unused_attributes_after_blank_preserve_siblings(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    for prefix in ["* A", "* A\n** B", "* A\nTerm:: Value"] {
        for marker in ["", "+\n"] {
            let source = format!("{prefix}\n+\n\n[[unused]]\n// note\n{marker}* Next");
            let parsed = assert_streamed_parity(&source, mode)?;
            let Some(BlockKind::UnorderedList(list)) =
                parsed.document().blocks().next().map(BlockRef::kind)
            else {
                return Err("missing list".into());
            };
            assert_eq!(list.items().count(), 2, "{source}");
            assert!(
                !parsed.document().references().contains("unused"),
                "{source}"
            );
        }
    }
    Ok(())
}
