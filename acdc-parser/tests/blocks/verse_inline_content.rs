use acdc_parser::{
    CompatibilityMode, FormatKind, Options,
    ast::{BlockKind, BlockRef, InlineKind, InlineRef},
    parse,
};

type Error = Box<dyn std::error::Error>;

#[rstest::rstest]
#[case::verse("[verse]", "____")]
#[case::attributed("[verse,Author,Title]", "_____")]
#[case::attribute(":kind: verse\n\n[{kind}]", "____")]
#[case::open("[verse]", "--")]
fn delimited_verse_keeps_tag_comments_only_inside_the_block(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[case] style: &str,
    #[case] fence: &str,
) -> Result<(), Error> {
    let text = "First\n// tag::x[]\nMiddle\n// end::x[]\nLast";
    let source = format!("{style}\n{fence}\n{text}\n{fence}\n\n[quote]\n____\n{text}\n____");
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let mut blocks = parsed.document().blocks().map(BlockRef::kind);
    let Some(BlockKind::DelimitedVerse(verse)) = blocks.next() else {
        return Err("expected verse".into());
    };
    assert!(
        matches!(verse.content().inlines().next().map(InlineRef::kind), Some(InlineKind::Plain(plain)) if plain.text() == text)
    );
    assert!(matches!(blocks.next(), Some(BlockKind::DelimitedQuote(_))));
    assert!(
        parsed
            .preprocessed_source()
            .ends_with("____\nFirst\nMiddle\nLast\n____")
    );
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
#[case::list("* Item\n[verse]")]
#[case::paragraph(":kind: quote\n\nBody\n:kind: verse\n\n[{kind}]")]
fn paragraph_text_does_not_change_a_quote_to_verse(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[case] prefix: &str,
) -> Result<(), Error> {
    let source = format!("{prefix}\n\n____\nFirst\n// tag::x[]\nLast\n// end::x[]\n____");
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    assert!(matches!(
        parsed.document().blocks().last().map(BlockRef::kind),
        Some(BlockKind::DelimitedQuote(_))
    ));
    assert!(
        parsed
            .preprocessed_source()
            .ends_with("____\nFirst\nLast\n____")
    );
    Ok(())
}

#[rstest::rstest]
fn verse_inline_locations_and_catalogs_follow_the_source(
    #[values("\n", "\r\n")] newline: &str,
) -> Result<(), Error> {
    let source = "= Verse\n:value: expanded\n\n[verse]\n____\nÉva *Bold* {value}\n  link:https://example.org[Link]\n\nanchor:target[]footnote:note[Verse note.] ((Term))\n____\n\nReuse footnote:note[].\n"
        .replace('\n', newline);
    let parsed = parse(&source, &Options::default())?;
    let Some(BlockKind::DelimitedVerse(block)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("expected verse block".into());
    };
    let nodes = block.content();
    assert!(nodes.inlines().any(
        |node| matches!(node.kind(), InlineKind::Formatted(span) if span.kind() == FormatKind::Bold)
    ));
    for expected in [
        "*Bold*",
        "link:https://example.org[Link]",
        "footnote:note[Verse note.]",
        "((Term))",
        "anchor:target[]",
    ] {
        assert!(
            nodes.inlines().any(|node| {
                let location = node.location();
                parsed
                    .preprocessed_source()
                    .get(location.absolute_start()..=location.absolute_end())
                    == Some(expected)
            }),
            "missing complete source span: {expected}"
        );
    }
    let [note] = &*parsed.document().footnotes().collect::<Vec<_>>() else {
        return Err("expected one reused footnote".into());
    };
    assert!(!note.content().is_empty());
    assert_eq!(note.number(), 1);
    Ok(())
}

#[test]
fn verse_explicit_substitutions_follow_the_feature_contract() -> Result<(), Error> {
    let source = "[verse,subs=\"none\"]\n____\n*Bold* footnote:[Inactive.]\n____\n";
    let parsed = parse(source, &Options::default())?;
    assert_eq!(parsed.document().footnotes().count(), 0);
    Ok(())
}
