use serde_json::json;

use crate::{
    Block, Content, Document, InlineImage, InlineNode, LineBreak, Location, Paragraph, Plain,
    Source, asg,
};

type Error = Box<dyn std::error::Error + Send + Sync>;

#[test]
fn prepared_content_attributes_keep_breaks_without_markup_or_fake_locations() -> Result<(), Error> {
    let nodes = vec![
        InlineNode::Plain(Plain::new("Left", Location::default())),
        InlineNode::LineBreak(LineBreak::new(Location::default())),
        InlineNode::Plain(Plain::new("Right", Location::default())),
    ];
    let mut image = InlineImage::new(Source::name("bird.svg"), Location::default());
    image.set_alt(Some(Content::new(nodes.clone())));
    image.set_tooltip(Some(Content::new(nodes.clone())));
    let paragraph = Paragraph::new(
        vec![InlineNode::Image(Box::new(image))],
        Location::default(),
    )
    .with_title(Content::new(nodes));
    let document = Document {
        blocks: crate::storage::Body::Nodes(vec![Block::Paragraph(paragraph)]),
        ..Document::default()
    };
    let value = asg::export_document_with_profile((&document).into(), asg::Profile::Acdc)?;
    for path in [
        "/blocks/0/title/1",
        "/blocks/0/inlines/0/alt/1",
        "/blocks/0/inlines/0/tooltip/1",
    ] {
        assert_eq!(
            value.pointer(path),
            Some(&json!({"name":"break","type":"inline"}))
        );
    }
    Ok(())
}
