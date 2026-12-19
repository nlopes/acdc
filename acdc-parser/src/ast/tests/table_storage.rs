use crate::{
    CompatibilityMode, Location, Options, Table, TableFrame, TableGrid, TablePresentation,
    TableStripes, ast::TableRef, parse,
};

type Error = Box<dyn std::error::Error>;
type Decoration = (TableFrame, TableGrid, TableStripes);

fn decoration(value: TablePresentation) -> Decoration {
    (value.frame(), value.grid(), value.stripes())
}

#[rstest::rstest]
fn tables_store_source_defaults_and_new_tables_use_builtins(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let parsed = parse(
        "= Tables\n:table-frame: sides\n:table-grid: rows\n:table-stripes: odd\n\n|===\n|One\n|===\n\n:table-frame: ends\n:table-grid: cols\n:table-stripes: even\n\n|===\n|Two\n|===\n",
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let tables = parsed
        .document_storage()
        .blocks
        .editable_nodes()
        .iter()
        .filter_map(|block| {
            if let crate::Block::DelimitedTable(block) = block {
                Some(block)
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    assert_eq!(tables.len(), 2);
    for (block, expected) in tables.into_iter().zip([
        (TableFrame::Sides, TableGrid::Rows, TableStripes::Odd),
        (TableFrame::Ends, TableGrid::Columns, TableStripes::Even),
    ]) {
        let table = TableRef::new(&block.0);
        assert_eq!(decoration(table.presentation()), expected);
    }
    let constructed = Table::new(Vec::new(), Location::default());
    assert_eq!(
        TableRef::new(&constructed.0).presentation(),
        TablePresentation::default()
    );
    Ok(())
}
