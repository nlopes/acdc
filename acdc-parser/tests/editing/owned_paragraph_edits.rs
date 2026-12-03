//! Paragraph content transfers keep parsed values after the old owner is gone.

use acdc_parser::{
    CompatibilityMode, Options, ParseResult,
    ast::ParagraphRef,
    edit::{Block, Paragraph},
    parse,
};

type Error = Box<dyn std::error::Error>;

const SOURCE: &str = "[#paragraph.note]\n.A *title*\nText *bold* footnote:[Note].\n";

fn paragraph(parsed: &ParseResult) -> Result<Paragraph<'_>, Error> {
    let block = parsed.document().blocks().next().ok_or("paragraph")?;
    let Block::Paragraph(paragraph) = Block::from(block) else {
        return Err("paragraph".into());
    };
    Ok(paragraph)
}

#[rstest::rstest]
fn content_transfers_outlive_the_old_owner_and_keep_source_lifetimes(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let parsed = parse(
        SOURCE,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let expected = paragraph(&parsed)?;
    let content = {
        let mut local = expected.clone();
        let content = std::mem::take(local.content_mut()).into_inlines();
        drop(local);
        content
    };
    let mut rebuilt = expected.clone();
    *rebuilt.content_mut() = content.into();
    assert_eq!(rebuilt, expected);
    assert!(!ParagraphRef::from(&rebuilt).content().is_empty());
    Ok(())
}
