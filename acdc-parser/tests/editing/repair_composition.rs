use acdc_parser::{
    CompatibilityMode, Location, Options,
    ast::{CaptionRef, DocumentRef},
    edit::{Block, Content, Document, RebuildError, Section},
    parse,
};

type Error = Box<dyn std::error::Error>;

fn notes<'a>(catalogs: &crate::Catalogs<'a>) -> Vec<(Option<String>, u32, Content<'a>)> {
    catalogs
        .footnotes
        .iter()
        .map(|note| {
            (
                note.id().map(str::to_owned),
                note.number(),
                note.content().clone(),
            )
        })
        .collect()
}

#[rstest::rstest]
fn one_rebuild_restores_footnote_anchors_and_refreshes_caption_snapshots(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let parsed = parse(
        "[[removed]]\n.First footnote:retained[anchor:restored[]*Retained* body.]\nimage::first.svg[]\n\n[[kept]]\n.Second footnote:retained[]\nimage::second.svg[]\n\nSee <<restored>>.\n",
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let original = parsed.document();
    let definition = original.footnotes().next().ok_or("definition")?;
    let anchor = original.references().get("restored").ok_or("anchor")?;
    let mut edited = Document::from(original);
    edited.blocks_mut().remove(0);

    // Footnote repair restores the retained body before reference repair runs, so
    // the anchor inside it stays registered.
    edited.rebuild()?;

    let read = DocumentRef::from(&edited);
    assert!(!read.references().contains("removed"));
    let restored = read.references().get("restored").ok_or("restored anchor")?;
    assert_eq!(restored.target(), anchor.target());
    assert_eq!(restored.location(), anchor.location());
    assert_eq!(read.footnotes().count(), 1);
    let retained = read.footnotes().next().ok_or("retained definition")?;
    assert_eq!(retained.content(), definition.content());
    assert_eq!(retained.location(), definition.location());
    let figure = read.references().get("kept").ok_or("surviving figure")?;
    assert!(matches!(
        figure.caption(),
        Some(CaptionRef::Numbered { number: Some(number), .. }) if number.get() == 1
    ));

    let before = serde_json::to_value(read)?;
    let catalogs = crate::catalogs(&edited);
    edited.rebuild()?;
    assert_eq!(serde_json::to_value(DocumentRef::from(&edited))?, before);
    let again = crate::catalogs(&edited);
    assert_eq!(again.toc, catalogs.toc);
    assert_eq!(again.references, catalogs.references);
    // The restored body now sits in the surviving occurrence, so a second rebuild
    // takes the definition's span from that occurrence instead of the removed one.
    assert_eq!(notes(&again), notes(&catalogs));
    Ok(())
}

#[rstest::rstest]
fn a_failed_rebuild_leaves_every_catalog_unchanged(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    // Footnotes and captions would change, but the new section has no ID.
    let parsed = parse(
        "[[first]]\n.First footnote:[Note.]\nimage::first.svg[]\n\n[[second]]\n.Second\nimage::second.svg[]\n",
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let mut edited = Document::from(parsed.document());
    edited.blocks_mut().remove(0);
    edited.blocks_mut().push(Block::Section(Section::new(
        Content::default(),
        1,
        Vec::new(),
        Location::default(),
    )));
    let before = serde_json::to_value(DocumentRef::from(&edited))?;
    let catalogs = crate::catalogs(&edited);
    let blocks = edited.blocks().to_vec();
    assert!(matches!(
        edited.rebuild(),
        Err(RebuildError::UnassignedSectionId { .. })
    ));
    assert_eq!(serde_json::to_value(DocumentRef::from(&edited))?, before);
    assert_eq!(crate::catalogs(&edited), catalogs);
    assert_eq!(edited.blocks(), blocks);
    assert_eq!(DocumentRef::from(&edited).footnotes().count(), 1);
    Ok(())
}
