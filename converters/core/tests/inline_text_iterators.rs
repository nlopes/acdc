//! Text extraction retains its policy across whole content and isolated fragments.

use std::fmt;

use acdc_converters_core::{InlineTextTransform, substitutions::TextBoundaries};
use acdc_parser::{
    CompatibilityMode, Options,
    ast::{BlockKind, InlineRef},
    parse, parse_inline,
};

type Error = Box<dyn std::error::Error>;

#[test]
fn text_policy_preserves_content_and_fragment_context() -> Result<(), Error> {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        for (source, semantic, rendered) in [
            (
                "A *bold* image:bird.svg[Bird] indexterm2:[--] end.",
                "A bold [Bird]\u{2009}—\u{2009}end.",
                "A bold [Bird]\u{2009}—\u{2009}end.",
            ),
            (
                "prefixindexterm2:[--]tail",
                "prefix—\u{200b}tail",
                "prefix—\u{200b}tail",
            ),
            (
                r"pass:r[(C) \(R) \*literal\* \->]",
                r"© (R) \*literal\* \->",
                r"© (R) \*literal\* \->",
            ),
            ("First +\nsecond.", "First\nsecond.", "First\nsecond."),
        ] {
            let parsed = parse(source, &options)?;
            let mut blocks = parsed.document().blocks();
            let (Some(block), None) = (blocks.next(), blocks.next()) else {
                return Err("one paragraph".into());
            };
            let BlockKind::Paragraph(paragraph) = block.kind() else {
                return Err("one paragraph".into());
            };
            let inlines: Vec<_> = paragraph.content().inlines().collect();
            for (transform, expected) in [
                (InlineTextTransform::default().line_break("\n"), semantic),
                (
                    InlineTextTransform::default().line_break("\n").rendered(),
                    rendered,
                ),
            ] {
                let mut content = String::new();
                transform.write_inlines(&mut content, paragraph.content().inlines())?;
                assert_eq!(content, expected, "{source:?} {mode:?}");
                let mut fragments = String::new();
                for (index, &node) in inlines.iter().enumerate() {
                    transform
                        .text_boundaries(TextBoundaries::BOTH.for_inline_refs(
                            Some(node),
                            inlines.iter().take(index).rev().copied(),
                            inlines.iter().skip(index + 1).copied(),
                        ))
                        .write_inlines(&mut fragments, std::iter::once(node))?;
                }
                assert_eq!(fragments, content);
            }
        }
    }
    Ok(())
}

#[test]
fn text_writing_stops_at_the_first_writer_error() -> Result<(), Error> {
    struct RejectText(usize);
    impl fmt::Write for RejectText {
        fn write_str(&mut self, _: &str) -> fmt::Result {
            self.0 += 1;
            Err(fmt::Error)
        }
    }
    let parsed = parse_inline("First *nested* last.", &Options::default())?;
    let mut writer = RejectText(0);
    assert!(
        InlineTextTransform::default()
            .write_inlines(&mut writer, parsed.content().inlines())
            .is_err()
    );
    assert_eq!(writer.0, 1);
    let mut empty = String::new();
    InlineTextTransform::default()
        .write_inlines(&mut empty, std::iter::empty::<InlineRef<'_>>())?;
    assert_eq!(empty, "");
    Ok(())
}

#[test]
fn typed_text_writing_accepts_temporary_inputs_and_appends_to_the_writer() -> Result<(), Error> {
    let document = parse("[[target]]\n== Destination\n", &Options::default())?;
    let transform = InlineTextTransform::default().references(document.document().references());
    let mut output = String::from("Prefix: ");
    {
        let source = String::from("*Temporary* <<target>>");
        let parsed = parse_inline(&source, &Options::default())?;
        transform.write_inlines(&mut output, parsed.content().inlines())?;
    }
    assert_eq!(output, "Prefix: Temporary Destination");
    Ok(())
}

#[test]
fn typed_catalog_projection_keeps_label_title_and_id_fallbacks() -> Result<(), Error> {
    use acdc_converters_core::xref::reference_text;

    let inline = parse_inline("<<target>>", &Options::default())?;
    // The parser does not register an empty reference label, so the title
    // still applies.
    for (source, label, expected) in [
        ("[#target]\n== Title\n", Some("Title"), "Title"),
        (
            "[#target,reftext=\"Label\"]\n== Title\n",
            Some("Label"),
            "Label",
        ),
        ("[#target,reftext=\"\"]\n== Title\n", Some("Title"), "Title"),
        ("[#target]\n====\nBody.\n====\n", None, "[target]"),
    ] {
        let parsed = parse(source, &Options::default())?;
        let references = parsed.document().references();
        assert_eq!(references.len(), 1, "{source}");
        assert_eq!(
            reference_text(references.get("target").ok_or("target")?)
                .map(|text| InlineTextTransform::default().content_to_string(text))
                .as_deref(),
            label,
            "{source}"
        );
        assert_eq!(
            InlineTextTransform::default()
                .references(references)
                .content_to_string(inline.content()),
            expected,
            "{source}"
        );
    }
    Ok(())
}
