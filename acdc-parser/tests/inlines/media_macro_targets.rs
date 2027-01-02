use acdc_parser::{
    CompatibilityMode, Options,
    ast::{BlockKind, BlockRef, ContentRef, InlineKind, SourceKind, SourceRef},
    parse, parse_inline,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn unexpected(message: &str, actual: impl std::fmt::Debug) -> Box<dyn std::error::Error> {
    std::io::Error::other(format!("{message}, got {actual:?}")).into()
}

fn inline_image_sources(content: ContentRef<'_>) -> impl Iterator<Item = SourceRef<'_>> {
    content.inlines().filter_map(|node| {
        let InlineKind::Image(image) = node.kind() else {
            return None;
        };
        Some(image.source())
    })
}

#[test]
fn block_media_macros_accept_spaced_local_targets() -> TestResult {
    let parsed = parse(
        ":asset: attribute file.png\n\nimage::block image.png[]\n\nimage::{asset}[]\n\naudio::audio clip.mp3[]\n\nvideo::video clip.mp4[]\n",
        &Options::default(),
    )?;
    let [
        BlockKind::Image(image),
        BlockKind::Image(attribute_image),
        BlockKind::Audio(audio),
        BlockKind::Video(video),
    ] = &*parsed
        .document()
        .blocks()
        .map(BlockRef::kind)
        .collect::<Vec<_>>()
    else {
        return Err(unexpected(
            "expected two images, one audio block, and one video block",
            parsed.document().blocks().collect::<Vec<_>>(),
        ));
    };

    assert_eq!(image.source().to_string(), "block image.png");
    assert_eq!(attribute_image.source().to_string(), "attribute file.png");
    assert_eq!(audio.source().to_string(), "audio clip.mp3");
    assert_eq!(video.source().to_string(), "video clip.mp4");

    Ok(())
}

#[test]
fn inline_images_accept_spaced_encoded_and_attribute_expanded_targets() -> TestResult {
    let parsed = parse(
        ":asset: attribute file.png\n\nInline image:inline image.png[], image:already%20encoded.png[], image:https://example.com/remote image.png[], image:D:/media/photo.png[], and image:{asset}[].\n",
        &Options::default(),
    )?;
    let [BlockKind::Paragraph(paragraph)] = &*parsed
        .document()
        .blocks()
        .map(BlockRef::kind)
        .collect::<Vec<_>>()
    else {
        return Err(unexpected(
            "expected one paragraph",
            parsed.document().blocks().collect::<Vec<_>>(),
        ));
    };
    let sources = inline_image_sources(paragraph.content())
        .map(|source| source.to_string())
        .collect::<Vec<_>>();

    assert_eq!(
        sources,
        [
            "inline image.png",
            "already%20encoded.png",
            "https://example.com/remote image.png",
            "D:/media/photo.png",
            "attribute file.png"
        ]
    );
    Ok(())
}

#[rstest::rstest]
fn spaced_image_urls_accept_an_expanded_scheme(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> TestResult {
    let options = Options::builder().with_compatibility_mode(mode).build()?;
    let parsed = parse(
        ":host: pass:q[https://docs.org]\n:scheme: pass:q[https]\n\nSee image:{host}/one two.png[] and image:{scheme}://docs.org/three four.png[] and link:page[Go].",
        &options,
    )?;
    let Some(BlockKind::Paragraph(paragraph)) =
        parsed.document().blocks().next().map(BlockRef::kind)
    else {
        return Err(unexpected(
            "expected a paragraph",
            parsed.document().blocks().next(),
        ));
    };
    let sources = inline_image_sources(paragraph.content())
        .map(|source| source.to_string())
        .collect::<Vec<_>>();
    assert_eq!(
        sources,
        [
            "https://docs.org/one two.png",
            "https://docs.org/three four.png"
        ]
    );
    assert!(
        paragraph
            .content()
            .inlines()
            .any(|node| matches!(node.kind(), InlineKind::Link(_)))
    );
    Ok(())
}

#[test]
fn media_macros_accept_encoded_paths_and_spaced_urls() -> TestResult {
    let parsed = parse(
        "image::already%20encoded.png[]\n\nimage::https://example.com/remote image.png[]\n",
        &Options::default(),
    )?;
    let [BlockKind::Image(encoded), BlockKind::Image(remote)] = &*parsed
        .document()
        .blocks()
        .map(BlockRef::kind)
        .collect::<Vec<_>>()
    else {
        return Err(unexpected(
            "expected encoded-path and remote image blocks",
            parsed.document().blocks().collect::<Vec<_>>(),
        ));
    };

    assert_eq!(encoded.source().to_string(), "already%20encoded.png");
    assert_eq!(
        remote.source().to_string(),
        "https://example.com/remote image.png"
    );
    Ok(())
}

#[rstest::rstest]
#[case("data:image/png;base64,aa+//A==")]
#[case("data:image/png;base64,++ab++cd")]
#[case("data:image/svg+xml;charset=utf-8,%3Csvg%20viewBox%3D%220,0,1,1%22%2F%3E")]
#[case("DaTa:image/png;base64,QUJD")]
fn image_data_uris_preserve_the_target(
    #[case] target: &str,
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> TestResult {
    let input = format!("Dot image:{target}[dot,12,34] here.\n\nimage::{target}[dot,12,34]\n");
    let parsed = parse(
        &input,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let mut blocks = parsed.document().blocks();
    let Some(BlockKind::Paragraph(paragraph)) = blocks.next().map(BlockRef::kind) else {
        return Err("expected paragraph".into());
    };
    let inline = inline_image_sources(paragraph.content())
        .next()
        .ok_or("expected inline image")?;
    let Some(BlockKind::Image(block)) = blocks.next().map(BlockRef::kind) else {
        return Err("expected block image".into());
    };
    for source in [inline, block.source()] {
        assert_eq!(source.kind(), SourceKind::Url(target));
        assert_eq!(source.file_name(), None);
    }
    assert!(parsed.warnings().is_empty(), "{:?}", parsed.warnings());
    Ok(())
}

#[test]
fn data_uris_allow_image_attributes_and_escapes() -> TestResult {
    let parsed = parse(
        ":bytes: ++ab++cd\n:src: data:image/png;base64,++ab++cd\n:mime: image/png\n\n\
         image::{src}[A]\n\nimage::data:image/png;base64,{bytes}[B]\n\n\
         image:{src}[C] and image:data:image/png;base64,{bytes}[D] and image:data:{mime};base64,++ab++cd[E].\n\n\
         \\image:data:image/png;base64,AA+/[literal] and data:image/png;base64,AA+/\n",
        &Options::default(),
    )?;
    let mut blocks = parsed.document().blocks().map(BlockRef::kind);
    let expected = SourceKind::Url("data:image/png;base64,++ab++cd");
    for _ in 0..2 {
        let Some(BlockKind::Image(image)) = blocks.next() else {
            return Err("expected block image".into());
        };
        assert_eq!(image.source().kind(), expected);
    }
    let Some(BlockKind::Paragraph(paragraph)) = blocks.next() else {
        return Err("expected paragraph".into());
    };
    let sources = inline_image_sources(paragraph.content())
        .map(SourceRef::kind)
        .collect::<Vec<_>>();
    assert_eq!(sources, [expected, expected, expected]);
    let Some(BlockKind::Paragraph(literal)) = blocks.next() else {
        return Err("expected literal text".into());
    };
    assert!(
        literal
            .content()
            .inlines()
            .all(|node| matches!(node.kind(), InlineKind::Plain(_)))
    );
    Ok(())
}

#[test]
fn media_macro_targets_reject_edge_whitespace() -> TestResult {
    let parsed = parse(
        "image:: leading.png[]\n\naudio:: leading.mp3[]\n\nvideo:: leading.mp4[]\n\nimage::trailing.png []\n",
        &Options::default(),
    )?;
    assert!(parsed.document().blocks().all(|block| !matches!(
        block.kind(),
        BlockKind::Image(_) | BlockKind::Audio(_) | BlockKind::Video(_)
    )));

    for input in [
        "image: leading.png[]",
        "image:trailing.png []",
        "image:data:image/png;base64,AA+/ []",
    ] {
        let parsed = parse_inline(input, &Options::default())?;
        assert!(
            parsed
                .content()
                .inlines()
                .all(|inline| !matches!(inline.kind(), InlineKind::Image(_)))
        );
    }

    Ok(())
}
