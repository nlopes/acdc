//! Column widths retain numeric zero, automatic columns and one shared scale.

use acdc_converters_core::table::column_widths;
use acdc_parser::{
    ColumnWidth::{Auto, Percentage, Proportional},
    CompatibilityMode, Options,
    ast::{BlockKind, BlockRef, ColumnFormatRef},
    parse,
};

type Error = Box<dyn std::error::Error>;

/// Parse a one-row table with the given column specifiers and pass its
/// columns to `check`.
fn with_columns<R>(
    cols: &str,
    check: impl FnOnce(Vec<ColumnFormatRef<'_>>) -> R,
) -> Result<R, Error> {
    let source = format!("[cols=\"{cols}\"]\n|===\n|A\n|===\n");
    let parsed = parse(&source, &Options::default())?;
    let Some(BlockKind::DelimitedTable(table)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err(format!("expected table: {cols}").into());
    };
    Ok(check(table.columns().collect()))
}

#[test]
fn width_rules_preserve_empty_zero_mixed_and_normalized_values() -> Result<(), Error> {
    assert_eq!(column_widths(std::iter::empty()), Vec::<Option<f64>>::new());
    for (cols, specifications, expected) in [
        ("1", vec![Proportional(1)], vec![Some(100.0)]),
        (
            "1,3",
            vec![Proportional(1), Proportional(3)],
            vec![Some(25.0), Some(75.0)],
        ),
        ("~,~", vec![Auto, Auto], vec![None, None]),
        (
            "0,0",
            vec![Proportional(0), Proportional(0)],
            vec![Some(50.0), Some(50.0)],
        ),
        (
            "0%,0%",
            vec![Percentage(0), Percentage(0)],
            vec![Some(50.0), Some(50.0)],
        ),
        (
            "20%,30%",
            vec![Percentage(20), Percentage(30)],
            vec![Some(40.0), Some(60.0)],
        ),
        (
            "75%,75%",
            vec![Percentage(75), Percentage(75)],
            vec![Some(50.0), Some(50.0)],
        ),
        (
            "3,3,~",
            vec![Proportional(3), Proportional(3), Auto],
            vec![Some(3.0), Some(3.0), None],
        ),
        ("0,~", vec![Proportional(0), Auto], vec![Some(0.0), None]),
        (
            "~,0,1,25%",
            vec![Auto, Proportional(0), Proportional(1), Percentage(25)],
            vec![None, Some(0.0), Some(1.0), Some(25.0)],
        ),
        (
            "1,3,100%",
            vec![Proportional(1), Proportional(3), Percentage(100)],
            vec![
                Some(100.0 / 104.0),
                Some(300.0 / 104.0),
                Some(10_000.0 / 104.0),
            ],
        ),
        (
            "4294967295,4294967295",
            vec![Proportional(u32::MAX), Proportional(u32::MAX)],
            vec![Some(50.0), Some(50.0)],
        ),
        (
            "4294967295,4294967295%,~",
            vec![Proportional(u32::MAX), Percentage(u32::MAX), Auto],
            vec![Some(50.0), Some(50.0), None],
        ),
    ] {
        with_columns(cols, |columns| {
            assert_eq!(
                columns
                    .iter()
                    .map(|column| column.width())
                    .collect::<Vec<_>>(),
                specifications,
                "{cols}"
            );
            let actual = column_widths(columns.iter().copied());
            let mut reversed = actual.clone();
            reversed.reverse();
            assert_eq!(column_widths(columns.iter().rev().copied()), reversed);
            assert_eq!(
                column_widths(columns.iter().copied().filter(|_| true)),
                actual
            );
            assert_eq!(actual.len(), expected.len());
            for (actual, expected) in actual.iter().zip(&expected) {
                assert_eq!(actual.is_some(), expected.is_some());
                if let (Some(actual), Some(expected)) = (actual, expected) {
                    assert!((actual - expected).abs() < 1e-10);
                    assert!(actual.is_finite() && (0.0..=100.0).contains(actual));
                }
            }
        })?;
    }
    Ok(())
}

#[test]
fn typed_table_widths_outlive_temporary_input() -> Result<(), Error> {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        for (columns, expected) in [
            ("1,3", vec![Some(25.0), Some(75.0)]),
            ("2*3,~", vec![Some(3.0), Some(3.0), None]),
            ("2*4294967295,~", vec![Some(50.0), Some(50.0), None]),
            ("0,0", vec![Some(50.0), Some(50.0)]),
        ] {
            let widths = {
                let source = format!("[cols=\"{columns}\"]\n|===\n|A |B |C\n|===\n");
                let parsed = parse(
                    &source,
                    &Options::builder().with_compatibility_mode(mode).build()?,
                )?;
                let Some(BlockKind::DelimitedTable(table)) =
                    parsed.document().blocks().next().map(BlockRef::kind)
                else {
                    return Err("expected table".into());
                };
                column_widths(table.columns())
            };
            assert_eq!(widths, expected);
        }
    }
    Ok(())
}

#[test]
fn long_column_lists_do_not_overflow_the_authored_integer_range() -> Result<(), Error> {
    // The parser accepts at most 100 columns; their authored widths still
    // add up past `u32::MAX`.
    with_columns("100*4294967295", |columns| {
        assert_eq!(columns.len(), 100);
        assert!(
            columns
                .iter()
                .all(|column| column.width() == Proportional(u32::MAX))
        );
        let widths = column_widths(columns.into_iter());
        assert_eq!(widths.len(), 100);
        assert!(widths.iter().all(|width| {
            width.is_some_and(|width| width.is_finite() && (width - 1.0).abs() < 1e-12)
        }));
    })
}
