use serde_json::json;

use crate::{
    Block, Content, Document, Header, InlineNode, Location, Options, Paragraph, Section, Verbatim,
    asg,
    ast::{ContentRef, ParagraphRef},
    parse,
};

type Error = Box<dyn std::error::Error + Send + Sync>;

#[test]
fn asg_preserves_present_empty_header_titles() -> Result<(), Error> {
    let parsed = parse("Text.", &Options::default())?;
    let location = Location::from(parsed.document().location());
    let document = Document {
        header: Some(Header::new(location.clone()).with_title(Content::default())),
        location,
        ..Document::default()
    };
    let value = asg::export_document((&document).into())?;
    assert_eq!(value.pointer("/header/title"), Some(&json!([])));
    Ok(())
}

#[test]
fn asg_omits_unknown_optional_locations_and_rejects_partial_ones() -> Result<(), Error> {
    let mut document = Document {
        blocks: crate::storage::Body::Nodes(vec![Block::Paragraph(Paragraph::new(
            Vec::new(),
            Location::default(),
        ))]),
        ..Document::default()
    };
    let value = asg::export_document((&document).into())?;
    assert!(value.get("location").is_none());
    assert!(value.pointer("/blocks/0/location").is_none());
    let Block::Paragraph(paragraph) = document
        .blocks
        .editable_nodes_mut()
        .first_mut()
        .ok_or("missing paragraph")?
    else {
        return Err("wrong block".into());
    };
    let mut location = Location::from(ParagraphRef::from(&*paragraph).location());
    location.start.line = 1;
    paragraph.set_location(location);
    assert!(
        matches!(asg::export_document((&document).into()), Err(asg::Error::InvalidLocation { path, .. }) if path == "/blocks/0/location/1")
    );
    Ok(())
}

#[test]
fn asg_distinguishes_absent_and_present_empty_section_titles() -> Result<(), Error> {
    for (title, present) in [(None, false), (Some(Content::default()), true)] {
        let mut section = Section::new(Content::default(), 1, Vec::new(), Location::default());
        section.set_title(title);
        let document = Document {
            blocks: crate::storage::Body::Nodes(vec![Block::Section(Box::new(section))]),
            ..Document::default()
        };
        let result = asg::export_document((&document).into());
        if present {
            assert_eq!(result?.pointer("/blocks/0/title"), Some(&json!([])));
        } else {
            assert!(
                matches!(result, Err(asg::Error::Unsupported { path, .. }) if path == "/blocks/0/title")
            );
        }
    }
    Ok(())
}

#[test]
fn asg_rejects_verbatim_without_a_literal_block_mapping() {
    let nodes = [InlineNode::Verbatim(Verbatim::new(
        "  literal\ntext  ",
        Location::default(),
    ))];
    assert!(
        matches!(asg::export_inlines(ContentRef::from(&Content::new(nodes.to_vec()))), Err(asg::Error::Unsupported { path, .. }) if path == "/0")
    );
    let document = Document {
        blocks: crate::storage::Body::Nodes(vec![Block::Paragraph(Paragraph::new(
            nodes.to_vec(),
            Location::default(),
        ))]),
        ..Document::default()
    };
    assert!(
        matches!(asg::export_document((&document).into()), Err(asg::Error::Unsupported { path, .. }) if path == "/blocks/0/inlines/0")
    );
}
