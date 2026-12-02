//! Owned document transfers preserve source lifetimes, and rebuilding restores derived catalogs.

use acdc_parser::{
    CompatibilityMode, DocumentAttributes, Location, Options, SafeMode,
    ast::{BlockKind, DocumentRef, StructuralRef},
    edit::Document,
    parse, parse_file,
};

type Error = Box<dyn std::error::Error>;

const SOURCE: &str = "= Transfers: Subtitle\nÉlodie Durand <elodie@example.org>\n:sectnums:\n\n[#one]\n== First\n\nText footnote:[Note].\n\n[#two]\n== Second\n\nBody.\n";

fn transfer(mut original: Document<'_>) -> Result<Document<'_>, Error> {
    let location = Location::from(DocumentRef::from(&original).location());
    let header = original.take_header();
    let attributes = original.take_attributes();
    let blocks = std::mem::take(original.blocks_mut());
    let empty = DocumentRef::from(&original);
    assert!(empty.header().is_none());
    assert_eq!(empty.blocks().count(), 0);
    drop(original);

    // Catalogs are derived, so the new owner rebuilds them from the moved tree.
    let mut rebuilt = Document::default();
    rebuilt.set_header(header);
    rebuilt.set_attributes(attributes);
    *rebuilt.blocks_mut() = blocks;
    rebuilt.set_location(location);
    rebuilt.rebuild()?;
    Ok(rebuilt)
}

fn paragraph_source(document: DocumentRef<'_>) -> Option<&str> {
    document.descendants().find_map(|node| {
        if let StructuralRef::Block(block) = node
            && let BlockKind::Paragraph(paragraph) = block.kind()
        {
            paragraph.source_text()
        } else {
            None
        }
    })
}

#[rstest::rstest]
fn parts_outlive_the_detached_owner_and_keep_all_stored_values(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let source = String::from(SOURCE);
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let expected = Document::from(parsed.document());
    let rebuilt = transfer(Document::from(parsed.document()))?;
    assert_eq!(crate::catalogs(&rebuilt), crate::catalogs(&expected));
    assert_eq!(
        serde_json::to_value(DocumentRef::from(&rebuilt))?,
        serde_json::to_value(parsed.document())?
    );
    let original = paragraph_source(parsed.document()).ok_or("source")?;
    let retained = paragraph_source(DocumentRef::from(&rebuilt)).ok_or("retained source")?;
    assert_eq!(original, retained);
    assert!(std::ptr::eq(original.as_ptr(), retained.as_ptr()));
    Ok(())
}

#[rstest::rstest]
fn tree_replacement_leaves_registration_snapshots_unchanged(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let parsed = parse(
        SOURCE,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let mut document = Document::from(parsed.document());
    let blocks = document.blocks_mut();
    assert_eq!(blocks.len(), 2);
    blocks.remove(0);
    let read = DocumentRef::from(&document);
    assert_eq!(read.blocks().count(), 1);
    assert_eq!(
        read.blocks()
            .next()
            .and_then(acdc_parser::ast::BlockRef::id)
            .map(acdc_parser::ast::ElementIdRef::as_str),
        Some("two")
    );
    assert!(read.references().contains("one"));
    assert!(read.references().contains("two"));
    assert_eq!(read.toc_entries().count(), 2);
    assert_eq!(read.footnotes().count(), 1);
    assert_eq!(parsed.document().blocks().count(), 2);

    document.rebuild()?;
    let read = DocumentRef::from(&document);
    assert!(!read.references().contains("one"));
    assert!(read.references().contains("two"));
    assert_eq!(read.toc_entries().count(), 1);
    assert_eq!(read.footnotes().count(), 0);
    Ok(())
}

#[rstest::rstest]
fn transfers_preserve_selected_include_provenance(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let directory = tempfile::tempdir()?;
    let root = directory.path().join("root.adoc");
    let included = directory.path().join("part.adoc");
    std::fs::write(&root, "include::part.adoc[tag=body,indent=0]\n")?;
    std::fs::write(&included, "// tag::body[]\n    λ source.\n// end::body[]\n")?;
    let parsed = parse_file(
        &root,
        &Options::builder()
            .with_compatibility_mode(mode)
            .with_safe_mode(SafeMode::Unsafe)
            .build()?,
    )?;
    let rebuilt = transfer(Document::from(parsed.document()))?;
    assert_eq!(
        crate::catalogs(&rebuilt),
        crate::catalogs(&Document::from(parsed.document()))
    );
    let original = parsed.document().blocks().next().ok_or("original")?;
    let copied = DocumentRef::from(&rebuilt)
        .blocks()
        .next()
        .ok_or("copied")?;
    assert_eq!(
        parsed.resolve_location(copied.location()),
        parsed.resolve_location(original.location())
    );
    assert_eq!(
        parsed.resolve_location(copied.location()).file,
        Some(included)
    );
    assert_eq!(
        paragraph_source(DocumentRef::from(&rebuilt)),
        Some("λ source.")
    );
    Ok(())
}

#[test]
fn default_parts_are_empty_and_replacement_is_explicit() -> Result<(), Error> {
    let mut document = Document::default();
    assert!(document.take_header().is_none());
    assert_eq!(document.take_attributes(), DocumentAttributes::default());
    assert_eq!(std::mem::take(document.blocks_mut()).len(), 0);
    assert_eq!(document.footnotes(), []);
    assert_eq!(document.toc_entries(), []);
    assert_eq!(document.references().len(), 0);
    document.set_header(None);
    document.set_attributes(DocumentAttributes::default());
    document.blocks_mut().clear();
    document.set_location(Location::default());
    document.rebuild()?;
    assert_eq!(document, Document::default());
    document
        .blocks_mut()
        .push(acdc_parser::edit::Block::Paragraph(
            acdc_parser::edit::Paragraph::new(Vec::new(), Location::default()),
        ));
    assert_eq!(DocumentRef::from(&document).blocks().count(), 1);
    document.blocks_mut().clear();
    assert_eq!(document, Document::default());
    Ok(())
}
