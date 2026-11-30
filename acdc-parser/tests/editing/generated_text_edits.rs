//! Edited documents hold text generated after parsing.

use acdc_parser::{
    Location, Options,
    ast::{BlockKind, BlockRef, ContentRef, DocumentRef, InlineKind},
    edit::{Anchor, Block, CrossReference, Document, InlineNode, Plain},
    parse,
};

type Error = Box<dyn std::error::Error>;

fn plain_text(content: ContentRef<'_>) -> String {
    content
        .inlines()
        .filter_map(|inline| {
            if let InlineKind::Plain(plain) = inline.kind() {
                Some(plain.text())
            } else {
                None
            }
        })
        .collect()
}

#[test]
fn parsed_documents_accept_generated_text_and_rebuild_catalogs() -> Result<(), Error> {
    let parsed = parse("== Draft\n\nFirst paragraph.\n", &Options::default())?;
    let mut edited = Document::from(parsed.document());
    let revision = 3;
    let blocks = edited.blocks_mut();
    let Some(Block::Section(section)) = blocks.first_mut() else {
        return Err("expected a section".into());
    };
    section.set_title(Some(
        vec![InlineNode::Plain(Plain::new(
            format!("Draft {revision}"),
            Location::default(),
        ))]
        .into(),
    ));
    let mut metadata = section.take_metadata();
    metadata.id = Some(Anchor::new(
        format!("draft-{revision}"),
        Location::default(),
    ));
    section.set_metadata(metadata)?;
    let children = section.blocks_mut();
    let Some(Block::Paragraph(paragraph)) = children.first_mut() else {
        return Err("expected a paragraph".into());
    };
    let mut content: Vec<_> = std::mem::take(paragraph.content_mut()).into_inlines();
    content.push(InlineNode::Plain(Plain::new(
        format!(" Revision {revision}, see "),
        Location::default(),
    )));
    content.push(InlineNode::from(CrossReference::new(
        format!("draft-{revision}"),
        Location::default(),
    )));
    *paragraph.content_mut() = content.into();
    edited.rebuild_references_and_toc()?;

    let read = DocumentRef::from(&edited);
    let reference = read.references().get("draft-3").ok_or("generated ID")?;
    assert_eq!(
        reference.title().map(plain_text).as_deref(),
        Some("Draft 3")
    );
    let Some(BlockKind::Section(section)) = read.blocks().next().map(BlockRef::kind) else {
        return Err("expected a section".into());
    };
    let Some(BlockKind::Paragraph(paragraph)) = section.blocks().next().map(BlockRef::kind) else {
        return Err("expected a paragraph".into());
    };
    assert_eq!(
        plain_text(paragraph.content()),
        "First paragraph. Revision 3, see "
    );
    let target = paragraph.content().inlines().find_map(|inline| {
        if let InlineKind::CrossReference(xref) = inline.kind() {
            Some(xref.target())
        } else {
            None
        }
    });
    assert_eq!(target, Some("draft-3"));
    Ok(())
}
