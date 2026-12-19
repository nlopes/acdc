//! Reference repair after extension edits: selected IDs, prepared document labels,
//! tree captions and atomic failures. Repair never invents source spans.

use crate::{
    Anchor, Block, BlockMetadata, Caption, CompatibilityMode, Content, Document,
    DocumentAttributes, FormatKind, InlineNode, Location, Options, Paragraph, Plain, RebuildError,
    ThematicBreak,
    ast::{AnchorRef, CaptionRef, ContentRef, CrossReferenceRef, DocumentRef, InlineKind},
    parse,
};

type Error = Box<dyn std::error::Error>;

const MODES: [CompatibilityMode; 2] = [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft];

fn options(mode: CompatibilityMode) -> Result<Options, Error> {
    Ok(Options::builder().with_compatibility_mode(mode).build()?)
}

fn text(content: ContentRef<'_>) -> String {
    content
        .inlines()
        .map(|node| {
            if let InlineKind::Plain(value) = node.kind() {
                value.text().to_owned()
            } else if let InlineKind::Raw(value) = node.kind() {
                value.text().to_owned()
            } else if let InlineKind::Formatted(value) = node.kind()
                && value.kind() == FormatKind::Bold
            {
                text(value.content())
            } else {
                String::new()
            }
        })
        .collect()
}

fn label(document: DocumentRef<'_>, target: &str) -> Result<Option<String>, Error> {
    Ok(document
        .references()
        .get(target)
        .ok_or("target")?
        .xreflabel()
        .map(text))
}

