use acdc_parser::{
    CompatibilityMode, FormatKind, Options,
    ast::{BlockKind, BlockRef, ElementIdRef, InlineKind, InlineRef},
    parse,
};

type Error = Box<dyn std::error::Error>;

#[rstest::rstest]
#[case::spaces("", "  ")]
#[case::tabs(".Code\n", "\t")]
#[case::anchor("[#sample]\n", "   ")]
fn implicit_literal_paragraphs_keep_unindented_comments(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[case] prefix: &str,
    #[case] indent: &str,
) -> Result<(), Error> {
    let text =
        format!("{indent}first\n// tag::x[]\n{indent}  code\n// plain\n// end::x[]\n{indent}last");
    let source = format!("{prefix}{text}\n\nOutside\n// end::outside[]\nNext");
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let mut blocks = parsed.document().blocks().map(BlockRef::kind);
    let Some(BlockKind::Paragraph(literal)) = blocks.next() else {
        return Err("expected literal paragraph".into());
    };
    assert_eq!(literal.metadata().style(), Some("literal"));
    assert_eq!(literal.source_text(), Some(text.as_str()));
    assert!(
        matches!(literal.content().inlines().next().map(InlineRef::kind), Some(InlineKind::Plain(plain)) if plain.text() == text)
    );
    assert!(
        matches!(blocks.next(), Some(BlockKind::Paragraph(p)) if p.source_text() == Some("Outside\nNext"))
    );
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case::continuation("First\n  continued")]
#[case::normal("[normal]\n  ordinary")]
#[case::unordered("  * item")]
#[case::ordered("  1. item")]
#[case::description("  term:: definition")]
fn indentation_alone_does_not_make_an_ordinary_line_literal(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[case] first: &str,
) -> Result<(), Error> {
    let source = format!("{first}\n// tag::x[]\nnext\n// end::x[]");
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    assert_eq!(parsed.preprocessed_source(), format!("{first}\nnext"));
    Ok(())
}

#[rstest::rstest]
#[case("normal", "normal", true)]
#[case("quote,Author,Citation", "quote", true)]
#[case("verse,Author,Citation", "verse", true)]
#[case("sidebar", "sidebar", true)]
#[case("example", "example", true)]
#[case("source,rust", "source", false)]
#[case("listing", "listing", false)]
#[case("literal", "literal", false)]
fn indented_styles_select_content_once(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[case] style: &str,
    #[case] expected: &str,
    #[case] formatted: bool,
) -> Result<(), Error> {
    let source = format!(".Title\n[{style},id=identity,role=role]\n  *Body* footnote:body[Note]\n");
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let [BlockKind::Paragraph(block)] = &*parsed
        .document()
        .blocks()
        .map(BlockRef::kind)
        .collect::<Vec<_>>()
    else {
        return Err("expected a paragraph source form".into());
    };
    assert_eq!(block.metadata().style(), Some(expected));
    assert_eq!(
        block
            .metadata()
            .title()
            .ok_or("missing title")?
            .inlines()
            .len(),
        1
    );
    assert_eq!(
        block.metadata().id().map(ElementIdRef::as_str),
        Some("identity")
    );
    assert_eq!(
        parsed.document().footnotes().count(),
        usize::from(formatted)
    );
    assert_eq!(
        block
            .content()
            .inlines()
            .any(|node| matches!(node.kind(), InlineKind::Formatted(span) if span.kind() == FormatKind::Bold)),
        formatted
    );
    if matches!(expected, "quote" | "verse") {
        assert!(block.metadata().attributes().contains("attribution"));
        assert!(block.metadata().attributes().contains("citetitle"));
    }
    assert_eq!(block.source_text(), Some("  *Body* footnote:body[Note]"));
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn indented_normal_retains_nested_source_locations(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let source = "[normal]\n  é *Bold*\n    https://example.org[Link] footnote:n[Note]";
    let parsed = parse(
        source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let [BlockKind::Paragraph(block)] = &*parsed
        .document()
        .blocks()
        .map(BlockRef::kind)
        .collect::<Vec<_>>()
    else {
        return Err("expected paragraph".into());
    };
    let first = block.content().inlines().next().ok_or("missing content")?;
    assert!(matches!(first.kind(), InlineKind::Plain(text) if text.text() == "é "));
    assert_eq!(first.location().start().column(), 3);
    let bold = block
        .content()
        .inlines()
        .find(|node| matches!(node.kind(), InlineKind::Formatted(span) if span.kind() == FormatKind::Bold))
        .ok_or("missing bold")?;
    assert_eq!(
        &source[bold.location().absolute_start()..=bold.location().absolute_end()],
        "*Bold*"
    );
    assert_eq!(parsed.document().footnotes().count(), 1);
    let note = parsed.document().footnotes().next().ok_or("missing note")?;
    assert_eq!(
        &source[note.location().absolute_start()..=note.location().absolute_end()],
        "footnote:n[Note]"
    );
    Ok(())
}

#[rstest::rstest]
fn paragraph_alias_depends_on_compatibility_mode(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let parsed = parse(
        "[paragraph]\n  *Body* footnote:n[Note]",
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let [BlockKind::Paragraph(block)] = &*parsed
        .document()
        .blocks()
        .map(BlockRef::kind)
        .collect::<Vec<_>>()
    else {
        return Err("expected paragraph".into());
    };
    let draft = mode == CompatibilityMode::Draft;
    assert_eq!(
        block.metadata().style(),
        Some(if draft { "normal" } else { "literal" })
    );
    assert_eq!(parsed.document().footnotes().count(), usize::from(draft));
    Ok(())
}

#[rstest::rstest]
fn indented_admonitions_keep_one_body_and_registration(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let source = ".Title\n[NOTE#identity.role]\n  *Body* footnote:n[Note]";
    let parsed = parse(
        source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let [BlockKind::Admonition(block)] = &*parsed
        .document()
        .blocks()
        .map(BlockRef::kind)
        .collect::<Vec<_>>()
    else {
        return Err("expected admonition".into());
    };
    assert_eq!(block.blocks().count(), 1);
    assert_eq!(parsed.document().footnotes().count(), 1);
    assert_eq!(block.location().absolute_end() + 1, source.len());
    Ok(())
}
