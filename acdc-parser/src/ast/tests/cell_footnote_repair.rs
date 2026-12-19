//! Footnote repair after extension edits keeps the catalog of each `a` style table
//! cell local, numbers notes in one sequence and fails without borrowing a
//! sibling's definition.

use crate::{
    Block, CompatibilityMode, Content, CrossReference, Document, Footnote, InlineNode, Location,
    Options, Paragraph, RebuildError, Table, TableCell, TableRow,
    ast::{BlockKind, DocumentRef, FootnoteDefinitionRef, InlineKind, StructuralRef, TableCellRef},
    parse,
};

type Error = Box<dyn std::error::Error>;

fn options(mode: CompatibilityMode) -> Result<Options, Error> {
    Ok(Options::builder().with_compatibility_mode(mode).build()?)
}

fn cells(document: DocumentRef<'_>) -> Vec<TableCellRef<'_>> {
    document
        .descendants()
        .filter_map(|node| {
            if let StructuralRef::TableCell(cell) = node {
                Some(cell)
            } else {
                None
            }
        })
        .collect()
}

fn catalog<'a>(
    definitions: impl Iterator<Item = FootnoteDefinitionRef<'a>>,
) -> Vec<(Option<&'a str>, u32)> {
    definitions.map(|note| (note.id(), note.number())).collect()
}

fn catalog_values(document: DocumentRef<'_>) -> Vec<Vec<serde_json::Value>> {
    cells(document)
        .into_iter()
        .map(|cell| {
            cell.footnotes()
                .map(|note| {
                    serde_json::json!({
                        "id": note.id(),
                        "number": note.number(),
                        "content": Content::from(note.content()),
                        "location": Location::from(note.location()),
                    })
                })
                .collect()
        })
        .collect()
}

fn table(values: &[&str]) -> String {
    let mut source = String::from("[cols=a,options=noheader]\n|===\n");
    for value in values {
        source.push_str("|\n");
        source.push_str(value);
        source.push_str("\n\n");
    }
    source.push_str("|===\n");
    source
}

