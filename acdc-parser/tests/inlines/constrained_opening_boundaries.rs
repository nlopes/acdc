use acdc_parser::{
    CompatibilityMode, FormatKind, Options,
    ast::{BlockKind, BlockRef, InlineKind},
    parse,
};

type Error = Box<dyn std::error::Error>;

#[rstest::rstest]
fn completed_italics_allow_an_adjacent_highlight(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values("_é_", "__é__")] italic: &str,
    #[values("", "[#key]")] attributes: &str,
) -> Result<(), Error> {
    let source = format!("{italic}{attributes}#now#.");
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let doc = parsed.document();
    assert_eq!(
        doc.references().contains("key"),
        !attributes.is_empty(),
        "{source}"
    );
    let span = doc.content_occurrences()
        .flat_map(|field| field.content().inlines())
        .find(|node| matches!(node.kind(), InlineKind::Formatted(f) if f.kind() == FormatKind::Highlight))
        .ok_or("missing highlight")?;
    let start = italic.len() + attributes.len();
    assert_eq!(span.location().absolute_start(), start);
    assert_eq!(span.location().absolute_end() + 1, start + "#now#".len());
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[test]
fn constrained_opening_punctuation_keeps_formatting_and_source_spans() -> Result<(), Error> {
    for prefix in ["=", "%", "$", "@", "<", ">", "&", "!", "«"] {
        for (marker, variant) in [("*", "bold"), ("_", "italic"), ("`", "code"), ("#", "mark")] {
            if prefix == "&" && marker == "#" {
                continue;
            }
            let quoted = format!("{marker}café{marker}");
            let source = format!("P {prefix}{quoted} Q.\n");
            let parsed = parse(&source, &Options::default())?;
            let [BlockKind::Paragraph(paragraph)] = &*parsed
                .document()
                .blocks()
                .map(BlockRef::kind)
                .collect::<Vec<_>>()
            else {
                return Err("expected one paragraph".into());
            };
            let span = paragraph
                .content()
                .inlines()
                .find(|node| {
                    matches!(
                        node.kind(),
                        InlineKind::Formatted(span) if matches!(
                            (variant, span.kind()),
                            ("bold", FormatKind::Bold)
                                | ("italic", FormatKind::Italic)
                                | ("code", FormatKind::Monospace)
                                | ("mark", FormatKind::Highlight)
                        )
                    )
                })
                .ok_or_else(|| format!("missing {variant}: {source:?}"))?
                .location();
            assert_eq!(
                &parsed.preprocessed_source()[span.absolute_start()..=span.absolute_end()],
                quoted,
                "{source:?}"
            );
        }
    }
    Ok(())
}

#[test]
fn constrained_opening_barriers_stay_literal() -> Result<(), Error> {
    for prefix in [":", ";", "}", "A", "1", "_", "café", "日", "&amp;", "&#42;"] {
        for marker in ["*", "_", "`", "#"] {
            if prefix == "_" && marker == "_" {
                continue;
            }
            let source = format!("P {prefix}{marker}word{marker} Q.\n");
            let parsed = parse(&source, &Options::default())?;
            let [BlockKind::Paragraph(paragraph)] = &*parsed
                .document()
                .blocks()
                .map(BlockRef::kind)
                .collect::<Vec<_>>()
            else {
                return Err("expected one paragraph".into());
            };
            assert!(
                paragraph.content().inlines().all(|node| !matches!(
                    node.kind(),
                    InlineKind::Formatted(span) if matches!(
                        span.kind(),
                        FormatKind::Bold
                            | FormatKind::Italic
                            | FormatKind::Monospace
                            | FormatKind::Highlight
                    )
                )),
                "unexpected formatting: {source:?}"
            );
        }
    }
    let parsed = parse("P &#word# Q.\n", &Options::default())?;
    let [BlockKind::Paragraph(paragraph)] = &*parsed
        .document()
        .blocks()
        .map(BlockRef::kind)
        .collect::<Vec<_>>()
    else {
        return Err("expected one paragraph".into());
    };
    assert!(
        paragraph
            .content()
            .inlines()
            .all(|node| !matches!(node.kind(), InlineKind::Formatted(span) if span.kind() == FormatKind::Highlight))
    );
    Ok(())
}

#[test]
fn constrained_opening_after_raw_tags_keeps_nested_source_spans() -> Result<(), Error> {
    for newline in ["\n", "\r\n"] {
        let source = format!("P pass:q[<del>*bold _café_*</del>] Q.{newline}");
        let parsed = parse(&source, &Options::default())?;
        let [BlockKind::Paragraph(paragraph)] = &*parsed
            .document()
            .blocks()
            .map(BlockRef::kind)
            .collect::<Vec<_>>()
        else {
            return Err("expected one paragraph".into());
        };
        let bold = paragraph
            .content()
            .inlines()
            .find_map(|node| {
                if let InlineKind::Formatted(bold) = node.kind()
                    && bold.kind() == FormatKind::Bold
                {
                    Some(bold)
                } else {
                    None
                }
            })
            .ok_or("missing bold after raw tag")?;
        assert_eq!(
            &parsed.preprocessed_source()
                [bold.location().absolute_start()..=bold.location().absolute_end()],
            "*bold _café_*"
        );
        let italic = bold
            .content()
            .inlines()
            .find(|node| matches!(node.kind(), InlineKind::Formatted(span) if span.kind() == FormatKind::Italic))
            .ok_or("missing nested italic")?
            .location();
        assert_eq!(
            &parsed.preprocessed_source()[italic.absolute_start()..=italic.absolute_end()],
            "_café_"
        );
    }
    Ok(())
}
