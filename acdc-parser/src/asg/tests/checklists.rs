use serde_json::json;

use crate::{
    Block, Document, ListItem, ListItemCheckedStatus, Location, OrderedList, asg, storage::Body,
};

type Error = Box<dyn std::error::Error + Send + Sync>;

#[test]
fn prepared_item_state_is_independent_of_marker_and_principal() -> Result<(), Error> {
    for (state, expected) in [
        (None, None),
        (Some(ListItemCheckedStatus::Unchecked), Some(false)),
        (Some(ListItemCheckedStatus::Checked), Some(true)),
    ] {
        let mut item = ListItem::new(Vec::new(), 1, ".", Location::default());
        item.set_checked(state);
        let document = Document {
            blocks: Body::Nodes(vec![Block::OrderedList(OrderedList::new(
                vec![item],
                ".",
                Location::default(),
            ))]),
            ..Document::default()
        };
        let value = asg::export_document_with_profile((&document).into(), asg::Profile::Acdc)?;
        assert_eq!(
            value.pointer("/blocks/0/items/0/checked"),
            expected.map(|checked| json!(checked)).as_ref()
        );
        assert_eq!(
            value.pointer("/blocks/0/items/0/principal"),
            Some(&json!([]))
        );
        assert_eq!(value.pointer("/blocks/0/items/0/marker"), Some(&json!(".")));
    }
    Ok(())
}