fn cell_table(cells: Vec<TableCell<'_>>) -> Block<'_> {
    Block::DelimitedTable(Table::new(vec![TableRow::new(cells)], Location::default()))
}

fn owned_cells(document: DocumentRef<'_>) -> Vec<TableCell<'_>> {
    cells(document)
        .into_iter()
        .map(crate::ast::TableCellRef::model)
        .collect()
}

fn drop_first_block(cell: &mut TableCell<'_>) {
    let remaining = std::mem::take(cell.blocks_mut()).into_iter().skip(1);
    *cell.blocks_mut() = remaining.collect();
}

#[rstest::rstest]
fn prepared_cell_repair_uses_local_catalogs_and_one_number_sequence(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let source = format!(
        "= Notes\n\n{}",
        table(&[
            "footnote:same[First.]\n\nfootnote:same[]",
            "footnote:same[Second.]\n\nfootnote:same[]",
        ])
    );
    let parsed = parse(&source, &options(mode)?)?;
    let mut owners = owned_cells(parsed.document());
    owners.iter_mut().for_each(drop_first_block);
    owners.reverse();
    let mut edited = Document::from(parsed.document());
    *edited.blocks.editable_nodes_mut() = vec![cell_table(owners)];
    edited.repair_catalogs()?;
    assert_eq!(catalog(DocumentRef::from(&edited).footnotes()), []);
    let owners = cells(DocumentRef::from(&edited));
    for (owner, number, body) in owners
        .iter()
        .zip([(1, "Second."), (2, "First.")])
        .map(|(owner, (number, body))| (owner, number, body))
    {
        assert_eq!(catalog(owner.footnotes()), [(Some("same"), number)]);
        let definition = owner.footnotes().next().ok_or("definition")?;
        let content = serde_json::to_string(&Content::from(definition.content()))?;
        assert!(content.contains(body));
    }
    let before = serde_json::to_value(DocumentRef::from(&edited))?;
    edited.repair_catalogs()?;
    assert_eq!(serde_json::to_value(DocumentRef::from(&edited))?, before);
    Ok(())
}

#[test]
fn failed_cell_repair_cannot_borrow_a_sibling_definition() -> Result<(), Error> {
    let source = format!(
        "= Notes\n\n{}",
        table(&[
            "footnote:same[First.]",
            "footnote:same[Second.]\n\nfootnote:same[]"
        ])
    );
    let parsed = parse(&source, &Options::default())?;
    let mut owners = owned_cells(parsed.document());
    let second = owners.get_mut(1).ok_or("second")?;
    drop_first_block(second);
    second.set_footnotes(Some(Vec::new()));
    let mut edited = Document::from(parsed.document());
    *edited.blocks.editable_nodes_mut() = vec![cell_table(owners)];
    let before = serde_json::to_value(DocumentRef::from(&edited))?;
    let retained = catalog_values(DocumentRef::from(&edited));
    assert!(
        matches!(edited.repair_catalogs(), Err(RebuildError::MissingFootnoteDefinition { id: Some(id), .. }) if id == "same")
    );
    assert_eq!(serde_json::to_value(DocumentRef::from(&edited))?, before);
    assert_eq!(catalog_values(DocumentRef::from(&edited)), retained);
    Ok(())
}

#[rstest::rstest]
fn derived_reference_titles_keep_the_source_owners_number_binding(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let source = format!(
        "= Notes\n\nfootnote:same[Outer.]\n\n{}",
        table(&[
            "[#first]\n.Title footnote:same[First.]\n====\nBody.\n====",
            "[#second]\n.Title footnote:same[Second.]\n====\nBody.\n====",
        ])
    );
    let parsed = parse(&source, &options(mode)?)?;
    let mut owners = owned_cells(parsed.document());
    owners.reverse();
    let mut edited = Document::from(parsed.document());
    let outer = std::mem::take(edited.blocks.editable_nodes_mut())
        .into_iter()
        .next()
        .ok_or("outer")?;
    *edited.blocks.editable_nodes_mut() = vec![cell_table(owners), outer];
    edited.repair_catalogs()?;
    let read = DocumentRef::from(&edited);
    assert_eq!(catalog(read.footnotes()), [(Some("same"), 3)]);
    for (target, expected) in [("first", 2), ("second", 1)] {
        let title = read
            .references()
            .get(target)
            .ok_or("target")?
            .title()
            .ok_or("title")?;
        let number = title.inlines().find_map(|node| {
            if let InlineKind::Footnote(note) = node.kind() {
                Some(note.number())
            } else {
                None
            }
        });
        assert_eq!(number, Some(expected));
    }
    Ok(())
}

fn nested_label_number(label: crate::ast::InlineRef<'_>) -> Result<u32, Error> {
    let InlineKind::CrossReference(outer) = label.kind() else {
        return Err("outer xref".into());
    };
    let InlineKind::CrossReference(inner) = outer
        .document_reftext()
        .ok_or("outer label")?
        .inlines()
        .next()
        .ok_or("inner xref")?
        .kind()
    else {
        return Err("inner xref".into());
    };
    let InlineKind::Footnote(note) = inner
        .document_reftext()
        .ok_or("inner label")?
        .inlines()
        .next()
        .ok_or("note")?
        .kind()
    else {
        return Err("note".into());
    };
    Ok(note.number())
}

#[test]
fn nested_document_labels_rebind_each_footnote_once() -> Result<(), Error> {
    let source = format!(
        "= Notes\n\nfootnote:same[Outer.]\n\n{}",
        table(&["footnote:same[Cell.]"])
    );
    let parsed = parse(&source, &Options::default())?;
    let mut inner = CrossReference::new("", Location::default());
    inner.set_document_reftext(Some(Content::new(vec![InlineNode::Footnote(Box::new(
        Footnote::reference(1, Location::default()).with_id("same"),
    ))])));
    let mut outer = CrossReference::new("", Location::default());
    outer.set_document_reftext(Some(Content::new(vec![InlineNode::CrossReference(
        Box::new(inner),
    )])));
    let mut edited = Document::from(parsed.document());
    let mut blocks = std::mem::take(edited.blocks.editable_nodes_mut()).into_iter();
    let outer_note = blocks.next().ok_or("outer note")?;
    let cell = blocks.next().ok_or("cell table")?;
    *edited.blocks.editable_nodes_mut() = vec![
        cell,
        outer_note,
        Block::Paragraph(Paragraph::new(
            vec![
                InlineNode::CrossReference(Box::new(outer.clone())),
                InlineNode::CrossReference(Box::new(outer)),
            ],
            Location::default(),
        )),
    ];
    for _ in 0..2 {
        edited.repair_catalogs()?;
        assert_eq!(
            catalog(DocumentRef::from(&edited).footnotes()),
            [(Some("same"), 2)]
        );
        let BlockKind::Paragraph(labels) = DocumentRef::from(&edited)
            .blocks()
            .nth(2)
            .ok_or("labels")?
            .kind()
        else {
            return Err("paragraph".into());
        };
        for label in labels.content().inlines() {
            assert_eq!(nested_label_number(label)?, 2);
        }
    }
    Ok(())
}
