use acdc_parser::{
    Options,
    ast::{BlockKind, BlockRef, InlineKind},
    parse, parse_inline,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn unexpected(message: &str, actual: impl std::fmt::Debug) -> Box<dyn std::error::Error> {
    std::io::Error::other(format!("{message}, got {actual:?}")).into()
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
        ":asset: attribute file.png\n\nInline image:inline image.png[], image:already%20encoded.png[], image:https://example.com/remote image.png[], and image:{asset}[].\n",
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
    let sources = paragraph
        .content()
        .inlines()
        .filter_map(|inline| {
            let InlineKind::Image(image) = inline.kind() else {
                return None;
            };
            Some(image.source().to_string())
        })
        .collect::<Vec<_>>();

    assert_eq!(
        sources,
        [
            "inline image.png",
            "already%20encoded.png",
            "https://example.com/remote image.png",
            "attribute file.png"
        ]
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

    for input in ["image: leading.png[]", "image:trailing.png []"] {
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

/// Asciidoctor's `BlockMediaMacroRx` target is `(\S|\S.*?\S)`: any characters,
/// including tabs, between a non-whitespace first and last character.
#[rstest::rstest]
#[case::parentheses("image::photo (1).png[]\n", "photo (1).png")]
#[case::tab("image::my\tfile.png[]\n", "my\tfile.png")]
#[case::plus("image::a+b.png[]\n", "a+b.png")]
#[case::tilde("image::x~2.png[]\n", "x~2.png")]
#[case::comma("image::x,y.png[]\n", "x,y.png")]
#[case::ampersand("image::a&b.png[]\n", "a&b.png")]
#[case::hash("image::a#b.png[]\n", "a#b.png")]
#[case::audio_parentheses("audio::song (1).mp3[]\n", "song (1).mp3")]
#[case::audio_tab("audio::my\tsong.mp3[]\n", "my\tsong.mp3")]
#[case::drive_letter("image::C:/img/x.png[]\n", "C:/img/x.png")]
#[case::url_quote(
    "image::https://example.com/a\"b.png[]\n",
    "https://example.com/a\"b.png"
)]
#[case::url_attribute(
    ":host: example.com\n\nimage::https://{host}/x (1).png[]\n",
    "https://example.com/x (1).png"
)]
#[case::attribute_parentheses(":name: photo\n\nimage::{name} (1).png[]\n", "photo (1).png")]
// Asciidoctor expands only attribute references in block media targets.
#[case::plus_pairs("image::a++b++.png[]\n", "a++b++.png")]
fn block_image_and_audio_macros_accept_asciidoctor_targets(
    #[case] input: &str,
    #[case] target: &str,
) -> TestResult {
    let parsed = parse(input, &Options::default())?;
    let sources = parsed
        .document()
        .blocks()
        .filter_map(|block| {
            if let BlockKind::Image(image) = block.kind() {
                return Some(image.source().to_string());
            }
            if let BlockKind::Audio(audio) = block.kind() {
                return Some(audio.source().to_string());
            }
            None
        })
        .collect::<Vec<_>>();
    assert_eq!(
        sources,
        [target],
        "{:?}",
        parsed.document().blocks().collect::<Vec<_>>()
    );
    Ok(())
}

fn inline_media_targets(input: &str) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let parsed = parse_inline(input, &Options::default())?;
    Ok(parsed
        .content()
        .inlines()
        .filter_map(|inline| {
            if let InlineKind::Image(image) = inline.kind() {
                return Some(image.source().to_string());
            }
            if let InlineKind::Icon(icon) = inline.kind() {
                return Some(icon.target().to_string());
            }
            None
        })
        .collect())
}

/// Asciidoctor's `InlineImageMacroRx` target, shared by `image:` and `icon:`,
/// is `[^:\s\[](?:[^\n\[]*[^\s\[])?`.
#[rstest::rstest]
#[case::parentheses("image:photo (1).png[]", "photo (1).png")]
#[case::tab("image:my\tfile.png[]", "my\tfile.png")]
#[case::plus("image:a+b.png[]", "a+b.png")]
#[case::tilde("image:x~2.png[]", "x~2.png")]
#[case::comma("image:x,y.png[]", "x,y.png")]
#[case::ampersand("image:a&b.png[]", "a&b.png")]
#[case::hash("image:a#b.png[]", "a#b.png")]
#[case::drive_letter("image:C:/img/x.png[]", "C:/img/x.png")]
#[case::url_quote("image:https://example.com/a\"b.png[]", "https://example.com/a\"b.png")]
#[case::icon_parentheses("icon:heart (1)[]", "heart (1)")]
#[case::icon_plus("icon:a+b[]", "a+b")]
#[case::icon_space("icon:my icon[]", "my icon")]
#[case::icon_comma("icon:x,y[]", "x,y")]
// A `+` after the macro colon does not open a passthrough.
#[case::plus_pair("image:+x.png+[]", "+x.png+")]
#[case::icon_plus_pair("icon:+heart+[]", "+heart+")]
// The unconstrained passthrough belongs to the surrounding text.
#[case::double_plus_pair("image:a++b++.png[]", "ab.png")]
fn inline_image_and_icon_macros_accept_asciidoctor_targets(
    #[case] input: &str,
    #[case] target: &str,
) -> TestResult {
    assert_eq!(inline_media_targets(&format!("α {input} ω"))?, [target]);
    Ok(())
}

