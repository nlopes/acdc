use serde_json::{Value, json};

use crate::{
    Block, ColumnFormat, Document, Location, Table, TableCell, TableRow, asg, storage::Body,
};

type Error = Box<dyn std::error::Error + Send + Sync>;

fn document(rows: Vec<TableRow<'static>>, width: usize) -> Document<'static> {
    let table =
        Table::new(rows, Location::default()).with_columns(vec![ColumnFormat::new(); width]);
    Document {
        blocks: Body::Nodes(vec![Block::DelimitedTable(table)]),
        ..Document::default()
    }
}

fn cell(colspan: usize, rowspan: usize) -> TableCell<'static> {
    let mut cell = TableCell::new(Vec::new());
    cell.set_colspan(colspan);
    cell.set_rowspan(rowspan);
    cell
}

#[test]
fn invalid_prepared_spans_reject_at_the_owning_dimension() {
    for (rows, width, expected) in [
        (
            vec![TableRow::new(vec![cell(0, 1)])],
            1,
            "/blocks/0/rows/0/cells/0/colspan",
        ),
        (
            vec![TableRow::new(vec![cell(1, 0)])],
            1,
            "/blocks/0/rows/0/cells/0/rowspan",
        ),
        (
            vec![TableRow::new(vec![cell(1, 2)])],
            1,
            "/blocks/0/rows/0/cells/0/rowspan",
        ),
        (
            vec![TableRow::new(vec![cell(2, 1)])],
            1,
            "/blocks/0/rows/0/cells/0/colspan",
        ),
        (
            vec![TableRow::new(vec![cell(1, 1)])],
            2,
            "/blocks/0/rows/0/cells",
        ),
        (
            vec![TableRow::new(vec![cell(usize::MAX, 1), cell(1, 1)])],
            0,
            "/blocks/0/rows/0/cells/1/colspan",
        ),
        (
            vec![
                TableRow::new(vec![cell(1, 1), cell(1, 2), cell(1, 1)]),
                TableRow::new(vec![cell(2, 1)]),
            ],
            3,
            "/blocks/0/rows/1/cells/0/colspan",
        ),
    ] {
        let document = document(rows, width);
        let value = asg::export_document_with_profile((&document).into(), asg::Profile::Acdc);
        assert!(
            matches!(&value,Err(asg::Error::Unsupported{path,..}) if path==expected),
            "{value:?}"
        );
    }
}

#[test]
fn unspecified_width_does_not_allocate_by_span_size_or_invent_cells() -> Result<(), Error> {
    let document = document(vec![TableRow::new(vec![cell(usize::MAX, 1)])], 0);
    let value = asg::export_document_with_profile((&document).into(), asg::Profile::Acdc)?;
    assert_eq!(
        value.pointer("/blocks/0/rows/0/cells/0/colspan"),
        Some(&json!(usize::MAX))
    );
    assert_eq!(value.pointer("/blocks/0/columns"), Some(&json!([])));
    assert_eq!(
        value
            .pointer("/blocks/0/rows/0/cells")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(1)
    );
    Ok(())
}
