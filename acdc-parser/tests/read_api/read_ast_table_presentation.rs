//! Table decoration preserves local declarations and document snapshots.

use std::fmt::Write;

use acdc_parser::{
    CompatibilityMode, Options, TableFrame, TableGrid, TablePresentation, TableStripes,
    ast::BlockKind, parse,
};

type Error = Box<dyn std::error::Error>;
type Decoration = (TableFrame, TableGrid, TableStripes);

const UNDECORATED: Decoration = (TableFrame::None, TableGrid::None, TableStripes::None);
const DEFAULTS: Decoration = (TableFrame::All, TableGrid::All, TableStripes::None);

fn decoration(value: TablePresentation) -> Decoration {
    (value.frame(), value.grid(), value.stripes())
}

/// Text declarations spelled in source, with their decoration over any defaults.
const TEXT_DECLARATIONS: [(&str, Decoration); 15] = [
    ("", UNDECORATED),
    ("\"\"", UNDECORATED),
    ("all", (TableFrame::All, TableGrid::All, TableStripes::All)),
    ("none", UNDECORATED),
    (
        "ends",
        (TableFrame::Ends, TableGrid::None, TableStripes::None),
    ),
    (
        "topbot",
        (TableFrame::Ends, TableGrid::None, TableStripes::None),
    ),
    (
        "sides",
        (TableFrame::Sides, TableGrid::None, TableStripes::None),
    ),
    (
        "rows",
        (TableFrame::None, TableGrid::Rows, TableStripes::None),
    ),
    (
        "cols",
        (TableFrame::None, TableGrid::Columns, TableStripes::None),
    ),
    (
        "odd",
        (TableFrame::None, TableGrid::None, TableStripes::Odd),
    ),
    (
        "even",
        (TableFrame::None, TableGrid::None, TableStripes::Even),
    ),
    (
        "hover",
        (TableFrame::None, TableGrid::None, TableStripes::Hover),
    ),
    ("INVALID", UNDECORATED),
    ("\"'all'\"", UNDECORATED),
    (
        "'all'",
        (TableFrame::All, TableGrid::All, TableStripes::All),
    ),
];

#[rstest::rstest]
fn local_values_mask_defaults_without_changing_their_meaning(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let mut source = String::from(
        "= Tables\n:table-frame: sides\n:table-grid: cols\n:table-stripes: even\n\n|===\n|Text.\n|===\n\n",
    );
    for (value, _) in TEXT_DECLARATIONS {
        write!(
            source,
            "[frame={value},grid={value},stripes={value}]\n|===\n|Text.\n|===\n\n"
        )?;
    }
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let expected = std::iter::once((
        "absent",
        (TableFrame::Sides, TableGrid::Columns, TableStripes::Even),
    ))
    .chain(TEXT_DECLARATIONS)
    .collect::<Vec<_>>();
    let blocks = parsed.document().blocks().collect::<Vec<_>>();
    assert_eq!(blocks.len(), expected.len());
    for (block, (value, expected)) in blocks.into_iter().zip(expected) {
        let BlockKind::DelimitedTable(table) = block.kind() else {
            return Err("table".into());
        };
        assert_eq!(decoration(table.presentation()), expected, "{value}");
    }
    Ok(())
}

#[rstest::rstest]
fn document_values_distinguish_absence_presence_unsets_and_exact_text(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    for (entries, expected) in [
        ("", DEFAULTS),
        (
            ":table-frame:\n:table-grid:\n:table-stripes:\n",
            UNDECORATED,
        ),
        (
            ":table-frame!:\n:table-grid!:\n:table-stripes!:\n",
            DEFAULTS,
        ),
        (
            ":table-frame: sides\n:table-grid: rows\n:table-stripes: odd\n",
            (TableFrame::Sides, TableGrid::Rows, TableStripes::Odd),
        ),
        (
            ":table-frame: INVALID\n:table-grid: INVALID\n:table-stripes: INVALID\n",
            UNDECORATED,
        ),
        (
            ":table-frame: 'sides'\n:table-grid: 'rows'\n:table-stripes: 'odd'\n",
            UNDECORATED,
        ),
    ] {
        let source = format!("= Tables\n{entries}\n|===\n|Cell\n|===\n");
        let parsed = parse(
            &source,
            &Options::builder().with_compatibility_mode(mode).build()?,
        )?;
        let block = parsed.document().blocks().next().ok_or("table")?;
        let BlockKind::DelimitedTable(table) = block.kind() else {
            return Err("table".into());
        };
        assert_eq!(decoration(table.presentation()), expected, "{entries:?}");
    }
    Ok(())
}

#[rstest::rstest]
fn presentation_uses_body_assignments_and_unsets(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let parsed = parse(
        "= Tables\n:table-frame: sides\n:table-grid: rows\n:table-stripes: odd\n\n|===\n|Header defaults\n|===\n\n:table-frame: ends\n:table-grid: cols\n:table-stripes: even\n\n|===\n|Body defaults\n|===\n\n:table-frame!:\n:table-grid!:\n:table-stripes!:\n\n|===\n|Unset defaults\n|===\n",
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let mut actual = Vec::new();
    for block in parsed.document().blocks() {
        if let BlockKind::DelimitedTable(table) = block.kind() {
            actual.push(decoration(table.presentation()));
        }
    }
    assert_eq!(
        actual,
        [
            (TableFrame::Sides, TableGrid::Rows, TableStripes::Odd),
            (TableFrame::Ends, TableGrid::Columns, TableStripes::Even),
            DEFAULTS,
        ]
    );
    Ok(())
}
