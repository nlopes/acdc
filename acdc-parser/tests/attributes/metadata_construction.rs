//! Checked builders preserve one owner for each semantic attribute.

use acdc_parser::{ElementAttributes, edit::BlockMetadata};

type Error = Box<dyn std::error::Error>;

#[rstest::rstest]
fn metadata_builder_rejects_dedicated_names_and_aliases(
    #[values(
        "id",
        "role",
        "roles",
        "opts",
        "options",
        "style",
        "caption",
        "reftext",
        "subs",
        "attribution",
        "citetitle"
    )]
    name: &str,
) -> Result<(), Error> {
    let mut attributes = ElementAttributes::default();
    attributes.set(name.to_owned().into(), "shadow".into());
    let error = BlockMetadata::new()
        .with_attributes(attributes)
        .err()
        .ok_or("reserved key accepted")?;
    assert_eq!(error.name, name);
    Ok(())
}

#[rstest::rstest]
fn attribute_edits_reject_dedicated_names_and_leave_metadata_unchanged(
    #[values(
        "title",
        "id",
        "role",
        "roles",
        "opts",
        "options",
        "style",
        "caption",
        "reftext",
        "subs",
        "attribution",
        "citetitle"
    )]
    name: &str,
) -> Result<(), Error> {
    let mut metadata = BlockMetadata::new();
    metadata.set_attribute("custom".into(), "kept".into())?;
    let before = metadata.clone();
    let error = metadata
        .set_attribute(name.to_owned().into(), "shadow".into())
        .err()
        .ok_or("reserved key accepted")?;
    assert_eq!(error.name, name);
    let error = metadata
        .remove_attribute(name)
        .err()
        .ok_or("reserved key removal accepted")?;
    assert_eq!(error.name, name);
    let mut attributes = metadata.attributes().clone();
    attributes.set(name.to_owned().into(), "shadow".into());
    let error = metadata
        .set_attributes(attributes)
        .err()
        .ok_or("reserved map accepted")?;
    assert_eq!(error.name, name);
    assert_eq!(metadata, before);
    Ok(())
}
