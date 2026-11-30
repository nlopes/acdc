//! Owned getters read the same values as the `ast` view of the same node.

use acdc_parser::{
    CompatibilityMode, Location, Options,
    ast::{
        ExampleRef, FootnoteRef, LinkRef, ListItemRef, ParagraphRef, RawRef, SectionRef, TableRef,
    },
    edit::{Block, Content, Document, InlineNode, TableRow},
    parse,
};

type Error = Box<dyn std::error::Error>;

const SOURCE: &str = "= Title\n\n\
[appendix]\n== Notes\n\n\
.Paragraph title\n\
See link:https://example.org[Example,title=Hover,opts=nofollow], pass:c[<raw>] and footnote:note[Body].\n\n\
* [x] done\n\n\
[%header%footer]\n|===\n|A |B\n\n|1 |2\n\n|x |y\n|===\n\n\
====\nExample\n====\n";

fn content(read: Option<acdc_parser::ast::ContentRef<'_>>) -> Option<Content<'_>> {
    read.map(Content::from)
}

fn section_and_body(document: &Document<'_>) -> Result<(), Error> {
    let Some(Block::Section(section)) = document.blocks().first() else {
        return Err("section".into());
    };
    let read = SectionRef::from(section);
    assert_eq!(section.title(), content(read.title()).as_ref());
    assert_eq!(section.level(), read.level());
    assert_eq!(section.kind(), read.kind());
    assert_eq!(section.location(), &Location::from(read.location()));
    let [
        Block::Paragraph(paragraph),
        Block::UnorderedList(list),
        Block::DelimitedTable(table),
        Block::DelimitedExample(example),
    ] = section.blocks()
    else {
        return Err("section body".into());
    };

    let read = ParagraphRef::from(paragraph);
    assert_eq!(paragraph.title(), content(read.title()).as_ref());
    assert_eq!(paragraph.location(), &Location::from(read.location()));
    inlines(paragraph.content().inlines());

    let [item] = list.items() else {
        return Err("one item".into());
    };
    let read = ListItemRef::from(item);
    assert_eq!(list.marker(), "*");
    assert_eq!(item.marker(), read.marker());
    assert_eq!(item.level(), read.level());
    assert_eq!(item.checked(), read.checked());

    let read = TableRef::from(table);
    assert_eq!(table.header(), read.header().map(TableRow::from).as_ref());
    assert_eq!(table.footer(), read.footer().map(TableRow::from).as_ref());
    assert_eq!(
        table.delimited_location(),
        &Location::from(read.delimited_location())
    );

    let read = ExampleRef::from(example);
    assert_eq!(
        example.open_delimiter_location(),
        read.open_delimiter_location().map(Location::from).as_ref()
    );
    assert_eq!(
        example.close_delimiter_location(),
        read.close_delimiter_location().map(Location::from).as_ref()
    );
    assert_eq!(example.location(), &Location::from(read.location()));
    Ok(())
}

fn inlines(nodes: &[InlineNode<'_>]) {
    let mut seen = 0;
    for node in nodes {
        if let InlineNode::Link(link) = node {
            let read = LinkRef::from(&**link);
            assert_eq!(link.tooltip(), content(read.tooltip()).as_ref());
            assert_eq!(
                link.options().into_iter().collect::<Vec<_>>(),
                read.options().iter().collect::<Vec<_>>()
            );
            assert_eq!(link.target().to_string(), read.target().to_string());
            seen += 1;
        } else if let InlineNode::Raw(raw) = node {
            let read = RawRef::from(raw);
            assert_eq!(raw.text(), read.text());
            assert_eq!(
                raw.substitutions(),
                read.substitutions().collect::<Vec<_>>()
            );
            assert_eq!(raw.location(), &Location::from(read.location()));
            seen += 1;
        } else if let InlineNode::Footnote(note) = node {
            let read = FootnoteRef::from(note);
            assert_eq!(note.id(), read.id());
            assert_eq!(note.number(), read.number());
            assert_eq!(note.location(), &Location::from(read.location()));
            seen += 1;
        }
    }
    assert_eq!(seen, 3, "link, raw text and footnote");
}

#[rstest::rstest]
fn owned_getters_match_the_read_view_of_the_same_node(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let parsed = parse(
        SOURCE,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let document = Document::from(parsed.document());
    let header = document.header().ok_or("header")?;
    assert!(header.title().is_some());
    assert_eq!(document.footnotes().len(), 1);
    section_and_body(&document)
}
