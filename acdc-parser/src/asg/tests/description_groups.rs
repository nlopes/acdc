use serde_json::json;

use crate::{
    Anchor, Block, DescriptionList, DescriptionListDefinition, DescriptionListItem,
    DescriptionListTerm, Document, Location, ReferenceTarget, asg,
};

type Error = Box<dyn std::error::Error>;

#[test]
fn constructed_empty_definitions_and_term_identities_need_named_export() -> Result<(), Error> {
    let terms = ["first", "second"].map(|id| {
        let mut term = DescriptionListTerm::new(Vec::new(), "::", Location::default());
        term.anchors_mut()
            .push(Anchor::new(id, Location::default()));
        term
    });
    let item = DescriptionListItem::new(terms.into(), Location::default()).with_definition(
        DescriptionListDefinition::new(Vec::new(), Location::default()),
    );
    let mut document = Document {
        blocks: vec![Block::DescriptionList(DescriptionList::new(
            vec![item],
            Location::default(),
        ))],
        ..Document::default()
    };
    // Register the term anchors as the parser would.
    for id in ["first", "second"] {
        let anchor = Anchor::new(id, Location::default());
        document.references.insert(
            id.into(),
            ReferenceTarget::for_anchor(&anchor, None, None, None),
        );
    }
    assert!(asg::export_document((&document).into()).is_err());
    let value = asg::export_document_with_profile((&document).into(), asg::Profile::Acdc)?;
    for (index, id) in ["first", "second"].into_iter().enumerate() {
        let owner = format!("/blocks/0/items/0/term_metadata/{index}");
        assert_eq!(
            value.pointer(&format!("/references/{id}/owner")),
            Some(&json!(owner))
        );
        assert_eq!(value.pointer(&format!("{owner}/id")), Some(&json!(id)));
    }
    assert_eq!(
        value.pointer("/blocks/0/items/0/definition_present"),
        Some(&json!(true))
    );
    assert!(value.pointer("/blocks/0/items/0/principal").is_none());
    Ok(())
}