fn xrefs(document: DocumentRef<'_>) -> Vec<CrossReferenceRef<'_>> {
    document
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter_map(|node| {
            if let InlineKind::CrossReference(xref) = node.kind() {
                Some(xref)
            } else {
                None
            }
        })
        .collect()
}

fn reftext_contexts(document: DocumentRef<'_>) -> Vec<Option<String>> {
    xrefs(document)
        .iter()
        .map(|xref| xref.document_reftext().map(text))
        .collect()
}

#[rstest::rstest]
#[case::anchors("[[first,Earlier]]\n[[second,Selected]]\n")]
#[case::retained_label("[[first,Selected]]\n[[second]]\n")]
#[case::named_first("[id=first,reftext=\"Earlier\"]\n[[second,Selected]]\n")]
#[case::named_last("[[first,Earlier]]\n[id=second,reftext=\"Selected\"]\n")]
#[case::named_ids("[id=first]\n[id=second,reftext=\"Selected\"]\n")]
fn repair_keeps_the_last_stacked_source_id_registered(
    #[case] metadata: &str,
    #[values("Paragraph.", "== Heading\n\nBody.", "----\nCode.\n----", "* Item")] body: &str,
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let source = format!("= Document\n\n{metadata}{body}\n");
    let parsed = parse(&source, &options(mode)?)?;
    let mut prepared = Document::from(parsed.document());
    prepared.repair_catalogs()?;
    let repaired = DocumentRef::from(&prepared);
    assert!(repaired.references().contains("second"));
    assert!(!repaired.references().contains("first"));
    assert_eq!(
        label(repaired, "second")?.as_deref(),
        Some("Selected"),
        "{metadata:?}"
    );
    assert_eq!(
        repaired
            .blocks()
            .next()
            .and_then(|block| block.metadata().primary_anchor())
            .map(AnchorRef::id),
        Some("second")
    );
    Ok(())
}

#[test]
fn prepared_ids_select_one_registration_without_inventing_source_spans() -> Result<(), Error> {
    for explicit in [None, Some("selected")] {
        let mut metadata =
            BlockMetadata::new().with_id(explicit.map(|id| Anchor::new(id, Location::default())));
        metadata.anchors = vec![
            Anchor::new("first", Location::default()),
            Anchor::new("second", Location::default()),
        ];
        let mut paragraph = Paragraph::new(Vec::new(), Location::default());
        *paragraph.metadata_mut() = metadata;
        let mut document = Document::default();
        document
            .blocks
            .editable_nodes_mut()
            .push(Block::Paragraph(paragraph));
        let selected = explicit.unwrap_or("second");
        let before = serde_json::to_value(DocumentRef::from(&document))?;
        assert_eq!(
            DocumentRef::from(&document)
                .blocks()
                .next()
                .and_then(|block| block.metadata().primary_anchor())
                .map(AnchorRef::id),
            Some(selected)
        );
        assert!(DocumentRef::from(&document).references().is_empty());
        assert_eq!(serde_json::to_value(DocumentRef::from(&document))?, before);
        document.repair_catalogs()?;
        let read = DocumentRef::from(&document);
        for id in ["first", "second", "selected"] {
            assert_eq!(read.references().contains(id), id == selected);
        }
        #[cfg(feature = "asg")]
        {
            let value = crate::asg::export_document_with_profile(read, crate::asg::Profile::Acdc)?;
            assert_eq!(
                value
                    .pointer("/blocks/0/id")
                    .and_then(serde_json::Value::as_str),
                Some(selected)
            );
            assert!(value.pointer("/blocks/0/id_location").is_none());
            for anchor in value
                .pointer("/blocks/0/anchors")
                .and_then(serde_json::Value::as_array)
                .ok_or("declarations")?
            {
                assert!(anchor.get("location").is_none());
            }
        }
    }
    Ok(())
}

fn assert_thematic_break_catalog(
    document: DocumentRef<'_>,
    expected: Option<&str>,
) -> Result<(), Error> {
    assert!(!document.references().contains("first"));
    let reference = document.references().get("second").ok_or("registered ID")?;
    assert_eq!(reference.target(), "second");
    assert_eq!(
        reference.xreflabel().map(text).as_deref(),
        expected.filter(|value| !value.is_empty())
    );
    Ok(())
}

#[rstest::rstest]
#[case::single("[[second,Selected]]", Some("Selected"))]
#[case::stacked("[[first,Earlier]]\n[[second,Selected]]", Some("Selected"))]
#[case::named("[id=second,reftext='Selected']", Some("Selected"))]
#[case::named_first("[id=first,reftext='Earlier']\n[[second,Selected]]", Some("Selected"))]
#[case::named_last("[[first,Earlier]]\n[id=second,reftext='Selected']", Some("Selected"))]
#[case::inherit_anchor("[[first,Selected]]\n[[second]]", Some("Selected"))]
#[case::inherit_named("[id=first,reftext='Selected']\n[[second]]", Some("Selected"))]
#[case::label_before("[reftext='Selected']\n[[second]]", Some("Selected"))]
#[case::label_after("[[second]]\n[reftext='Selected']", Some("Selected"))]
#[case::empty_label("[[second,Earlier]]\n[reftext='']", Some(""))]
#[case::no_label("[[first]]\n[[second]]", None)]
fn repair_keeps_thematic_break_ids_and_labels(
    #[case] metadata: &str,
    #[case] expected: Option<&str>,
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let source = format!("{metadata}\n'''\n");
    let parsed = parse(&source, &options(mode)?)?;
    let before = serde_json::to_value(parsed.document())?;
    let mut prepared = Document::from(parsed.document());
    prepared.repair_catalogs()?;
    assert_thematic_break_catalog(DocumentRef::from(&prepared), expected)?;
    assert_eq!(serde_json::to_value(DocumentRef::from(&prepared))?, before);
    Ok(())
}

#[test]
fn prepared_selection_does_not_invent_registration_or_source_locations() -> Result<(), Error> {
    let mut rule = ThematicBreak::new(Location::default());
    *rule.anchors_mut() = vec![
        Anchor::new("first", Location::default()),
        Anchor::new("second", Location::default()).with_reftext(Some(Content::new(vec![
            InlineNode::Plain(Plain::new("Selected", Location::default())),
        ]))),
    ];
    let mut document = Document::default();
    document
        .blocks
        .editable_nodes_mut()
        .push(Block::ThematicBreak(rule));
    let read = DocumentRef::from(&document);
    assert_eq!(
        read.blocks()
            .next()
            .and_then(|block| block.metadata().id())
            .ok_or("prepared ID")?
            .as_str(),
        "second"
    );
    assert!(read.references().is_empty());
    document.repair_catalogs()?;
    let read = DocumentRef::from(&document);
    assert_thematic_break_catalog(read, Some("Selected"))?;
    #[cfg(feature = "asg")]
    {
        let value = crate::asg::export_document_with_profile(read, crate::asg::Profile::Acdc)?;
        assert!(value.pointer("/blocks/0/id_location").is_none());
        assert!(value.pointer("/blocks/0/anchors/0/location").is_none());
    }
    Ok(())
}

#[test]
fn repair_keeps_the_document_reftext_on_both_header_targets() -> Result<(), Error> {
    for mode in MODES {
        for (attributes, expected) in [
            ("", Some("Header label")),
            (":reftext: *Document* label", Some("Document label")),
            (":reftext:", None),
            (":reftext!:", None),
        ] {
            let source = format!(
                "[[guide,Header label]]\n= Main: Subtitle\n{attributes}\n\n<<guide>>; xref:#[].\n"
            );
            let parsed = parse(&source, &options(mode)?)?;
            let mut document = Document::from(parsed.document());
            document.repair_catalogs()?;
            for target in ["guide", ""] {
                assert_eq!(
                    label(DocumentRef::from(&document), target)?.as_deref(),
                    expected,
                    "{mode:?} {attributes:?} {target}"
                );
            }
        }
    }
    Ok(())
}

#[rstest::rstest]
fn repair_keeps_the_prepared_document_label_content(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    #[values("[[guide,*Header* label]]", "[#guide,reftext='*Header* label']")] metadata: &str,
    #[values("<<guide>>.", "xref:#[].", "<<guide>> and xref:#[].")] body: &str,
) -> Result<(), Error> {
    let source = format!("{metadata}\n= Main: Subtitle\n:reftext: *Document* label\n\n{body}\n");
    let parsed = parse(&source, &options(mode)?)?;
    let before = serde_json::to_value(parsed.document())?;
    let prepared = Content::from(
        parsed
            .document()
            .references()
            .get("guide")
            .ok_or("header target")?
            .xreflabel()
            .ok_or("document label")?,
    );
    let mut document = Document::from(parsed.document());
    document.repair_catalogs()?;
    let repaired = DocumentRef::from(&document);
    assert_eq!(
        repaired
            .references()
            .get("guide")
            .ok_or("repaired target")?
            .xreflabel(),
        Some(ContentRef::from(&prepared))
    );
    assert_eq!(serde_json::to_value(repaired)?, before);
    Ok(())
}

#[rstest::rstest]
fn repair_keeps_the_document_label_beside_a_shared_header_label(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let parsed = parse(
        "[[guide,Header label]]\n= Main\n:reftext: Document label\n\n[[other,Header label]]\nOther.\n\n<<Document label>> and <<Header label>>.\n",
        &options(mode)?,
    )?;
    let mut document = Document::from(parsed.document());
    document.repair_catalogs()?;
    assert_eq!(
        label(DocumentRef::from(&document), "guide")?.as_deref(),
        Some("Document label")
    );
    Ok(())
}

#[rstest::rstest]
fn body_reftext_context_survives_repair(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let source = "[[guide,Anchor label]]\n= Main: Subtitle\n:word: Header\n:reftext: {word} label\n\n<<guide>> xref:#[]\n\n:word: Body\n:reftext: *{word}* label\n:word: Later\n\n<<guide>> xref:#[] <<guide,Explicit>>\n\n:reftext:\n\n<<guide>>\n\n:reftext!:\n\n<<guide>>\n";
    let parsed = parse(source, &options(mode)?)?;
    let expected = vec![
        None,
        None,
        Some("Body label".to_owned()),
        Some("Body label".to_owned()),
        None,
        Some(String::new()),
        Some(String::new()),
    ];
    assert_eq!(reftext_contexts(parsed.document()), expected);
    let before = serde_json::to_value(parsed.document())?;
    let mut owned = Document::from(parsed.document());
    owned.repair_catalogs()?;
    assert_eq!(reftext_contexts(DocumentRef::from(&owned)), expected);
    assert_eq!(serde_json::to_value(DocumentRef::from(&owned))?, before);
    Ok(())
}

#[rstest::rstest]
fn prepared_reordering_does_not_replay_document_attributes(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let source = "[[guide]]\n= Main\n:reftext: Header\n\nBefore <<guide>>.\n\n:reftext: Body\n\nAfter <<guide>>.\n\n:reftext: Unused\n";
    let parsed = parse(source, &options(mode)?)?;
    let mut owned = Document::from(parsed.document());
    owned.blocks.editable_nodes_mut().reverse();
    owned.attributes = DocumentAttributes::default();
    owned.repair_catalogs()?;
    let read = DocumentRef::from(&owned);
    assert_eq!(reftext_contexts(read), [Some("Body".to_owned()), None]);
    assert_eq!(label(read, "guide")?.as_deref(), Some("Header"));
    Ok(())
}

#[test]
fn registered_captions_keep_their_snapshot_until_repair() -> Result<(), Error> {
    let parsed = parse(
        "= Doc\n\n[#figure]\n.Figure title\nimage::figure.svg[]\n",
        &Options::default(),
    )?;
    let mut document = Document::from(parsed.document());
    let image = document
        .blocks
        .editable_nodes_mut()
        .iter_mut()
        .find_map(|block| {
            if let Block::Image(image) = block {
                Some(image)
            } else {
                None
            }
        })
        .ok_or("image")?;
    let mut metadata = image.take_metadata();
    metadata.caption = Some(Caption::Custom("Changed tree".into()));
    image.set_metadata(metadata)?;
    assert!(
        matches!(DocumentRef::from(&document).references().get("figure").ok_or("figure")?.caption(), Some(CaptionRef::Numbered { number: Some(number), .. }) if number.get() == 1)
    );
    document.repair_catalogs()?;
    assert_eq!(
        DocumentRef::from(&document)
            .references()
            .get("figure")
            .ok_or("figure")?
            .caption(),
        Some(CaptionRef::Custom("Changed tree"))
    );
    Ok(())
}

#[rstest::rstest]
fn shared_description_list_definitions_keep_one_catalog_and_repair_atomically(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    use crate::{DescriptionList, DescriptionListItem, Section, ast::BlockKind};
    let parsed = parse(
        "[[first]]first::\n[[second]]second:: Shared footnote:shared[One note] and ((one index term)).\n+\nAttached footnote:shared[].\n",
        &options(mode)?,
    )?;
    let BlockKind::DescriptionList(list) = parsed.document().blocks().next().ok_or("list")?.kind()
    else {
        return Err("description list".into());
    };
    let group = list.items().next().ok_or("group")?;
    let mut item = DescriptionListItem::new(
        group.terms().map(|term| term.node.clone()).collect(),
        group.location().into(),
    );
    item.set_definition(group.definition().map(|definition| definition.node.clone()));
    let list = DescriptionList::new(vec![item], list.location().into());
    let mut document = Document::from(parsed.document());
    *document.blocks.editable_nodes_mut() = vec![Block::DescriptionList(list.clone())];
    document.repair_catalogs()?;
    let read = DocumentRef::from(&document);
    assert_eq!(read.footnotes().count(), 1);
    assert!(read.references().contains("first"));
    assert!(read.references().contains("second"));
    assert_eq!(
        read.content_occurrences()
            .flat_map(|field| field.content().inlines())
            .filter(|inline| matches!(inline.kind(), InlineKind::IndexTerm(_)))
            .count(),
        1
    );
    let mut groups = list.items().to_vec();
    let item = groups.first_mut().ok_or("group")?;
    let mut definition = item.take_definition().ok_or("definition")?;
    definition
        .blocks_mut()
        .push(Block::Section(Box::new(Section::new(
            Content::default(),
            1,
            Vec::new(),
            Location::default(),
        ))));
    item.set_definition(Some(definition));
    let mut broken = list;
    *broken.items_mut() = groups;
    *document.blocks.editable_nodes_mut() = vec![Block::DescriptionList(broken)];
    let before = serde_json::to_value(DocumentRef::from(&document))?;
    assert!(matches!(
        document.repair_catalogs(),
        Err(RebuildError::UnassignedSectionId { .. })
    ));
    assert_eq!(serde_json::to_value(DocumentRef::from(&document))?, before);
    Ok(())
}
