use crate::{
    Block, CompatibilityMode, Content, Image, Location, Options, Paragraph, Source, TitleSlot,
    ast::{
        AttributeValueRef, AttributesRef, BlockKind, BlockRef, ContentRef, ImageRef, ParagraphRef,
    },
    parse,
};

type Error = Box<dyn std::error::Error>;

fn assert_inventory(attributes: AttributesRef<'_>) {
    let entries = attributes.iter().collect::<Vec<_>>();
    for (index, (name, value)) in entries.iter().enumerate() {
        assert!(attributes.contains(name));
        assert_eq!(attributes.get(name), Some(*value), "{name}");
        assert!(
            !entries
                .iter()
                .take(index)
                .any(|(previous, _)| previous == name)
        );
        assert!(!matches!(*name, "roles" | "options"));
    }
    assert_eq!(attributes.is_empty(), entries.is_empty());
    for (alias, canonical) in [("roles", "role"), ("options", "opts")] {
        assert_eq!(attributes.get(alias), attributes.get(canonical));
        assert_eq!(attributes.contains(alias), attributes.contains(canonical));
    }
    assert_eq!(attributes.get("missing"), None);
    assert!(!attributes.contains("missing"));
}

#[rstest::rstest]
fn parser_tokens_and_identity_follow_existing_mode_semantics(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let parsed = parse(
        "[[anchor]]\n[role=first,opts=first]\n[role=second,options=second]\n.Title footnote:[Title note.]\nParagraph.\n\n\
         [#image,role=first,opts=first]\nimage::bird.png[Bird,role=second,opts=second]\n",
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let before = serde_json::to_value(parsed.document_storage())?;
    let warnings = format!("{:?}", parsed.warnings());
    let footnotes = parsed.document_storage().footnotes.len();
    let references = parsed.document_storage().references.len();
    assert_eq!(footnotes, 1);
    assert!(references > 0);
    let mut blocks = parsed.document().blocks();
    let Some(BlockKind::Paragraph(paragraph)) = blocks.next().map(BlockRef::kind) else {
        return Err("missing paragraph".into());
    };
    let Some(Block::Paragraph(owner)) = parsed.document_storage().blocks.editable_nodes().first()
    else {
        return Err("missing paragraph owner".into());
    };
    assert_eq!(
        paragraph.metadata().roles().iter().collect::<Vec<_>>(),
        owner.metadata.roles.as_slice()
    );
    assert_eq!(
        paragraph.metadata().options().iter().collect::<Vec<_>>(),
        owner.metadata.options.as_slice()
    );
    assert_eq!(
        paragraph.metadata().attributes().get("id"),
        Some(AttributeValueRef::Text("anchor"))
    );
    assert_eq!(
        paragraph.metadata().attributes().get("style"),
        paragraph.metadata().style().map(AttributeValueRef::Text)
    );
    assert_inventory(paragraph.metadata().attributes());
    let Some(BlockKind::Image(image)) = blocks.next().map(BlockRef::kind) else {
        return Err("missing image".into());
    };
    let Some(Block::Image(owner)) = parsed.document_storage().blocks.editable_nodes().get(1) else {
        return Err("missing image owner".into());
    };
    assert_eq!(
        image.metadata().roles().iter().collect::<Vec<_>>(),
        owner.metadata.roles.as_slice()
    );
    assert_eq!(
        image.metadata().options().iter().collect::<Vec<_>>(),
        owner.metadata.options.as_slice()
    );
    assert_inventory(image.metadata().attributes());
    assert_eq!(serde_json::to_value(parsed.document_storage())?, before);
    assert_eq!(format!("{:?}", parsed.warnings()), warnings);
    assert_eq!(parsed.document_storage().footnotes.len(), footnotes);
    assert_eq!(parsed.document_storage().references.len(), references);
    Ok(())
}

#[test]
fn dedicated_presence_suppresses_stale_map_entries() {
    let mut paragraph = Paragraph::new(Vec::new(), Location::default());
    for name in ["title", "id", "role", "roles", "opts", "options", "style"] {
        paragraph
            .metadata
            .attributes
            .set(name.into(), "stale".into());
    }
    let empty = ParagraphRef::from(&paragraph);
    assert_inventory(empty.metadata().attributes());
    assert!(empty.metadata().attributes().is_empty());
    assert!(empty.metadata().id().is_none());
    assert!(empty.metadata().roles().is_empty());
    assert!(empty.metadata().options().is_empty());
    assert_eq!(empty.metadata().style(), None);

    paragraph.title = TitleSlot::new(Vec::new());
    paragraph.metadata.roles = vec!["one", "one", "two"].into();
    paragraph.metadata.options = vec!["first", "second"].into();
    paragraph.metadata.replace_style("");
    let node = ParagraphRef::from(&paragraph);
    assert_inventory(node.metadata().attributes());
    assert_content(
        node.metadata().attributes(),
        "title",
        node.metadata().title(),
    );
    assert!(node.metadata().title().is_some_and(ContentRef::is_empty));
    assert_eq!(
        node.metadata().attributes().get("style"),
        Some(AttributeValueRef::Text(""))
    );
    assert_eq!(
        node.metadata().roles().iter().collect::<Vec<_>>(),
        ["one", "one", "two"]
    );
    assert!(node.metadata().roles().contains("one"));
    assert!(!node.metadata().roles().contains("missing"));
    assert_eq!(
        node.metadata().attributes().get("role"),
        Some(AttributeValueRef::Tokens(node.metadata().roles()))
    );
    assert_eq!(
        node.metadata().attributes().get("opts"),
        Some(AttributeValueRef::Tokens(node.metadata().options()))
    );
    assert_eq!(node.metadata().attributes().iter().count(), 4);
}

fn assert_content(attributes: AttributesRef<'_>, name: &str, content: Option<ContentRef<'_>>) {
    assert_eq!(
        attributes.get(name),
        content.map(AttributeValueRef::Content)
    );
    assert_eq!(attributes.contains(name), content.is_some());
}

#[test]
fn block_image_fields_keep_absent_empty_and_contextual_names_distinct() {
    let mut block = Image::new(Source::name("bird"), Location::default());
    block.metadata.attributes.set("alt".into(), "stale".into());
    assert!(ImageRef::from(&block).metadata().attributes().is_empty());
    block.alt = Some(Content::default());
    block.title = TitleSlot::new(Vec::new());
    let image = ImageRef::from(&block);
    assert_inventory(image.metadata().attributes());
    assert_content(image.metadata().attributes(), "alt", image.alt());
    assert_content(
        image.metadata().attributes(),
        "title",
        image.metadata().title(),
    );
    assert_eq!(image.metadata().attributes().iter().count(), 2);
}

#[test]
fn block_audio_title_content_suppresses_stale_scalar_metadata() -> Result<(), Error> {
    let mut audio = crate::Audio::new(
        Source::Url(crate::model::SourceUrl::new(
            "https://EXAMPLE.org:443/music",
        )?),
        Location::default(),
    );
    audio.title = TitleSlot::new(Vec::new());
    audio
        .metadata
        .attributes
        .set("title".into(), "stale title".into());
    let read = crate::ast::AudioRef::from(&audio);
    assert!(read.metadata().title().is_some_and(ContentRef::is_empty));
    assert_content(
        read.metadata().attributes(),
        "title",
        read.metadata().title(),
    );
    Ok(())
}

#[test]
fn delimited_quote_content_suppresses_stale_scalar_attribution() -> Result<(), Error> {
    use crate::{
        AttributeValue,
        model::{Delimited, Quote},
    };

    for (author, citation) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut block = Delimited::new(Vec::new(), "____", Location::default());
        block.metadata.attribution = author.then(Content::default);
        block.metadata.citetitle = citation.then(Content::default);
        block
            .metadata
            .attributes
            .set("attribution".into(), AttributeValue::from("SHADOW AUTHOR"));
        block
            .metadata
            .attributes
            .set("citetitle".into(), AttributeValue::from("SHADOW BOOK"));
        block.metadata.roles = vec!["", "one", "one"].into();
        let block = Block::DelimitedQuote(Quote(block));
        let BlockKind::DelimitedQuote(quote) = BlockRef::from(&block).kind() else {
            return Err("quote".into());
        };
        assert_eq!(quote.attribution().is_some(), author);
        assert_eq!(quote.citetitle().is_some(), citation);
        assert_eq!(
            quote.metadata().roles().iter().collect::<Vec<_>>(),
            ["", "one", "one"]
        );
        assert_content(
            quote.metadata().attributes(),
            "attribution",
            quote.attribution(),
        );
        assert_content(
            quote.metadata().attributes(),
            "citetitle",
            quote.citetitle(),
        );
        assert_inventory(quote.metadata().attributes());
    }
    Ok(())
}

#[test]
fn url_targets_keep_authored_text_and_canonical_path_segments() -> Result<(), Error> {
    use crate::model::SourceUrl;
    for (text, name) in [
        (
            "https://EXAMPLE.org:443/a/../song.mp3?path=/x#part",
            Some("song.mp3"),
        ),
        ("https://example.org/café", Some("caf%C3%A9")),
        ("https://example.org/media/", None),
        ("https://example.org", None),
        ("mailto:person@example.org", None),
    ] {
        let url = SourceUrl::new(text)?;
        assert_eq!(url.as_str(), text);
        assert_eq!(Source::Url(url).file_name(), name);
    }
    assert_eq!(
        SourceUrl::new("https://EXAMPLE.org:443")?,
        SourceUrl::new("https://example.org/")?
    );
    Ok(())
}
