use acdc_parser::{
    CompatibilityMode, Location, Options, WarningKind,
    ast::{DocumentRef, FootnoteDefinitionRef, StructuralRef, TableCellRef},
    parse, parse_file,
};

type Error = Box<dyn std::error::Error>;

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

#[rstest::rstest]
fn source_names_stay_in_their_owning_document(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let source = format!(
        "= Notes\n\nfootnote:same[Outer.]\n\n{}\nfootnote:cell[] footnote:same[]\n",
        table(&[
            "footnote:same[] footnote:cell[First.] footnote:cell[]",
            "footnote:cell[] footnote:cell[Second.] footnote:cell[]",
        ])
    );
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    assert_eq!(catalog(parsed.document().footnotes()), [(Some("same"), 1)]);
    let owners = cells(parsed.document());
    assert_eq!(owners.len(), 2);
    for (cell, number) in owners.iter().zip([2, 3]) {
        assert!(cell.owns_footnotes());
        assert_eq!(catalog(cell.footnotes()), [(Some("cell"), number)]);
    }
    let invalid = parsed.warnings().iter().filter(|warning| matches!(&warning.kind,
        WarningKind::ContentRecovery { message } if message.starts_with("invalid footnote reference:"))).count();
    assert_eq!(invalid, 3);
    let native = serde_json::to_value(parsed.document())?;
    assert_eq!(
        native.pointer("/blocks/1/content/rows/0/columns/0/footnote_scope"),
        Some(&serde_json::json!(true))
    );
    let json = serde_json::to_string(&native)?;
    assert_eq!(json.matches("First.").count(), 1);
    assert_eq!(json.matches("Second.").count(), 1);
    Ok(())
}

#[rstest::rstest]
fn nested_owners_and_ordinary_cells_keep_global_numbers(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let nested = "footnote:parent[Parent.]\n\n[cols=a,options=noheader]\n!===\n!\nfootnote:parent[] footnote:child[Child.]\n!===\n\nfootnote:child[] footnote:parent[]";
    let source = format!(
        "= Notes\n\n{}\nfootnote:parent[] footnote:outer[Outer.]\n\n[cols=\"1,1\",options=noheader]\n|===\n|footnote:outer[] |footnote:normal[Normal.]\n|===\n\nfootnote:normal[]\n",
        table(&[nested])
    );
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    assert_eq!(
        catalog(parsed.document().footnotes()),
        [(Some("outer"), 3), (Some("normal"), 4)]
    );
    let owners = cells(parsed.document());
    assert_eq!(owners.len(), 4);
    assert_eq!(
        catalog(owners.first().ok_or("parent")?.footnotes()),
        [(Some("parent"), 1)]
    );
    assert_eq!(
        catalog(owners.get(1).ok_or("child")?.footnotes()),
        [(Some("child"), 2)]
    );
    assert!(
        owners
            .iter()
            .skip(2)
            .all(|cell| !cell.owns_footnotes() && cell.footnotes().next().is_none())
    );
    Ok(())
}

#[rstest::rstest]
fn reference_labels_register_under_their_owning_cell(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let source = format!(
        "= Notes\n\n{}\nfootnote:late[]\n",
        table(&[
            "[#target,reftext='Label footnote:late[Late.]']\n.Title footnote:title[Title.]\n====\nBody footnote:body[Body.].\n====",
            "footnote:late[]",
        ])
    );
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    assert_eq!(catalog(parsed.document().footnotes()), []);
    let owners = cells(parsed.document());
    let expected = if mode == CompatibilityMode::Draft {
        vec![(Some("title"), 1), (Some("late"), 2), (Some("body"), 3)]
    } else {
        vec![(Some("title"), 1), (Some("body"), 2)]
    };
    assert_eq!(catalog(owners.first().ok_or("cell")?.footnotes()), expected);
    assert_eq!(catalog(owners.get(1).ok_or("sibling")?.footnotes()), []);
    Ok(())
}

#[rstest::rstest]
fn selected_includes_keep_cell_provenance(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let directory = tempfile::tempdir()?;
    std::fs::write(
        directory.path().join("notes.adoc"),
        "Excluded footnote:wrong[Wrong.]\nfootnote:included[Included.]\nfootnote:included[]\n",
    )?;
    let source = directory.path().join("main.adoc");
    std::fs::write(
        &source,
        format!(
            "= Notes\n\n{}\nfootnote:included[]\n",
            table(&["include::notes.adoc[lines=2..3]"])
        ),
    )?;
    let parsed = parse_file(
        &source,
        &Options::builder()
            .with_compatibility_mode(mode)
            .with_safe_mode(acdc_parser::SafeMode::Unsafe)
            .build()?,
    )?;
    assert_eq!(catalog(parsed.document().footnotes()), []);
    let owners = cells(parsed.document());
    let note = owners
        .first()
        .ok_or("cell")?
        .footnotes()
        .next()
        .ok_or("note")?;
    assert_eq!((note.id(), note.number()), (Some("included"), 1));
    let location = Location::from(note.location());
    assert_eq!(location.start.line, 2);
    assert_eq!(
        location.start.file.as_deref().map(Vec::as_slice),
        Some(["notes.adoc".to_owned()].as_slice())
    );
    Ok(())
}
