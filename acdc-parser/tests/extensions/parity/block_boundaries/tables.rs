use acdc_parser::{
    CompatibilityMode::{self, Asciidoctor, Draft},
    ast::{BlockKind, BlockRef},
};

use super::{TestResult, assert_streamed_parity, first_cell};

#[rstest::rstest]
#[case("a|a\\|b\n// skip\nÄ")]
#[case("a|a\\|b\n// skip | ignored\n*End*")]
#[case("a|a\\|b\n// skip\n\\|Ä")]
#[case("a|a\\|b\n// first\n// second\n\n*End*")]
#[case("a|* A\\|b\n//-\n* B")]
#[case("a|> a\\|b\n// omit\n> *End*")]
#[case("a|a\\|b\n// skip\n--")]
#[case("a|\\|A\n// skip\nEnd")]
#[case("a|a\\|b *bold*\n// skip\n{empty}End")]
#[case("a|a\\|b or \\|c\n// skip\n*End*")]
#[case("a|Some text\n// skip\n\\|end")]
#[case("a|a\\|b\n// skip\n====\ntext\n====")]
#[case("a|a\\|b\n// skip\n\n. Child\\|text\n. Next")]
fn multiline_asciidoc_cells_keep_the_last_source_position(
    #[case] body: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("[%noheader]\n|===\n{body}\n|===");
    let parsed = assert_streamed_parity(&source, mode)?;
    let cell = first_cell(&parsed)?;
    let last = cell.blocks().last().ok_or("missing cell content")?;
    let end = last.location().end();
    assert_eq!(end.line(), 2 + u32::try_from(body.lines().count())?);
    assert_eq!(
        end.column(),
        u32::try_from(body.lines().last().ok_or("last line")?.chars().count())?
    );
    Ok(())
}

#[rstest::rstest]
fn escaped_separators_in_asciidoc_cell_paragraphs_and_quotes(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = include_str!("../../../../fixtures/tests/table_multiline_asciidoc_escapes.adoc");
    let parsed = assert_streamed_parity(source, mode)?;
    let Some(BlockKind::Paragraph(p)) = first_cell(&parsed)?.blocks().next().map(BlockRef::kind)
    else {
        return Err("missing cell paragraph".into());
    };
    assert_eq!(p.source_text(), Some("a|b\n*End*"));
    let span = p
        .content()
        .inlines()
        .last()
        .ok_or("missing bold text")?
        .location();
    assert_eq!(
        source.get(span.absolute_start()..=span.absolute_end()),
        Some("*End*")
    );
    Ok(())
}
