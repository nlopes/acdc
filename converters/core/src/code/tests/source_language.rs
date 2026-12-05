//! Source language controls preserve exact text and require source-style blocks.

use crate::code::source_language;
use acdc_parser::{CompatibilityMode, Options, ast::BlockKind, parse};

type Error = Box<dyn std::error::Error>;

#[test]
fn source_languages_keep_exact_text_and_require_the_source_style() -> Result<(), Error> {
    let values = [
        ("", None),
        (",language=\"\"", Some("")),
        (",language=text", Some("text")),
        (",language=custom-language", Some("custom-language")),
        (",language=\"'rust'\"", Some("'rust'")),
        (",language='\"rust\"'", Some("\"rust\"")),
        (",language=\"  α-language  \"", Some("  α-language  ")),
    ];
    for style in [
        None,
        Some("source"),
        Some("Source"),
        Some("listing"),
        Some("literal"),
    ] {
        for (attributes, language) in values {
            let source = format!("[{}{attributes}]\ntext\n", style.unwrap_or_default());
            let parsed = parse(&source, &Options::default())?;
            let block = parsed.document().blocks().next().ok_or("block")?;
            let expected = if style == Some("source") {
                language
            } else {
                None
            };
            assert_eq!(
                source_language(block.attributes().ok_or("attributes")?),
                expected,
                "{source}"
            );
        }
    }
    Ok(())
}

#[test]
fn language_text_borrows_the_document_not_the_attribute_view() -> Result<(), Error> {
    let parsed = parse(
        "[source,language=\"owned language\"]\ntext\n\n[listing,language=edited]\ntext\n",
        &Options::default(),
    )?;
    let mut blocks = parsed.document().blocks();
    let text = {
        let attributes = blocks.next().ok_or("source block")?.attributes();
        source_language(attributes.ok_or("attributes")?).ok_or("language")?
    };
    assert_eq!(text, "owned language");
    let listing = blocks.next().ok_or("listing block")?;
    assert_eq!(
        source_language(listing.attributes().ok_or("attributes")?),
        None
    );
    Ok(())
}

#[test]
fn parsed_paragraphs_and_delimited_blocks_keep_language_controls() -> Result<(), Error> {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        for (source, expected) in [
            ("[source,rust]\ntext", Some("rust")),
            ("[source,custom-language]\ntext", Some("custom-language")),
            ("[source,language=\"\"]\ntext", Some("")),
            ("[source]\ntext", None),
            ("[listing,language=python]\ntext", None),
            ("[source,rust]\n----\ntext\n----", Some("rust")),
            (
                "[source,custom-language]\n----\ntext\n----",
                Some("custom-language"),
            ),
        ] {
            let options = Options::builder().with_compatibility_mode(mode).build()?;
            let parsed = parse(source, &options)?;
            let kind = parsed
                .document()
                .blocks()
                .next()
                .ok_or("typed block")?
                .kind();
            let attributes = if let BlockKind::Paragraph(paragraph) = kind {
                paragraph.attributes()
            } else if let BlockKind::DelimitedListing(listing) = kind {
                listing.attributes()
            } else {
                return Err("expected typed paragraph or listing".into());
            };
            assert_eq!(source_language(attributes), expected, "{mode:?} {source}");
        }
    }
    Ok(())
}
