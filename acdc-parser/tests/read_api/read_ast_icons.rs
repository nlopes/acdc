use acdc_parser::{
    CompatibilityMode, Options, SafeMode,
    ast::{AttributeValueRef, BlockKind, BlockRef, ContentRef, IconRef, InlineKind},
    parse, parse_file,
};

type Error = Box<dyn std::error::Error>;

fn first_icon(content: ContentRef<'_>) -> Result<IconRef<'_>, Error> {
    content
        .inlines()
        .find_map(|inline| {
            if let InlineKind::Icon(icon) = inline.kind() {
                Some(icon)
            } else {
                None
            }
        })
        .ok_or_else(|| "icon".into())
}

#[test]
fn icons_keep_independent_content_and_controls() -> Result<(), Error> {
    let parsed = parse(
        "icon:star[] icon:star[alt=\"\",title=\"\",id=,size=]",
        &Options::default(),
    )?;
    let Some(BlockKind::Paragraph(paragraph)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("paragraph".into());
    };
    let icons = paragraph
        .content()
        .inlines()
        .filter_map(|inline| {
            if let InlineKind::Icon(icon) = inline.kind() {
                Some(icon)
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    let [absent, read] = icons[..] else {
        return Err("two icons".into());
    };
    assert!(absent.attributes().is_empty());
    assert!(absent.alt().is_none());
    assert!(absent.tooltip().is_none());
    assert!(absent.id().is_none());
    assert_eq!(read.size(), Some(""));
    assert!(read.alt().ok_or("empty alt")?.is_empty());
    assert!(read.tooltip().ok_or("empty tooltip")?.is_empty());
    assert_eq!(read.id().ok_or("empty id")?.as_str(), "");
    assert_eq!(
        read.attributes().get("size"),
        Some(AttributeValueRef::Text(""))
    );
    Ok(())
}

#[rstest::rstest]
fn icon_ids_follow_expansion_includes_and_table_cells(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let directory = tempfile::tempdir()?;
    let main = directory.path().join("main.adoc");
    let include = directory.path().join("icons.adoc");
    std::fs::write(
        &main,
        ":icon-id: expanded\n\ninclude::icons.adoc[]\n\n[cols=a]\n|===\n|icon:star[id=cell]\n|===\n",
    )?;
    let source = "A paragraph.\n\né icon:star[id={icon-id},role=++one two++,opts=++first,second++,custom=++a,b++]\n";
    std::fs::write(&include, source)?;
    let parsed = parse_file(
        &main,
        &Options::builder()
            .with_compatibility_mode(mode)
            .with_safe_mode(SafeMode::Unsafe)
            .build()?,
    )?;
    let mut blocks = parsed.document().blocks();
    blocks.next().ok_or("first paragraph")?;
    let BlockKind::Paragraph(paragraph) = blocks.next().ok_or("paragraph")?.kind() else {
        return Err("paragraph".into());
    };
    let icon = first_icon(paragraph.content())?;
    let id = icon.id().ok_or("included id")?;
    assert_eq!(id.as_str(), "expanded");
    let resolved = parsed.resolve_location(id.location().ok_or("ID source location")?);
    assert_eq!(resolved.file, Some(include));
    assert_eq!(resolved.location.start.line, 3);
    assert_eq!(
        resolved.location.absolute_start,
        source.find("{icon-id}").ok_or("id reference")?
    );
    assert_eq!(icon.roles().iter().collect::<Vec<_>>(), ["one", "two"]);
    assert_eq!(
        icon.options().iter().collect::<Vec<_>>(),
        ["first", "second"]
    );
    assert_eq!(
        icon.attributes().get("custom"),
        Some(AttributeValueRef::Text("a,b"))
    );
    let BlockKind::DelimitedTable(table) = blocks.next().ok_or("table")?.kind() else {
        return Err("table".into());
    };
    let cell = table
        .rows()
        .next()
        .ok_or("row")?
        .cells()
        .next()
        .ok_or("cell")?;
    let BlockKind::Paragraph(paragraph) = cell.blocks().next().ok_or("cell paragraph")?.kind()
    else {
        return Err("cell paragraph".into());
    };
    let id = first_icon(paragraph.content())?.id().ok_or("cell id")?;
    assert_eq!(id.as_str(), "cell");
    assert_eq!(id.location().ok_or("ID source location")?.start().line(), 7);
    Ok(())
}
