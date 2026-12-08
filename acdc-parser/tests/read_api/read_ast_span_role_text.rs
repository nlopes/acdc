use acdc_parser::{
    FormatKind, Options, ParseResult,
    ast::{BlockKind, FormattedRef, InlineKind},
    parse,
};

type Error = Box<dyn std::error::Error>;

/// Each span kind with its markup, in source order.
const KINDS: [(FormatKind, &str); 8] = [
    (FormatKind::Bold, "*x*"),
    (FormatKind::Italic, "_x_"),
    (FormatKind::Monospace, "`x`"),
    (FormatKind::Highlight, "#x#"),
    (FormatKind::Subscript, "~x~"),
    (FormatKind::Superscript, "^x^"),
    (FormatKind::DoubleQuoted, "\"`x`\""),
    (FormatKind::SingleQuoted, "'`x`'"),
];

fn spans(parsed: &ParseResult) -> Result<Vec<FormattedRef<'_>>, Error> {
    let BlockKind::Paragraph(paragraph) =
        parsed.document().blocks().next().ok_or("paragraph")?.kind()
    else {
        return Err("paragraph".into());
    };
    Ok(paragraph
        .content()
        .inlines()
        .filter_map(|inline| {
            if let InlineKind::Formatted(span) = inline.kind() {
                Some(span)
            } else {
                None
            }
        })
        .collect())
}

#[test]
fn span_roles_read_as_tokens_with_optional_presence() -> Result<(), Error> {
    for (role, expected) in [
        (None, &[][..]),
        (Some("one\ttwo\u{2003}one"), &["one", "two\u{2003}one"]),
        (Some("\"one\" &amp; <two>"), &["\"one\"", "&amp;", "<two>"]),
    ] {
        let source = KINDS
            .map(|(_, markup)| {
                role.map_or_else(|| markup.to_owned(), |role| format!("[{role}]{markup}"))
            })
            .join(" ");
        let parsed = parse(&source, &Options::default())?;
        let spans = spans(&parsed)?;
        assert_eq!(spans.len(), KINDS.len(), "{source}");
        for (span, (kind, _)) in spans.into_iter().zip(KINDS) {
            assert_eq!(span.kind(), kind);
            assert_eq!(span.roles().iter().collect::<Vec<_>>(), expected);
            assert_eq!(span.roles().is_present(), role.is_some());
            assert_eq!(span.attributes().contains("role"), role.is_some());
        }
    }
    Ok(())
}

#[test]
fn role_tokens_borrow_the_document_after_the_handle_is_dropped() -> Result<(), Error> {
    let parsed = parse("[one\ttwo\u{2003}one]*x*", &Options::default())?;
    let tokens = {
        let span = *spans(&parsed)?.first().ok_or("span")?;
        span.roles().iter().collect::<Vec<_>>()
    };
    assert_eq!(tokens, ["one", "two\u{2003}one"]);
    let span = *spans(&parsed)?.first().ok_or("span")?;
    assert_eq!(
        tokens.first().map(|token| token.as_ptr()),
        span.roles().iter().next().map(str::as_ptr)
    );
    Ok(())
}
