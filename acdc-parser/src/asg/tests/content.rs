use serde_json::{Value, json};

use crate::{
    Block, Caption, CaptionKind, Content, Document, InlineNode, Location, Paragraph, Plain, asg,
    ast::DocumentRef,
};

type Error = Box<dyn std::error::Error + Send + Sync>;

fn export(document: DocumentRef<'_>) -> Result<Value, asg::Error> {
    asg::export_document_with_profile(document, asg::Profile::Acdc)
}

#[test]
fn content_presence_and_caption_variants_do_not_collapse() -> Result<(), Error> {
    let mut document = Document::default();
    let mut paragraph = Paragraph::new(Vec::new(), Location::default());
    paragraph.set_title(Some(Content::default()));
    let mut metadata = std::mem::take(paragraph.metadata_mut());
    metadata.attribution = Some(Content::default());
    metadata.citetitle = Some(Content::default());
    for (caption, expected) in [
        (None, None),
        (
            Some(Caption::Unnumbered),
            Some(json!({"kind":"unnumbered"})),
        ),
        (
            Some(Caption::Custom("".into())),
            Some(json!({"kind":"custom","prefix":[]})),
        ),
        (
            Some(Caption::Custom("*literal*".into())),
            Some(
                json!({"kind":"custom","prefix":[{"name":"text","type":"string","value":"*literal*"}]}),
            ),
        ),
        (
            Some(Caption::CustomContent(Content::default())),
            Some(json!({"kind":"custom","prefix":[]})),
        ),
        (
            Some(Caption::Numbered {
                kind: CaptionKind::Figure,
                label: "Figure".into(),
                number: None,
            }),
            Some(json!({"kind":"numbered","counter":"figure","label":"Figure"})),
        ),
        (
            Some(Caption::Numbered {
                kind: CaptionKind::Example,
                label: "".into(),
                number: std::num::NonZeroU32::new(3),
            }),
            Some(json!({"kind":"numbered","counter":"example","label":"","number":3})),
        ),
    ] {
        metadata.caption = caption;
        *paragraph.metadata_mut() = metadata.clone();
        document.blocks = vec![Block::Paragraph(paragraph.clone())];
        let value = export((&document).into())?;
        assert_eq!(value.pointer("/blocks/0/title"), Some(&json!([])));
        assert_eq!(value.pointer("/blocks/0/attribution"), Some(&json!([])));
        assert_eq!(value.pointer("/blocks/0/citetitle"), Some(&json!([])));
        assert_eq!(value.pointer("/blocks/0/caption"), expected.as_ref());
    }
    Ok(())
}

#[test]
fn programmatic_literal_content_is_not_parsed_again() -> Result<(), Error> {
    let mut paragraph = Paragraph::new(Vec::new(), Location::default());
    let metadata = paragraph.metadata_mut();
    metadata.attribution = Some(Content::new(vec![InlineNode::Plain(Plain::new(
        "*literal* {name}",
        Location::default(),
    ))]));
    let document = Document {
        blocks: vec![Block::Paragraph(paragraph)],
        ..Document::default()
    };
    let value = export((&document).into())?;
    assert_eq!(
        value.pointer("/blocks/0/attribution/0/value"),
        Some(&json!("*literal* {name}"))
    );
    Ok(())
}

#[test]
fn caller_built_content_exports_literal_text_without_reparsing() -> Result<(), Error> {
    for text in [None, Some("*literal* {name} α")] {
        let content = Content::new(
            text.into_iter()
                .map(|content| InlineNode::Plain(Plain::new(content, Location::default())))
                .collect(),
        );
        let before = serde_json::to_value(&content)?;
        for profile in [asg::Profile::Upstream, asg::Profile::Acdc] {
            let value = asg::export_inlines_with_profile((&content).into(), profile)?;
            if let Some(text) = text {
                assert_eq!(value.pointer("/0/name"), Some(&json!("text")));
                assert_eq!(value.pointer("/0/value"), Some(&json!(text)));
                assert!(value.pointer("/0/inlines").is_none());
                assert!(value.pointer("/1").is_none());
            } else {
                assert_eq!(value, json!([]));
            }
            assert_eq!(serde_json::to_value(&content)?, before);
        }
    }
    Ok(())
}
