use acdc_parser::{
    FormatKind, Options,
    ast::{InlineKind, InlineRef},
    parse, parse_inline,
};

type Error = Box<dyn std::error::Error>;

fn formatted_content(node: InlineKind<'_>) -> Result<Vec<InlineRef<'_>>, Error> {
    if let InlineKind::Formatted(span) = node
        && matches!(
            span.kind(),
            FormatKind::Bold | FormatKind::Italic | FormatKind::Monospace | FormatKind::Highlight
        )
    {
        Ok(span.content().inlines().collect())
    } else {
        Err(format!("expected formatting, got {node:?}").into())
    }
}

#[test]
fn link_formatting_boundaries_register_nested_notes_once() -> Result<(), Error> {
    let source = include_str!("../../fixtures/tests/link_formatting_boundaries.adoc");
    let parsed = parse(source, &Options::default())?;
    let mut definitions = parsed.document().footnotes();
    let (Some(note), None) = (definitions.next(), definitions.next()) else {
        return Err("expected one retained note definition".into());
    };
    assert_eq!(note.id(), Some("one"));
    assert_eq!(note.number(), 1);
    assert!(!note.content().is_empty());
    assert!(parsed.warnings().is_empty(), "{:?}", parsed.warnings());
    Ok(())
}

#[rstest::rstest]
fn link_formatting_boundaries_keep_complete_labels_and_source_spans(
    #[values("*", "_", "`", "#")] marker: &str,
    #[values(
        "https://example.org",
        "link:manual.html",
        "mailto:user@example.org",
        "xref:target",
        "<<target,"
    )]
    target: &str,
) -> Result<(), Error> {
    let label = format!("{marker}café{marker} after");
    let link = if target.starts_with("<<") {
        format!("{target}{label}>>")
    } else {
        format!("{target}[{label}]")
    };
    let source = format!("{marker}Before {link} end{marker}");
    let parsed = parse_inline(&source, &Options::default())?;
    let parsed_inlines = parsed.content().inlines().collect::<Vec<_>>();
    let [outer] = parsed_inlines.as_slice() else {
        return Err(format!("expected one complete formatted span: {parsed_inlines:?}").into());
    };
    let original_content = formatted_content(outer.kind())?;
    let [plain, node, tail] = original_content.as_slice() else {
        return Err(format!("expected a link inside the outer formatting: {outer:?}").into());
    };
    let (InlineKind::Plain(_), InlineKind::Plain(tail)) = (plain.kind(), tail.kind()) else {
        return Err(format!("expected text around the link: {original_content:?}").into());
    };
    assert_eq!(tail.text(), " end");
    let location = node.location();
    assert_eq!(
        &source[location.absolute_start()..=location.absolute_end()],
        link
    );
    let kind = node.kind();
    let text = if let InlineKind::UrlMacro(link) = kind {
        link.text()
    } else if let InlineKind::Link(link) = kind {
        link.text()
    } else if let InlineKind::Mailto(link) = kind {
        link.text()
    } else if let InlineKind::CrossReference(link) = kind {
        link.text()
    } else {
        return Err(format!("expected a complete link: {kind:?}").into());
    }
    .inlines()
    .collect::<Vec<_>>();
    let [inner, after] = text.as_slice() else {
        return Err(format!("expected independently formatted label: {text:?}").into());
    };
    let InlineKind::Plain(after) = after.kind() else {
        return Err(format!("expected trailing label text: {text:?}").into());
    };
    assert_eq!(after.text(), " after");
    assert_eq!(
        std::mem::discriminant(&inner.kind()),
        std::mem::discriminant(&outer.kind())
    );
    let location = inner.location();
    assert_eq!(
        &source[location.absolute_start()..=location.absolute_end()],
        format!("{marker}café{marker}")
    );
    Ok(())
}
