use serde_json::json;

use crate::{
    Block, Document, Footnote, InlineNode, Location, Options, Paragraph, Table, TableRow, asg,
    ast::StructuralRef, parse,
};

type Error = Box<dyn std::error::Error>;

#[test]
fn prepared_cells_reject_foreign_bindings_and_duplicate_global_numbers() -> Result<(), Error> {
    let parsed = parse(
        "[cols=a,options=noheader]\n|===\n|footnote:same[Cell.]\n|===\n",
        &Options::default(),
    )?;
    let cell = parsed
        .document()
        .descendants()
        .find_map(|node| {
            if let StructuralRef::TableCell(cell) = node {
                Some(cell)
            } else {
                None
            }
        })
        .ok_or("cell")?;
    let mut document = Document::from(parsed.document());
    document
        .blocks
        .editable_nodes_mut()
        .push(Block::Paragraph(Paragraph::new(
            vec![InlineNode::Footnote(Box::new(
                Footnote::reference(1, Location::default()).with_id("same"),
            ))],
            Location::default(),
        )));
    let before = serde_json::to_value(&document)?;
    assert!(asg::export_document_with_profile((&document).into(), asg::Profile::Acdc).is_err());
    assert_eq!(serde_json::to_value(&document)?, before);

    let cell = cell.model();
    *document.blocks.editable_nodes_mut() = vec![Block::DelimitedTable(Table::new(
        vec![TableRow::new(vec![cell.clone(), cell])],
        Location::default(),
    ))];
    assert!(
        matches!(asg::export_document_with_profile((&document).into(), asg::Profile::Acdc),
        Err(asg::Error::Unsupported { path, .. }) if path.ends_with("/footnotes/0/number"))
    );
    document.repair_catalogs()?;
    let value = asg::export_document_with_profile((&document).into(), asg::Profile::Acdc)?;
    assert_eq!(
        value.pointer("/blocks/0/rows/0/cells/0/footnotes/0/number"),
        Some(&json!(1))
    );
    assert_eq!(
        value.pointer("/blocks/0/rows/0/cells/1/footnotes/0/number"),
        Some(&json!(2))
    );
    Ok(())
}
