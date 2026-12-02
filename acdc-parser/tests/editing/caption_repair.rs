//! Rebuilding captions preserves prepared prefixes and other registrations.

use std::collections::HashMap;

use acdc_parser::{
    CaptionKind, CompatibilityMode, Location, Options,
    ast::{BlockRef, CaptionRef, DocumentRef, ImageRef, StructuralRef},
    edit::{
        Block, Content, Document, Image, InlineNode, Plain, RebuildError, ReferenceTarget, Source,
    },
    parse,
};

type Error = Box<dyn std::error::Error>;
const MODES: [CompatibilityMode; 2] = [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft];
const SOURCE: &str = include_str!("../../fixtures/tests/caption_repair_snapshots.adoc");

fn caption<'a>(document: DocumentRef<'a>, id: &str) -> Option<CaptionRef<'a>> {
    document.descendants().find_map(|node| {
        let StructuralRef::Block(block) = node else {
            return None;
        };
        if block.id().is_some_and(|value| value.as_str() == id) {
            CaptionRef::resolve(block.attributes()?, document.attributes(), None)
        } else {
            None
        }
    })
}

fn references<'a>(document: &Document<'a>) -> HashMap<String, ReferenceTarget<'a>> {
    document
        .references()
        .map(|(id, reference)| (id.to_owned(), reference.clone()))
        .collect()
}

fn numbered<'a>(document: DocumentRef<'a>, id: &str) -> Option<(&'a str, u32)> {
    if let CaptionRef::Numbered {
        label,
        number: Some(number),
        ..
    } = caption(document, id)?
    {
        Some((label, number.get()))
    } else {
        None
    }
}

#[test]
fn moving_and_removing_blocks_refreshes_numbers_without_replaying_attributes() -> Result<(), Error>
{
    for mode in MODES {
        let parsed = parse(
            SOURCE,
            &Options::builder().with_compatibility_mode(mode).build()?,
        )?;
        let original = serde_json::to_value(parsed.document())?;
        let mut document = Document::from(parsed.document());
        let blocks = document.blocks_mut();
        let second = blocks
            .iter()
            .position(|block| {
                BlockRef::from(block)
                    .id()
                    .is_some_and(|anchor| anchor.as_str() == "two")
            })
            .ok_or("second")?;
        let second = blocks.remove(second);
        blocks.retain(|block| {
            BlockRef::from(block)
                .id()
                .is_none_or(|anchor| anchor.as_str() != "one")
        });
        blocks.insert(0, second);
        document.set_attributes(
            Options::with_attributes([("figure-caption", "Wrong")])?.into_document_attributes(),
        );
        document.rebuild()?;
        let read = DocumentRef::from(&document);
        assert_eq!(numbered(read, "two"), Some(("Later", 1)));
        assert_eq!(numbered(read, "blank"), Some(("", 2)));
        assert_eq!(
            read.references().get("two").ok_or("two")?.caption(),
            caption(read, "two")
        );
        assert!(!read.references().contains("one"));
        assert_eq!(caption(read, "unnumbered"), Some(CaptionRef::Unnumbered));
        assert_eq!(
            caption(read, "custom"),
            caption(parsed.document(), "custom")
        );
        assert_eq!(caption(read, "empty"), caption(parsed.document(), "empty"));
        assert_eq!(serde_json::to_value(parsed.document())?, original);
    }
    Ok(())
}

#[test]
fn unchanged_rebuild_preserves_source_snapshots_and_all_counter_categories() -> Result<(), Error> {
    for mode in MODES {
        let parsed = parse(
            SOURCE,
            &Options::builder().with_compatibility_mode(mode).build()?,
        )?;
        let before = serde_json::to_value(parsed.document())?;
        let mut document = Document::from(parsed.document());
        document.rebuild()?;
        let read = DocumentRef::from(&document);
        assert_eq!(serde_json::to_value(read)?, before);
        for (id, label, number) in [
            ("one", "First", 1),
            ("two", "Later", 2),
            ("blank", "", 3),
            ("cell", "", 4),
            ("inner", "Example", 1),
            ("outer", "Example", 2),
            ("source", "Code", 1),
            ("table", "Table", 1),
        ] {
            assert_eq!(numbered(read, id), Some((label, number)), "{id}");
            assert_eq!(
                read.references().get(id).ok_or("target")?.caption(),
                caption(read, id),
                "{id}"
            );
        }
        let blocks = document.blocks().to_vec();
        let references = references(&document);
        document.rebuild()?;
        assert_eq!(document.blocks(), blocks);
        assert_eq!(self::references(&document), references);
    }
    Ok(())
}

