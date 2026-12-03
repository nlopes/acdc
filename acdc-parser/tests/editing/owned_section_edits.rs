//! Section metadata and body edits leave assigned state and source provenance intact.

use acdc_parser::{
    CompatibilityMode, Options,
    ast::{BlockKind, DocumentRef, SectionRef},
    edit::{Block, Section},
    parse,
};

type Error = Box<dyn std::error::Error>;

const SOURCE: &str =
    "= Guide\n:sectnums:\n:toc:\n\n== Same\n\nText.\n\n== Same\n\nNested *body*.\n";

fn section(document: DocumentRef<'_>, index: usize) -> Result<Section<'_>, Error> {
    let Block::Section(section) = Block::from(document.blocks().nth(index).ok_or("section")?)
    else {
        return Err("section".into());
    };
    Ok(section)
}

#[rstest::rstest]
fn failed_metadata_replacements_leave_all_section_state_unchanged(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let parsed = parse(
        SOURCE,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let mut edited = section(parsed.document(), 1)?;
    let original = edited.clone();
    for name in [
        "title",
        "id",
        "roles",
        "opts",
        "style",
        "caption",
        "reftext",
        "subs",
        "attribution",
        "citetitle",
    ] {
        assert!(
            edited
                .metadata_mut()
                .set_attribute(name.into(), "shadow".into())
                .is_err(),
            "{name}"
        );
        assert_eq!(edited, original, "{name}");
    }
    Ok(())
}

#[rstest::rstest]
fn owned_children_outlive_the_old_owner_and_keep_source_provenance(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let parsed = parse(
        SOURCE,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let original = section(parsed.document(), 1)?;
    let blocks = {
        let mut local = original.clone();
        let blocks = std::mem::take(local.blocks_mut());
        drop(local);
        blocks
    };
    let mut rebuilt = original.clone();
    *rebuilt.blocks_mut() = blocks;
    assert_eq!(rebuilt, original);
    let block = SectionRef::from(&rebuilt).blocks().next().ok_or("body")?;
    let BlockKind::Paragraph(paragraph) = block.kind() else {
        return Err("paragraph".into());
    };
    assert_eq!(paragraph.source_text(), Some("Nested *body*."));
    Ok(())
}
