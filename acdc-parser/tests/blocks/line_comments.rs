use std::path::Path;

use acdc_parser::{
    CompatibilityMode, Options, SafeMode,
    ast::{BlockKind, BlockRef, InlineKind, StructuralRef},
    parse,
};

type Error = Box<dyn std::error::Error>;

#[rstest::rstest]
#[case::direct("// hidden")]
#[case::generated("ifndef::absent[// hidden]")]
#[case::included("include::middle.adoc[]")]
fn comments_preserve_the_next_span(#[case] middle: &str) -> Result<(), Error> {
    let dir = tempfile::tempdir()?;
    std::fs::write(dir.path().join("middle.adoc"), "// hidden\n")?;
    let input = format!("First\n{middle}\n*Last*");
    let opts = Options::builder()
        .with_safe_mode(SafeMode::Safe)
        .with_base_dir(dir.path())
        .build()?;
    let parsed = parse(&input, &opts)?;
    assert_eq!(parsed.preprocessed_source(), "First\n// hidden\n*Last*");
    let [BlockKind::Paragraph(p)] = &*parsed
        .document()
        .blocks()
        .map(BlockRef::kind)
        .collect::<Vec<_>>()
    else {
        return Err("expected one paragraph".into());
    };
    assert_eq!(p.source_text(), Some("First\n*Last*"));
    let [first, last] = &*p.content().inlines().collect::<Vec<_>>() else {
        return Err("expected text and bold span".into());
    };
    assert!(matches!(first.kind(), InlineKind::Plain(t) if t.text() == "First\n"));
    assert!(matches!(last.kind(), InlineKind::Formatted(_)));
    let span = last.location();
    assert_eq!(span.start().line(), 3);
    assert_eq!(
        input.get(span.absolute_start()..=span.absolute_end()),
        Some("*Last*")
    );
    Ok(())
}

#[rstest::rstest]
#[case::verse("[verse]")]
#[case::resolved(":kind: verse\n\n[{kind}]")]
#[case::after_table("|===\n| Row\n|===\n:kind: verse\n[{kind}]")]
#[case::after_comment("////\nComment\n////\n:kind: verse\n[{kind}]")]
#[case::after_break("'''\n:kind: verse\n[{kind}]")]
#[case::author("= Title\nJane Doe\n:kind: verse\n\n[{kind}]")]
#[case::revision("= Title\nJane Doe\nv1.0, 2025-11-18\n:kind: verse\n\n[{kind}]")]
fn verse_and_quote_read_the_same_lines_differently(#[case] metadata: &str) -> Result<(), Error> {
    let body = "// First\nText\n// Last\n";
    let input = format!("{metadata}\n____\n{body}____\n\n[quote]\n____\nText\n// Last\n____");
    let parsed = parse(&input, &Options::default())?;
    let mut blocks = parsed
        .document()
        .blocks()
        .map(BlockRef::kind)
        .filter(|kind| {
            matches!(
                kind,
                BlockKind::DelimitedVerse(_) | BlockKind::DelimitedQuote(_)
            )
        });
    let (Some(BlockKind::DelimitedVerse(verse)), Some(BlockKind::DelimitedQuote(quote))) =
        (blocks.next(), blocks.next())
    else {
        return Err("expected verse and quote".into());
    };
    assert!(blocks.next().is_none());
    assert_eq!(verse.source_text(), Some(body));
    let Some(BlockKind::Paragraph(p)) = quote.blocks().next().map(BlockRef::kind) else {
        return Err("expected quoted paragraph".into());
    };
    assert_eq!(p.source_text(), Some("Text"));
    assert_eq!(p.location().end().line(), p.location().start().line());
    Ok(())
}

#[test]
fn draft_passes_comments_to_the_block_parser() -> Result<(), Error> {
    let options = Options::builder()
        .with_compatibility_mode(CompatibilityMode::Draft)
        .build()?;
    let input = "First\n// hidden\nLast\n\n[verse]\n____\nFirst\n// hidden\nLast\n____";
    let parsed = parse(input, &options)?;
    assert_eq!(parsed.preprocessed_source(), input);
    let Some(BlockKind::Paragraph(p)) = parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("expected paragraph".into());
    };
    assert_eq!(p.source_text(), Some("First\nLast"));
    Ok(())
}

