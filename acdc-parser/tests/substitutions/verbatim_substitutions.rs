use acdc_parser::{
    FormatKind, Options,
    ast::{BlockKind, BlockRef, InlineKind, InlineRef},
    parse,
};

type Error = Box<dyn std::error::Error>;

#[test]
fn default_literal_paragraph_keeps_formatting_escapes() -> Result<(), Error> {
    let text = r"\*literal\* \^up^ \~down~ \__italic__";
    let parsed = parse(&format!("[literal]\n{text}\n"), &Options::default())?;
    let [BlockKind::Paragraph(paragraph)] = &*parsed
        .document()
        .blocks()
        .map(BlockRef::kind)
        .collect::<Vec<_>>()
    else {
        return Err("expected literal paragraph".into());
    };
    let [InlineKind::Plain(plain)] = &*paragraph
        .content()
        .inlines()
        .map(InlineRef::kind)
        .collect::<Vec<_>>()
    else {
        return Err("expected one literal fragment".into());
    };
    assert_eq!(plain.text(), text);
    Ok(())
}

#[test]
fn quotes_disabled_preserves_formatting_escapes_and_source_spans() -> Result<(), Error> {
    let text = r"\*bold\* \_italic\_ \`code\` \#mark\# \^up\^ \~down\~ \**bold** \__italic__ \``code`` \##mark## \&";
    for body in [text.to_string(), format!("https://example.org[{text}]")] {
        for style in ["", "literal,"] {
            let source = format!("[{style}subs=\"+macros,-quotes\"]\n{body}\n");
            let parsed = parse(&source, &Options::default())?;
            let [BlockKind::Paragraph(paragraph)] = &*parsed
                .document()
                .blocks()
                .map(BlockRef::kind)
                .collect::<Vec<_>>()
            else {
                return Err("expected one paragraph".into());
            };
            let nodes = match &*paragraph
                .content()
                .inlines()
                .map(InlineRef::kind)
                .collect::<Vec<_>>()
            {
                [InlineKind::Link(link)] => link.text(),
                [InlineKind::UrlMacro(url)] => url.text(),
                _ => paragraph.content(),
            };
            let mut actual = String::new();
            for node in nodes.inlines() {
                let InlineKind::Plain(plain) = node.kind() else {
                    return Err(format!(
                        "expected literal text with quotes disabled: {source}: {node:?}"
                    )
                    .into());
                };
                actual.push_str(plain.text());
                let span = &plain.location();
                assert_eq!(
                    source.get(span.absolute_start()..=span.absolute_end()),
                    Some(plain.text())
                );
            }
            assert_eq!(actual, text, "{source}");
        }
    }
    Ok(())
}

// Snapshots record locations, but this asserts that dedenting display text does
// not also shorten the original inclusive source span.
#[test]
fn verbatim_quotes_keep_indented_multiline_source_spans() -> Result<(), Error> {
    let source = "[subs=+quotes]\n *First\n   café* after.\n";
    let parsed = parse(source, &Options::default())?;
    let [BlockKind::Paragraph(paragraph)] = &*parsed
        .document()
        .blocks()
        .map(BlockRef::kind)
        .collect::<Vec<_>>()
    else {
        return Err("expected literal paragraph".into());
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
        .ok_or("missing bold text")?;
    let [InlineKind::Plain(text)] = &*bold
        .content()
        .inlines()
        .map(InlineRef::kind)
        .collect::<Vec<_>>()
    else {
        return Err("expected one formatted text fragment".into());
    };
    assert_eq!(text.text(), "First\n  café");
    let end = text.location().absolute_end();
    let last = source
        .get(end..)
        .and_then(|s| s.chars().next())
        .ok_or("invalid end")?;
    assert_eq!(
        source.get(text.location().absolute_start()..end + last.len_utf8()),
        Some("First\n   café")
    );
    assert_eq!(
        (
            text.location().start().line(),
            text.location().start().column()
        ),
        (2, 3)
    );
    assert_eq!(
        (text.location().end().line(), text.location().end().column()),
        (3, 7)
    );
    Ok(())
}
