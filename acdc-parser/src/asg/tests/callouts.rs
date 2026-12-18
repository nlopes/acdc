use serde_json::json;

use crate::{
    Block, CalloutList, CalloutListItem, CalloutMarker, Content, Document, InlineNode, Location,
    asg,
};

type Error = Box<dyn std::error::Error + Send + Sync>;

#[test]
fn prepared_markers_do_not_renumber_or_invent_locations() -> Result<(), Error> {
    let content = Content::new(vec![
        InlineNode::Callout(CalloutMarker::auto(42, Location::default())),
        InlineNode::Callout(CalloutMarker::explicit(0, Location::default())),
    ]);
    assert_eq!(
        asg::export_inlines_with_profile((&content).into(), asg::Profile::Acdc)?,
        json!([
            {"name":"callout","type":"inline","form":"auto","number":42},
            {"name":"callout","type":"inline","form":"explicit","number":0},
        ])
    );
    let document = Document {
        blocks: crate::storage::Body::Nodes(vec![Block::CalloutList(CalloutList::new(
            vec![CalloutListItem::new(
                CalloutMarker::auto(42, Location::default()),
                Vec::new(),
                Location::default(),
            )],
            Location::default(),
        ))]),
        ..Document::default()
    };
    let value = asg::export_document_with_profile((&document).into(), asg::Profile::Acdc)?;
    assert_eq!(value.pointer("/blocks/0/items/0/number"), Some(&json!(42)));
    assert_eq!(
        value.pointer("/blocks/0/items/0/marker"),
        Some(&json!("<.>"))
    );
    assert!(
        value
            .pointer("/blocks/0/items/0/callout_location")
            .is_none()
    );
    assert!(
        matches!(asg::export_document((&document).into()), Err(asg::Error::Unsupported{path,..}) if path == "/blocks/0/items/0/callout/number")
    );
    Ok(())
}
