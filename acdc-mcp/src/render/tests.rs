use acdc_parser::ast::{InlineKind, InlineRef};

use super::{Format, render_many};

#[test]
fn media_and_ui_content_use_the_current_parser_model() -> Result<(), acdc_parser::Error> {
    let source = "= Rendering\n:experimental:\n\nbtn:[*Save*] kbd:[Ctrl+S] menu:File[Open > *Recent*] image:icon.svg[*Inline*]\n\nimage::figure.svg[*Block*]\n\nvideo::first,second,third[youtube]";
    let parsed = acdc_parser::parse(source, &acdc_parser::Options::default())?;
    let plain = render_many(parsed.document().blocks(), Format::Plain);
    assert_eq!(
        plain,
        "Save Ctrl+S File > Open > Recent Inline (icon.svg)\n\n*Block* (figure.svg)\n\nfirst,second,third"
    );
    let adoc = render_many(parsed.document().blocks(), Format::Asciidoc);
    for expected in [
        "**Save**",
        "Ctrl+S",
        "File > Open > **Recent**",
        "image:icon.svg[Inline]",
        "image::figure.svg[*Block*]",
        "video::first,second,third[]",
    ] {
        assert!(adoc.contains(expected), "missing {expected:?} in {adoc:?}");
    }
    Ok(())
}

#[test]
fn resolved_symbols_retain_text_in_both_formats() -> Result<(), acdc_parser::Error> {
    let parsed = acdc_parser::parse_inline("(C)", &acdc_parser::Options::default())?;
    let content = parsed.content();
    assert!(matches!(
        content
            .inlines()
            .map(InlineRef::kind)
            .collect::<Vec<_>>()
            .as_slice(),
        [InlineKind::Symbol(_)]
    ));
    for format in [Format::Plain, Format::Asciidoc] {
        assert_eq!(super::inline_text(content, format), "©");
    }
    Ok(())
}

#[test]
fn character_references_preserve_asciidoc_and_decode_plain_text() -> Result<(), acdc_parser::Error>
{
    for (spelling, text) in [
        ("&#169;", "©"),
        ("&amp;", "&"),
        ("&NotEqualTilde;", "≂̸"),
        ("&unknown;", "&unknown;"),
        ("&#55296;", "&#55296;"),
    ] {
        let parsed = acdc_parser::parse_inline(spelling, &acdc_parser::Options::default())?;
        let content = parsed.content();
        assert!(
            matches!(
                content
                    .inlines()
                    .map(InlineRef::kind)
                    .collect::<Vec<_>>()
                    .as_slice(),
                [InlineKind::CharacterReference(_)]
            ),
            "{spelling}"
        );
        assert_eq!(super::inline_text(content, Format::Asciidoc), spelling);
        assert_eq!(super::inline_text(content, Format::Plain), text);
    }
    Ok(())
}
