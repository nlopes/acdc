use acdc_parser::{
    ColumnStyle, CompatibilityMode, Options,
    edit::{Block, Document, TableRow},
    parse,
};

use super::HeadResources;

type Error = Box<dyn std::error::Error>;
type Flags = (bool, bool, bool);

fn flags(source: &str, options: &Options<'_>) -> Result<Flags, Error> {
    let parsed = parse(source, options)?;
    let resources = HeadResources::collect(parsed.document());
    assert_eq!(
        super::uses_stem(parsed.document()),
        resources.stem || resources.nested_stem
    );
    Ok((resources.stem, resources.font_icons, resources.nested_stem))
}

#[test]
fn head_resources_keep_header_values_and_any_enabled_body_resources() -> Result<(), Error> {
    let cases = [
        ("= Doc\n\nBody.\n", (false, false, false)),
        ("= Doc\n:stem:\n\nBody.\n", (true, false, false)),
        ("= Doc\n:icons: font\n\nBody.\n", (false, true, false)),
        (
            "= Doc\n:stem:\n:icons: font\n\nBody.\n\n:stem!:\n:icons!:\n\nAfter.\n",
            (true, true, false),
        ),
        (
            "= Doc\n\nBody.\n\n:stem: latexmath\n:icons: font\n\nAfter.\n\n:stem!:\n:icons: image\n",
            (true, true, false),
        ),
        (
            "= Doc\n\n[source]\n----\n:stem:\n:icons: font\n----\n",
            (false, false, false),
        ),
        (
            "= Doc\n\n////\n:stem:\n:icons: font\n////\n",
            (false, false, false),
        ),
    ];
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        for (source, expected) in cases {
            assert_eq!(flags(source, &options)?, expected, "{mode:?}: {source}");
        }
    }
    Ok(())
}

#[test]
fn head_resources_follow_compound_blocks_and_list_attachments() -> Result<(), Error> {
    let sources = [
        "== Section\n\nInside.\n\n:stem:\n:icons: font\n\nAfter.\n",
        "--\nInside.\n\n:stem:\n:icons: font\n\nAfter.\n--\n",
        "****\nInside.\n\n:stem:\n:icons: font\n\nAfter.\n****\n",
        "____\nInside.\n\n:stem:\n:icons: font\n\nAfter.\n____\n",
        "[NOTE]\n====\nInside.\n\n:stem:\n:icons: font\n\nAfter.\n====\n",
        "* Item\n+\n--\nInside.\n\n:stem:\n:icons: font\n\nAfter.\n--\n",
        ". Item\n+\n--\nInside.\n\n:stem:\n:icons: font\n\nAfter.\n--\n",
        "Term:: Definition\n+\n--\nInside.\n\n:stem:\n:icons: font\n\nAfter.\n--\n",
        "[source]\n----\nputs 'x' <1>\n----\n<1> Explanation\n+\n--\nInside.\n\n:stem:\n:icons: font\n\nAfter.\n--\n",
    ];
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        for source in sources {
            assert_eq!(
                flags(source, &options)?,
                (true, true, false),
                "{mode:?}: {source}"
            );
        }
    }
    Ok(())
}

#[test]
fn head_resources_keep_nested_stem_separate_and_restore_parent_attributes() -> Result<(), Error> {
    let source = "= Doc\n\nOutside.\n\n[cols=a]\n|===\n|\nInside.\n\n:stem:\n:icons: font\n\nAfter.\n|===\n\n:probe: outside\n\nLast.\n";
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        assert_eq!(flags(source, &options)?, (false, false, true));
    }
    Ok(())
}

#[test]
fn head_resources_find_attributes_at_the_start_of_cells_and_after_prose() -> Result<(), Error> {
    let cell_start =
        "= Doc\n\nOutside.\n\n[cols=a]\n|===\n|:stem:\n:icons: font\n\nInside.\n|===\n";
    let body_event = "= Doc\n\nOutside.\n\n[cols=a]\n|===\n|:stem:\n:icons: font\n\nInside.\n\n:probe: body\n\nAfter.\n|===\n";
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        assert_eq!(flags(cell_start, &options)?, (false, false, true));
        assert_eq!(flags(body_event, &options)?, (false, false, true));
    }
    Ok(())
}

