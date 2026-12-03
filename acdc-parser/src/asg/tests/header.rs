use serde_json::json;

use crate::{
    Document, Location, Options, asg,
    ast::BlockKind,
    edit::{BlockMetadata, Content, Header, InlineNode, Plain},
    parse,
};

type Error = Box<dyn std::error::Error + Send + Sync>;

fn with_header(header: Header<'_>) -> Document<'_> {
    Document {
        header: Some(header),
        ..Document::default()
    }
}

#[test]
fn subtitle_presence_and_prepared_content_are_not_combined_or_reparsed() -> Result<(), Error> {
    for subtitle in [
        None,
        Some(Content::new(Vec::new())),
        Some(Content::new(vec![InlineNode::Plain(Plain::new(
            "*literal subtitle*",
            Location::default(),
        ))])),
    ] {
        let mut header = Header::new(Location::default()).with_title(Content::default());
        header.set_subtitle(subtitle.clone());
        let document = with_header(header);
        let value = asg::export_document_with_profile((&document).into(), asg::Profile::Acdc)?;
        assert_eq!(value.pointer("/header/title"), Some(&json!([])));
        match subtitle {
            None => assert!(value.pointer("/header/subtitle").is_none()),
            Some(subtitle) if subtitle.is_empty() => {
                assert_eq!(value.pointer("/header/subtitle"), Some(&json!([])));
            }
            Some(_) => assert_eq!(
                value.pointer("/header/subtitle/0/value"),
                Some(&json!("*literal subtitle*"))
            ),
        }
    }
    Ok(())
}

#[test]
fn strict_headers_and_unsupported_nested_content_keep_explicit_errors() -> Result<(), Error> {
    for (source, path) in [
        ("= Main: Subtitle", "/header/subtitle"),
        ("[#guide]\n= Main", "/header/metadata/anchors"),
        ("[.notice]\n= Main", "/header/metadata/roles"),
    ] {
        let parsed = parse(source, &Options::default())?;
        assert!(
            matches!(asg::export_document(parsed.document()), Err(asg::Error::Unsupported {path: actual, ..}) if actual == path)
        );
    }
    let parsed = parse("= Main: icon:heart[]", &Options::default())?;
    let value = asg::export_document_with_profile(parsed.document(), asg::Profile::Acdc)?;
    assert_eq!(
        value.pointer("/header/subtitle/0/target"),
        Some(&json!("heart"))
    );
    let parsed = parse("icon:heart[]", &Options::default())?;
    let BlockKind::Paragraph(paragraph) =
        parsed.document().blocks().next().ok_or("paragraph")?.kind()
    else {
        return Err("paragraph".into());
    };
    let mut metadata = BlockMetadata::new();
    metadata.reftext = Some(Content::new(
        paragraph
            .content()
            .inlines()
            .map(InlineNode::from)
            .collect(),
    ));
    let document = with_header(
        Header::new(Location::default())
            .with_title(Content::default())
            .with_metadata(metadata),
    );
    let value = asg::export_document_with_profile((&document).into(), asg::Profile::Acdc)?;
    assert_eq!(
        value.pointer("/header/reftext/0/target"),
        Some(&json!("heart"))
    );
    let metadata = BlockMetadata::new().with_roles(vec!["notice"]);
    let mut header = Header::new(Location::default())
        .with_title(Content::default())
        .with_metadata(metadata);
    header.set_title(None);
    let document = with_header(header);
    assert!(
        matches!(asg::export_document_with_profile((&document).into(), asg::Profile::Acdc), Err(asg::Error::Unsupported {path, ..}) if path == "/header/title")
    );
    Ok(())
}

#[test]
fn header_catalogs_keep_stale_duplicate_and_independent_label_checks() -> Result<(), Error> {
    let parsed = parse(
        "[#guide]\n= Main: Subtitle\n\nSee <<guide>>.",
        &Options::default(),
    )?;
    let mut document = Document::from(parsed.document());
    let mut header = Header::from(parsed.document().header().ok_or("header")?);
    header.set_subtitle(Some(Content::new(Vec::new())));
    document.header = Some(header);
    assert!(
        matches!(asg::export_document_with_profile((&document).into(), asg::Profile::Acdc), Err(asg::Error::Unsupported {path, ..}) if path == "/references/guide")
    );
    let parsed = parse("[#guide]\n= Main\n\n[#guide]\nBody.", &Options::default())?;
    assert!(
        matches!(asg::export_document_with_profile(parsed.document(), asg::Profile::Acdc), Err(asg::Error::Unsupported {path, ..}) if path == "/blocks/0/id")
    );
    let parsed = parse(
        "= Main: Subtitle\n:reftext: Other\n\nxref:#[].",
        &Options::default(),
    )?;
    let value = asg::export_document_with_profile(parsed.document(), asg::Profile::Acdc)?;
    assert_eq!(value.pointer("/references//owner"), Some(&json!("/header")));
    assert_eq!(
        value.pointer("/references//reftext/0/value"),
        Some(&json!("Other"))
    );
    Ok(())
}