#[rstest::rstest]
#[case("* First")]
#[case(". First")]
#[case("Term:: First")]
#[case("<1> First")]
fn comments_do_not_split_list_text(#[case] start: &str) -> Result<(), Error> {
    let input = format!("{start}\n// footnote:[hidden]\n// another\n_Last_");
    let parsed = parse(&input, &Options::default())?;
    let [block] = &*parsed.document().blocks().collect::<Vec<_>>() else {
        return Err("expected one list".into());
    };
    let principal = if let BlockKind::OrderedList(list) = block.kind() {
        list.items().next().ok_or("ordered item")?.principal()
    } else if let BlockKind::UnorderedList(list) = block.kind() {
        list.items().next().ok_or("unordered item")?.principal()
    } else if let BlockKind::DescriptionList(list) = block.kind() {
        list.items()
            .next()
            .ok_or("term")?
            .definition()
            .ok_or("definition")?
            .principal()
            .ok_or("principal")?
    } else if let BlockKind::CalloutList(list) = block.kind() {
        list.items().next().ok_or("callout")?.principal()
    } else {
        return Err("expected a list".into());
    };
    assert_eq!(parsed.document().footnotes().count(), 0);
    let [first, last] = &*principal.inlines().collect::<Vec<_>>() else {
        return Err("expected text and italic span".into());
    };
    assert!(matches!(first.kind(), InlineKind::Plain(t) if t.text() == "First\n"));
    assert!(matches!(last.kind(), InlineKind::Formatted(_)));
    assert_eq!(last.location().start().line(), 4);
    Ok(())
}

#[test]
fn only_full_comment_lines_are_ignored() -> Result<(), Error> {
    let input =
        "First // inline\n/// triple\n // indented\n// footnote:[hidden]\n// hidden\nLast\n// tail";
    let parsed = parse(input, &Options::default())?;
    let Some(BlockKind::Paragraph(p)) = parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("expected paragraph".into());
    };
    assert_eq!(
        p.source_text(),
        Some("First // inline\n/// triple\n // indented\nLast")
    );
    assert_eq!(parsed.document().footnotes().count(), 0);
    assert_eq!(p.location().end().line(), 6);
    Ok(())
}

#[test]
fn directives_in_buffered_quote_bodies_run_before_comment_parsing() -> Result<(), Error> {
    for style in ["verse", "quote"] {
        let input =
            format!("[{style}]\n____\nFirst\n////\nifndef::missing[Selected]\n////\nLast\n____");
        let parsed = parse(&input, &Options::default())?;
        assert_eq!(parsed.conditionals().count(), 1);
        assert!(parsed.preprocessed_source().contains("Selected\n////"));
    }
    Ok(())
}

fn paragraphs(source: &str, options: &Options) -> Result<String, Error> {
    let parsed = parse(source, options)?;
    let mut paragraphs = Vec::new();
    for node in parsed.document().descendants() {
        if let StructuralRef::Block(block) = node
            && let BlockKind::Paragraph(p) = block.kind()
            && let Some(text) = p.source_text()
        {
            paragraphs.push(text);
        }
    }
    Ok(paragraphs.join("\n"))
}

#[test]
fn styled_paragraph_comments_respect_metadata_and_boundaries() -> Result<(), Error> {
    for metadata in [
        "[source,text]",
        "[listing.role#id%nowrap]",
        "[style=literal]",
        "[\"verse\"]\n[#id]\n.Title",
        ":kind: source\n[{kind}]",
    ] {
        for (prefix, boundary) in [
            ("", "\n"),
            ("", "+"),
            ("====\n", "===="),
            ("--\n", "--"),
            ("****\n", "****"),
        ] {
            let source = format!(
                "{prefix}{metadata}\n// leading\ncode\n// visible\n{boundary}\nordinary\n// hidden\nafter"
            );
            let result = paragraphs(&source, &Options::default())?;
            assert!(result.contains("// visible"), "{source}: {result}");
            assert!(!result.contains("// leading"), "{source}: {result}");
            assert!(!result.contains("// hidden"), "{source}: {result}");
        }
    }
    for prefix in [
        "[source]\n[quote]",
        "[source]\n== Section",
        "[source]\n\n[normal]",
    ] {
        let source = format!("{prefix}\nordinary\n// hidden\nafter");
        let result = paragraphs(&source, &Options::default())?;
        assert!(!result.contains("// hidden"), "{source}: {result}");
    }
    Ok(())
}

