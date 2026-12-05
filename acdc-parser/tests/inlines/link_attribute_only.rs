use acdc_parser::{
    Options,
    ast::{AttributesRef, ContentRef, InlineKind, InlineRef},
    parse_inline,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn unexpected(message: &str, actual: impl std::fmt::Debug) -> Box<dyn std::error::Error> {
    std::io::Error::other(format!("{message}, got {actual:?}")).into()
}

fn assert_plain_text(text: ContentRef<'_>, expected: &str) -> TestResult {
    let inlines = text.inlines().map(InlineRef::kind).collect::<Vec<_>>();
    let [InlineKind::Plain(text)] = inlines.as_slice() else {
        return Err(unexpected("expected plain macro text", inlines));
    };
    assert_eq!(text.text(), expected);
    Ok(())
}

/// Present attribute names, which include roles and options alongside scalar controls.
fn names(attributes: AttributesRef<'_>) -> Vec<&str> {
    let mut names = attributes.iter().map(|(name, _)| name).collect::<Vec<_>>();
    names.sort_unstable();
    names
}

#[test]
fn attribute_only_link_role_is_not_display_text() -> TestResult {
    let parsed = parse_inline(
        "link:https://example.com[role=include]",
        &Options::default(),
    )?;
    let inlines = parsed
        .content()
        .inlines()
        .map(InlineRef::kind)
        .collect::<Vec<_>>();
    let [InlineKind::Link(link)] = inlines.as_slice() else {
        return Err(unexpected("expected one link macro", inlines));
    };

    assert_eq!(link.target().to_string(), "https://example.com");
    assert!(link.text().is_empty());
    assert_eq!(names(link.attributes()), ["role"]);
    assert_eq!(link.roles().iter().collect::<Vec<_>>(), ["include"]);

    Ok(())
}

#[test]
fn attribute_only_url_role_is_not_display_text() -> TestResult {
    let parsed = parse_inline("https://example.com[role=include]", &Options::default())?;
    let inlines = parsed
        .content()
        .inlines()
        .map(InlineRef::kind)
        .collect::<Vec<_>>();
    let [InlineKind::UrlMacro(url)] = inlines.as_slice() else {
        return Err(unexpected("expected one URL macro", inlines));
    };

    assert_eq!(url.target().to_string(), "https://example.com");
    assert!(url.text().is_empty());
    assert_eq!(names(url.attributes()), ["role"]);
    assert_eq!(url.roles().iter().collect::<Vec<_>>(), ["include"]);

    Ok(())
}

#[test]
fn attribute_like_mailto_content_remains_display_text() -> TestResult {
    let parsed = parse_inline("mailto:joe@example.com[role=include]", &Options::default())?;
    let inlines = parsed
        .content()
        .inlines()
        .map(InlineRef::kind)
        .collect::<Vec<_>>();
    let [InlineKind::Mailto(mailto)] = inlines.as_slice() else {
        return Err(unexpected("expected one mailto macro", inlines));
    };

    assert_eq!(mailto.target().to_string(), "mailto:joe@example.com");
    assert_plain_text(mailto.text(), "role=include")?;
    assert!(mailto.attributes().is_empty());

    Ok(())
}

#[test]
fn quoted_named_attribute_syntax_remains_link_text() -> TestResult {
    let parsed = parse_inline(
        "link:https://example.com[\"role=include\"]",
        &Options::default(),
    )?;
    let inlines = parsed
        .content()
        .inlines()
        .map(InlineRef::kind)
        .collect::<Vec<_>>();
    let [InlineKind::Link(link)] = inlines.as_slice() else {
        return Err(unexpected("expected one link macro", inlines));
    };

    assert_plain_text(link.text(), "role=include")?;
    assert!(link.attributes().is_empty());

    Ok(())
}

#[test]
fn positional_value_without_named_attribute_remains_link_text() -> TestResult {
    let parsed = parse_inline(
        "link:https://example.com[Example,positional-id]",
        &Options::default(),
    )?;
    let inlines = parsed
        .content()
        .inlines()
        .map(InlineRef::kind)
        .collect::<Vec<_>>();
    let [InlineKind::Link(link)] = inlines.as_slice() else {
        return Err(unexpected("expected one link macro", inlines));
    };

    assert_plain_text(link.text(), "Example,positional-id")?;
    assert!(link.attributes().is_empty());

    Ok(())
}

#[test]
fn link_with_text_and_attributes_parses_both() -> TestResult {
    let parsed = parse_inline(
        "link:https://example.com[Example,role=external,window=_blank]",
        &Options::default(),
    )?;
    let inlines = parsed
        .content()
        .inlines()
        .map(InlineRef::kind)
        .collect::<Vec<_>>();
    let [InlineKind::Link(link)] = inlines.as_slice() else {
        return Err(unexpected("expected one link macro", inlines));
    };

    assert_eq!(link.target().to_string(), "https://example.com");
    assert_plain_text(link.text(), "Example")?;
    assert_eq!(names(link.attributes()), ["role", "window"]);
    assert_eq!(link.roles().iter().collect::<Vec<_>>(), ["external"]);
    assert_eq!(link.window(), Some("_blank"));

    Ok(())
}

#[test]
fn url_with_text_and_attributes_parses_both() -> TestResult {
    let parsed = parse_inline(
        "https://example.com[Example,role=external,window=_blank]",
        &Options::default(),
    )?;
    let inlines = parsed
        .content()
        .inlines()
        .map(InlineRef::kind)
        .collect::<Vec<_>>();
    let [InlineKind::UrlMacro(url)] = inlines.as_slice() else {
        return Err(unexpected("expected one URL macro", inlines));
    };

    assert_eq!(url.target().to_string(), "https://example.com");
    assert_plain_text(url.text(), "Example")?;
    assert_eq!(names(url.attributes()), ["role", "window"]);
    assert_eq!(url.roles().iter().collect::<Vec<_>>(), ["external"]);
    assert_eq!(url.window(), Some("_blank"));

    Ok(())
}

#[test]
fn mailto_with_text_and_attributes_parses_both() -> TestResult {
    let parsed = parse_inline(
        "mailto:joe@example.com[Joe,role=include]",
        &Options::default(),
    )?;
    let inlines = parsed
        .content()
        .inlines()
        .map(InlineRef::kind)
        .collect::<Vec<_>>();
    let [InlineKind::Mailto(mailto)] = inlines.as_slice() else {
        return Err(unexpected("expected one mailto macro", inlines));
    };

    assert_eq!(mailto.target().to_string(), "mailto:joe@example.com");
    assert_plain_text(mailto.text(), "Joe")?;
    assert_eq!(names(mailto.attributes()), ["role"]);
    assert_eq!(mailto.roles().iter().collect::<Vec<_>>(), ["include"]);

    Ok(())
}
