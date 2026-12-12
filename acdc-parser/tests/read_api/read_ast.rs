use acdc_parser::{
    CompatibilityMode, FormatKind, Location, Options, SafeMode,
    ast::{
        BlockKind, BlockRef, ContentRef, DocumentRef, FormattedRef, InlineKind, InlineRef,
        LocationRef, ParagraphRef, SectionRef,
    },
    parse, parse_file,
};

type Error = Box<dyn std::error::Error>;

fn plain(content: ContentRef<'_>) -> Result<&str, Error> {
    let mut inlines = content.inlines();
    let Some(inline) = inlines.next() else {
        return Err("missing inline".into());
    };
    let InlineKind::Plain(text) = inline.kind() else {
        return Err("expected plain text".into());
    };
    assert!(inlines.next().is_none());
    Ok(text.text())
}

fn bold_word(bold: FormattedRef<'_>) -> Result<&str, Error> {
    plain(bold.content())
}

#[rstest::rstest]
fn read_sections_titles_and_bodies_after_the_input_is_dropped(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let parsed = {
        let input = String::from(
            "= Views\n\n== *One*\n\n.First paragraph\nHello, *world*.\n\n\
             === Child\n\nChild body.\n\n== Two\n\nSecond body.\n",
        );
        parse(
            &input,
            &Options::builder().with_compatibility_mode(mode).build()?,
        )?
    };
    assert_eq!(
        plain(parsed.document().title().ok_or("missing document title")?)?,
        "Views"
    );
    let mut roots = parsed.document().blocks();
    let Some(BlockKind::Section(first)) = roots.next().map(BlockRef::kind) else {
        return Err("missing first section".into());
    };
    assert_eq!(first.level(), 1);
    let title = first.title().ok_or("missing section title")?;
    let Some(InlineKind::Formatted(bold)) = title.inlines().next().map(InlineRef::kind) else {
        return Err("expected bold title".into());
    };
    assert_eq!(bold.kind(), FormatKind::Bold);
    assert_eq!(bold_word(bold)?, "One");
    let mut children = first.blocks();
    let Some(BlockKind::Paragraph(paragraph)) = children.next().map(BlockRef::kind) else {
        return Err("missing paragraph".into());
    };
    assert_eq!(
        plain(
            paragraph
                .metadata()
                .title()
                .ok_or("missing paragraph title")?
        )?,
        "First paragraph"
    );
    let mut body = paragraph.content().inlines();
    let Some(InlineKind::Plain(text)) = body.next().map(InlineRef::kind) else {
        return Err("missing paragraph text".into());
    };
    assert_eq!(text.text(), "Hello, ");
    let Some(InlineKind::Formatted(bold)) = body.next().map(InlineRef::kind) else {
        return Err("missing bold body text".into());
    };
    assert_eq!(bold.kind(), FormatKind::Bold);
    assert_eq!(bold_word(bold)?, "world");
    let Some(BlockKind::Section(child)) = children.next().map(BlockRef::kind) else {
        return Err("missing child section".into());
    };
    assert_eq!(child.level(), 2);
    assert_eq!(plain(child.title().ok_or("missing child title")?)?, "Child");
    assert!(children.next().is_none());
    let Some(BlockKind::Section(second)) = roots.next().map(BlockRef::kind) else {
        return Err("missing second section".into());
    };
    assert_eq!(plain(second.title().ok_or("missing second title")?)?, "Two");
    assert!(roots.next().is_none());
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[test]
fn paragraph_titles_keep_absent_and_empty_presence() -> Result<(), Error> {
    let parsed = parse("Missing.\n\n[title=\"\"]\nEmpty.", &Options::default())?;
    let paragraphs = parsed
        .document()
        .blocks()
        .map(BlockRef::kind)
        .collect::<Vec<_>>();
    let [BlockKind::Paragraph(missing), BlockKind::Paragraph(empty)] = paragraphs.as_slice() else {
        return Err("expected two paragraphs".into());
    };
    assert!(missing.metadata().title().is_none());
    assert!(empty.metadata().title().is_some_and(ContentRef::is_empty));
    assert_eq!(plain(empty.content())?, "Empty.");
    Ok(())
}

#[test]
fn borrowed_nodes_and_direct_iterators_support_shared_reads() -> Result<(), Error> {
    fn handle<T: Copy + Send + Sync>() {}
    fn iterator<I: Iterator + Send + Sync>(value: I) -> I {
        value
    }
    handle::<DocumentRef<'_>>();
    handle::<SectionRef<'_>>();
    handle::<ParagraphRef<'_>>();
    handle::<ContentRef<'_>>();
    let parsed = parse("A paragraph.", &Options::default())?;
    let blocks = iterator(parsed.document().blocks());
    std::thread::scope(|scope| {
        scope.spawn(move || assert_eq!(blocks.count(), 1));
        assert_eq!(parsed.document().blocks().count(), 1);
    });
    let Some(BlockKind::Paragraph(paragraph)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing paragraph".into());
    };
    let inlines = iterator(paragraph.content().inlines());
    std::thread::scope(|scope| {
        scope.spawn(move || assert_eq!(inlines.count(), 1));
    });
    Ok(())
}

#[test]
fn semantic_kinds_flatten_tables_and_macros() -> Result<(), Error> {
    let parsed = parse(
        "|===\n|Cell\n|===\n\nimage::block.png[Block]\n\nimage:inline.png[Inline]\n",
        &Options::default(),
    )?;
    let mut blocks = parsed.document().blocks();
    let table = blocks.next().ok_or("missing table")?;
    let BlockKind::DelimitedTable(table_view) = table.kind() else {
        return Err("expected table kind".into());
    };
    assert_eq!(table_view.location().start().line(), 1);
    assert_eq!(table.location().end().line(), 3);
    assert!(matches!(
        blocks.next().map(BlockRef::kind),
        Some(BlockKind::Image(_))
    ));
    let Some(BlockKind::Paragraph(paragraph)) = blocks.next().map(BlockRef::kind) else {
        return Err("missing inline-image paragraph".into());
    };
    let image = paragraph
        .content()
        .inlines()
        .next()
        .ok_or("missing image")?;
    assert!(matches!(image.kind(), InlineKind::Image(_)));
    assert_eq!(image.location().start().line(), 7);
    assert!(blocks.next().is_none());
    Ok(())
}

#[test]
fn locations_retain_unicode_coordinates() -> Result<(), Error> {
    let parsed = parse("é *猫*", &Options::default())?;
    let Some(BlockKind::Paragraph(paragraph)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("missing paragraph".into());
    };
    let Some(InlineKind::Formatted(bold)) =
        paragraph.content().inlines().nth(1).map(InlineRef::kind)
    else {
        return Err("missing bold span".into());
    };
    assert_eq!(bold.kind(), FormatKind::Bold);
    assert_eq!(bold.location().start().column(), 3);
    assert_eq!(bold.location().end().column(), 5);
    assert_eq!(bold.location().absolute_start(), 3);
    assert_eq!(bold.location().absolute_end(), 7);
    assert!(bold.location().start().include_chain().is_none());
    assert_eq!(
        parsed
            .resolve_location(bold.location())
            .location
            .start
            .column,
        3
    );
    Ok(())
}

#[test]
fn included_nodes_resolve_to_the_original_file() -> Result<(), Error> {
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/preprocessor");
    let primary = directory.join("include_tag_diagnostics_main.adoc");
    let parsed = parse_file(
        &primary,
        &Options::builder()
            .with_safe_mode(SafeMode::Unsafe)
            .build()?,
    )?;
    let selected = parsed
        .document()
        .blocks()
        .find_map(|block| {
            let BlockKind::Paragraph(paragraph) = block.kind() else {
                return None;
            };
            (plain(paragraph.content()).ok() == Some("Selected.")).then_some(paragraph)
        })
        .ok_or("missing selected paragraph")?;
    let source = parsed.resolve_location(selected.location());
    assert_eq!(
        source.file,
        Some(directory.join("include_tag_diagnostics_target.adoc"))
    );
    assert_eq!(source.location.start.line, 2);
    assert_eq!(
        selected
            .location()
            .start()
            .include_chain()
            .ok_or("missing include chain")?
            .last(),
        Some("include_tag_diagnostics_target.adoc")
    );
    let first = parsed
        .document()
        .blocks()
        .next()
        .ok_or("missing primary block")?;
    assert_eq!(
        parsed.resolve_location(first.location()).file,
        Some(primary)
    );
    Ok(())
}

#[test]
fn reads_preserve_json_catalogs_and_diagnostics() -> Result<(), Error> {
    let parsed = parse(
        "= Views\n:toc:\n\n[[one]]\n== One\n\nText footnote:[Note] and <<one>>.\n",
        &Options::default(),
    )?;
    let json = serde_json::to_value(parsed.document())?;
    let warnings = format!("{:?}", parsed.warnings());
    let footnotes = parsed.document().footnotes().count();
    let references = parsed.document().references().iter().count();
    let toc_entries = parsed.document().toc_entries().count();
    assert_eq!(footnotes, 1);
    assert!(references > 0);
    assert_eq!(toc_entries, 1);
    for _ in 0..2 {
        for block in parsed.document().blocks() {
            if let BlockKind::Section(section) = block.kind() {
                assert_eq!(plain(section.title().ok_or("missing title")?)?, "One");
                for child in section.blocks() {
                    if let BlockKind::Paragraph(paragraph) = child.kind() {
                        assert!(
                            paragraph
                                .content()
                                .inlines()
                                .any(|inline| matches!(inline.kind(), InlineKind::Footnote(_)))
                        );
                    }
                }
            }
        }
    }
    assert_eq!(serde_json::to_value(parsed.document())?, json);
    assert_eq!(format!("{:?}", parsed.warnings()), warnings);
    assert_eq!(parsed.document().footnotes().count(), footnotes);
    assert_eq!(parsed.document().references().iter().count(), references);
    assert_eq!(parsed.document().toc_entries().count(), toc_entries);
    Ok(())
}

#[test]
fn copied_source_span_keeps_provenance_after_its_owner_is_dropped() {
    let mut expected = Location::default();
    expected.absolute_start = 41;
    expected.absolute_end = 73;
    expected.start.line = 7;
    expected.start.column = 3;
    expected.start.file = Some(std::sync::Arc::new(vec![
        "part.adoc".into(),
        "nested/é.adoc".into(),
    ]));
    expected.end.line = 8;
    expected.end.column = 5;
    expected.end.file = expected.start.file.clone();
    let copied = {
        let owner = expected.clone();
        Location::from(LocationRef::from(&owner))
    };
    assert_eq!(copied, expected);
}