#[test]
fn styled_paragraph_comments_respect_setext_headings() -> Result<(), Error> {
    let options = Options::builder().build()?;
    for title in ["= Title", "Title\n====="] {
        let source = format!("{title}\n\n[source]\nHeading\n-------\nordinary\n// hidden\ntail");
        let result = paragraphs(&source, &options)?;
        assert!(!result.contains("// hidden"), "{source}: {result}");
        let result = parse(
            &source,
            &Options::builder()
                .with_compatibility_mode(CompatibilityMode::Draft)
                .build()?,
        )?;
        assert_eq!(result.preprocessed_source(), source);
    }
    for source in [
        "[source]\nfirst\nHeading\n-------\n// visible",
        "[source]\n+\ncode\n// visible",
    ] {
        let result = paragraphs(source, &options)?;
        assert!(result.contains("// visible"), "{source}: {result}");
    }
    Ok(())
}

#[test]
fn styled_paragraph_comments_cross_selected_and_nested_includes() -> Result<(), Error> {
    let options = Options::builder()
        .with_safe_mode(SafeMode::Unsafe)
        .with_base_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/tests"))
        .build()?;
    let source = include_str!("../../fixtures/tests/styled_paragraph_comment_includes.adoc");
    let result = paragraphs(source, &options)?;
    for visible in [
        "// I02", "// I04", "// I05", "// I07", "// I09", "// I14", "// I16", "// I18",
    ] {
        assert!(result.contains(visible), "missing {visible}: {result}");
    }
    assert!(!result.contains("HIDDEN"), "{result}");
    assert_eq!(result.matches("// I02").count(), 2);
    assert_eq!(result.matches("// I04").count(), 3);
    Ok(())
}

#[test]
fn styled_paragraph_comments_follow_emitted_conditional_content() -> Result<(), Error> {
    for middle in [
        "ifdef::missing[]\n\n[quote]\n////\nendif::[]",
        "ifndef::missing[code]",
    ] {
        let source = format!("[source]\ncode\n{middle}\n// visible");
        let result = paragraphs(&source, &Options::default())?;
        assert!(result.ends_with("// visible"), "{result}");
    }
    let source = "[source]\nifndef::missing[code]\n// visible\n\nordinary\n// hidden";
    let result = paragraphs(source, &Options::default())?;
    assert_eq!(result, "code\n// visible\nordinary");
    Ok(())
}

#[test]
fn normal_style_filters_before_removing_indentation() -> Result<(), Error> {
    let source = "[normal]\n  First\n// hidden\n  *Last*";
    let parsed = parse(source, &Options::default())?;
    let Some(BlockKind::Paragraph(p)) = parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("expected paragraph".into());
    };
    assert_eq!(p.source_text(), Some("  First\n  *Last*"));
    let last = p.content().inlines().last().ok_or("bold span")?;
    assert_eq!(last.location().start().line(), 4);
    assert_eq!(last.location().start().column(), 3);
    Ok(())
}

#[test]
fn indented_literal_retains_slash_lines() -> Result<(), Error> {
    let input = "  First\n// visible\n  Last";
    let parsed = parse(input, &Options::default())?;
    let Some(BlockKind::Paragraph(p)) = parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("expected literal paragraph".into());
    };
    assert!(
        p.source_text()
            .is_some_and(|text| text.contains("// visible"))
    );
    Ok(())
}

#[rstest::rstest]
#[case::list_sibling("* First\n+\nMore\n* Second\n[verse]\n\n")]
#[case::author("= Doc\n[verse]\n\n")]
#[case::discrete(
    "= Doc\n:kind: quote\n\n[discrete]\n= Interlude\nText\n:kind: verse\n\n[{kind}]\n"
)]
fn text_that_looks_like_metadata_cannot_change_a_quote(#[case] before: &str) -> Result<(), Error> {
    let source = format!("{before}____\nFirst\n// hidden\nLast\n____");
    let result = paragraphs(&source, &Options::default())?;
    assert!(result.ends_with("First\nLast"), "{result}");
    Ok(())
}

