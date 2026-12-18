use crate::{
    Block, Content, Document, Header, InlineNode, Location, Paragraph, Verbatim, asg,
    ast::ParagraphRef,
};

#[test]
fn absent_header_title_reports_the_required_property() {
    let mut header = Header::new(Location::default()).with_title(Content::default());
    header.set_title(None);
    let document = Document {
        header: Some(header),
        ..Document::default()
    };
    assert!(
        matches!(asg::export_document((&document).into()), Err(asg::Error::Unsupported {path, ..}) if path == "/header/title")
    );
}

#[test]
fn unknown_inline_source_does_not_borrow_the_parents_coordinates() {
    let mut location = Location::default();
    location.start.line = 1;
    location.end.line = 10;
    let mut paragraph = Paragraph::new(
        vec![InlineNode::Verbatim(Verbatim::new(
            "code",
            Location::default(),
        ))],
        location.clone(),
    );
    let mut paragraph_location = Location::from(ParagraphRef::from(&paragraph).location());
    paragraph_location.end.line = 2;
    paragraph.set_location(paragraph_location);
    let document = Document {
        blocks: crate::storage::Body::Nodes(vec![Block::Paragraph(paragraph)]),
        location,
        ..Document::default()
    };
    assert!(matches!(
        asg::export_document((&document).into()),
        Err(asg::Error::Unsupported {
            construct: Some("verbatim text"),
            location: None,
            ..
        })
    ));
}

#[test]
fn invalid_locations_are_distinct_from_unsupported_values() {
    let mut location = Location::default();
    location.start.line = 1;
    let document = Document {
        blocks: crate::storage::Body::Nodes(vec![Block::Paragraph(Paragraph::new(
            Vec::new(),
            location,
        ))]),
        ..Document::default()
    };
    assert!(
        matches!(asg::export_document((&document).into()), Err(asg::Error::InvalidLocation {
        path, construct: Some("paragraph"), location: None, ..
    }) if path == "/blocks/0/location/1")
    );
}
