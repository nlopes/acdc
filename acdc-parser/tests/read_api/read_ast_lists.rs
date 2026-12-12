use acdc_parser::{
    CalloutMarkerKind, CompatibilityMode, FormatKind, ListItemCheckedStatus, Options, SafeMode,
    ast::{AttributeValueRef, BlockKind, ContentRef, InlineKind},
    parse, parse_file,
};

type Error = Box<dyn std::error::Error>;

fn text(content: ContentRef<'_>) -> Result<String, Error> {
    let mut result = String::new();
    for inline in content.inlines() {
        let kind = inline.kind();
        if let InlineKind::Plain(node) = kind {
            result.push_str(node.text());
        } else if let InlineKind::Formatted(node) = kind
            && node.kind() == FormatKind::Bold
        {
            result.push_str(&text(node.content())?);
        } else if let InlineKind::Raw(node) = kind {
            result.push_str(node.text());
        } else {
            return Err("unexpected test content".into());
        }
    }
    Ok(result)
}

#[rstest::rstest]
fn unordered_items_keep_principal_blocks_markers_and_checklist_states(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let parsed = parse(
        ".Tasks\n[#tasks,role=todo,options=custom]\n* [ ] *First*\n+\nAttached.\n+\n** [x] Nested\n* Plain\n",
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let BlockKind::UnorderedList(list) = parsed.document().blocks().next().ok_or("list")?.kind()
    else {
        return Err("unordered list".into());
    };
    assert_eq!(text(list.metadata().title().ok_or("title")?)?, "Tasks");
    assert_eq!(list.metadata().id().ok_or("id")?.as_str(), "tasks");
    assert_eq!(list.marker(), "*");
    assert!(list.metadata().roles().contains("todo"));
    assert!(list.metadata().options().contains("custom"));
    assert_eq!(
        list.metadata().attributes().get("title"),
        list.metadata().title().map(AttributeValueRef::Content)
    );
    let mut items = list.items();
    let first = items.next().ok_or("first")?;
    assert_eq!(text(first.principal())?, "First");
    assert_eq!(first.checked(), Some(ListItemCheckedStatus::Unchecked));
    assert_eq!(first.marker(), "*");
    let mut attached = first.blocks();
    let BlockKind::Paragraph(paragraph) = attached.next().ok_or("paragraph")?.kind() else {
        return Err("paragraph".into());
    };
    assert_eq!(text(paragraph.content())?, "Attached.");
    let BlockKind::UnorderedList(nested) = attached.next().ok_or("nested")?.kind() else {
        return Err("nested".into());
    };
    let child = nested.items().next().ok_or("child")?;
    assert_eq!(child.checked(), Some(ListItemCheckedStatus::Checked));
    assert_eq!(child.marker(), "**");
    assert!(child.level() > first.level());
    let second = items.next().ok_or("second")?;
    assert_eq!(text(second.principal())?, "Plain");
    assert_eq!(second.checked(), None);
    assert!(second.blocks().next().is_none());
    assert!(items.next().is_none());
    assert_eq!(parsed.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn ordered_lists_preserve_numbering_controls_without_rendering_numbers(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let parsed = parse(
        "[loweralpha,start=3]\n. First\n. [x] Literal checkbox\n",
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let BlockKind::OrderedList(list) = parsed.document().blocks().next().ok_or("list")?.kind()
    else {
        return Err("ordered list".into());
    };
    assert_eq!(list.metadata().style(), Some("loweralpha"));
    assert_eq!(
        list.metadata().attributes().get("start"),
        Some(AttributeValueRef::Text("3"))
    );
    assert_eq!(list.marker(), ".");
    let mut items = list.items();
    assert_eq!(items.next().ok_or("first")?.marker(), ".");
    let second = items.next().ok_or("second")?;
    assert_eq!(second.checked(), None);
    assert_eq!(text(second.principal())?, "[x] Literal checkbox");
    Ok(())
}

#[rstest::rstest]
fn description_entries_keep_terms_principal_text_and_attached_blocks(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let parsed = parse(
        "[horizontal]\n*First*::\nSecond:: Principal\n+\nAttached.\n\nThird:: Last\n",
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let BlockKind::DescriptionList(list) = parsed.document().blocks().next().ok_or("list")?.kind()
    else {
        return Err("description list".into());
    };
    assert_eq!(list.metadata().style(), Some("horizontal"));
    let mut items = list.items();
    let first = items.next().ok_or("first")?;
    let mut terms = first.terms();
    assert_eq!(text(terms.next().ok_or("first term")?.content())?, "First");
    let second = terms.next().ok_or("second term")?;
    assert_eq!(text(second.content())?, "Second");
    assert_eq!(second.delimiter(), "::");
    assert!(terms.next().is_none());
    let definition = first.definition().ok_or("definition")?;
    assert_eq!(
        text(definition.principal().ok_or("principal")?)?,
        "Principal"
    );
    let BlockKind::Paragraph(attached) = definition.blocks().next().ok_or("attached")?.kind()
    else {
        return Err("paragraph".into());
    };
    assert_eq!(text(attached.content())?, "Attached.");
    assert_eq!(
        text(
            items
                .next()
                .ok_or("third")?
                .terms()
                .next()
                .ok_or("term")?
                .content()
        )?,
        "Third"
    );
    assert!(items.next().is_none());
    Ok(())
}

#[rstest::rstest]
fn callout_items_preserve_marker_kinds_numbers_and_continuations(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let parsed = parse(
        "----\nfirst <.>\nsecond <2>\n----\n<.> First *explanation*\n+\nAttached.\n<2> Second\n",
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let before = serde_json::to_value(parsed.document())?;
    let mut blocks = parsed.document().blocks();
    let BlockKind::DelimitedListing(listing) = blocks.next().ok_or("listing")?.kind() else {
        return Err("listing".into());
    };
    let mut markers = listing.content().inlines().filter_map(|inline| {
        if let InlineKind::Callout(marker) = inline.kind() {
            Some(marker)
        } else {
            None
        }
    });
    let BlockKind::CalloutList(list) = blocks.next().ok_or("list")?.kind() else {
        return Err("callout list".into());
    };
    let mut items = list.items();
    let first = items.next().ok_or("first")?;
    let first_marker = markers.next().ok_or("first marker")?;
    assert_eq!(first.callout().number(), first_marker.number());
    assert_eq!(first.callout().kind(), CalloutMarkerKind::Auto);
    assert_eq!(first.callout().number(), 1);
    assert_eq!(text(first.principal())?, "First explanation");
    assert_eq!(first.blocks().count(), 1);
    assert!(first.callout().location().start().line() > first_marker.location().start().line());
    let second = items.next().ok_or("second")?;
    assert_eq!(
        second.callout().number(),
        markers.next().ok_or("second marker")?.number()
    );
    assert_eq!(second.callout().kind(), CalloutMarkerKind::Explicit);
    assert_eq!(second.callout().number(), 2);
    assert_eq!(serde_json::to_value(parsed.document())?, before);
    Ok(())
}

// Lines removed before parsing must not move a callout item's marker off its line.
#[rstest::rstest]
fn callout_item_markers_stay_on_their_source_line(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values(
        "Text\n// A comment line.\n\n",
        "ifdef::missing[]\nHidden\nendif::[]\n\n"
    )]
    prefix: &str,
) -> Result<(), Error> {
    let source = format!("{prefix}----\nputs 1 # <1>\n----\n<1> First callout\n");
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let item = parsed
        .document()
        .blocks()
        .find_map(|block| {
            if let BlockKind::CalloutList(list) = block.kind() {
                list.items().next()
            } else {
                None
            }
        })
        .ok_or("callout item")?;
    let line = source
        .lines()
        .position(|line| line.starts_with("<1>"))
        .ok_or("item line")?
        + 1;
    let marker = item.callout().location();
    assert_eq!(marker.start().line(), u32::try_from(line)?);
    assert_eq!(marker.absolute_start(), item.location().absolute_start());
    Ok(())
}

// A callout list item's marker location covers the marker, not the explanation.
#[rstest::rstest]
fn callout_item_marker_locations_cover_only_the_marker(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values(
        "----\na <1>\nb <2>\n----\n<1> First\n<2> Second *bold*\n",
        "----\na <.>\nb <.>\n----\n<.> First\n<.> Second *bold*\n"
    )]
    source: &str,
) -> Result<(), Error> {
    let parsed = parse(
        source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let list = parsed
        .document()
        .blocks()
        .find_map(|block| {
            if let BlockKind::CalloutList(list) = block.kind() {
                Some(list)
            } else {
                None
            }
        })
        .ok_or("callout list")?;
    let mut count = 0;
    for item in list.items() {
        let marker = item.callout().location();
        let line_start = item.location().absolute_start();
        let expected = source[line_start..]
            .split_whitespace()
            .next()
            .ok_or("marker text")?;
        assert_eq!(
            source.get(marker.absolute_start()..=marker.absolute_end()),
            Some(expected)
        );
        count += 1;
    }
    assert_eq!(count, 2);
    Ok(())
}

#[test]
fn included_description_delimiters_keep_unicode_source_coordinates() -> Result<(), Error> {
    let directory = tempfile::tempdir()?;
    let main = directory.path().join("main.adoc");
    let include = directory.path().join("terms.adoc");
    std::fs::write(&main, "include::terms.adoc[]\n")?;
    std::fs::write(&include, "λ:: Meaning\n")?;
    let parsed = parse_file(
        &main,
        &Options::builder()
            .with_safe_mode(SafeMode::Unsafe)
            .build()?,
    )?;
    let BlockKind::DescriptionList(list) = parsed.document().blocks().next().ok_or("list")?.kind()
    else {
        return Err("description list".into());
    };
    let item = list.items().next().ok_or("item")?;
    let term = item.terms().next().ok_or("term")?;
    let location = parsed.resolve_location(term.delimiter_location().ok_or("delimiter")?);
    assert_eq!(location.file, Some(include));
    assert_eq!(
        (location.location.start.line, location.location.start.column),
        (1, 2)
    );
    assert_eq!(text(term.content())?, "λ");
    assert_eq!(
        text(
            item.definition()
                .ok_or("definition")?
                .principal()
                .ok_or("principal")?
        )?,
        "Meaning"
    );
    Ok(())
}