#[rstest::rstest]
#[case::header("= Doc\n////\nComment\n////\nJane Doe")]
#[case::heading("==\tHeading")]
fn accepted_style_preserves_listing_text(#[case] prefix: &str) -> Result<(), Error> {
    let source = format!("{prefix}\n:kind: source\n\n[{{kind}}]\n--\nFirst\n// code\nLast\n--");
    let parsed = parse(&source, &Options::default())?;
    let text = parsed.document().descendants().find_map(|node| {
        if let StructuralRef::Block(block) = node
            && let BlockKind::DelimitedListing(listing) = block.kind()
        {
            return listing.source_text();
        }
        None
    });
    assert_eq!(text, Some("First\n// code\nLast\n"));
    Ok(())
}

#[rstest::rstest]
#[case::ordered(". Before")]
#[case::unordered("* Before")]
fn table_after_a_list_preserves_slash_lines_in_the_next_listing(
    #[case] first: &str,
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let source = format!(
        "****\n{first}\n\n|===\n| Cell\n// hidden\n|===\n\n----\nText\n// literal\n----\n****"
    );
    let options = Options::builder().with_compatibility_mode(mode).build()?;
    let parsed = parse(&source, &options)?;
    let Some(BlockKind::DelimitedSidebar(sidebar)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("expected sidebar".into());
    };
    let Some(BlockKind::DelimitedListing(listing)) = sidebar.blocks().last().map(BlockRef::kind)
    else {
        return Err("expected listing after the table".into());
    };
    assert_eq!(listing.source_text(), Some("Text\n// literal\n"));
    assert_eq!(
        parsed.preprocessed_source(),
        if mode == CompatibilityMode::Draft {
            source
        } else {
            source.replace("// hidden\n", "")
        }
    );
    Ok(())
}

#[test]
fn comments_do_not_register_footnotes_or_shift_the_next_one() -> Result<(), Error> {
    let input = "First\n// footnote:[hidden]\nLast footnote:[visible]";
    let parsed = parse(input, &Options::default())?;
    assert_eq!(parsed.document().footnotes().count(), 1);
    let Some(BlockKind::Paragraph(p)) = parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("expected paragraph".into());
    };
    let last = p.content().inlines().last().ok_or("footnote")?;
    assert_eq!(last.location().start().line(), 3);
    Ok(())
}

#[rstest::rstest]
#[case::document("Term::", "// ignored")]
#[case::section("== Heading\n\nTerm::", "// ignored\n// also ignored\n")]
fn comments_after_a_bare_term_do_not_extend_enclosing_spans(
    #[case] source: &str,
    #[case] comments: &str,
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let options = Options::builder().with_compatibility_mode(mode).build()?;
    let input = format!("{source}\n{comments}");
    let parsed = parse(&input, &options)?;
    let document = parsed.document();
    let outer = document.blocks().next().ok_or("missing list or section")?;
    let list = if let BlockKind::Section(section) = outer.kind() {
        section.blocks().next().ok_or("missing list")?
    } else {
        outer
    };
    let BlockKind::DescriptionList(items) = list.kind() else {
        return Err("expected description list".into());
    };
    assert!(
        items
            .items()
            .next()
            .ok_or("missing term")?
            .definition()
            .is_none()
    );
    for span in [list.location(), outer.location(), document.location()] {
        assert_eq!(span.absolute_end(), source.len() - 1);
        assert_eq!(span.end().line() as usize, source.lines().count());
        assert_eq!(span.end().column(), 6);
    }
    Ok(())
}

#[test]
fn verse_with_table_fences_keeps_slash_lines() -> Result<(), Error> {
    let body = "|===\nFirst\n// visible\n|===\n";
    for prefix in ["", "ifndef::absent[]\n"] {
        let suffix = if prefix.is_empty() { "" } else { "\nendif::[]" };
        let input = format!("{prefix}[verse]\n____\n{body}____{suffix}");
        let parsed = parse(&input, &Options::default())?;
        let Some(BlockKind::DelimitedVerse(verse)) =
            parsed.document().blocks().next().map(BlockRef::kind)
        else {
            return Err("expected verse".into());
        };
        assert_eq!(verse.source_text(), Some(body));
    }
    Ok(())
}
