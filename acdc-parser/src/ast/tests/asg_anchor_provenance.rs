//! ASG export of caller-built anchors: unknown ranges are omitted and partial ranges
//! fail export.

use serde_json::json;

use crate::{Anchor, Block, Document, InlineNode, Location, Paragraph, asg, ast::DocumentRef};

type Error = Box<dyn std::error::Error + Send + Sync>;

fn document(anchor: Anchor<'static>) -> Document<'static> {
    let mut document = Document::default();
    document
        .blocks
        .editable_nodes_mut()
        .push(Block::Paragraph(Paragraph::new(
            vec![InlineNode::Anchor(Box::new(anchor))],
            Location::default(),
        )));
    document
}

#[test]
fn partial_identity_ranges_remain_visible_and_fail_export() -> Result<(), Error> {
    let mut location = Location::default();
    location.end.line = 1;
    let anchor = Anchor::new("partial", location);
    assert_eq!(
        serde_json::to_value(&anchor)?.pointer("/location/0/line"),
        Some(&json!(0))
    );
    let document = document(anchor);
    assert!(
        matches!(asg::export_document_with_profile(DocumentRef::from(&document), asg::Profile::Acdc), Err(asg::Error::InvalidLocation{path,..}) if path == "/blocks/0/inlines/0/location/0")
    );
    Ok(())
}

#[test]
fn unknown_anchor_ranges_export_without_locations() -> Result<(), Error> {
    let document = document(Anchor::new("caller", Location::default()));
    let value =
        asg::export_document_with_profile(DocumentRef::from(&document), asg::Profile::Acdc)?;
    assert_eq!(
        value.pointer("/blocks/0/inlines/0/id"),
        Some(&json!("caller"))
    );
    assert!(value.pointer("/blocks/0/inlines/0/location").is_none());
    Ok(())
}
