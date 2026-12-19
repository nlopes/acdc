use crate::{
    Anchor, BlockMetadata, DiscreteHeading, InlineNode, Location, Options, Plain,
    ast::{DiscreteHeadingRef, IdOrigin, SectionRef},
    editable::parse,
};

type Error = Box<dyn std::error::Error>;

#[test]
fn retained_id_origin_survives_direct_metadata_edits() -> Result<(), Error> {
    let parsed = parse(
        "[id=explicit]\n== Heading\n\n== Generated\n",
        &Options::default(),
    )?;
    let mut owners = parsed.document_storage().blocks.editable_nodes().iter();
    let crate::Block::Section(explicit) = owners.next().ok_or("explicit")? else {
        return Err("section".into());
    };
    let mut explicit = explicit.as_ref().clone();
    explicit.metadata = BlockMetadata::default();
    let id = SectionRef::from(&explicit)
        .metadata()
        .id()
        .ok_or("retained explicit ID")?;
    assert_eq!((id.as_str(), id.origin()), ("explicit", IdOrigin::Explicit));
    assert!(id.location().is_none());
    let crate::Block::Section(generated) = owners.next().ok_or("generated")? else {
        return Err("section".into());
    };
    let mut generated = generated.as_ref().clone();
    generated.metadata.id = Some(Box::new(Anchor::new("override", Location::default())));
    assert_eq!(
        SectionRef::from(&generated)
            .metadata()
            .id()
            .ok_or("override")?
            .origin(),
        IdOrigin::Explicit
    );
    generated.metadata.id = None;
    let id = SectionRef::from(&generated)
        .metadata()
        .id()
        .ok_or("retained generated ID")?;
    assert_eq!(
        (id.as_str(), id.origin()),
        ("_generated", IdOrigin::Generated)
    );
    assert!(id.location().is_none());
    assert!(
        SectionRef::from(&generated.with_metadata(BlockMetadata::default()))
            .metadata()
            .id()
            .is_some_and(|id| id.as_str() == "_generated" && id.origin() == IdOrigin::Generated)
    );
    Ok(())
}

// SC-615
/// A heading built without the parser has no assigned ID; its resolved ID still
/// derives from the title.
#[test]
fn built_discrete_heading_resolves_a_title_derived_id() {
    let built = DiscreteHeading::new(
        vec![InlineNode::Plain(Plain::new("Built", Location::default()))],
        1,
        Location::default(),
    );
    let built = DiscreteHeadingRef::new(&built);
    assert!(built.metadata().id().is_none());
    assert_eq!(built.resolve_id(), "_built");
}
