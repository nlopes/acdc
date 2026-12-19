use serde_json::json;

use crate::{
    Anchor, AttributeValue, Block, BlockMetadata, Caption, Content, Document, Location, Paragraph,
    SubstitutionSpec, asg,
};

type Error = Box<dyn std::error::Error + Send + Sync>;

type MetadataEdit = fn(&mut BlockMetadata<'static>);

const EXTRA_MEANING: [(&str, MetadataEdit); 5] = [
    ("caption", |metadata| {
        metadata.caption = Some(Caption::Unnumbered);
    }),
    ("attribution", |metadata| {
        metadata.attribution = Some(Content::new(Vec::new()));
    }),
    ("citetitle", |metadata| {
        metadata.citetitle = Some(Content::new(Vec::new()));
    }),
    ("substitutions", |metadata| {
        metadata.substitutions = Some(SubstitutionSpec::Source(vec!["unknown".into()]));
    }),
    ("anchors", |metadata| {
        metadata.anchors = vec![
            Anchor::new("first", Location::default()),
            Anchor::new("second", Location::default()),
        ];
    }),
];

#[test]
fn supported_metadata_preserves_presence_and_rejects_extra_meaning() -> Result<(), Error> {
    let mut paragraph = Paragraph::new(Vec::new(), Location::default());
    let metadata = paragraph.metadata_mut();
    metadata.set_attribute("empty".into(), AttributeValue::String("".into()))?;
    metadata.set_attribute("flag".into(), AttributeValue::Bool(true))?;
    metadata.roles = vec!["one", "two"].into();
    metadata.options = vec!["first", "second"].into();
    let mut document = Document {
        blocks: crate::storage::Body::Nodes(vec![Block::Paragraph(paragraph)]),
        ..Document::default()
    };
    let projected = asg::export_document((&document).into())?;
    assert_eq!(
        projected.pointer("/blocks/0/metadata/attributes"),
        Some(&json!({"empty":"", "flag":""}))
    );
    assert_eq!(
        projected.pointer("/blocks/0/metadata/roles"),
        Some(&json!(["one", "two"]))
    );
    assert_eq!(
        projected.pointer("/blocks/0/metadata/options"),
        Some(&json!(["first", "second"]))
    );
    for (attribute, property) in [
        (AttributeValue::None, "ambiguous"),
        (AttributeValue::Bool(false), "unset"),
    ] {
        let mut paragraph = Paragraph::new(Vec::new(), Location::default());
        let metadata = paragraph.metadata_mut();
        metadata.set_attribute(property.into(), attribute)?;
        *document.blocks.editable_nodes_mut() = vec![Block::Paragraph(paragraph)];
        assert!(
            matches!(asg::export_document((&document).into()), Err(asg::Error::Unsupported {path, ..})
            if path == format!("/blocks/0/metadata/attributes/{property}"))
        );
    }
    for (property, edit) in EXTRA_MEANING {
        let mut paragraph = Paragraph::new(Vec::new(), Location::default());
        edit(paragraph.metadata_mut());
        *document.blocks.editable_nodes_mut() = vec![Block::Paragraph(paragraph)];
        assert!(
            matches!(asg::export_document((&document).into()), Err(asg::Error::Unsupported {path, ..})
            if path == format!("/blocks/0/metadata/{property}"))
        );
    }
    Ok(())
}
