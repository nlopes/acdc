use acdc_parser::{
    AttributeValue, CompatibilityMode, ElementAttributes, FormatKind, Location, Options,
    ast::{
        AttributeValueRef, AttributesRef, BlockKind, BlockRef, ContentRef, InlineImageRef,
        InlineKind, InlineRef, TokensRef,
    },
    extensions::{BlockBuilder, BlockStyle, RawBlockContext, RawBlockInput, Registry},
    parse,
};

type Error = Box<dyn std::error::Error>;

fn assert_inventory(attributes: AttributesRef<'_>) {
    let entries = attributes.iter().collect::<Vec<_>>();
    for (index, (name, value)) in entries.iter().enumerate() {
        assert!(attributes.contains(name));
        assert_eq!(attributes.get(name), Some(*value), "{name}");
        assert!(
            !entries
                .iter()
                .take(index)
                .any(|(previous, _)| previous == name)
        );
        assert!(!matches!(*name, "roles" | "options"));
    }
    assert_eq!(attributes.is_empty(), entries.is_empty());
    for (alias, canonical) in [("roles", "role"), ("options", "opts")] {
        assert_eq!(attributes.get(alias), attributes.get(canonical));
        assert_eq!(attributes.contains(alias), attributes.contains(canonical));
    }
    assert_eq!(attributes.get("missing"), None);
    assert!(!attributes.contains("missing"));
}

fn assert_content(attributes: AttributesRef<'_>, name: &str, content: Option<ContentRef<'_>>) {
    assert_eq!(
        attributes.get(name),
        content.map(AttributeValueRef::Content)
    );
    assert_eq!(attributes.contains(name), content.is_some());
}

#[rstest::rstest]
fn nested_callers_read_typed_and_generic_content_consistently(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let parsed = parse(
        "= Attributes\n\n== Section\n\n[cols=a,frame=none,grid=none]\n.Table title\n|===\n|\n\
         .Paragraph title\nimage:bird.png[alt='*Bird*',title='*Hover*',width=120,role='one two',opts='nofollow,noopener',id=bird]\n|===\n",
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let Some(BlockKind::Section(section)) = parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("expected section".into());
    };
    assert_inventory(section.attributes());
    assert_content(section.attributes(), "title", section.title());
    let Some(BlockKind::DelimitedTable(table)) = section.blocks().next().map(BlockRef::kind) else {
        return Err("expected table".into());
    };
    assert_inventory(table.attributes());
    assert_content(table.attributes(), "title", table.title());
    assert_eq!(table.attributes().get("frame"), table.declared_frame());
    assert_eq!(table.attributes().get("grid"), table.declared_grid());
    assert_eq!(table.attributes().get("stripes"), table.declared_stripes());
    let cell = table
        .rows()
        .next()
        .ok_or("missing row")?
        .cells()
        .next()
        .ok_or("missing cell")?;
    let Some(BlockKind::Paragraph(paragraph)) = cell.blocks().next().map(BlockRef::kind) else {
        return Err("expected paragraph".into());
    };
    assert_inventory(paragraph.attributes());
    assert_content(paragraph.attributes(), "title", paragraph.title());
    let Some(InlineKind::Image(image)) = paragraph.content().inlines().next().map(InlineRef::kind)
    else {
        return Err("expected inline image".into());
    };
    assert_inventory(image.attributes());
    assert_content(image.attributes(), "alt", image.alt());
    assert_content(image.attributes(), "title", image.tooltip());
    let Some(AttributeValueRef::Content(alt)) = image.attributes().get("alt") else {
        return Err("expected content attribute".into());
    };
    assert!(matches!(
        alt.inlines().next().map(InlineRef::kind),
        Some(InlineKind::Formatted(span)) if span.kind() == FormatKind::Bold
    ));
    assert_eq!(
        image.attributes().get("width"),
        Some(AttributeValueRef::Text("120"))
    );
    assert_eq!(
        image.attributes().get("id"),
        image.id().map(|id| AttributeValueRef::Text(id.as_str()))
    );
    assert_eq!(image.roles().iter().collect::<Vec<_>>(), ["one", "two"]);
    assert_eq!(
        image.options().iter().collect::<Vec<_>>(),
        ["nofollow", "noopener"]
    );
    assert_eq!(
        image.attributes().get("roles"),
        Some(AttributeValueRef::Tokens(image.roles()))
    );
    assert_eq!(
        image.attributes().get("options"),
        Some(AttributeValueRef::Tokens(image.options()))
    );
    Ok(())
}

