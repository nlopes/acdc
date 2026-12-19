use crate::{AttributeValue, Block, Document, Location, Paragraph, asg};

#[test]
fn dedicated_metadata_cannot_be_shadowed_by_scalar_attributes() {
    let mut paragraph = Paragraph::new(Vec::new(), Location::default());
    paragraph.metadata.replace_style("example");
    paragraph
        .metadata
        .attributes
        .set("style".into(), AttributeValue::String("source".into()));
    let mut document = Document::default();
    document
        .blocks
        .editable_nodes_mut()
        .push(Block::Paragraph(paragraph));
    assert!(
        matches!(asg::export_document((&document).into()), Err(asg::Error::Unsupported {path, ..}) if path == "/blocks/0/metadata/attributes/style")
    );
}
