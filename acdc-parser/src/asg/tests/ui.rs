use serde_json::json;

use crate::{
    Block, Button, Content, Document, FormatKind, Formatted, FormattingForm, InlineNode,
    KeyboardShortcut, Location, MenuPath, Paragraph, Plain, asg,
};

type Error = Box<dyn std::error::Error + Send + Sync>;

fn plain(text: &'static str) -> Content<'static> {
    Content::new(vec![InlineNode::Plain(Plain::new(
        text,
        Location::default(),
    ))])
}

#[test]
fn prepared_labels_preserve_empty_components_and_inline_structure() -> Result<(), Error> {
    let formatted = Content::new(vec![InlineNode::Formatted(Formatted::new(
        FormatKind::Bold,
        FormattingForm::Constrained,
        vec![InlineNode::Plain(Plain::new(
            "Formatted",
            Location::default(),
        ))],
        Location::default(),
    ))]);
    let document = Document {
        blocks: crate::storage::Body::Nodes(vec![Block::Paragraph(Paragraph::new(
            vec![
                InlineNode::Button(Button::new(plain("*literal*"), Location::default())),
                InlineNode::KeyboardShortcut(KeyboardShortcut::new(
                    vec![Content::default(), formatted.clone(), Content::default()],
                    Location::default(),
                )),
                InlineNode::MenuPath(Box::new(MenuPath::new(
                    Content::default(),
                    vec![Content::default(), formatted],
                    Location::default(),
                ))),
            ],
            Location::default(),
        ))]),
        ..Document::default()
    };
    let value = asg::export_document_with_profile((&document).into(), asg::Profile::Acdc)?;
    for (path, expected) in [
        ("/blocks/0/inlines/0/inlines/0/value", json!("*literal*")),
        ("/blocks/0/inlines/1/keys/0", json!([])),
        ("/blocks/0/inlines/1/keys/1/0/variant", json!("strong")),
        ("/blocks/0/inlines/1/keys/2", json!([])),
        ("/blocks/0/inlines/2/target", json!([])),
        ("/blocks/0/inlines/2/items/0", json!([])),
        ("/blocks/0/inlines/2/items/1/0/variant", json!("strong")),
    ] {
        assert_eq!(value.pointer(path), Some(&expected), "{path}");
    }
    assert!(value.pointer("/blocks/0/inlines/0/location").is_none());
    Ok(())
}