#[test]
fn scalar_values_and_owned_names_are_read_without_cloning_or_stripping_quotes() -> Result<(), Error>
{
    // No source spells false or valueless block attributes; style defaults supply them.
    let mut defaults = ElementAttributes::default();
    defaults.set("false".into(), false.into());
    defaults.set("none".into(), AttributeValue::None);
    let mut registry = Registry::builder();
    registry.register(
        BlockStyle::raw(
            "carrier",
            [RawBlockContext::Listing],
            |_: RawBlockInput<'_>| Ok(Some(BlockBuilder::paragraph("Text."))),
        )
        .with_defaults(defaults),
    )?;
    let parsed = registry
        .build()
        .parse(
            "[carrier,custom=\"\\\"literal quotes\\\"\",empty=]\n----\nbody\n----\n",
            &Options::default(),
        )?
        .finish()?;
    let attributes = parsed
        .document()
        .blocks()
        .next()
        .ok_or("paragraph")?
        .attributes()
        .ok_or("attributes")?;
    assert_inventory(attributes);
    let Some(AttributeValueRef::Text(text)) = attributes.get(&String::from("custom")) else {
        return Err("expected scalar text".into());
    };
    assert_eq!(text, "\"literal quotes\"");
    let (name, value) = attributes
        .iter()
        .find(|(name, _)| *name == "custom")
        .ok_or("missing custom entry")?;
    assert_eq!(value, AttributeValueRef::Text(text));
    // Repeated reads return the stored text, not copies.
    assert_eq!(value.as_str().map(str::as_ptr), Some(text.as_ptr()));
    let (again, _) = attributes
        .iter()
        .find(|(name, _)| *name == "custom")
        .ok_or("missing custom entry")?;
    assert_eq!(again.as_ptr(), name.as_ptr());
    assert_eq!(attributes.get("empty"), Some(AttributeValueRef::Text("")));
    assert_eq!(
        attributes.get("false"),
        Some(AttributeValueRef::Bool(false))
    );
    assert_eq!(attributes.get("none"), Some(AttributeValueRef::None));
    assert_eq!(attributes.iter().count(), 4);
    Ok(())
}

fn inline_images(parsed: &acdc_parser::ParseResult) -> Result<Vec<InlineImageRef<'_>>, Error> {
    let Some(BlockKind::Paragraph(paragraph)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("expected paragraph".into());
    };
    Ok(paragraph
        .content()
        .inlines()
        .filter_map(|inline| {
            if let InlineKind::Image(image) = inline.kind() {
                Some(image)
            } else {
                None
            }
        })
        .collect())
}

#[test]
fn image_fields_keep_absent_empty_and_contextual_names_distinct() -> Result<(), Error> {
    let parsed = parse(
        "image:bird[] image:bird[title=\"\",id=,tooltip=extension,style=,source=\"another extension\"]",
        &Options::default(),
    )?;
    let [absent, image] = inline_images(&parsed)?[..] else {
        return Err("expected two inline images".into());
    };
    assert!(absent.attributes().is_empty());
    assert!(!absent.attributes().contains("title"));
    assert_inventory(image.attributes());
    assert_content(image.attributes(), "title", image.tooltip());
    assert!(image.tooltip().is_some_and(ContentRef::is_empty));
    assert_content(image.attributes(), "alt", image.alt());
    assert_eq!(
        image.attributes().get("tooltip"),
        Some(AttributeValueRef::Text("extension"))
    );
    assert_eq!(
        image.attributes().get("style"),
        Some(AttributeValueRef::Text(""))
    );
    assert_eq!(
        image.attributes().get("source"),
        Some(AttributeValueRef::Text("another extension"))
    );
    assert_eq!(
        image.attributes().get("id"),
        Some(AttributeValueRef::Text(""))
    );
    Ok(())
}

