use crate::{
    AttributeValue, Block, Caption, CharacterReference, CharacterReferenceKind, Content, Document,
    FormatKind, Header, InlineImage, InlineNode, Location, Options, Paragraph, Source, TitleSlot,
    asg, editable::parse,
};
use serde_json::{Value, json};

type Error = Box<dyn std::error::Error + Send + Sync>;

fn export(document: &Document<'_>) -> Result<Value, asg::Error> {
    asg::export_document_with_profile(document.into(), asg::Profile::Acdc)
}

#[test]
fn image_support_composes_through_every_supported_content_owner() -> Result<(), Error> {
    let parsed = parse("*image:photo.png[Alt]*", &Options::default())?;
    let Block::Paragraph(source) = parsed
        .document_storage()
        .blocks
        .editable_nodes()
        .first()
        .ok_or("paragraph")?
    else {
        return Err("paragraph".into());
    };
    assert!(
        matches!(source.content.inlines().first(), Some(InlineNode::Formatted(span)) if span.kind() == FormatKind::Bold)
    );
    let mut paragraph = Paragraph::new(source.content.clone(), Location::default());
    paragraph.title = TitleSlot::new(source.content.clone().into_inlines());
    paragraph.metadata.reftext = Some(Content::new(source.content.clone().into_inlines()));
    paragraph.metadata.attribution = Some(Content::new(source.content.clone().into_inlines()));
    paragraph.metadata.citetitle = Some(Content::new(source.content.clone().into_inlines()));
    paragraph.metadata.caption = Some(Caption::CustomContent(Content::new(
        source.content.clone().into_inlines(),
    )));
    let mut document = Document {
        header: Some(
            Header::new(Location::default())
                .with_title(crate::Content::new(source.content.clone().into_inlines())),
        ),
        ..Document::default()
    };
    document
        .blocks
        .editable_nodes_mut()
        .push(Block::Paragraph(paragraph));
    let value = export(&document)?;
    for path in [
        "/header/title",
        "/blocks/0/title",
        "/blocks/0/reftext",
        "/blocks/0/attribution",
        "/blocks/0/citetitle",
        "/blocks/0/caption/prefix",
        "/blocks/0/inlines",
    ] {
        assert_eq!(
            value.pointer(&format!("{path}/0/inlines/0/name")),
            Some(&json!("image")),
            "{path}"
        );
    }
    Ok(())
}

#[test]
fn unsupported_image_content_and_scalar_states_fail_by_property() -> Result<(), Error> {
    let invalid = InlineNode::CharacterReference(
        CharacterReference::new(CharacterReferenceKind::Numeric(0), Location::default())
            .ok_or("numeric reference")?,
    );
    for property in ["alt", "tooltip"] {
        let mut image = InlineImage::new(Source::name("photo.png"), Location::default());
        if property == "alt" {
            image.alt = Some(Content::new(vec![invalid.clone()]));
        } else {
            image.tooltip = Some(Content::new(vec![invalid.clone()]));
        }
        let mut document = Document::default();
        document
            .blocks
            .editable_nodes_mut()
            .push(Block::Paragraph(Paragraph::new(
                vec![InlineNode::Image(Box::new(image))],
                Location::default(),
            )));
        assert!(
            matches!(export(&document),Err(asg::Error::Unsupported {path,..}) if path==format!("/blocks/0/inlines/0/{property}/0"))
        );
    }
    for attribute in [AttributeValue::None, AttributeValue::Bool(false)] {
        let mut image = InlineImage::new(Source::name("photo.png"), Location::default());
        image.set_attribute("custom".into(), attribute)?;
        let mut document = Document::default();
        document
            .blocks
            .editable_nodes_mut()
            .push(Block::Paragraph(Paragraph::new(
                vec![InlineNode::Image(Box::new(image))],
                Location::default(),
            )));
        assert!(
            matches!(export(&document),Err(asg::Error::Unsupported {path,..}) if path=="/blocks/0/inlines/0/metadata/attributes/custom")
        );
    }
    Ok(())
}

#[test]
fn block_image_metadata_cannot_shadow_promoted_content() {
    for name in ["alt", "title"] {
        let mut image = crate::Image::new(Source::name("photo.png"), Location::default());
        image
            .metadata
            .attributes
            .set(name.into(), AttributeValue::String("shadow".into()));
        let mut document = Document::default();
        document
            .blocks
            .editable_nodes_mut()
            .push(Block::Image(Box::new(image)));
        for profile in [asg::Profile::Upstream, asg::Profile::Acdc] {
            assert!(
                matches!(asg::export_document_with_profile((&document).into(),profile),Err(asg::Error::Unsupported {path,..}) if path==format!("/blocks/0/metadata/attributes/{name}"))
            );
        }
    }
}
