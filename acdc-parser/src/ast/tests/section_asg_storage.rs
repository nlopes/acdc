use crate::{Block, Document, Location, asg};

#[test]
fn section_policy_errors_identify_the_native_property() {
    for (kind, numbered, expected) in [
        (crate::SectionKind::Appendix, false, "kind"),
        (crate::SectionKind::Normal, true, "numbering"),
    ] {
        let mut section = crate::Section::new(
            crate::Content::new(Vec::new()),
            1,
            Vec::new(),
            Location::default(),
        )
        .with_numbering(numbered);
        section.kind = kind;
        let mut document = Document::default();
        document
            .blocks
            .editable_nodes_mut()
            .push(Block::Section(Box::new(section)));
        assert!(
            matches!(asg::export_document((&document).into()), Err(asg::Error::Unsupported {
            path, construct: Some("section"), ..
        }) if path == format!("/blocks/0/{expected}"))
        );
    }
}