#[test]
fn handles_and_iterators_support_shared_reads_after_temporary_handles() -> Result<(), Error> {
    fn handle<T: Copy + Send + Sync>() {}
    fn iterator<I: Iterator + Send + Sync>(value: I) -> I {
        value
    }
    handle::<AttributesRef<'_>>();
    handle::<AttributeValueRef<'_>>();
    handle::<TokensRef<'_>>();
    let parsed = parse("image:bird[role=\"one two\"]", &Options::default())?;
    let [image] = inline_images(&parsed)?[..] else {
        return Err("expected one inline image".into());
    };
    let entries = iterator(image.attributes().iter());
    let tokens = iterator(image.roles().iter());
    std::thread::scope(|scope| {
        scope.spawn(move || assert_eq!(entries.count(), 1));
        scope.spawn(move || assert_eq!(tokens.count(), 2));
    });
    Ok(())
}

#[rstest::rstest]
fn attribute_locations_keep_recorded_spans_and_absence(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let source =
        "Before.\n\n[NOTE,icon=missing.svg]\n====\nBody.\n====\n\nimage:bird.png[id=bird]\n";
    let parsed = parse(
        source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let mut blocks = parsed.document().blocks();
    assert!(
        blocks
            .next()
            .ok_or("paragraph")?
            .attributes()
            .ok_or("attributes")?
            .location()
            .is_none()
    );
    let BlockKind::Admonition(note) = blocks.next().ok_or("admonition")?.kind() else {
        return Err("expected admonition".into());
    };
    let span = note.attributes().location().ok_or("metadata span")?;
    let start = source.find("[NOTE").ok_or("metadata start")?;
    assert_eq!(span.absolute_start(), start);
    assert_eq!(span.start().line(), 3);
    assert_eq!(span.start().column(), 1);
    assert!(span.absolute_end() < source.find("====").ok_or("delimiter")?);
    assert!(source[start..=span.absolute_end()].starts_with("[NOTE,icon=missing.svg]"));
    assert_ne!(span, note.location());
    let BlockKind::Paragraph(paragraph) = blocks.next().ok_or("inline paragraph")?.kind() else {
        return Err("expected inline paragraph".into());
    };
    let InlineKind::Image(image) = paragraph
        .content()
        .inlines()
        .next()
        .ok_or("inline image")?
        .kind()
    else {
        return Err("expected inline image".into());
    };
    assert!(image.attributes().location().is_none());
    Ok(())
}

#[rstest::rstest]
fn attribute_locations_keep_include_provenance(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let directory = tempfile::tempdir()?;
    let child = directory.path().join("note.adoc");
    std::fs::write(
        &child,
        "éarlier paragraph.\n\n[NOTE,icon=missing.svg]\n====\nBody.\n====\n",
    )?;
    let source = format!("include::{}[]\n", child.display());
    let parsed = parse(
        &source,
        &Options::builder()
            .with_safe_mode(acdc_parser::SafeMode::Unsafe)
            .with_compatibility_mode(mode)
            .build()?,
    )?;
    let note = parsed
        .document()
        .blocks()
        .find_map(|block| {
            if let BlockKind::Admonition(note) = block.kind() {
                Some(note)
            } else {
                None
            }
        })
        .ok_or("included note")?;
    let span = note.attributes().location().ok_or("included metadata")?;
    assert_eq!(span.start().line(), 3);
    assert_eq!(span.start().column(), 1);
    assert_eq!(
        span.start()
            .include_chain()
            .ok_or("start chain")?
            .collect::<Vec<_>>(),
        [child.to_str().ok_or("child path")?]
    );
    assert_eq!(
        span.end()
            .include_chain()
            .ok_or("end chain")?
            .collect::<Vec<_>>(),
        [child.to_str().ok_or("child path")?]
    );
    let copied = Location::from(span);
    assert_eq!(span, (&copied).into());
    Ok(())
}
