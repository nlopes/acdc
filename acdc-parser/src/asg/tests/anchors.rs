use serde_json::json;

use crate::{
    Anchor, Block, CharacterReference, CharacterReferenceKind, Content, Document, InlineNode,
    Location, Paragraph, Plain, asg,
};

type Error = Box<dyn std::error::Error + Send + Sync>;

fn paragraph_document(paragraph: Paragraph<'static>) -> Document<'static> {
    Document {
        blocks: crate::storage::Body::Nodes(vec![Block::Paragraph(paragraph)]),
        ..Document::default()
    }
}

fn invalid_label() -> Result<Content<'static>, Error> {
    Ok(Content::new(vec![InlineNode::CharacterReference(
        CharacterReference::new(CharacterReferenceKind::Numeric(0), Location::default())
            .ok_or("numeric reference")?,
    )]))
}

#[test]
fn prepared_declarations_keep_duplicate_ids_and_empty_labels_without_inventing_spans()
-> Result<(), Error> {
    let mut paragraph = Paragraph::new(Vec::new(), Location::default());
    let metadata = paragraph.metadata_mut();
    metadata.id = Some(Box::new(Anchor::new("id", Location::default())));
    metadata.anchors =
        vec![Anchor::new("id", Location::default()).with_reftext(Some(Content::default()))];
    metadata.reftext = Some(Content::new(vec![InlineNode::Plain(Plain::new(
        "Selected",
        Location::default(),
    ))]));
    let document = paragraph_document(paragraph);
    let value = asg::export_document_with_profile((&document).into(), asg::Profile::Acdc)?;
    assert_eq!(value.pointer("/blocks/0/id"), Some(&json!("id")));
    assert_eq!(
        value.pointer("/blocks/0/anchors"),
        Some(&json!([{"id":"id","reftext":[]}]))
    );
    assert_eq!(
        value.pointer("/blocks/0/reftext/0/value"),
        Some(&json!("Selected"))
    );
    assert!(value.pointer("/blocks/0/id_location").is_none());
    Ok(())
}

#[test]
fn anchor_children_and_bibliography_keep_explicit_boundaries() -> Result<(), Error> {
    let anchor = Anchor::new("inline", Location::default()).with_reftext(Some(invalid_label()?));
    let document = paragraph_document(Paragraph::new(
        vec![InlineNode::Anchor(Box::new(anchor))],
        Location::default(),
    ));
    let result = asg::export_document_with_profile((&document).into(), asg::Profile::Acdc);
    assert!(
        matches!(&result,Err(asg::Error::Unsupported{path,..}) if path=="/blocks/0/inlines/0/reftext/0"),
        "{result:?}"
    );
    let mut anchor = Anchor::new("entry", Location::default());
    anchor.set_bibliography(None);
    let document = paragraph_document(Paragraph::new(
        vec![InlineNode::Anchor(Box::new(anchor))],
        Location::default(),
    ));
    let result = asg::export_document_with_profile((&document).into(), asg::Profile::Acdc);
    assert!(
        matches!(
            &result,
            Err(asg::Error::Unsupported {
                construct: Some("anchor"),
                ..
            })
        ),
        "{result:?}"
    );
    Ok(())
}

#[test]
fn unused_primary_anchor_label_does_not_replace_effective_reference_text() -> Result<(), Error> {
    let mut paragraph = Paragraph::new(Vec::new(), Location::default());
    let metadata = paragraph.metadata_mut();
    metadata.id = Some(Box::new(
        Anchor::new("id", Location::default()).with_reftext(Some(invalid_label()?)),
    ));
    metadata.reftext = Some(Content::new(vec![InlineNode::Plain(Plain::new(
        "Selected",
        Location::default(),
    ))]));
    let document = paragraph_document(paragraph);
    let value = asg::export_document_with_profile((&document).into(), asg::Profile::Acdc)?;
    assert_eq!(
        value.pointer("/blocks/0/reftext/0/value"),
        Some(&json!("Selected"))
    );
    Ok(())
}
