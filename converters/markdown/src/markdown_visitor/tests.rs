use std::borrow::Cow;

use acdc_converters_core::{
    Converter as _, Diagnostics, Options as ConverterOptions, TraversalContext, WarningSource,
    table::CellKind,
};
use acdc_parser::{Options as ParserOptions, ast::BlockKind, parse, parse_inline};

use super::{
    code_fence, escape_link_destination, flatten_table_cell, gfm_row_cells, plain_cell_text,
    single_plain_text,
};
use crate::{Converter, MarkdownVisitor};

type Error = Box<dyn std::error::Error>;

#[test]
fn unhandled_blocks_emit_a_structured_warning_with_source_context() -> Result<(), Error> {
    let parsed = parse("Paragraph.\n", &ParserOptions::default())?;
    let doc = parsed.document();
    let block = doc.blocks().next().ok_or("missing test block")?;
    let converter = Converter::new(
        ConverterOptions::default(),
        ParserOptions::builder()
            .with_attributes(acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs()),
    )?;
    let mut output = Vec::new();
    let mut warnings = Vec::new();
    let source = WarningSource::new("markdown");
    let mut diagnostics = Diagnostics::new(&source, &mut warnings);
    {
        let attribute_header =
            acdc_converters_core::Converter::document_attributes(&converter).clone();
        let mut traversal = TraversalContext::new(&attribute_header);
        let mut visitor = MarkdownVisitor::new(&mut output, &converter, diagnostics.reborrow());
        visitor.visit_unhandled_block(&mut traversal, block);
    }

    assert_eq!(output, [] as [u8; 0]);
    let warning = warnings.first().ok_or("missing fallback warning")?;
    assert!(
        warning.message.contains("unknown parser block feature"),
        "{warnings:?}"
    );
    assert!(warning.advice().is_some(), "{warnings:?}");
    assert!(warning.source_location().is_some(), "{warnings:?}");
    Ok(())
}

#[test]
fn literal_text_escapes_adjacent_delimiters_and_existing_entities_once() {
    type Visitor<'a> = MarkdownVisitor<'a, 'a, Vec<u8>>;
    assert!(matches!(
        Visitor::escape_literal("plain café"),
        std::borrow::Cow::Borrowed(_)
    ));
    assert_eq!(
        Visitor::escape_literal("α[&amp;]*_>β|\\<"),
        r"α\[&amp;amp;\]\*\_\>β\|\\\<"
    );
    assert_eq!(Visitor::escape_markdown("&amp;[x]"), r"&amp;\[x\]");
}

#[test]
fn prose_escapes_only_markdown_delimiters_and_literal_ampersands() {
    type Visitor<'a> = MarkdownVisitor<'a, 'a, Vec<u8>>;
    for offset in 0..=16 {
        let prefix = "a".repeat(offset);
        for byte in 0..=127u8 {
            let c = char::from(byte);
            let text = format!("{prefix}é{c}文");
            let markdown = match c {
                '\\' | '`' | '*' | '_' | '[' | ']' | '|' | '<' | '>' => format!("{prefix}é\\{c}文"),
                _ => text.clone(),
            };
            let literal = if c == '&' {
                format!("{prefix}é&amp;文")
            } else {
                markdown.clone()
            };
            assert_eq!(Visitor::escape_markdown(&text), markdown);
            assert_eq!(Visitor::escape_literal(&text), literal);
        }
    }
}

#[test]
fn code_fences_are_longer_than_every_run_of_backticks() {
    for (text, span, block) in [
        ("plain", "`", "```"),
        ("one ` here", "``", "```"),
        ("中``é`", "```", "```"),
        ("```x`", "````", "````"),
        ("a``b````", "`````", "`````"),
    ] {
        assert_eq!(code_fence(text, "`"), span);
        assert_eq!(code_fence(text, "```"), block);
    }
}

#[test]
fn only_a_single_plain_node_can_skip_text_extraction() -> Result<(), Error> {
    let options = ParserOptions::default();
    let plain = parse_inline("naïve text", &options)?;
    assert_eq!(single_plain_text(plain.content()), Some("naïve text"));
    for input in ["", "*bold*", "left *bold* right", "before &amp; after"] {
        let parsed = parse_inline(input, &options)?;
        assert_eq!(single_plain_text(parsed.content()), None, "{input}");
    }
    Ok(())
}

#[test]
fn link_destinations_preserve_utf8_and_existing_percent_escapes() {
    let url = "https://Example.org/é%20文?q=a&b#link";
    assert!(matches!(escape_link_destination(url), Cow::Borrowed(text) if text == url));
    assert_eq!(
        escape_link_destination("a b\t\\(x)<é>\u{7f}文"),
        r"a%20b%09%5C\(x\)%3Cé%3E%7F文"
    );
}

#[test]
fn gfm_table_cells_keep_blank_lines_and_escape_only_unquoted_pipes() {
    assert!(matches!(
        flatten_table_cell("  plain \r\n"),
        Cow::Borrowed("plain")
    ));
    assert_eq!(flatten_table_cell(" é | \r\n\r\n 文\n"), "é \\|<br><br>文");
    assert_eq!(flatten_table_cell(r"a\|b\\|c\\\|d|"), r"a\|b\\\|c\\\|d\|");
}

#[test]
fn only_single_line_plain_cells_skip_capture() -> Result<(), Error> {
    let source = "[cols=\"3*\"]\n|===\n|café |*bold* |line one\nline two\n|===\n";
    let parsed = parse(source, &ParserOptions::default())?;
    let block = parsed.document().blocks().next().ok_or("missing table")?;
    let BlockKind::DelimitedTable(table) = block.kind() else {
        return Err("expected a table".into());
    };
    let row = table.rows().next().ok_or("missing body row")?;
    let text: Vec<_> = row.cells().map(plain_cell_text).collect();
    assert_eq!(text, [Some("café"), None, None]);
    Ok(())
}

#[test]
fn gfm_rows_pad_missing_cells_without_consuming_cells_for_spans() -> Result<(), Error> {
    let parsed = parse("|===\n|first |last\n|===\n", &ParserOptions::default())?;
    let block = parsed.document().blocks().next().ok_or("missing table")?;
    let BlockKind::DelimitedTable(table) = block.kind() else {
        return Err("expected a table".into());
    };
    let row = table.rows().next().ok_or("missing body row")?;
    let slots = [
        CellKind::VSpan,
        CellKind::Content { cell_index: 0 },
        CellKind::HSpan,
        CellKind::Content { cell_index: 1 },
    ];
    let text = |width, layout| {
        gfm_row_cells(row, width, layout)
            .map(|cell| cell.and_then(plain_cell_text))
            .collect::<Vec<_>>()
    };
    assert_eq!(text(1, None), [Some("first")]);
    assert_eq!(text(3, None), [Some("first"), Some("last"), None]);
    assert_eq!(
        text(4, Some(&slots)),
        [None, Some("first"), None, Some("last")]
    );
    Ok(())
}