#[test]
fn inline_targets_keep_caption_ownership_ahead_of_duplicate_blocks() -> Result<(), Error> {
    for mode in MODES {
        let parsed = parse(
            "= T\n\nanchor:shared[]First target.\n\n[#shared]\n.Image\nimage::bird.svg[]\n",
            &Options::builder().with_compatibility_mode(mode).build()?,
        )?;
        let mut document = Document::from(parsed.document());
        document.rebuild()?;
        let read = DocumentRef::from(&document);
        assert_eq!(numbered(read, "shared"), Some(("Figure", 1)));
        assert!(
            read.references()
                .get("shared")
                .ok_or("first")?
                .caption()
                .is_none()
        );
    }
    Ok(())
}

#[test]
fn a_block_without_a_caption_stays_unnumbered_and_clears_its_reference_snapshot()
-> Result<(), Error> {
    let parsed = parse(SOURCE, &Options::default())?;
    let mut document = Document::from(parsed.document());
    for block in document.blocks_mut() {
        if let Block::Image(image) = block
            && ImageRef::from(&*image)
                .id()
                .is_some_and(|anchor| anchor.as_str() == "two")
        {
            let mut metadata = image.metadata().clone();
            metadata.caption = None;
            image.set_metadata(metadata)?;
        }
    }
    document.rebuild()?;
    let read = DocumentRef::from(&document);
    assert_eq!(caption(read, "two"), None);
    assert!(
        read.references()
            .get("two")
            .ok_or("two")?
            .caption()
            .is_none()
    );
    assert_eq!(numbered(read, "one"), Some(("First", 1)));
    assert_eq!(numbered(read, "blank"), Some(("", 2)));
    assert_eq!(numbered(read, "cell"), Some(("", 3)));
    assert_eq!(document.highest_caption_number(CaptionKind::Figure), 3);
    Ok(())
}

#[test]
fn a_constructed_titled_image_rebuilds_without_a_caption_and_stays_unnumbered() -> Result<(), Error>
{
    let parsed = parse(
        "= T\n\n[#first]\n.First\nimage::first.svg[]\n",
        &Options::default(),
    )?;
    let mut document = Document::from(parsed.document());
    document.blocks_mut().insert(
        0,
        Block::Image(
            Image::new(Source::name("new.svg"), Location::default()).with_title(vec![
                InlineNode::Plain(Plain::new("Constructed", Location::default())),
            ]),
        ),
    );
    document.rebuild()?;
    let read = DocumentRef::from(&document);
    assert_eq!(numbered(read, "first"), Some(("Figure", 1)));
    assert_eq!(document.highest_caption_number(CaptionKind::Figure), 1);
    let image = read.blocks().next().ok_or("constructed image")?;
    assert!(
        CaptionRef::resolve(
            image.attributes().ok_or("attributes")?,
            read.attributes(),
            None
        )
        .is_none()
    );
    Ok(())
}

#[test]
fn adding_or_removing_a_title_updates_only_the_prepared_automatic_counter() -> Result<(), Error> {
    let parsed = parse(
        "= T\n\n[#first]\nimage::first.svg[]\n\n[#second]\n.Second\nimage::second.svg[]\n",
        &Options::default(),
    )?;
    let mut document = Document::from(parsed.document());
    for block in document.blocks_mut() {
        if let Block::Image(image) = block {
            if ImageRef::from(&*image)
                .id()
                .is_some_and(|anchor| anchor.as_str() == "first")
            {
                image.set_title(Some(Content::new(vec![InlineNode::Plain(Plain::new(
                    "Added",
                    Location::default(),
                ))])));
            } else {
                image.set_title(None);
            }
        }
    }
    document.rebuild()?;
    let read = DocumentRef::from(&document);
    assert_eq!(numbered(read, "first"), Some(("Figure", 1)));
    assert!(matches!(
        caption(read, "second"),
        Some(CaptionRef::Numbered { number: None, .. })
    ));
    assert_eq!(document.highest_caption_number(CaptionKind::Figure), 1);
    assert_eq!(
        read.references().get("first").ok_or("first")?.caption(),
        caption(read, "first")
    );
    assert_eq!(
        read.references().get("second").ok_or("second")?.caption(),
        caption(read, "second")
    );
    Ok(())
}

