//! `highest_caption_number` reads the captions stored in the tree, including ones on
//! blocks added after parsing, without consulting the registered catalog.

use std::num::NonZeroU32;

use crate::{
    Block, Caption, CaptionKind, CompatibilityMode, Document, InlineNode, Location, Options, Plain,
    ast::DocumentRef, parse,
};

type Error = Box<dyn std::error::Error>;

const SOURCE: &str = "= Doc\n:listing-caption: Listing\n\n\
    [#figure]\n.Figure title\nimage::figure.svg[]\n\n\
    [#table]\n.Table title\n|===\n|Cell\n|===\n\n\
    [#example]\n.Example title\n====\nBody.\n====\n\n\
    [#listing]\n.Listing title\n----\ncode\n----\n\n\
    [#plain]\nPlain paragraph.\n\n\
    :caption: Global:\n\n[#global]\n.Global title\nimage::global.svg[]\n\n\
    :caption!:\n\n[#rich]\n.Rich title\n[caption='*Préfixe*: ']\nimage::rich.svg[]\n\n\
    [#empty]\n.Empty title\n[caption='']\nimage::empty.svg[]\n\n\
    :figure-caption!:\n\n[#disabled]\n.Disabled title\nimage::disabled.svg[]\n";

#[rstest::rstest]
fn edited_tree_captions_drive_the_highest_numbers(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let parsed = parse(
        SOURCE,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    // The figure's registered caption stays numbered 1 while the loop edits the
    // tree, so the counts below come from the tree.
    let mut document = Document::from(parsed.document());
    for (caption, expected_figure, expected_example) in [
        (None, 0, 1),
        (Some(Caption::Unnumbered), 0, 1),
        (Some(Caption::Custom("Custom".into())), 0, 1),
        (
            Some(Caption::Numbered {
                kind: CaptionKind::Figure,
                label: "".into(),
                number: None,
            }),
            0,
            1,
        ),
        (
            Some(Caption::Numbered {
                kind: CaptionKind::Figure,
                label: "".into(),
                number: NonZeroU32::new(41),
            }),
            41,
            1,
        ),
        (
            Some(Caption::Numbered {
                kind: CaptionKind::Example,
                label: "Other category".into(),
                number: NonZeroU32::new(17),
            }),
            0,
            17,
        ),
    ] {
        let image = document
            .blocks
            .editable_nodes_mut()
            .iter_mut()
            .find_map(|block| {
                if let Block::Image(image) = block {
                    Some(image)
                } else {
                    None
                }
            })
            .ok_or("image")?;
        image.set_title(None);
        let mut metadata = image.take_metadata();
        metadata.caption = caption;
        image.set_metadata(metadata)?;
        let before = serde_json::to_value(DocumentRef::from(&document))?;
        let handle = DocumentRef::from(&document);
        assert_eq!(
            [
                handle.highest_caption_number(CaptionKind::Figure),
                handle.highest_caption_number(CaptionKind::Example),
                handle.highest_caption_number(CaptionKind::Table),
                handle.highest_caption_number(CaptionKind::Listing),
            ],
            [expected_figure, expected_example, 1, 1]
        );
        assert_eq!(serde_json::to_value(DocumentRef::from(&document))?, before);
    }
    Ok(())
}

#[test]
fn captioned_blocks_in_table_header_rows_are_read_back() -> Result<(), Error> {
    let parsed = parse(
        "[cols=\"1\",options=header]\n|===\n|Header\n|Body\n|===\n",
        &Options::default(),
    )?;
    let mut document = Document::default();
    *document.blocks.editable_nodes_mut() = parsed.document().blocks().map(Block::from).collect();
    let Some(Block::DelimitedTable(table)) = document.blocks.editable_nodes_mut().first_mut()
    else {
        return Err("expected a table".into());
    };
    let mut header = table.take_header().ok_or("expected header content")?;
    let mut cells: Vec<_> = std::mem::take(header.cells_mut());
    let mut content: Vec<_> = std::mem::take(
        cells
            .first_mut()
            .ok_or("expected header content")?
            .blocks_mut(),
    );
    let Some(Block::Paragraph(paragraph)) = content.first_mut() else {
        return Err("expected a header paragraph".into());
    };
    // Parsing keeps headers inline, so only an edit puts a captioned block in a header row.
    paragraph.set_title(Some(
        vec![InlineNode::Plain(Plain::new(
            "Caller title",
            Location::default(),
        ))]
        .into(),
    ));
    let metadata = paragraph.metadata_mut();
    // An example caption needs the example style to fit the paragraph.
    metadata.style = Some("example".into());
    metadata.caption = Some(Caption::Numbered {
        kind: CaptionKind::Example,
        label: "Example".into(),
        number: NonZeroU32::new(77),
    });
    *cells
        .first_mut()
        .ok_or("expected header content")?
        .blocks_mut() = content;
    *header.cells_mut() = cells;
    table.set_header(Some(header));
    assert_eq!(
        DocumentRef::from(&document).highest_caption_number(CaptionKind::Example),
        77
    );
    Ok(())
}
