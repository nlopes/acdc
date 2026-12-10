use acdc_parser::{
    CompatibilityMode, FormatKind, NestingLimits, Options, WarningKind,
    ast::{BlockKind, BlockRef, InlineKind, InlineRef},
    parse, parse_inline, parse_inline_formatting, parse_inline_formatting_with_limits,
};

type Error = Box<dyn std::error::Error>;

#[rstest::rstest]
#[case(include_str!("../../fixtures/tests/compatibility_standalone_inlines.adoc"), &[1, 1])]
#[case(include_str!("../../fixtures/tests/compatibility_standalone_inline_recovery.adoc"), &[])]
fn standalone_fragments_use_document_inline_semantics(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[case] source: &str,
    #[case] expected_footnotes: &[u32],
) -> Result<(), Error> {
    let source = source.trim_end_matches('\n');
    let options = Options::builder().with_compatibility_mode(mode).build()?;
    let document = parse(source, &options)?;
    let [BlockKind::Paragraph(_)] = &*document
        .document()
        .blocks()
        .map(BlockRef::kind)
        .collect::<Vec<_>>()
    else {
        return Err("expected one paragraph".into());
    };
    let fragment = parse_inline(source, &options)?;
    assert_eq!(
        &serde_json::to_value(fragment.content())?,
        serde_json::to_value(document.document())?
            .pointer("/blocks/0/inlines")
            .ok_or("missing paragraph inlines")?
    );
    assert_eq!(fragment.warnings(), document.warnings());
    let footnotes: Vec<_> = fragment
        .content()
        .inlines()
        .filter_map(|node| {
            if let InlineKind::Footnote(note) = node.kind() {
                Some(note.number())
            } else {
                None
            }
        })
        .collect();
    assert_eq!(footnotes, expected_footnotes);
    Ok(())
}

#[rstest::rstest]
#[case("")]
#[case(" ")]
#[case("\n")]
#[case(" \t\n π \n \t")]
fn standalone_fragments_preserve_surrounding_whitespace(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[case] source: &str,
) -> Result<(), Error> {
    let parsed = parse_inline(
        source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let mut text = String::new();
    for node in parsed.content().inlines() {
        let InlineKind::Plain(plain) = node.kind() else {
            return Err("expected literal whitespace".into());
        };
        text.push_str(plain.text());
        let location = plain.location();
        assert_eq!(
            &source[location.absolute_start()..=location.absolute_end()],
            plain.text()
        );
    }
    assert_eq!(text, source);
    Ok(())
}

#[rstest::rstest]
fn standalone_attribute_expansion_obeys_the_selected_mode(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .with_attribute("word", "*selected*")
        .build()?;
    let source = "π {word} (C)";
    let parsed = parse_inline(source, &options)?;
    assert!(
        parsed
            .content()
            .inlines()
            .any(|node| matches!(node.kind(), InlineKind::Symbol(_)))
    );
    let bold = parsed
        .content()
        .inlines()
        .any(|node| matches!(node.kind(), InlineKind::Formatted(span) if span.kind() == FormatKind::Bold));
    assert_eq!(bold, mode == CompatibilityMode::Draft);
    for node in parsed.content().inlines() {
        let location = node.location();
        assert!(location.absolute_start() <= location.absolute_end());
        assert!(location.absolute_end() < source.len());
    }
    Ok(())
}

#[rstest::rstest]
fn inline_nesting_limit_preserves_text_and_following_formatting(
    #[values("*", "#", "`")] marker: &str,
) -> Result<(), Error> {
    let run = marker.repeat(24);
    let source = format!("π {run} and _after_");
    for parsed in [
        parse_inline(&source, &Options::default())?,
        parse_inline_formatting(&source),
    ] {
        let [warning] = parsed.warnings() else {
            return Err("expected one nesting warning".into());
        };
        assert!(
            matches!(&warning.kind, WarningKind::ContentRecovery { message } if message.contains("inline nesting"))
        );
        let location = &warning
            .source_location()
            .ok_or("missing warning location")?
            .location;
        assert_eq!((location.start.column, location.end.column), (11, 18));
        let mut nodes = parsed.content().inlines();
        assert!(
            matches!(nodes.next_back().map(InlineRef::kind), Some(InlineKind::Formatted(span)) if span.kind() == FormatKind::Italic)
        );
        let mut node = nodes.nth(1).ok_or("missing nested span")?;
        for _ in 0..8 {
            let InlineKind::Formatted(span) = node.kind() else {
                return Err("missing formatting".into());
            };
            node = span.content().inlines().next().ok_or("empty span")?;
        }
        assert!(
            matches!(node.kind(), InlineKind::Plain(plain) if plain.text() == marker.repeat(8))
        );
    }
    Ok(())
}

#[rstest::rstest]
fn document_inline_nesting_limit_locates_each_recovery(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let text = format!("Words {}.", "*".repeat(24));
    let source = format!(
        "= {text}\n\n.{text}\n{text}\n\n* {text}\n\n|===\n|{text}\n|===\n\n[subs=quotes]\n----\n{text}\n----"
    );
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let recovered: Vec<_> = parsed
        .warnings()
        .iter()
        .filter_map(|warning| {
            if let WarningKind::ContentRecovery { message } = &warning.kind
                && message.contains("inline nesting")
            {
                return Some(warning.source_location()?.location.start.line);
            }
            None
        })
        .collect();
    assert_eq!(recovered, [1, 3, 4, 6, 9, 14]);
    Ok(())
}

#[test]
fn nesting_limit_setters_preserve_the_other_depth() -> Result<(), Error> {
    let defaults = NestingLimits::default();
    let inline = Options::builder().with_max_inline_depth(3).build()?;
    let block = Options::builder().with_max_block_depth(5).build()?;
    assert_eq!(inline.nesting_limits.block, defaults.block);
    assert_eq!(block.nesting_limits.inline, defaults.inline);

    let inline_first = inline.into_builder().with_max_block_depth(5).build()?;
    let block_first = block.into_builder().with_max_inline_depth(3).build()?;
    let expected = NestingLimits {
        inline: 3,
        block: 5,
    };
    assert_eq!(inline_first.nesting_limits, expected);
    assert_eq!(block_first.nesting_limits, expected);
    Ok(())
}

#[test]
fn caller_nesting_limits_control_inline_recovery() -> Result<(), Error> {
    let text = "Text *bold _italic_*.";
    for (inline, recovered) in [(0, true), (1, true), (2, false), (24, false)] {
        let limits = NestingLimits { inline, block: 0 };
        let options = Options::builder()
            .with_nesting_limits(limits)
            .build()?
            .into_static()
            .into_builder()
            .build()?;
        assert_eq!(options.nesting_limits, limits);
        for parsed in [
            parse_inline(text, &options)?,
            parse_inline_formatting_with_limits(text, limits),
        ] {
            assert_eq!(parsed.warnings().len(), usize::from(recovered));
            if let Some(warning) = parsed.warnings().first() {
                assert!(
                    matches!(&warning.kind, WarningKind::ContentRecovery { message }
                    if message.contains(&format!("exceeds the limit of {inline}")))
                );
            }
            if inline == 0 {
                assert!(
                    matches!(parsed.content().inlines().next().map(InlineRef::kind),
                    Some(InlineKind::Plain(plain)) if plain.text() == text)
                );
            }
        }
    }
    Ok(())
}