#[test]
fn head_resources_keep_cell_overrides_and_column_defaults_after_owner_edits() -> Result<(), Error> {
    fn with_cell_style(mut row: TableRow<'_>, style: Option<ColumnStyle>) -> TableRow<'_> {
        let cells = std::mem::take(row.cells_mut()).into_iter().map(|mut cell| {
            cell.set_style(style);
            cell
        });
        *row.cells_mut() = cells.collect();
        row
    }

    let source = "[cols=a]\n|===\n|\nInside.\n\n:stem:\n:icons: font\n\nAfter.\n|===\n";
    let parsed = parse(source, &Options::default())?;
    for (declared, local, expected) in [
        (
            ColumnStyle::Default,
            Some(ColumnStyle::AsciiDoc),
            (false, false, true),
        ),
        (ColumnStyle::AsciiDoc, None, (false, false, true)),
        (ColumnStyle::Default, None, (true, true, false)),
    ] {
        let mut document = Document::default();
        document.set_attributes(acdc_parser::DocumentAttributes::from(
            parsed.document().attributes(),
        ));
        *document.blocks_mut() = parsed
            .document()
            .blocks()
            .map(acdc_parser::edit::Block::from)
            .collect();
        for block in document.blocks_mut() {
            if let Block::DelimitedTable(table) = block {
                let formats = std::mem::take(table.columns_mut())
                    .into_iter()
                    .map(|format| format.with_style(declared));
                *table.columns_mut() = formats.collect();
                let header = table.take_header().map(|row| with_cell_style(row, local));
                let footer = table.take_footer().map(|row| with_cell_style(row, local));
                let rows = std::mem::take(table.rows_mut())
                    .into_iter()
                    .map(|row| with_cell_style(row, local));
                *table.rows_mut() = rows.collect();
                table.set_header(header);
                table.set_footer(footer);
            }
        }
        let resources = HeadResources::collect((&document).into());
        assert_eq!(
            (resources.stem, resources.font_icons, resources.nested_stem),
            expected
        );
    }
    Ok(())
}

#[test]
fn head_resources_use_stored_cell_order_for_spanning_column_defaults() -> Result<(), Error> {
    let parsed = parse(
        "[cols=a]\n|===\n|Inside.\n\n:stem:\n:icons: font\n\nAfter.\n|===\n",
        &Options::default(),
    )?;
    let mut document = Document::default();
    *document.blocks_mut() = parsed
        .document()
        .blocks()
        .map(acdc_parser::edit::Block::from)
        .collect();
    let blocks = document.blocks_mut();
    let Some(Block::DelimitedTable(table)) = blocks.first_mut() else {
        return Err("expected a table".into());
    };
    let mut rows: Vec<_> = std::mem::take(table.rows_mut());
    let row = rows.first_mut().ok_or("expected a table row")?;
    let mut second = std::mem::take(row.cells_mut())
        .into_iter()
        .next()
        .ok_or("expected a table cell")?;
    let mut first = second.clone();
    first.blocks_mut().clear();
    first.set_style(Some(ColumnStyle::Default));
    first.set_colspan(2);
    second.set_style(None);
    *row.cells_mut() = vec![first, second];
    *table.rows_mut() = rows;
    let format = table
        .columns()
        .first()
        .cloned()
        .ok_or("expected a column format")?;
    *table.columns_mut() = [
        ColumnStyle::Default,
        ColumnStyle::AsciiDoc,
        ColumnStyle::Default,
    ]
    .into_iter()
    .map(|style| format.clone().with_style(style))
    .collect();
    let resources = HeadResources::collect((&document).into());
    assert_eq!(
        (resources.stem, resources.font_icons, resources.nested_stem),
        (false, false, true)
    );
    Ok(())
}
