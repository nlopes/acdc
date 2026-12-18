use serde_json::json;

use crate::{
    Block, Content, Document, ElementId, FormatKind, Formatted, FormattingForm, InlineNode,
    Location, Paragraph, Plain, asg,
};

type Error = Box<dyn std::error::Error + Send + Sync>;

#[test]
fn prepared_spans_keep_metadata_empty_content_and_unknown_locations() -> Result<(), Error> {
    let mut quotation = Formatted::new(
        FormatKind::DoubleQuoted,
        FormattingForm::Constrained,
        Vec::new(),
        Location::default(),
    );
    quotation.replace_role("one two");
    quotation.set_id(Some(ElementId::new("quoted", Location::default())));
    let subscript = Formatted::new(
        FormatKind::Subscript,
        FormattingForm::Unconstrained,
        vec![InlineNode::Plain(Plain::new("x", Location::default()))],
        Location::default(),
    );
    let superscript = Formatted::new(
        FormatKind::Superscript,
        FormattingForm::Constrained,
        vec![InlineNode::Formatted(subscript)],
        Location::default(),
    );
    let paragraph = Paragraph::new(vec![InlineNode::Formatted(quotation)], Location::default())
        .with_title(Content::new(vec![InlineNode::Formatted(superscript)]));
    let document = Document {
        blocks: crate::storage::Body::Nodes(vec![Block::Paragraph(paragraph)]),
        ..Document::default()
    };
    let value = asg::export_document_with_profile((&document).into(), asg::Profile::Acdc)?;
    assert_eq!(
        value.pointer("/blocks/0/inlines/0"),
        Some(&json!({
            "name":"span","type":"inline","variant":"quotation","form":"constrained",
            "quotes":["“","”"],"id":"quoted","metadata":{"roles":["one","two"]},"inlines":[],
        }))
    );
    assert_eq!(
        value.pointer("/blocks/0/title/0/inlines/0/variant"),
        Some(&json!("subscript"))
    );
    assert_eq!(
        value.pointer("/blocks/0/title/0/inlines/0/form"),
        Some(&json!("unconstrained"))
    );
    assert!(value.pointer("/blocks/0/title/0/location").is_none());
    assert!(value.get("references").is_none());
    Ok(())
}
