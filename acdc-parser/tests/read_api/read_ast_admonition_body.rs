//! Simple admonition bodies expose their original paragraph without changing the tree.

use acdc_parser::{
    CompatibilityMode, Options,
    ast::{BlockKind, ContentRef},
    parse,
};

type Error = Box<dyn std::error::Error>;

#[rstest::rstest]
fn simple_admonitions_keep_paragraph_attributes_content_and_locations(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let source = ".A note\n[#note,role=alert,subs=\"normal,-replacements\"]\nNOTE: A *café* note footnote:[One note].\n\n[WARNING]\n====\nFirst.\n\nSecond.\n====\n";
    let parsed = parse(
        source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let before = serde_json::to_value(parsed.document())?;
    let mut admonitions = parsed.document().blocks().filter_map(|block| {
        if let BlockKind::Admonition(admonition) = block.kind() {
            Some(admonition)
        } else {
            None
        }
    });
    let note = admonitions.next().ok_or("note")?;
    let paragraph = note.simple_paragraph().ok_or("simple paragraph")?;
    assert_eq!(
        note.metadata().id().ok_or("admonition ID")?.as_str(),
        "note"
    );
    assert!(note.metadata().roles().contains("alert"));
    assert!(paragraph.metadata().id().is_none());
    assert!(paragraph.metadata().roles().is_empty());
    assert!(paragraph.metadata().attributes().get("subs").is_some());
    let BlockKind::Paragraph(original) = note.blocks().next().ok_or("body")?.kind() else {
        return Err("expected paragraph".into());
    };
    assert_eq!(paragraph.content(), original.content());
    assert_eq!(paragraph.location(), original.location());
    assert_eq!(paragraph.metadata().title(), original.metadata().title());
    assert!(
        admonitions
            .next()
            .ok_or("compound warning")?
            .simple_paragraph()
            .is_none()
    );
    assert!(admonitions.next().is_none());
    assert_eq!(parsed.document().footnotes().count(), 1);
    assert_eq!(serde_json::to_value(parsed.document())?, before);
    Ok(())
}

#[rstest::rstest]
fn only_paragraph_admonitions_expose_a_simple_paragraph(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let options = Options::builder().with_compatibility_mode(mode).build()?;
    let parsed = parse("[role=alert,title=\"\"]\nTIP: Text.", &options)?;
    let BlockKind::Admonition(admonition) = parsed
        .document()
        .blocks()
        .next()
        .ok_or("admonition")?
        .kind()
    else {
        return Err("expected admonition".into());
    };
    let selected = admonition
        .simple_paragraph()
        .ok_or("paragraph simple paragraph")?;
    assert!(selected.metadata().title().is_none());
    assert!(
        admonition
            .metadata()
            .title()
            .is_some_and(ContentRef::is_empty)
    );
    assert!(admonition.metadata().roles().contains("alert"));
    assert!(selected.metadata().roles().is_empty());

    for source in [
        "[TIP]\n====\n====",
        "[TIP]\n====\nOne.\n\nTwo.\n====",
        "[TIP]\n====\nNOTE: Inner.\n====",
        "[TIP]\n====\nOne.\n====",
    ] {
        let parsed = parse(source, &options)?;
        let BlockKind::Admonition(owner) = parsed
            .document()
            .blocks()
            .next()
            .ok_or("admonition")?
            .kind()
        else {
            return Err(format!("expected admonition: {source:?}").into());
        };
        assert!(owner.simple_paragraph().is_none(), "{source:?}");
    }
    Ok(())
}
