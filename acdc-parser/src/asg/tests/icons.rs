use serde_json::{Value, json};

use crate::{
    AttributeValue, Block, CharacterReference, CharacterReferenceKind, Content, Document, Icon,
    InlineNode, Location, Paragraph, Plain, Source, asg,
};

type Error = Box<dyn std::error::Error + Send + Sync>;

fn document(icon: Icon<'static>) -> Document<'static> {
    Document {
        blocks: crate::storage::Body::Nodes(vec![Block::Paragraph(Paragraph::new(
            vec![InlineNode::Icon(Box::new(icon))],
            Location::default(),
        ))]),
        ..Document::default()
    }
}

fn export(document: &Document<'_>) -> Result<Value, asg::Error> {
    asg::export_document_with_profile(document.into(), asg::Profile::Acdc)
}

#[test]
fn prepared_icons_keep_absent_empty_and_literal_values() -> Result<(), Error> {
    let mut icon = Icon::new(Source::name(""), Location::default());
    icon.set_tooltip(Some(Content::default()));
    icon.set_attribute("size".into(), AttributeValue::String("".into()))?;
    let value = export(&document(icon))?;
    assert_eq!(
        value.pointer("/blocks/0/inlines/0/target"),
        Some(&json!(""))
    );
    assert!(value.pointer("/blocks/0/inlines/0/alt").is_none());
    assert_eq!(
        value.pointer("/blocks/0/inlines/0/tooltip"),
        Some(&json!([]))
    );
    assert_eq!(
        value.pointer("/blocks/0/inlines/0/metadata/attributes/size"),
        Some(&json!(""))
    );
    assert!(value.pointer("/blocks/0/inlines/0/location").is_none());
    let mut icon = Icon::new(Source::name("étoile"), Location::default());
    icon.set_alt(Some(Content::new(vec![InlineNode::Plain(Plain::new(
        "*literal*",
        Location::default(),
    ))])));
    let value = export(&document(icon))?;
    assert_eq!(
        value.pointer("/blocks/0/inlines/0/alt/0/value"),
        Some(&json!("*literal*"))
    );
    assert!(value.pointer("/blocks/0/inlines/0/tooltip").is_none());
    Ok(())
}

#[test]
fn invalid_icon_children_and_controls_keep_exact_paths() -> Result<(), Error> {
    for property in ["alt", "tooltip"] {
        let mut icon = Icon::new(Source::name("star"), Location::default());
        let content = Some(Content::new(vec![InlineNode::CharacterReference(
            CharacterReference::new(CharacterReferenceKind::Numeric(0), Location::default())
                .ok_or("numeric reference")?,
        )]));
        if property == "alt" {
            icon.set_alt(content);
        } else {
            icon.set_tooltip(content);
        }
        assert!(
            matches!(export(&document(icon)), Err(asg::Error::Unsupported{path,..}) if path == format!("/blocks/0/inlines/0/{property}/0"))
        );
    }
    for value in [AttributeValue::None, AttributeValue::Bool(false)] {
        let mut icon = Icon::new(Source::name("star"), Location::default());
        icon.set_attribute("custom".into(), value)?;
        assert!(
            matches!(export(&document(icon)), Err(asg::Error::Unsupported{path,..}) if path == "/blocks/0/inlines/0/metadata/attributes/custom")
        );
    }
    Ok(())
}