/// Like Asciidoctor, an inline media target runs to the first `[` on its line.
#[test]
fn inline_media_target_runs_to_the_first_bracket_on_its_line() -> TestResult {
    assert_eq!(
        inline_media_targets("See image:a.png and image:b.png[] here.")?,
        ["a.png and image:b.png"]
    );
    Ok(())
}

#[test]
fn escaped_inline_image_with_asciidoctor_target_stays_text() -> TestResult {
    let parsed = parse_inline("α \\image:photo (1).png[] ω", &Options::default())?;
    let mut text = String::new();
    for inline in parsed.content().inlines() {
        let InlineKind::Plain(plain) = inline.kind() else {
            return Err(unexpected("expected plain text", inline));
        };
        text.push_str(plain.text());
    }
    assert_eq!(text, "α image:photo (1).png[] ω");
    Ok(())
}

#[derive(Debug, Clone, Copy)]
enum Form {
    Paragraph,
    DescriptionList,
}

/// A looser target must not turn text that Asciidoctor rejects into media.
#[rstest::rstest]
#[case::image_without_target("image::\n", Form::DescriptionList)]
#[case::image_empty_target("image::[]\n", Form::Paragraph)]
#[case::audio_without_target("audio::\n", Form::DescriptionList)]
#[case::audio_empty_target("audio::[]\n", Form::Paragraph)]
#[case::image_tab_before_attributes("image::x.png\t[]\n", Form::Paragraph)]
#[case::audio_space_before_attributes("audio::song (1).mp3 []\n", Form::Paragraph)]
#[case::text_after_attributes("image::photo (1).png[] trailing\n", Form::Paragraph)]
#[case::unclosed_attributes("image::photo (1).png[alt\n", Form::Paragraph)]
#[case::escaped("\\image::photo (1).png[]\n", Form::Paragraph)]
#[case::target_across_lines("image::photo\n(1).png[]\n", Form::Paragraph)]
fn block_media_macros_keep_targets_asciidoctor_rejects_as_text(
    #[case] input: &str,
    #[case] form: Form,
) -> TestResult {
    let parsed = parse(input, &Options::default())?;
    let blocks = parsed
        .document()
        .blocks()
        .map(BlockRef::kind)
        .collect::<Vec<_>>();
    let matches_form = match form {
        Form::Paragraph => matches!(blocks.as_slice(), [BlockKind::Paragraph(_)]),
        Form::DescriptionList => matches!(blocks.as_slice(), [BlockKind::DescriptionList(_)]),
    };
    assert!(matches_form, "expected {form:?}, got {blocks:?}");
    Ok(())
}

/// Asciidoctor reads a tab after `::` as a description list separator, while acdc
/// keeps the line as a paragraph. Neither reads it as media.
#[rstest::rstest]
#[case::image("image::\tx.png[]\n")]
#[case::audio("audio::\tx.mp3[]\n")]
fn block_media_macros_reject_a_leading_tab(#[case] input: &str) -> TestResult {
    let parsed = parse(input, &Options::default())?;
    assert!(parsed.document().blocks().all(|block| !matches!(
        block.kind(),
        BlockKind::Image(_) | BlockKind::Audio(_) | BlockKind::Video(_)
    )));
    Ok(())
}

#[rstest::rstest]
#[case::image_block_form("image::photo (1).png[]")]
#[case::icon_block_form("icon::heart (1)[]")]
#[case::image_leading_tab("image:\tphoto.png[]")]
#[case::image_tab_before_attributes("image:photo (1).png\t[]")]
#[case::icon_leading_space("icon: heart[]")]
#[case::icon_space_before_attributes("icon:heart (1) []")]
#[case::without_attributes("image:photo (1).png and more")]
#[case::target_across_lines("image:photo\n(1).png[]")]
fn inline_media_macros_keep_targets_asciidoctor_rejects_as_text(#[case] input: &str) -> TestResult {
    assert_eq!(
        inline_media_targets(&format!("α {input} ω"))?,
        Vec::<String>::new()
    );
    Ok(())
}
