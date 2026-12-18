use serde_json::json;

use crate::{
    Block, ColumnFormat, ColumnStyle, ColumnWidth, Document, InlineNode, Location, Options,
    Paragraph, Table, TableCell, TableRow, Verbatim, asg, parse,
};

type Error = Box<dyn std::error::Error + Send + Sync>;

fn with_table(table: Table<'_>) -> Document<'_> {
    Document {
        blocks: crate::storage::Body::Nodes(vec![Block::DelimitedTable(table)]),
        ..Document::default()
    }
}

#[test]
fn empty_table_parts_keep_presence_and_prepared_column_values() -> Result<(), Error> {
    for header in [false, true] {
        for footer in [false, true] {
            let table = Table::new(Vec::new(), Location::default())
                .with_header(header.then(|| TableRow::new(Vec::new())))
                .with_footer(footer.then(|| TableRow::new(Vec::new())))
                .with_columns(vec![
                    ColumnFormat::new().with_width(ColumnWidth::Percentage(42)),
                    ColumnFormat::new().with_width(ColumnWidth::Proportional(0)),
                    ColumnFormat::new().with_width(ColumnWidth::Auto),
                ]);
            let document = with_table(table);
            let value = asg::export_document_with_profile((&document).into(), asg::Profile::Acdc)?;
            assert_eq!(value.pointer("/blocks/0/header").is_some(), header);
            assert_eq!(value.pointer("/blocks/0/footer").is_some(), footer);
            assert_eq!(value.pointer("/blocks/0/rows"), Some(&json!([])));
            assert_eq!(
                value.pointer("/blocks/0/columns/0/width"),
                Some(&json!({"kind":"percentage","value":42}))
            );
            assert_eq!(
                value.pointer("/blocks/0/columns/1/width/value"),
                Some(&json!(0))
            );
            assert_eq!(
                value.pointer("/blocks/0/presentation"),
                Some(&json!({"frame":"all", "grid":"all", "stripes":"none"}))
            );
            assert!(value.pointer("/blocks/0/delimited_location").is_none());
        }
    }
    Ok(())
}

#[test]
fn literal_column_context_preserves_prepared_verbatim_paragraphs() -> Result<(), Error> {
    let paragraph = Paragraph::new(
        vec![InlineNode::Verbatim(Verbatim::new(
            "*literal* <raw>",
            Location::default(),
        ))],
        Location::default(),
    );
    let table = Table::new(
        vec![TableRow::new(vec![TableCell::new(vec![Block::Paragraph(
            paragraph,
        )])])],
        Location::default(),
    )
    .with_columns(vec![ColumnFormat::new().with_style(ColumnStyle::Literal)]);
    let document = with_table(table);
    let value = asg::export_document_with_profile((&document).into(), asg::Profile::Acdc)?;
    assert_eq!(
        value.pointer("/blocks/0/rows/0/cells/0/blocks/0/name"),
        Some(&json!("paragraph"))
    );
    assert_eq!(
        value.pointer("/blocks/0/rows/0/cells/0/blocks/0/inlines/0/value"),
        Some(&json!("*literal* <raw>"))
    );
    assert!(value.pointer("/blocks/0/rows/0/cells/0/style").is_none());
    Ok(())
}

#[test]
fn table_decoration_keeps_source_defaults_after_prepared_metadata_edits() -> Result<(), Error> {
    let parsed = parse(
        ":table-frame: sides\n\n|===\n|Cell\n|===",
        &Options::default(),
    )?;
    let Block::DelimitedTable(mut block) =
        Block::from(parsed.document().blocks().next().ok_or("table")?)
    else {
        return Err("table".into());
    };
    for expected in ["none", "sides"] {
        let mut metadata = block.metadata_mut();
        if expected == "none" {
            metadata.set_attribute("frame".into(), "none".into())?;
        } else {
            metadata.remove_attribute("frame")?;
        }
        drop(metadata);
        let document = with_table(block.clone());
        let value = asg::export_document_with_profile((&document).into(), asg::Profile::Acdc)?;
        assert_eq!(
            value.pointer("/blocks/0/presentation/frame"),
            Some(&json!(expected))
        );
    }
    Ok(())
}

#[test]
fn strict_tables_and_invalid_ordinary_cell_blocks_reject() -> Result<(), Error> {
    let parsed = parse("|===\n|Cell\n|===", &Options::default())?;
    assert!(
        matches!(asg::export_document(parsed.document()),Err(asg::Error::Unsupported {path,..}) if path=="/blocks/0/inner")
    );
    let parsed = parse("|===\n|icon:heart[]\n|===", &Options::default())?;
    let value = asg::export_document_with_profile(parsed.document(), asg::Profile::Acdc)?;
    assert_eq!(
        value.pointer("/blocks/0/rows/0/cells/0/blocks/0/inlines/0/target"),
        Some(&json!("heart"))
    );
    let parsed = parse("* Nested item", &Options::default())?;
    let child = Block::from(parsed.document().blocks().next().ok_or("list")?);
    let document = with_table(Table::new(
        vec![TableRow::new(vec![TableCell::new(vec![child])])],
        Location::default(),
    ));
    assert!(
        matches!(asg::export_document_with_profile((&document).into(),asg::Profile::Acdc),Err(asg::Error::Unsupported {path,construct:Some("unordered list"),..}) if path=="/blocks/0/rows/0/cells/0/blocks/0")
    );
    let paragraph = Paragraph::new(
        vec![InlineNode::Verbatim(Verbatim::new(
            "unclassified",
            Location::default(),
        ))],
        Location::default(),
    );
    let document = with_table(Table::new(
        vec![TableRow::new(vec![TableCell::new(vec![Block::Paragraph(
            paragraph,
        )])])],
        Location::default(),
    ));
    assert!(
        matches!(asg::export_document_with_profile((&document).into(),asg::Profile::Acdc),Err(asg::Error::Unsupported {path,construct:Some("verbatim text"),..}) if path=="/blocks/0/rows/0/cells/0/blocks/0/inlines/0")
    );
    Ok(())
}
