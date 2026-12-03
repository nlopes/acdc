//! Typed table grids preserve span placement and access to original cells.

use acdc_converters_core::table::{
    CellKind::{Content, HSpan, VSpan},
    column_count, grid_rows, has_spans,
};
use acdc_parser::{
    CompatibilityMode, Options, ParseResult,
    ast::{BlockKind, BlockRef, TableCellRef, TableRef, TableRowRef},
    parse,
};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn table_ref(parsed: &ParseResult) -> TestResult<TableRef<'_>> {
    let Some(BlockKind::DelimitedTable(table)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err("expected table".into());
    };
    Ok(table)
}

fn same_cell(actual: TableCellRef<'_>, expected: TableCellRef<'_>) {
    assert_eq!(actual.colspan(), expected.colspan());
    assert_eq!(actual.rowspan(), expected.rowspan());
    let blocks = actual.blocks().collect::<Vec<_>>();
    assert_eq!(blocks.len(), expected.blocks().count());
    for (actual, expected) in blocks.into_iter().zip(expected.blocks()) {
        assert_eq!(
            actual.location().absolute_start(),
            expected.location().absolute_start()
        );
        assert_eq!(
            actual.location().absolute_end(),
            expected.location().absolute_end()
        );
    }
}

fn same_row(actual: TableRowRef<'_>, expected: TableRowRef<'_>) {
    assert_eq!(actual.cells().count(), expected.cells().count());
    for (actual, expected) in actual.cells().zip(expected.cells()) {
        same_cell(actual, expected);
    }
}

fn assert_grid_preserves_source_rows(table: TableRef<'_>, width: usize) -> TestResult {
    let rows: Vec<_> = table
        .header()
        .into_iter()
        .chain(table.rows())
        .chain(table.footer())
        .collect();
    let formats = table.columns().count();
    let expected_columns = if formats > 0 {
        formats
    } else {
        rows.iter()
            .map(|row| row.cells().map(|cell| cell.colspan().max(1)).sum::<usize>())
            .max()
            .unwrap_or(1)
    };
    assert_eq!(column_count(table), expected_columns);
    assert_eq!(
        has_spans(table),
        rows.iter().any(|row| row
            .cells()
            .any(|cell| cell.colspan() > 1 || cell.rowspan() > 1))
    );
    let grid = grid_rows(table, width);
    assert_eq!(grid.len(), rows.len());
    for (index, (actual, original)) in grid.iter().zip(&rows).enumerate() {
        same_row(actual.ast_row, *original);
        assert_eq!(actual.cells.len(), width);
        assert_eq!(actual.is_header, table.header().is_some() && index == 0);
        assert_eq!(
            actual.is_footer,
            table.footer().is_some() && index + 1 == rows.len()
        );
        for marker in &actual.cells {
            if let Content { cell_index } = *marker {
                let cell = actual
                    .ast_row
                    .cells()
                    .nth(cell_index)
                    .ok_or("content cell")?;
                let original = original.cells().nth(cell_index).ok_or("original cell")?;
                same_cell(cell, original);
            }
        }
    }
    Ok(())
}

#[test]
fn typed_grids_preserve_row_roles_combined_spans_and_source_cells() -> TestResult {
    let source = "\
[cols=\"4*\",options=\"header,footer\"]
|===
|H1 |H2 |H3 |H4

2.2+|Wide *café* |A |B
|C |D

|F1 |F2 |F3 |F4
|===
";
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let parsed = parse(
            source,
            &Options::builder().with_compatibility_mode(mode).build()?,
        )?;
        let table = table_ref(&parsed)?;
        assert_grid_preserves_source_rows(table, 4)?;
        let grid = grid_rows(table, 4);
        let [header, first, second, footer] = grid.as_slice() else {
            return Err("expected four rows".into());
        };
        assert!(header.is_header);
        assert!(!header.is_footer);
        assert!(!(first.is_header || first.is_footer));
        assert!(!(second.is_header || second.is_footer));
        assert!(!footer.is_header);
        assert!(footer.is_footer);
        assert_eq!(
            first.cells,
            [
                Content { cell_index: 0 },
                HSpan,
                Content { cell_index: 1 },
                Content { cell_index: 2 }
            ]
        );
        assert_eq!(
            second.cells,
            [
                VSpan,
                VSpan,
                Content { cell_index: 0 },
                Content { cell_index: 1 }
            ]
        );
        let wide = first.ast_row.cells().next().ok_or("spanning cell")?;
        assert_eq!((wide.colspan(), wide.rowspan()), (2, 2));
        let content = wide.blocks().next().ok_or("cell paragraph")?;
        assert!(
            source
                .get(content.location().absolute_start()..content.location().absolute_end())
                .ok_or("cell source")?
                .contains("café")
        );
    }
    Ok(())
}