#[test]
fn repeated_selected_includes_keep_prefix_snapshots() -> Result<(), Error> {
    for mode in MODES {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("main.adoc");
        std::fs::write(
            directory.path().join("part.adoc"),
            "Discarded.\n\n// tag::selected[]\n[#shared]\n.Image footnote:[Kept snapshot]\nimage::bird.svg[]\n// end::selected[]\n",
        )?;
        std::fs::write(
            &path,
            "= T\n:figure-caption: First\n\ninclude::part.adoc[tag=selected]\n\n:figure-caption: Second\n\ninclude::part.adoc[tag=selected]\n",
        )?;
        let parsed = acdc_parser::parse_file(
            &path,
            &Options::builder()
                .with_safe_mode(acdc_parser::SafeMode::Unsafe)
                .with_compatibility_mode(mode)
                .build()?,
        )?;
        let before = serde_json::to_value(parsed.document())?;
        let mut document = Document::from(parsed.document());
        let mut removed = false;
        document.blocks_mut().retain(|block| {
            if !removed && matches!(block, Block::Image(_)) {
                removed = true;
                false
            } else {
                true
            }
        });
        document.rebuild()?;
        let read = DocumentRef::from(&document);
        assert_eq!(numbered(read, "shared"), Some(("Second", 1)));
        assert_eq!(
            read.references().get("shared").ok_or("shared")?.caption(),
            caption(read, "shared")
        );
        // The removed image's title footnote leaves the catalog with it.
        assert_eq!(read.footnotes().count(), 1);
        assert_eq!(serde_json::to_value(parsed.document())?, before);
        document.rebuild()?;
        let read = DocumentRef::from(&document);
        assert_eq!(
            read.references().get("shared").ok_or("shared")?.caption(),
            caption(read, "shared")
        );
        assert_eq!(read.footnotes().count(), 1);
    }
    Ok(())
}

#[test]
fn header_and_heading_targets_keep_ownership_ahead_of_captioned_duplicates() -> Result<(), Error> {
    for first in ["[#shared]\n= Header\n", "= T\n\n[#shared]\n== Heading\n"] {
        let source = format!("{first}\n[#shared]\n.Image\nimage::bird.svg[]\n");
        let parsed = parse(&source, &Options::default())?;
        let mut document = Document::from(parsed.document());
        document.rebuild()?;
        let read = DocumentRef::from(&document);
        assert_eq!(numbered(read, "shared"), Some(("Figure", 1)));
        assert!(
            read.references()
                .get("shared")
                .ok_or("shared")?
                .caption()
                .is_none()
        );
    }
    Ok(())
}

#[test]
fn an_incompatible_numbered_category_requires_new_prepared_context() -> Result<(), Error> {
    let parsed = parse(".Image\nimage::bird.svg[]\n", &Options::default())?;
    let mut document = Document::from(parsed.document());
    let mut blocks: Vec<_> = std::mem::take(document.blocks_mut());
    let Block::Image(image) = blocks.first_mut().ok_or("image")? else {
        return Err("image".into());
    };
    let mut metadata = image.metadata().clone();
    metadata.caption = Some(acdc_parser::edit::Caption::Numbered {
        kind: CaptionKind::Listing,
        label: "Wrong category".into(),
        number: None,
    });
    image.set_metadata(metadata)?;
    *document.blocks_mut() = blocks.clone();
    assert!(matches!(
        document.rebuild(),
        Err(RebuildError::IncompatibleCaption { .. })
    ));
    assert_eq!(document.blocks(), blocks);
    Ok(())
}
