//! Table decoration preserves local declarations and document snapshots.

use std::{collections::HashMap, fmt::Write};

use acdc_parser::{
    CompatibilityMode, Options, TableFrame, TableGrid, TablePresentation, TableStripes,
    ast::{BlockKind, BlockRef, DocumentAttributesRef},
    parse,
};

type Error = Box<dyn std::error::Error>;
type Decoration = (TableFrame, TableGrid, TableStripes);

const UNDECORATED: Decoration = (TableFrame::None, TableGrid::None, TableStripes::None);
const DEFAULTS: Decoration = (TableFrame::All, TableGrid::All, TableStripes::None);

fn decoration(value: TablePresentation) -> Decoration {
    (value.frame(), value.grid(), value.stripes())
}

/// Resolve a block's local declarations against a document snapshot, checking
/// that the snapshot and lookup forms agree.
fn resolve(block: BlockRef<'_>, document: DocumentAttributesRef<'_>) -> TablePresentation {
    let attributes = block.attributes();
    let actual = TablePresentation::resolve(attributes, document);
    assert_eq!(
        TablePresentation::resolve_with(attributes, |name| document.get(name)),
        actual
    );
    actual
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
        "= Tables\n:table-frame: sides\n:table-grid: cols\n:table-stripes: even\n\nText.\n\n",
    );
    for (value, _) in TEXT_DECLARATIONS {
        write!(
            source,
            "[frame={value},grid={value},stripes={value}]\nText.\n\n"
        )?;
    }
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let document = parsed.document().attributes();
    let expected = std::iter::once((
        "absent",
        (TableFrame::Sides, TableGrid::Columns, TableStripes::Even),
    ))
    .chain(TEXT_DECLARATIONS)
    .collect::<Vec<_>>();
    let blocks = parsed.document().blocks().collect::<Vec<_>>();
    assert_eq!(blocks.len(), expected.len());
    for (block, (value, expected)) in blocks.into_iter().zip(expected) {
        assert_eq!(decoration(resolve(block, document)), expected, "{value}");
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
        let document = parsed.document().attributes();
        let block = parsed.document().blocks().next().ok_or("table")?;
        let BlockKind::DelimitedTable(table) = block.kind() else {
            return Err("table".into());
        };
        let value = resolve(block, document);
        assert_eq!(TablePresentation::resolve(None, document), value);
        assert_eq!(table.presentation(), Some(value));
        assert_eq!(decoration(value), expected, "{entries:?}");
    }
    Ok(())
}

#[rstest::rstest]
fn lookup_resolution_uses_body_assignments_and_unsets_without_updating_tables(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let parsed = parse(
        "= Tables\n:table-frame: sides\n:table-grid: rows\n:table-stripes: odd\n\n|===\n|Header defaults\n|===\n\n:table-frame: ends\n:table-grid: cols\n:table-stripes: even\n\n|===\n|Body defaults\n|===\n\n:table-frame!:\n:table-grid!:\n:table-stripes!:\n\n|===\n|Unset defaults\n|===\n",
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let header = parsed.document().attributes();
    let mut overlay = HashMap::new();
    let mut actual = Vec::new();
    for block in parsed.document().blocks() {
        if let BlockKind::DocumentAttribute(event) = block.kind() {
            overlay.insert(event.name(), event.assignment().value());
        } else if let BlockKind::DelimitedTable(table) = block.kind() {
            let lookup = |name: &str| {
                overlay
                    .get(name)
                    .copied()
                    .unwrap_or_else(|| header.get(name))
            };
            let stored = table.presentation();
            let resolved = TablePresentation::resolve_with(Some(table.attributes()), lookup);
            assert_eq!(Some(resolved), stored);
            assert_eq!(table.presentation(), stored);
            actual.push(decoration(resolved));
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
    assert_eq!(
        decoration(TablePresentation::resolve(None, header)),
        (TableFrame::Sides, TableGrid::Rows, TableStripes::Odd)
    );
    Ok(())
}

#[test]
fn local_values_mask_lookup_defaults_without_requesting_them() -> Result<(), Error> {
    let parsed = parse("[frame=,grid=,stripes=]\nText.\n", &Options::default())?;
    let block = parsed.document().blocks().next().ok_or("declaring block")?;
    let mut requested = Vec::new();
    let resolved = TablePresentation::resolve_with(block.attributes(), |name| {
        requested.push(name.to_owned());
        None
    });
    assert_eq!(requested, [] as [String; 0]);
    assert_eq!(decoration(resolved), UNDECORATED);
    Ok(())
}