#[test]
fn typed_grids_preserve_empty_tables_and_column_fallbacks() -> TestResult {
    let parsed = parse("|===\n|===\n", &Options::default())?;
    let empty = table_ref(&parsed)?;
    assert_eq!(empty.columns().count(), 0);
    assert_eq!(column_count(empty), 1);
    assert!(!has_spans(empty));
    for width in [0, 1, 3] {
        assert!(grid_rows(empty, width).is_empty());
        assert_grid_preserves_source_rows(empty, width)?;
    }

    // Without column formats, the widest row decides, counting its spans.
    let parsed = parse("|===\n|A |B |C\n2+|D |E\n|===\n", &Options::default())?;
    let inferred = table_ref(&parsed)?;
    assert_eq!(inferred.columns().count(), 0);
    assert_eq!(column_count(inferred), 3);
    assert!(has_spans(inferred));
    for width in [0, 1, 2, 3, 4] {
        assert_grid_preserves_source_rows(inferred, width)?;
    }
    let grid = grid_rows(inferred, 3);
    let [first, second] = grid.as_slice() else {
        return Err("expected two rows".into());
    };
    assert_eq!(
        first.cells,
        [
            Content { cell_index: 0 },
            Content { cell_index: 1 },
            Content { cell_index: 2 }
        ]
    );
    assert_eq!(
        second.cells,
        [Content { cell_index: 0 }, HSpan, Content { cell_index: 1 }]
    );
    Ok(())
}

#[test]
fn typed_grids_preserve_truncation_padding_and_spans() -> TestResult {
    let parsed = parse(
        "[cols=\"3*\",options=\"footer\"]\n|===\n.0+|Z 2.3+|W\n|S\n|F\n|===\n",
        &Options::default(),
    )?;
    let table = table_ref(&parsed)?;
    let mut cells = table.rows().flat_map(TableRowRef::cells);
    let (Some(zero), Some(wide)) = (cells.next(), cells.next()) else {
        return Err("expected spanning cells".into());
    };
    assert_eq!((zero.colspan(), zero.rowspan()), (1, 0));
    assert_eq!((wide.colspan(), wide.rowspan()), (2, 3));
    assert_eq!(column_count(table), 3);
    assert!(has_spans(table));
    for width in [0, 1, 2, 3, 8, 10] {
        assert_grid_preserves_source_rows(table, width)?;
    }
    let grid = grid_rows(table, 3);
    let [first, second, footer] = grid.as_slice() else {
        return Err("expected three rows".into());
    };
    assert_eq!(
        first.cells,
        [Content { cell_index: 0 }, Content { cell_index: 1 }, HSpan]
    );
    assert_eq!(second.cells, [Content { cell_index: 0 }, VSpan, VSpan]);
    assert_eq!(footer.cells, [Content { cell_index: 0 }, VSpan, VSpan]);
    assert!(footer.is_footer);

    // Spans are clamped to a narrower grid; wider grids pad with placeholders.
    let narrow = grid_rows(table, 2);
    let [first, ..] = narrow.as_slice() else {
        return Err("expected rows".into());
    };
    assert_eq!(
        first.cells,
        [Content { cell_index: 0 }, Content { cell_index: 1 }]
    );
    let wide = grid_rows(table, 5);
    let [first, second, ..] = wide.as_slice() else {
        return Err("expected rows".into());
    };
    assert_eq!(
        first.cells,
        [
            Content { cell_index: 0 },
            Content { cell_index: 1 },
            HSpan,
            HSpan,
            HSpan
        ]
    );
    assert_eq!(
        second.cells,
        [Content { cell_index: 0 }, VSpan, VSpan, HSpan, HSpan]
    );
    Ok(())
}
