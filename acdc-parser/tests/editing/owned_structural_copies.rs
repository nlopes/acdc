//! Block copies keep the declaration ranges of included source.

use acdc_parser::{
    CompatibilityMode, Options, SafeMode,
    ast::{BlockKind, BlockRef},
    edit::Block,
    parse_file,
};

type Error = Box<dyn std::error::Error>;

#[rstest::rstest]
fn copies_preserve_selected_include_source_and_declaration_ranges(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let directory = tempfile::tempdir()?;
    let root = directory.path().join("root.adoc");
    let included = directory.path().join("part.adoc");
    std::fs::write(&root, "include::part.adoc[tag=body,indent=0]\n")?;
    std::fs::write(
        &included,
        "// tag::body[]\n    [source,rust]\n    ----\n    λ <1>\n    ----\n// end::body[]\n",
    )?;
    let parsed = parse_file(
        &root,
        &Options::builder()
            .with_safe_mode(SafeMode::Unsafe)
            .with_compatibility_mode(mode)
            .build()?,
    )?;
    let block = parsed.document().blocks().next().ok_or("listing")?;
    let BlockKind::DelimitedListing(original) = block.kind() else {
        return Err("listing".into());
    };
    let copy = Block::from(block);
    let BlockKind::DelimitedListing(copied) = BlockRef::from(&copy).kind() else {
        return Err("copied listing".into());
    };
    assert_eq!(copied.source_text(), original.source_text());
    assert_eq!(
        copied.open_delimiter_location(),
        original.open_delimiter_location()
    );
    assert_eq!(
        copied.close_delimiter_location(),
        original.close_delimiter_location()
    );
    assert_eq!(
        parsed.resolve_location(copied.location()),
        parsed.resolve_location(original.location())
    );
    assert_eq!(
        parsed.resolve_location(copied.location()).file,
        Some(included)
    );
    assert_eq!(
        Some(&serde_json::to_value(&copy)?),
        serde_json::to_value(parsed.document())?.pointer("/blocks/0")
    );
    Ok(())
}
