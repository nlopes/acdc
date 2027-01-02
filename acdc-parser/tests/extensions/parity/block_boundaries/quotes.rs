use acdc_parser::{
    CompatibilityMode::{self, Asciidoctor, Draft},
    ast::{BlockKind, BlockRef},
};

use super::{TestResult, assert_streamed_parity};

#[rstest::rstest]
fn paragraph_styles_take_precedence_over_quote_shorthand(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source =
        "[comment]\n\"Hidden\"\n-- Author\n\n[NOTE]\n> Visible\n\n[comment]\n____\nVisible\n____";
    let parsed = assert_streamed_parity(source, mode)?;
    let mut blocks = parsed.document().blocks().map(BlockRef::kind);
    assert!(matches!(blocks.next(), Some(BlockKind::Comment(_))));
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
