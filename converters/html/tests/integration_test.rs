use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    error::Error as StdError,
    fs::read_to_string,
    path::{Path, PathBuf},
};

use acdc_converters_core::{
    Converter as _, Diagnostics, GeneratorMetadata, Options as ConverterOptions, WarningSource,
};
use acdc_converters_dev::{
    fixtures::{
        parse_fixture, parse_fixture_in_mode, parse_fixture_streamed, parse_fixture_with_options,
    },
    output::remove_lines_trailing_whitespace,
};
use acdc_converters_html::{Converter, HtmlVariant, RenderOptions};
use acdc_parser::{
    AttributeValue, CompatibilityMode, Options as ParserOptions, SafeMode, parse, parse_file,
};

mod support;

type Error = Box<dyn StdError>;

#[test]
fn quoted_header_values_stay_inside_html_attributes() -> Result<(), Error> {
    let source = "= Header\n:author: \"Jane Doe\"\n:email: \"jane@example.org\"\n\nBody.\n";
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let parsed = parse(
            source,
            &ParserOptions::builder()
                .with_compatibility_mode(mode)
                .build()?,
        )?;
        for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
            let converter = Converter::new_with_variant(
                ConverterOptions::default(),
                ParserOptions::builder().with_compatibility_mode(mode),
                variant,
            )?;
            let mut output = Vec::new();
            let mut warnings = Vec::new();
            let warning_source = WarningSource::new("html");
            converter.convert_to_writer(
                parsed.document(),
                &mut output,
                &RenderOptions::default(),
                &mut Diagnostics::new(&warning_source, &mut warnings),
            )?;
            let output = String::from_utf8(output)?;
            for expected in [
                "<meta name=\"author\" content=\"&quot;Jane Doe&quot;\">",
                "href=\"mailto:&quot;jane@example.org&quot;\"",
                "class=\"author\">&quot;Jane Doe&quot;</span>",
            ] {
                assert!(output.contains(expected), "missing {expected}: {output}");
            }
            assert!(warnings.is_empty(), "{warnings:?}");
        }
    }
    Ok(())
}

#[test]
fn image_text_preserves_curved_quotation_punctuation() -> Result<(), Error> {
    let source = include_str!("fixtures/source/html/embedded/resolved_curved_quotes.adoc");
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let parsed = parse(
            source,
            &ParserOptions::builder()
                .with_compatibility_mode(mode)
                .build()?,
        )?;
        for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
            let converter = Converter::new_with_variant(
                ConverterOptions::default(),
                ParserOptions::builder().with_compatibility_mode(mode),
                variant,
            )?;
            let mut output = Vec::new();
            let mut warnings = Vec::new();
            let warning_source = WarningSource::new("html");
            converter.convert_to_writer(
                parsed.document(),
                &mut output,
                &RenderOptions::default(),
                &mut Diagnostics::new(&warning_source, &mut warnings),
            )?;
            let output = String::from_utf8(output)?;
            for expected in [
                r#"alt="“alt”""#,
                r#"title="“tooltip”""#,
                r#"alt="&quot;`block alt`&quot;""#,
            ] {
                assert!(output.contains(expected), "missing {expected}: {output}");
            }
            assert!(warnings.is_empty(), "{warnings:?}");
        }
    }
    Ok(())
}

#[test]
fn block_substitutions_are_honored_in_every_build() -> Result<(), Error> {
    let source = include_str!("fixtures/source/html/embedded/subs_runtime_builds.adoc");
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let parsed = parse(
            source,
            &ParserOptions::builder()
                .with_compatibility_mode(mode)
                .build()?,
        )?;
        assert_eq!(parsed.document().footnotes().count(), 0);
        for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
            let converter = Converter::new_with_variant(
                ConverterOptions::default(),
                ParserOptions::builder().with_compatibility_mode(mode),
                variant,
            )?;
            let mut output = Vec::new();
            let mut warnings = Vec::new();
            let warning_source = WarningSource::new("html");
            let mut diagnostics = Diagnostics::new(&warning_source, &mut warnings);
            converter.convert_to_writer(
                parsed.document(),
                &mut output,
                &RenderOptions::default(),
                &mut diagnostics,
            )?;
            let output = String::from_utf8(output)?;
            for expected in [
                "<em>raw paragraph</em> & *literal* footnote:[Unregistered.]",
                "&lt;em&gt;escaped paragraph&lt;/em&gt; &amp; *literal*",
                "<em>raw listing</em> & literal",
                "&lt;em&gt;escaped listing&lt;/em&gt; &amp; literal",
                "alpha < beta & raw",
                "alpha &lt; beta &amp; escaped",
            ] {
                assert!(output.contains(expected), "missing {expected}: {output}");
            }
            assert!(warnings.is_empty(), "{warnings:?}");
        }
    }
    Ok(())
}

#[test]
fn decoded_attribute_values_keep_literal_quotes() -> Result<(), Error> {
    let source = include_str!("fixtures/source/html/embedded/decoded_attribute_values.adoc");
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let parsed = parse(
            source,
            &ParserOptions::builder()
                .with_compatibility_mode(mode)
                .build()?,
        )?;
        for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
            let converter = Converter::new_with_variant(
                ConverterOptions::default(),
                ParserOptions::builder().with_compatibility_mode(mode),
                variant,
            )?;
            let mut output = Vec::new();
            let mut warnings = Vec::new();
            let warning_source = WarningSource::new("html");
            let mut diagnostics = Diagnostics::new(&warning_source, &mut warnings);
            converter.convert_to_writer(
                parsed.document(),
                &mut output,
                &RenderOptions::default(),
                &mut diagnostics,
            )?;
            let output = String::from_utf8(output)?;
            for expected in [
                "id=\"'link-id'\"",
                "class=\"'link-role'\"",
                "target=\"'review'\"",
                "id=\"'url-id'\"",
                "class=\"'url-role'\"",
                "target=\"'url-pane'\"",
                "id=\"'mail-id'\"",
                "class=\"'mail-role'\"",
                "target=\"'mail-pane'\"",
                "target=\"''\"",
                "target=\"'_blank'\"",
                "style=\"width: &quot;75%&quot;;\"",
            ] {
                assert!(output.contains(expected), "missing {expected}: {output}");
            }
            let alignment = match variant {
                HtmlVariant::Standard => "text-'center'",
                HtmlVariant::Semantic => "text-align: 'center'",
            };
            assert!(output.contains(alignment), "{output}");
            assert!(!output.contains("rel=\"noopener\""), "{output}");
            assert!(warnings.is_empty(), "{warnings:?}");
        }
    }
    Ok(())
}

#[test]
fn decoded_source_controls_keep_literal_quotes() -> Result<(), Error> {
    let source = include_str!("fixtures/source/html/embedded/decoded_source_controls.adoc");
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let parsed = parse(
            source,
            &ParserOptions::builder()
                .with_compatibility_mode(mode)
                .build()?,
        )?;
        for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
            let converter = Converter::new_with_variant(
                ConverterOptions::default(),
                ParserOptions::builder().with_compatibility_mode(mode),
                variant,
            )?;
            let mut output = Vec::new();
            let mut warnings = Vec::new();
            let warning_source = WarningSource::new("html");
            let mut diagnostics = Diagnostics::new(&warning_source, &mut warnings);
            converter.convert_to_writer(
                parsed.document(),
                &mut output,
                &RenderOptions::default(),
                &mut diagnostics,
            )?;
            let output = String::from_utf8(output)?;
            assert!(!output.contains("value '#'"), "{output}");
            assert!(output.contains(">'Catalog'</a>"), "{output}");
            assert!(warnings.is_empty(), "{warnings:?}");
        }
    }
    Ok(())
}

#[test]
fn inline_identity_attributes_cannot_create_html_elements() -> Result<(), Error> {
    let source = include_str!("fixtures/source/html/embedded/inline_identity_attributes.adoc");
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let parsed = parse(
            source,
            &ParserOptions::builder()
                // Keep the fixture's syntect fallback warning out of this escaping test.
                .with_attribute("source-highlighter", "giallo")
                .with_compatibility_mode(mode)
                .build()?,
        )?;
        for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
            let converter = Converter::new_with_variant(
                ConverterOptions::default(),
                ParserOptions::builder().with_compatibility_mode(mode),
                variant,
            )?;
            let mut output = Vec::new();
            let mut warnings = Vec::new();
            let warning_source = WarningSource::new("html");
            let mut diagnostics = Diagnostics::new(&warning_source, &mut warnings);
            converter.convert_to_writer(
                parsed.document(),
                &mut output,
                &RenderOptions::default(),
                &mut diagnostics,
            )?;
            let output = String::from_utf8(output)?;
            assert!(!output.contains("<svg"), "{output}");
            for expected in [
                "[[unsafe\"&gt;&lt;svg/onload=alert(1)&gt;]]",
                "[[quote\"target]]",
                "href=\"#quote&quot;target\"",
                "id=\"link&quot;target\"",
                "id=\"url&quot;target\"",
                "id=\"mail&quot;target\"",
                if cfg!(feature = "highlighting") {
                    "[[code&quot;target]]"
                } else {
                    "[[code\"target]]"
                },
                "class=\"safe&quot;data\"",
                "target=\"frame&quot;pane\"",
            ] {
                assert!(output.contains(expected), "missing {expected}: {output}");
            }
            assert!(warnings.is_empty(), "{warnings:?}");
        }
    }
    Ok(())
}

#[test]
fn block_identity_attributes_cannot_create_html_elements() -> Result<(), Error> {
    let source = include_str!("fixtures/source/html/embedded/block_identity_attributes.adoc");
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let parsed = parse(
            source,
            &ParserOptions::builder()
                .with_compatibility_mode(mode)
                .build()?,
        )?;
        for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
            let converter = Converter::new_with_variant(
                ConverterOptions::default(),
                ParserOptions::builder().with_compatibility_mode(mode),
                variant,
            )?;
            let mut output = Vec::new();
            let mut warnings = Vec::new();
            let warning_source = WarningSource::new("html");
            let mut diagnostics = Diagnostics::new(&warning_source, &mut warnings);
            converter.convert_to_writer(
                parsed.document(),
                &mut output,
                &RenderOptions::default(),
                &mut diagnostics,
            )?;
            let output = String::from_utf8(output)?;
            assert!(!output.contains("<svg"), "{output}");
            for expected in [
                "id=\"document&quot;target\"",
                "id=\"paragraph&quot;target\"",
                "id=\"section&quot;target\"",
                "id=\"discrete&quot;target\"",
                "href=\"#section&quot;target\"",
                "document&quot;role",
                "toc&quot;role",
            ] {
                assert!(output.contains(expected), "missing {expected}: {output}");
            }
            assert!(warnings.is_empty(), "{warnings:?}");
        }
    }
    Ok(())
}

fn rendered_code_texts(output: &str) -> Result<Vec<String>, Error> {
    output
        .split("<code")
        .skip(1)
        .map(|block| {
            let (_, block) = block.split_once('>').ok_or("missing code opener")?;
            let (block, _) = block.split_once("</code>").ok_or("missing code closer")?;
            // Line gutters are presentation, not part of the source text.
            let block = block
                .split_once("<td class=\"code\"><pre>")
                .map_or(block, |(_, code)| code);
            let mut fragments = block.split('<');
            let mut text = fragments.next().unwrap_or_default().to_owned();
            for fragment in fragments {
                let (_, content) = fragment.split_once('>').ok_or("unterminated HTML tag")?;
                text.push_str(content);
            }
            let decoded = acdc_converters_core::decode_numeric_char_refs(&text)
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&quot;", "\"")
                .replace("&apos;", "'")
                .replace("&amp;", "&");
            Ok(decoded.trim_end_matches('\n').to_owned())
        })
        .collect()
}

#[test]
fn resolved_xml_delimiters_survive_plain_and_highlighted_rendering() -> Result<(), Error> {
    let source = include_str!("fixtures/source/html/embedded/subs_resolved_code_text.adoc");
    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        for settings in [
            vec![("source-highlighter", AttributeValue::Bool(false))],
            vec![(
                "source-highlighter",
                AttributeValue::String("giallo".into()),
            )],
            vec![
                (
                    "source-highlighter",
                    AttributeValue::String("giallo".into()),
                ),
                ("highlight-css", AttributeValue::String("class".into())),
            ],
            vec![
                (
                    "source-highlighter",
                    AttributeValue::String("giallo".into()),
                ),
                (
                    "highlight-style",
                    AttributeValue::String("missing-theme".into()),
                ),
            ],
        ] {
            let output = convert_string_with_variant(source, &settings, variant)?;
            assert_eq!(
                rendered_code_texts(&output)?,
                ["<tag>café ©</tag> <!--(1)-->"]
            );
        }
    }
    Ok(())
}

#[rstest::rstest]
#[case("highlighted_callout_positions")]
#[case("callout_icon_guards")]
#[case("callout_xml_line_comment")]
#[case("callout_prefix_spaces")]
#[case("subs_highlighted_callout_positions")]
#[case("subs_callout_icon_guards")]
#[case("subs_callout_xml_line_comment")]
#[case("subs_callout_prefix_spaces")]
fn highlighted_callouts_preserve_plain_code_text_and_targets(
    #[case] stem: &str,
) -> Result<(), Error> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("tests/fixtures/source/html/embedded/{stem}.adoc"));
    let source = read_to_string(path)?;
    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        let plain = convert_string_with_variant(
            &source,
            &[("source-highlighter", AttributeValue::Bool(false))],
            variant,
        )?;
        let plain_text = rendered_code_texts(&plain)?;
        assert_ne!(plain_text, [] as [String; 0]);
        for mut settings in [
            vec![],
            vec![("highlight-css", AttributeValue::String("class".into()))],
            vec![(
                "highlight-style",
                AttributeValue::String("missing-theme".into()),
            )],
        ] {
            settings.push((
                "source-highlighter",
                AttributeValue::String("giallo".into()),
            ));
            let output = convert_string_with_variant(&source, &settings, variant)?;
            assert_eq!(
                rendered_code_texts(&output)?,
                plain_text,
                "{stem} {variant:?} {settings:?}"
            );
            for marker in ["<i class=\"conum\"", "<b class=\"conum\">"] {
                assert_eq!(
                    output.matches(marker).count(),
                    plain.matches(marker).count(),
                    "{stem} {variant:?} {settings:?}: {marker}"
                );
            }
            if stem.starts_with("subs_") {
                check_link_structure(&output, stem)?;
            }
            if cfg!(feature = "highlighting") && stem == "highlighted_callout_positions" {
                for numbers in ["7\n8\n9", "20"] {
                    assert!(
                        output.contains(&format!("<pre class=\"lineno\">{numbers}</pre>")),
                        "{output}"
                    );
                }
                // Class mode adds the theme class: `class="hll syntax-hl"`.
                assert_eq!(output.matches("class=\"hll").count(), 3, "{output}");
            }
        }
    }
    Ok(())
}

#[test]
fn quote_titles_keep_macro_targets_once() -> Result<(), Error> {
    let parsed = parse(
        include_str!("fixtures/source/html/embedded/quote_block_titles.adoc"),
        &ParserOptions::default(),
    )?;
    assert_eq!(parsed.document().footnotes().count(), 1);
    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        let output = render_fixture_document(parsed.document(), variant, true)?;
        let ids = output
            .split(" id=\"")
            .skip(1)
            .filter_map(|part| part.split_once('"').map(|(id, _)| id))
            .collect::<Vec<_>>();
        assert_eq!(ids.len(), ids.iter().collect::<HashSet<_>>().len());
        for target in ["quote-target", "title-target"] {
            assert!(ids.contains(&target), "missing {target} in {variant:?}");
        }
        for target in output
            .split("href=\"#")
            .skip(1)
            .filter_map(|part| part.split_once('"').map(|(id, _)| id))
        {
            assert!(ids.contains(&target), "unresolved {target} in {variant:?}");
        }
    }
    assert_eq!(parsed.document().footnotes().count(), 1);
    Ok(())
}

#[rstest::rstest]
#[case::absent("= T\n\n", false, false)]
#[case::named("= T\n:source-highlighter: giallo\n\n", true, false)]
#[case::empty("= T\n:source-highlighter:\n\n", true, false)]
#[case::unset(
    "= T\n:source-highlighter: rouge\n:source-highlighter!:\n\n",
    false,
    false
)]
#[case::caller_unset("= T\n:source-highlighter: giallo\n\n", false, true)]
#[case::verbatim("= T\n\n----\n:source-highlighter: giallo\n----\n\n", false, false)]
#[case::comment(
    "= T\n\nParagraph.\n\n////\n:source-highlighter: giallo\n////\n\n",
    false,
    false
)]
#[case::body("= T\n\nParagraph.\n\n:source-highlighter: giallo\n\n", false, false)]
fn fixture_expectations_follow_effective_header_highlighter(
    #[case] prefix: &str,
    #[case] highlighter: bool,
    #[case] caller_unset: bool,
) -> Result<(), Error> {
    let input = format!("{prefix}[source,rust]\n----\nfn main() {{}}\n----\n");
    let mut options = ParserOptions::builder();
    if caller_unset {
        options = options.with_attribute("source-highlighter", false);
    }
    let parsed = parse(&input, &options.build()?)?;
    let expected = if !cfg!(feature = "highlighting") && highlighter {
        "example.no-highlighting.html"
    } else {
        "example.html"
    };
    assert_eq!(
        support::expected_fixture_path(Path::new("expected"), "example", parsed.document()),
        Path::new("expected").join(expected)
    );
    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        let output = render_fixture_document(parsed.document(), variant, true)?;
        assert_eq!(
            output.contains("<span style=\"color:"),
            cfg!(feature = "highlighting") && highlighter,
            "{output}"
        );
    }
    Ok(())
}

#[cfg(not(feature = "highlighting"))]
#[test]
fn plain_source_keeps_text_callouts_and_wrap_options() -> Result<(), Error> {
    for (directory, variant) in [
        ("html", HtmlVariant::Standard),
        ("html5s", HtmlVariant::Semantic),
    ] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
            "tests/fixtures/source/{directory}/embedded/source_line_options.adoc"
        ));
        let output = render_fixture(&path, variant, true)?;
        assert!(!output.contains("<span style=\"color:"), "{output}");
        assert!(!output.contains("syntax-"), "{output}");
        assert!(!output.contains("<table"), "{output}");
        assert_eq!(output.matches("<pre").count(), 14, "{output}");
        for text in [
            "fn ten() {}\nfn eleven() {}",
            "fn invalid_start() {}",
            "plain one\nplain two",
            "fn paragraph_one() {}\nfn paragraph_two() {}",
            "fn callout_one() {} <b class=\"conum\">(1)</b>",
            "First callout.",
            "Second callout.",
            "fn after_unset() {}",
        ] {
            assert!(output.contains(text), "missing {text}: {output}");
        }
        assert_eq!(output.matches("class=\"highlight nowrap\"").count(), 2);
    }
    Ok(())
}

#[cfg(not(feature = "highlighting"))]
#[test]
fn plain_code_keeps_enabled_macros_and_literal_controls() -> Result<(), Error> {
    for (directory, variant) in [
        ("html", HtmlVariant::Standard),
        ("html5s", HtmlVariant::Semantic),
    ] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
            "tests/fixtures/source/{directory}/embedded/subs_highlight_attributes.adoc"
        ));
        let output = render_fixture(&path, variant, true)?;
        check_link_structure(&output, "plain_highlight_attributes")?;
        assert!(!output.contains("syntax-"), "{output}");
        assert!(!output.contains("<span style=\"color:"), "{output}");
        assert!(!output.contains("<table"), "{output}");
        for text in [
            "href=\"https://example.org/highlight\"",
            "href=\"#target\"",
            "href=\"#_indexterm_0\"",
            "id=\"_indexterm_1\"",
            "Visible &#174;",
            "H04 &#169;",
            "<b class=\"conum\">(1)</b>",
            "Attached callout.",
            "Shared note.",
            "H06 footnote:[Disabled note.] indexterm2:[Disabled term]",
        ] {
            assert!(output.contains(text), "missing {text}: {output}");
        }
        assert!(!output.contains("href=\"#_indexterm_2\""), "{output}");
    }
    Ok(())
}

#[test]
fn formatted_attribute_footnotes_keep_unique_link_targets() -> Result<(), Error> {
    check_link_label_footnote_targets("document_attribute_formatted")?;
    check_link_label_footnote_targets("document_attribute_profile_edges")?;
    #[cfg(feature = "highlighting")]
    check_link_label_footnote_targets("subs_document_attribute_formatted")?;
    Ok(())
}

#[cfg(feature = "highlighting")]
#[test]
fn document_attribute_pass_raw_tags_remain_nested_under_highlighting() -> Result<(), Error> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/source/html/embedded/subs_document_attribute_pass_highlighting.adoc");
    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        let output = render_fixture(&path, variant, true)?;
        let mut open = Vec::new();
        for fragment in output.split('<').skip(1) {
            let Some((tag, _)) = fragment.split_once('>') else {
                continue;
            };
            if tag.starts_with("span ") || tag == "span" {
                open.push("span");
            } else if tag == "em" || tag.starts_with("em ") {
                open.push("em");
            } else if let Some(close) = tag.strip_prefix('/')
                && matches!(close, "em" | "span")
            {
                assert_eq!(open.pop(), Some(close), "{output}");
            }
        }
        assert!(open.is_empty(), "{output}");
        assert!(output.contains("<em>"), "{output}");
        assert!(output.contains("Generated {name}"), "{output}");
        assert!(output.contains("<em title=\"a > b\">"), "{output}");
        assert!(output.contains("<em title='x > y'>"), "{output}");
        assert!(output.contains("<!-- a > b -->"), "{output}");
    }
    Ok(())
}

#[test]
fn incomplete_links_keep_only_complete_targets_active() -> Result<(), Error> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/source/html/embedded/incomplete_links.adoc");
    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        let output = render_fixture(&path, variant, true)?;
        check_link_structure(&output, "incomplete_links")?;
        for target in [
            "https://complete.example",
            "https://inner.example",
            "https://other.example",
        ] {
            assert!(output.contains(&format!("href=\"{target}\"")), "{target}");
        }
        for tag in output.split('<').filter(|part| part.starts_with("a ")) {
            let attributes = tag.split_once('>').ok_or("unterminated anchor")?.0;
            assert!(!attributes.contains("unfinished.example"), "{attributes}");
            assert!(
                !attributes.contains("mailto:user@example.org"),
                "{attributes}"
            );
        }
    }
    Ok(())
}

#[test]
fn named_index_delimiters_keep_links_separate_and_targets_valid() -> Result<(), Error> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/source/html/embedded/named_index_delimiters.adoc");
    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        let output = render_fixture(&path, variant, true)?;
        check_link_structure(&output, "named_index_delimiters")?;
        assert!(output.contains("href=\"https://outer.example\""));
        assert!(output.contains("href=\"mailto:inner@example.org\""));
    }
    Ok(())
}

#[test]
fn link_formatting_boundaries_keep_tags_nested_and_targets_valid() -> Result<(), Error> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/source/html/embedded/link_formatting_boundaries.adoc");
    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        let output = render_fixture(&path, variant, true)?;
        check_link_structure(&output, "link_formatting_boundaries")?;
        let mut stack = Vec::new();
        for part in output.split('<').skip(1) {
            let tag = part.split_once('>').ok_or("unterminated tag")?.0;
            let name = tag.split_whitespace().next().unwrap_or_default();
            if matches!(
                name.trim_start_matches('/'),
                "a" | "strong" | "em" | "code" | "mark"
            ) {
                if let Some(closing) = name.strip_prefix('/') {
                    assert_eq!(stack.pop(), Some(closing), "crossed tags: {output}");
                } else {
                    stack.push(name);
                }
            }
        }
        assert!(stack.is_empty(), "unclosed formatting: {output}");
        assert!(output.contains("href=\"https://outer.example\""));
        assert!(output.contains("href=\"mailto:inner@example.org\""));
    }
    Ok(())
}

#[test]
fn nested_links_keep_separate_anchors_and_targets() -> Result<(), Error> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/source/html/embedded/nested_links.adoc");
    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        for embedded in [true, false] {
            let output = render_fixture(&path, variant, embedded)?;
            check_link_structure(&output, "nested_links")?;
            for target in [
                "mailto:first@example.org",
                "mailto:only@example.org",
                "https://image.example",
                "https://middle.example",
            ] {
                assert!(
                    output.contains(&format!("href=\"{target}\"")),
                    "missing target {target}"
                );
            }
        }
    }
    Ok(())
}

#[test]
fn link_label_quotes_keep_footnote_links_separate() -> Result<(), Error> {
    check_link_label_footnote_targets("link_label_quotes")
}

#[test]
fn link_label_brackets_keep_footnote_links_separate() -> Result<(), Error> {
    check_link_label_footnote_targets("link_label_brackets")
}

#[test]
fn passthrough_brackets_keep_unique_link_targets() -> Result<(), Error> {
    check_link_label_footnote_targets("passthrough_brackets")?;
    check_link_label_footnote_targets("subs_passthrough_brackets")?;
    Ok(())
}

#[test]
fn anchor_macros_keep_unique_targets_without_nested_links() -> Result<(), Error> {
    check_link_label_footnote_targets("anchor_macro")?;
    #[cfg(feature = "highlighting")]
    check_link_label_footnote_targets("subs_anchor_macro_highlighting")?;
    Ok(())
}

#[test]
fn standalone_callouts_keep_unique_link_targets() -> Result<(), Error> {
    check_link_label_footnote_targets("standalone_callouts")
}

#[test]
fn callout_nested_lists_keep_unique_link_targets() -> Result<(), Error> {
    check_link_label_footnote_targets("callout_nested_lists")
}

#[test]
fn xref_nested_footnotes_have_separate_unique_targets() -> Result<(), Error> {
    check_link_label_footnote_targets("xref_nested_footnotes")?;
    check_link_label_footnote_targets("subs_xref_nested_footnotes")?;
    #[cfg(feature = "highlighting")]
    check_link_label_footnote_targets("subs_xref_nested_footnotes_highlighting")?;
    Ok(())
}

#[test]
fn footnotes_in_link_labels_have_separate_unique_targets() -> Result<(), Error> {
    check_link_label_footnote_targets("footnotes_in_link_labels")
}

#[test]
fn verbatim_footnotes_in_link_labels_have_separate_unique_targets() -> Result<(), Error> {
    check_link_label_footnote_targets("subs_footnotes_in_link_labels")
}

#[cfg(feature = "highlighting")]
#[test]
fn highlighted_footnotes_in_link_labels_have_separate_unique_targets() -> Result<(), Error> {
    check_link_label_footnote_targets("subs_footnotes_in_link_labels_highlighting")
}

#[rstest::rstest]
#[case("subs_resolved_index_catalog")]
#[case("index_dash_context")]
#[case("subs_index_stage_labels")]
#[case("subs_visible_index_typography")]
fn resolved_index_catalogs_keep_unique_occurrences_and_valid_links(
    #[case] stem: &str,
) -> Result<(), Error> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("tests/fixtures/source/html/embedded/{stem}.adoc"));
    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        check_link_targets(&render_fixture(&path, variant, true)?, stem)?;
    }
    Ok(())
}

fn check_link_label_footnote_targets(name: &str) -> Result<(), Error> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("tests/fixtures/source/html/embedded/{name}.adoc"));
    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        let output = render_fixture(&path, variant, true)?;
        check_link_structure(&output, name)?;
    }
    Ok(())
}

fn check_link_structure(output: &str, name: &str) -> Result<(), Error> {
    assert!(
        output.contains("href=\"#_footnote"),
        "no footnote links in {name}"
    );
    check_link_targets(output, name)
}

fn check_link_targets(output: &str, name: &str) -> Result<(), Error> {
    let mut inside_anchor = false;
    let mut ids = HashSet::new();
    for part in output.split('<').skip(1) {
        let tag = part.split_once('>').ok_or("unterminated HTML tag")?.0;
        if tag.starts_with("a ") {
            assert!(!inside_anchor, "nested anchor in {name}: <{tag}>");
            inside_anchor = true;
        } else if tag == "/a" {
            assert!(inside_anchor, "unmatched closing anchor in {name}");
            inside_anchor = false;
        }
        if let Some((_, tail)) = tag.split_once(" id=\"") {
            let id = tail.split_once('"').ok_or("unterminated ID")?.0;
            assert!(ids.insert(id), "duplicate ID {id} in {name}");
        }
    }
    assert!(!inside_anchor, "unclosed anchor in {name}");
    for tail in output.split("href=\"#").skip(1) {
        let id = tail.split_once('"').ok_or("unterminated link")?.0;
        assert!(ids.contains(id), "missing target {id} in {name}");
    }
    Ok(())
}

#[test]
fn index_relationships_target_their_own_catalog() -> Result<(), Error> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/source/html/embedded/index_multiple_catalogs.adoc");
    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        let output = render_fixture(&path, variant, true)?;
        let mut links = 0;
        for tail in output.split("href=\"#_indextermdef_").skip(1) {
            let (suffix, _) = tail.split_once('"').ok_or("missing link terminator")?;
            assert_eq!(
                output
                    .matches(&format!("id=\"_indextermdef_{suffix}\""))
                    .count(),
                1
            );
            links += 1;
        }
        assert_eq!(links, 5);
    }
    Ok(())
}

#[cfg(feature = "highlighting")]
#[test]
fn highlighted_index_links_resolve_inside_code() -> Result<(), Error> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/source/html/embedded/subs_verbatim_index_highlighting.adoc");
    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        let output = render_fixture(&path, variant, true)?;
        let mut count = 0;
        for tail in output.split("href=\"#_indexterm_").skip(1) {
            let (number, _) = tail.split_once('"').ok_or("missing link terminator")?;
            let anchor = format!("id=\"_indexterm_{number}\"");
            assert_eq!(output.matches(&anchor).count(), 1);
            let (prefix, _) = output.split_once(&anchor).ok_or("missing anchor")?;
            assert!(
                prefix
                    .rfind("<pre")
                    .is_some_and(|start| { prefix.rfind("</pre>").is_none_or(|end| start > end) })
            );
            count += 1;
        }
        assert_eq!(count, 3);
    }
    Ok(())
}

#[cfg(feature = "highlighting")]
#[test]
fn index_dash_context_keeps_highlighted_link_offsets_and_catalog_targets() -> Result<(), Error> {
    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        for mode in ["inline", "class", "fallback"] {
            let input = ":acdc-index:\n:source-highlighter: giallo\n\n\
                [source,text,subs=\"specialchars,macros,replacements\"]\n----\n\
                prefixindexterm:[Hidden]indexterm2:[--]tail link:https://next.example/context[Next]\n\
                prefixindexterm2:[--]tail link:https://next.example/second[Second]\n\
                prefixindexterm2:[--]link:https://next.example/tail[Tail]\n\
                link:https://next.example/before[Before]indexterm2:[--]tail\n\
                prefix indexterm2:[--] tail link:https://next.example/spaced[Spaced]\n\
                prefix-indexterm2:[-]tail link:https://next.example/split[Split]\n\
                indexterm2:[Sam']s link:https://next.example/apostrophe[Apostrophe]\n\
                ----\n\n[index]\n== Index\n";
            let attributes = match mode {
                "class" => vec![("highlight-css", AttributeValue::String("class".into()))],
                "fallback" => vec![(
                    "highlight-style",
                    AttributeValue::String("missing-theme".into()),
                )],
                _ => Vec::new(),
            };
            let output = convert_string_with_variant(input, &attributes, variant)?;
            if mode == "class" {
                assert!(
                    output.contains("class=\"highlight syntax-code\""),
                    "{output}"
                );
            }
            for (target, label) in [
                ("context", "Next"),
                ("second", "Second"),
                ("tail", "Tail"),
                ("before", "Before"),
                ("spaced", "Spaced"),
                ("split", "Split"),
                ("apostrophe", "Apostrophe"),
            ] {
                let link = format!("<a href=\"https://next.example/{target}\">{label}</a>");
                assert_eq!(output.matches(&link).count(), 1, "{mode}: {output}");
                assert_eq!(output.matches(label).count(), 1, "{mode}: {output}");
            }
            assert!(output.contains("—\u{200b}"), "{mode}: {output}");
            let (_, catalog) = output
                .split_once("class=\"indexterms\"")
                .ok_or("missing index catalog")?;
            assert!(catalog.contains(">--\n"), "{mode}: {output}");
            let mut in_tag = false;
            let visible = output
                .chars()
                .filter(|character| match character {
                    '<' => {
                        in_tag = true;
                        false
                    }
                    '>' => {
                        in_tag = false;
                        false
                    }
                    _ => !in_tag,
                })
                .collect::<String>();
            let visible = acdc_converters_core::decode_numeric_char_refs(&visible);
            assert!(visible.contains("prefix--Tail"), "{mode}: {output}");
            assert!(visible.contains("Before--tail"), "{mode}: {output}");
            assert!(
                visible.contains("prefix\u{2009}—\u{2009}tail Spaced"),
                "{mode}: {output}"
            );
            assert!(
                visible.contains("prefix—\u{200b}tail Split"),
                "{mode}: {output}"
            );
            assert!(visible.contains("Sam’s Apostrophe"), "{mode}: {output}");
            for number in 0..8 {
                assert_eq!(
                    output
                        .matches(&format!("id=\"_indexterm_{number}\""))
                        .count(),
                    1,
                    "{mode}: {output}"
                );
                assert_eq!(
                    catalog
                        .matches(&format!("href=\"#_indexterm_{number}\""))
                        .count(),
                    1,
                    "{mode}: {output}"
                );
            }
            assert!(!output.contains("_indexterm_8"), "{mode}: {output}");
        }
    }
    Ok(())
}

#[cfg(feature = "highlighting")]
#[rstest::rstest]
#[case::link_labels("subs_footnotes_in_link_labels_highlighting")]
#[case::cross_references("subs_xref_nested_footnotes_highlighting")]
#[case::verbatim_footnotes("subs_verbatim_footnotes_highlighting")]
#[case::visible_indexes("subs_visible_index_typography_class")]
fn class_highlighting_fixtures_select_class_spans(#[case] stem: &str) -> Result<(), Error> {
    for (directory, variant) in [
        ("html", HtmlVariant::Standard),
        ("html5s", HtmlVariant::Semantic),
    ] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
            "tests/fixtures/source/{directory}/embedded/{stem}.adoc"
        ));
        let output = render_fixture(&path, variant, true)?;
        assert!(
            output.contains("class=\"syntax-"),
            "{directory}/{stem}: {output}"
        );
        assert!(
            !output.contains("style=\"color:"),
            "{directory}/{stem}: {output}"
        );
    }
    Ok(())
}

#[cfg(feature = "highlighting")]
#[rstest::rstest]
#[case::primary("subs_highlight_attributes", true)]
#[case::unset("subs_highlight_attributes_unset", false)]
fn highlight_attribute_fixtures_preserve_mode_and_targets(
    #[case] stem: &str,
    #[case] class_mode: bool,
) -> Result<(), Error> {
    for (directory, variant) in [
        ("html", HtmlVariant::Standard),
        ("html5s", HtmlVariant::Semantic),
    ] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
            "tests/fixtures/source/{directory}/embedded/{stem}.adoc"
        ));
        let output = render_fixture(&path, variant, true)?;
        assert_eq!(
            output.contains("class=\"syntax-"),
            class_mode,
            "{stem}: {output}"
        );
        assert_eq!(
            output.contains("style=\"color:"),
            !class_mode,
            "{stem}: {output}"
        );
        check_link_structure(&output, stem)?;
    }
    Ok(())
}

#[cfg(feature = "highlighting")]
#[test]
fn visible_index_typography_keeps_following_links_and_unique_targets() -> Result<(), Error> {
    for stem in [
        "subs_visible_index_typography_highlighting",
        "subs_visible_index_typography_class",
    ] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("tests/fixtures/source/html/embedded/{stem}.adoc"));
        for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
            let output = render_fixture(&path, variant, true)?;
            for number in (4..=23).chain([28]) {
                let label = format!("Next{number:02}");
                let link = format!("<a href=\"https://next.example/{number:02}\">{label}</a>");
                assert_eq!(output.matches(&link).count(), 1, "{stem}: {output}");
                assert_eq!(output.matches(&label).count(), 1, "{stem}: {output}");
            }
            let mut occurrences = HashSet::new();
            for tail in output.split("href=\"#_indexterm_").skip(1) {
                let (number, _) = tail
                    .split_once('"')
                    .ok_or("missing index link terminator")?;
                assert!(
                    occurrences.insert(number),
                    "duplicate index entry: {output}"
                );
                let anchor = format!("id=\"_indexterm_{number}\"");
                assert_eq!(output.matches(&anchor).count(), 1, "{stem}: {output}");
            }
            assert!(!occurrences.is_empty());
        }
    }
    Ok(())
}

#[test]
fn highlighted_index_catalog_follows_source_occurrences() -> Result<(), Error> {
    let input = include_str!("fixtures/source/html/embedded/subs_index_occurrence_order.adoc");
    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        for attrs in [
            vec![],
            vec![("highlight-css", AttributeValue::String("class".into()))],
            vec![(
                "highlight-style",
                AttributeValue::String("missing-theme".into()),
            )],
            vec![("source-highlighter", AttributeValue::Bool(false))],
        ] {
            let output = convert_string_with_variant(input, &attrs, variant)?;
            check_link_structure(&output, "subs_index_occurrence_order")?;
            for (case, occurrence) in [
                (0, 0),
                (1, 1),
                (2, 2),
                (3, 3),
                (4, 4),
                (5, 5),
                (6, 6),
                (7, 7),
                (8, 8),
                (9, 9),
                (10, 10),
                (12, 13),
                (13, 14),
                (14, 15),
                (15, 16),
                (17, 18),
            ] {
                let marker = format!("C{case:02}");
                let line = output
                    .lines()
                    .find(|line| line.contains(&marker))
                    .ok_or("missing case line")?;
                assert!(
                    line.contains(&format!("id=\"_indexterm_{occurrence}\"")),
                    "{variant:?} {attrs:?}: {line}"
                );
            }
            let multiline = output
                .lines()
                .find(|line| line.contains("label "))
                .ok_or("missing multiline label")?;
            for occurrence in [11, 12] {
                assert!(
                    multiline.contains(&format!("id=\"_indexterm_{occurrence}\"")),
                    "{variant:?} {attrs:?}: {multiline}"
                );
            }
            let (_, catalog) = output
                .split_once("<dt>Shared")
                .ok_or("missing Shared catalog entry")?;
            let (catalog, _) = catalog
                .split_once("</dt>")
                .ok_or("unterminated catalog entry")?;
            let occurrences = catalog
                .split("href=\"#_indexterm_")
                .skip(1)
                .map(|tail| {
                    tail.split_once('"')
                        .ok_or("unterminated catalog link")?
                        .0
                        .parse::<usize>()
                        .map_err(Error::from)
                })
                .collect::<Result<Vec<_>, Error>>()?;
            assert_eq!(
                occurrences,
                (0..19)
                    .filter(|id| ![5, 17].contains(id))
                    .collect::<Vec<_>>()
            );
            assert!(
                !output.contains("_indexterm_19"),
                "unexpected registration: {output}"
            );

            let mut attrs = attrs;
            attrs.push(("acdc-index", AttributeValue::Bool(false)));
            let disabled = convert_string_with_variant(input, &attrs, variant)?;
            assert!(!disabled.contains("_indexterm_"), "{disabled}");
        }
    }
    Ok(())
}

#[cfg(feature = "highlighting")]
#[test]
fn visible_index_typography_keeps_registration_labels_and_source_order() -> Result<(), Error> {
    let input = ":source-highlighter: giallo\n:acdc-index:\n\n\
        [source,rust,subs=\"+macros,+replacements\"]\n----\n\
        (((Hidden first)))indexterm2:[One (C)] https://next.example[Next]\n\
        indexterm2:[Two (R)](((Hidden last)))\n----\n\n[index]\n== Index\n";
    for mode in ["inline", "class"] {
        let output = convert_string(
            input,
            &[("highlight-css", AttributeValue::String(mode.into()))],
        )?;
        assert_eq!(
            output.contains("class=\"syntax-"),
            mode == "class",
            "{mode}: {output}"
        );
        assert_eq!(
            output.contains("style=\"color:"),
            mode == "inline",
            "{mode}: {output}"
        );
        let (_, catalog) = output
            .split_once("class=\"indexterms\"")
            .ok_or("missing index catalog")?;
        for (number, label) in [
            (0, "Hidden first"),
            (1, "One (C)"),
            (2, "Two (R)"),
            (3, "Hidden last"),
        ] {
            let id = format!("id=\"_indexterm_{number}\"");
            assert_eq!(output.matches(&id).count(), 1, "{output}");
            let (_, entry) = catalog
                .split_once(label)
                .ok_or("missing registration label")?;
            let (entry, _) = entry.split_once("</dt>").ok_or("missing index entry end")?;
            assert!(
                entry.contains(&format!("href=\"#_indexterm_{number}\"")),
                "{output}"
            );
        }
        assert!(
            !output.contains("_indexterm_4"),
            "unexpected registration: {output}"
        );
    }
    Ok(())
}

#[cfg(feature = "highlighting")]
#[test]
fn visible_index_typography_survives_missing_theme_fallback() -> Result<(), Error> {
    let input = read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(
        "tests/fixtures/source/html/embedded/subs_visible_index_typography_highlighting.adoc",
    ))?;
    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        let output = convert_string_with_variant(
            &input,
            &[(
                "highlight-style",
                AttributeValue::String("missing-theme".into()),
            )],
            variant,
        )?;
        let mut fragments = output.split("<a id=\"_indexterm_");
        let mut display = fragments.next().unwrap_or_default().to_owned();
        for fragment in fragments {
            display.push_str(
                fragment
                    .split_once("\"></a>")
                    .ok_or("incomplete index anchor")?
                    .1,
            );
        }
        // Theme fallback retains highlighting, so ignore token spans while
        // checking displayed text together with its link targets.
        let display = display.replace("</span>", "");
        let mut fragments = display.split("<span");
        let mut display = fragments.next().unwrap_or_default().to_owned();
        for fragment in fragments {
            display.push_str(fragment.split_once('>').ok_or("incomplete token span")?.1);
        }
        for line in [
            "I04 Code © ® ™ After <a href=\"https://next.example/04\">Next04</a>",
            "I08 (C) Escaped After <a href=\"https://next.example/08\">Next08</a>",
            "I12 © Decoded After <a href=\"https://next.example/12\">Next12</a>",
            "I22 © Own enabled After <a href=\"https://next.example/22\">Next22</a>",
        ] {
            assert!(display.contains(line), "{variant:?}: {output}");
        }
        assert!(output.contains("<b class=\"conum\">(1)</b>"), "{output}");
    }
    Ok(())
}

#[test]
fn index_catalog_links_resolve_to_unique_occurrences() -> Result<(), Error> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/source/html/embedded/index_placement.adoc");
    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        let output = render_fixture(&path, variant, true)?;
        let mut links = 0;
        for tail in output.split("href=\"#_indexterm_").skip(1) {
            let (number, _) = tail.split_once('"').ok_or("missing link terminator")?;
            let anchor = format!("id=\"_indexterm_{number}\"");
            assert_eq!(output.matches(&anchor).count(), 1, "{output}");
            links += 1;
        }
        assert!(links > 0, "the fixture must contain catalog links");
    }
    Ok(())
}

#[test]
fn bibliography_conversion_keeps_parent_safe_mode() -> Result<(), Error> {
    for (mode, level) in [
        (SafeMode::Unsafe, 0),
        (SafeMode::Safe, 1),
        (SafeMode::Server, 10),
        (SafeMode::Secure, 20),
    ] {
        let parsed = parse(
            "[bibliography]\n* [[[ref,pass:a[{safe-mode-name}; {safe-mode-level}]]]] Entry.\n* [[[home,pass:a[{user-home}]]]] Home.\n",
            &ParserOptions::builder().with_safe_mode(mode).build()?,
        )?;
        let converter = Converter::new_with_variant(
            ConverterOptions::builder().safe_mode(mode).build(),
            ParserOptions::builder(),
            HtmlVariant::Standard,
        )?;
        let mut output = Vec::new();
        let mut warnings = Vec::new();
        let source = WarningSource::new("html");
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        converter.convert_to_writer(
            parsed.document(),
            &mut output,
            &RenderOptions {
                embedded: true,
                ..RenderOptions::default()
            },
            &mut diagnostics,
        )?;
        let html = String::from_utf8(output)?;
        assert!(
            html.contains(&format!("[{mode}; {level}] Entry.")),
            "{html}"
        );
        if mode >= SafeMode::Server {
            assert!(html.contains("[.] Home."), "{html}");
        }
        assert!(warnings.is_empty(), "{warnings:?}");
    }
    Ok(())
}

#[test]
fn oversized_source_indent_is_a_bounded_structured_warning() -> Result<(), Error> {
    for highlighter in [false, true] {
        for assignment in [
            ":source-indent: 18446744073709551615\n\n[source]",
            "\n[source,indent=18446744073709551615]",
        ] {
            let input = format!("= T\n{assignment}\n----\n    text\n----\n");
            let options = ParserOptions::builder()
                .with_attribute("source-highlighter", highlighter)
                .build()?;
            let parsed = parse(&input, &options)?;
            let attributes = acdc_parser::DocumentAttributes::from(parsed.document().attributes());
            let converter = Converter::new_with_variant(
                ConverterOptions::default(),
                ParserOptions::builder().with_attributes(attributes.into_inputs()),
                HtmlVariant::Standard,
            )?;
            let mut output = Vec::new();
            let mut warnings = Vec::new();
            let source = WarningSource::new("html");
            let mut diagnostics = Diagnostics::new(&source, &mut warnings);
            converter.convert_to_writer(
                parsed.document(),
                &mut output,
                &RenderOptions {
                    embedded: true,
                    ..RenderOptions::default()
                },
                &mut diagnostics,
            )?;
            assert!(output.len() < 2048);
            assert!(warnings.iter().any(|warning| {
                warning.message.contains("unsupported source indentation")
                    && warning.advice().is_some()
            }));
        }
    }
    Ok(())
}

fn temp_output_path(name: &str, extension: &str) -> PathBuf {
    std::env::temp_dir().join(format!("acdc-{name}-{}.{extension}", std::process::id()))
}

fn run_fixture_test(
    path: &Path,
    expected_dir: &Path,
    variant: HtmlVariant,
    embedded: bool,
    mode: CompatibilityMode,
) -> Result<(), Error> {
    let file_name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or("Invalid fixture file name")?;

    let parsed = parse_fixture_in_mode(path, mode)?;
    // Require both baselines even in highlighting-enabled CI, so new inputs
    // cannot omit the plain rendering coverage.
    if support::has_highlighter(parsed.document()) {
        let plain_path = expected_dir
            .join(file_name)
            .with_extension("no-highlighting.html");
        assert!(plain_path.is_file(), "missing {}", plain_path.display());
    }
    let expected_path = support::expected_fixture_path(expected_dir, file_name, parsed.document());

    let actual = render_fixture_document(parsed.document(), variant, embedded)?;
    let expected = read_to_string(&expected_path)?;
    let expected_normalized = remove_lines_trailing_whitespace(&expected);
    let actual_normalized = remove_lines_trailing_whitespace(&actual);

    pretty_assertions::assert_eq!(
        expected_normalized,
        actual_normalized,
        "HTML output mismatch for fixture: {file_name}",
    );
    Ok(())
}

fn render_fixture(path: &Path, variant: HtmlVariant, embedded: bool) -> Result<String, Error> {
    let parsed = parse_fixture(path)?;
    render_fixture_document(parsed.document(), variant, embedded)
}

fn render_fixture_document(
    doc: acdc_parser::ast::DocumentRef<'_>,
    variant: HtmlVariant,
    embedded: bool,
) -> Result<String, Error> {
    Ok(String::from_utf8(
        support::render_document(doc, variant, embedded)?.output,
    )?)
}

#[rstest::rstest]
#[case::bibliography_recognition(
    r"= References
:label: a[b]c

Citations: <<brackets>>, <<note>>, <<escaped>>, <<multiline>>.

[bibliography]
* [[[brackets,{label}]]] Bracketed attribute.
* [[[note,footnote:[A note.] +]]] Footnote label.
* [[[escaped,\pass:[raw]]]] Escaped macro.
* [[[multiline,pass:a[first
second]]]] Multiline passthrough.
",
    &[
        r##"Citations: <a href="#brackets">[{label}]</a>, <a href="#note">[footnote:[A note.] +]</a>, <a href="#escaped">[\pass:[raw]</a>, <a href="#multiline">[multiline]</a>."##,
        r#"<a id="brackets"></a>[a[b]c] Bracketed attribute."#,
        r##"<a id="note"></a>[<sup class="footnote">[<a id="_footnoteref_1" class="footnote" href="#_footnotedef_1" title="View footnote.">1</a>]</sup> +] Footnote label."##,
        r#"<a id="escaped"></a>[pass:[raw]] Escaped macro."#,
        r#"<a id="multiline"></a>[first
second] Multiline passthrough."#,
    ],
    &[
        r##"
<a href="#_footnoteref_1">1</a>. A note."##,
    ],
)]
#[case::toc_attribute_normalization(
    r#"= TOC attributes
:toc: left

Root: [{toc}] [{toc-position}] [{toc-placement}] [{toc-class}].

[cols="2*a",options="noheader"]
|===
|
:toc: macro

Child: [{toc}] [{toc-position}] [{toc-placement}] [{toc-class}].
|
Sibling: [{toc}] [{toc-position}] [{toc-placement}] [{toc-class}].
|===

Parent: [{toc}] [{toc-position}] [{toc-placement}] [{toc-class}].
"#,
    &[
        r"Root: [] [left] [auto] [toc2].",
        r"Child: [] [content] [macro] [toc2].",
        r"Sibling: [{toc}] [{toc-position}] [auto] [toc2].",
        r"Parent: [] [left] [auto] [toc2].",
    ],
    &[],
)]
#[case::toc_nested_body(
    r"= T
:toc: left

[cols=a]
|===
|
Before.

:toc: right

Text: [{toc}] [{toc-position}] [{toc-placement}] [{toc-class}].
|===
",
    &[
        r"Before.",
        r"Text: [right] [{toc-position}] [auto] [toc2].",
    ],
    &[],
)]
#[case::toc_nested_class(
    r"= T

[cols=a]
|===
|
:toc: left
:toc-class: child

Child: [{toc}] [{toc-position}] [{toc-placement}] [{toc-class}].
|===

Parent: [{toc}] [{toc-position}] [{toc-placement}] [{toc-class}].
",
    &[
        r"Child: [] [left] [auto] [child].",
        r"Parent: [{toc}] [{toc-position}] [auto] [{toc-class}].",
    ],
    &[],
)]
#[case::toc_nested_comments(
    r"= T
:toc: left

[cols=a]
|===
|
// Comment
:toc: right

Text: [{toc}] [{toc-position}] [{toc-placement}] [{toc-class}].
|===
",
    &[
        r"Text: [] [right] [auto] [toc2].",
    ],
    &[],
)]
#[case::toc_nested_gap(
    r"= T
:toc: left

[cols=a]
|===
|
// Comment

:toc: right

Text: [{toc}] [{toc-position}] [{toc-placement}] [{toc-class}].
|===
",
    &[
        r"Text: [] [right] [auto] [toc2].",
    ],
    &[],
)]
#[case::toc_nested_header(
    r"= T
:toc: left

[cols=a]
|===
|
:toc: right

Text: [{toc}] [{toc-position}] [{toc-placement}] [{toc-class}].
|===
",
    &[
        r"Text: [] [right] [auto] [toc2].",
    ],
    &[],
)]
fn inline_html_preserves_attribute_context(
    #[case] input: &str,
    #[case] paragraphs: &[&str],
    #[case] footnotes: &[&str],
) -> Result<(), Error> {
    let html = convert_string(input, &[])?;
    for (open, close, expected) in [
        ("<p", "</p>", paragraphs),
        ("<div class=\"footnote\"", "</div>", footnotes),
    ] {
        let actual: Vec<_> = html
            .split(open)
            .skip(1)
            .filter_map(|part| {
                let (attributes, rest) = part.split_once('>')?;
                if !attributes.is_empty() && !attributes.starts_with([' ', '>']) {
                    return None;
                }
                let content = rest.split_once(close)?.0;
                Some(if open == "<p" {
                    content
                } else {
                    content.trim_end()
                })
            })
            .collect();
        assert_eq!(actual, expected, "{input}");
    }
    Ok(())
}

#[rstest::rstest]
#[tracing_test::traced_test]
fn test_with_fixtures(
    #[files("tests/fixtures/source/html/embedded/*.adoc")] path: PathBuf,
) -> Result<(), Error> {
    run_fixture_test(
        &path,
        Path::new("tests/fixtures/expected/html/embedded"),
        HtmlVariant::Standard,
        true,
        CompatibilityMode::Asciidoctor,
    )
}

#[rstest::rstest]
#[tracing_test::traced_test]
fn test_standalone_with_fixtures(
    #[files("tests/fixtures/source/html/standalone/*.adoc")] path: PathBuf,
) -> Result<(), Error> {
    run_fixture_test(
        &path,
        Path::new("tests/fixtures/expected/html/standalone"),
        HtmlVariant::Standard,
        false,
        CompatibilityMode::Asciidoctor,
    )
}

#[rstest::rstest]
#[tracing_test::traced_test]
fn test_html5s_with_fixtures(
    #[files("tests/fixtures/source/html5s/embedded/*.adoc")] path: PathBuf,
) -> Result<(), Error> {
    run_fixture_test(
        &path,
        Path::new("tests/fixtures/expected/html5s/embedded"),
        HtmlVariant::Semantic,
        true,
        CompatibilityMode::Asciidoctor,
    )
}

#[rstest::rstest]
#[tracing_test::traced_test]
fn test_html5s_standalone_with_fixtures(
    #[files("tests/fixtures/source/html5s/standalone/*.adoc")] path: PathBuf,
) -> Result<(), Error> {
    run_fixture_test(
        &path,
        Path::new("tests/fixtures/expected/html5s/standalone"),
        HtmlVariant::Semantic,
        false,
        CompatibilityMode::Asciidoctor,
    )
}

#[rstest::rstest]
#[tracing_test::traced_test]
fn draft_html_fixtures(
    #[files("tests/fixtures/source/html/embedded/draft/*.adoc")] path: PathBuf,
) -> Result<(), Error> {
    run_fixture_test(
        &path,
        Path::new("tests/fixtures/expected/html/embedded/draft"),
        HtmlVariant::Standard,
        true,
        CompatibilityMode::Draft,
    )
}

#[rstest::rstest]
#[tracing_test::traced_test]
fn draft_html5s_fixtures(
    #[files("tests/fixtures/source/html5s/embedded/draft/*.adoc")] path: PathBuf,
) -> Result<(), Error> {
    run_fixture_test(
        &path,
        Path::new("tests/fixtures/expected/html5s/embedded/draft"),
        HtmlVariant::Semantic,
        true,
        CompatibilityMode::Draft,
    )
}

/// A fixture parsed through an extension registry must render exactly as the
/// ordinary parse does, with the same parser and converter warnings.
fn assert_streamed_fixture_parity(
    path: &Path,
    mode: CompatibilityMode,
    variant: HtmlVariant,
    embedded: bool,
) -> Result<(), Error> {
    let options = ParserOptions::builder()
        .with_compatibility_mode(mode)
        .with_safe_mode(SafeMode::Unsafe)
        .build()?;
    let ordinary = parse_fixture_with_options(path, &options)?;
    let streamed = parse_fixture_streamed(path, &options)?;
    let name = format!("{} ({mode:?})", path.display());
    pretty_assertions::assert_eq!(
        ordinary.warnings(),
        streamed.warnings(),
        "parser warnings for {name}"
    );
    let expected = support::render_document(ordinary.document(), variant, embedded)?;
    let actual = support::render_document(streamed.document(), variant, embedded)?;
    pretty_assertions::assert_eq!(
        String::from_utf8(expected.output)?,
        String::from_utf8(actual.output)?,
        "HTML for {name}"
    );
    pretty_assertions::assert_eq!(
        expected.warnings,
        actual.warnings,
        "converter warnings for {name}"
    );
    Ok(())
}

#[rstest::rstest]
fn streamed_fixtures_render_identically(
    #[files("tests/fixtures/source/html/embedded/*.adoc")] path: PathBuf,
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    assert_streamed_fixture_parity(&path, mode, HtmlVariant::Standard, true)
}

#[rstest::rstest]
fn streamed_standalone_fixtures_render_identically(
    #[files("tests/fixtures/source/html/standalone/*.adoc")] path: PathBuf,
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    assert_streamed_fixture_parity(&path, mode, HtmlVariant::Standard, false)
}

#[rstest::rstest]
fn streamed_html5s_fixtures_render_identically(
    #[files("tests/fixtures/source/html5s/embedded/*.adoc")] path: PathBuf,
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    assert_streamed_fixture_parity(&path, mode, HtmlVariant::Semantic, true)
}

#[rstest::rstest]
fn streamed_html5s_standalone_fixtures_render_identically(
    #[files("tests/fixtures/source/html5s/standalone/*.adoc")] path: PathBuf,
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    assert_streamed_fixture_parity(&path, mode, HtmlVariant::Semantic, false)
}

/// Helper: convert an `AsciiDoc` string to full-page HTML with custom attributes.
fn convert_string(input: &str, extra_attrs: &[(&str, AttributeValue)]) -> Result<String, Error> {
    convert_string_with_variant(input, extra_attrs, HtmlVariant::Standard)
}

fn convert_string_with_variant(
    input: &str,
    extra_attrs: &[(&str, AttributeValue)],
    variant: HtmlVariant,
) -> Result<String, Error> {
    convert_string_with_warnings(input, extra_attrs, variant).map(|(html, _)| html)
}

fn convert_string_with_warnings(
    input: &str,
    extra_attrs: &[(&str, AttributeValue)],
    variant: HtmlVariant,
) -> Result<(String, Vec<acdc_converters_core::Warning>), Error> {
    let mut attrs = HashMap::<Cow<'_, str>, AttributeValue<'_>>::new();
    for (k, v) in extra_attrs {
        attrs.insert((*k).into(), v.clone());
    }
    let parser_options = ParserOptions::from_attributes(attrs)?;
    let parsed = parse(input, &parser_options)?;
    let doc = parsed.document();
    let converter_options = ConverterOptions::builder()
        .generator_metadata(GeneratorMetadata::new("acdc", "0.1.0"))
        .build();
    let converter = Converter::new_with_variant(
        converter_options,
        ParserOptions::builder()
            .with_attributes(acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs()),
        variant,
    )?;
    let render_options = RenderOptions::default();
    let mut output = Vec::new();
    let mut warnings = Vec::new();
    let source = WarningSource::new("html");
    let mut diagnostics = Diagnostics::new(&source, &mut warnings);
    converter.convert_to_writer(doc, &mut output, &render_options, &mut diagnostics)?;
    Ok((String::from_utf8(output)?, warnings))
}

#[test]
fn stem_formulas_are_literal_text_in_both_html_variants() -> Result<(), Error> {
    let source = ":stem: tex\n:value: expanded\n\nstem:[{value} <x> & z]\n\n[asciimath]\n++++\na < b & c\n++++";
    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        let html = convert_string_with_variant(source, &[], variant)?;
        assert!(html.contains("\\({value} &lt;x&gt; &amp; z\\)"), "{html}");
        assert!(html.contains("\\$a &lt; b &amp; c\\$"), "{html}");
    }
    Ok(())
}

#[test]
fn stem_attribute_substitutions_do_not_turn_formula_text_into_html() -> Result<(), Error> {
    let source = ":formula: x < y & z\n\n[stem,subs=\"+attributes\"]\n++++\n{formula}\n++++";
    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        let html = convert_string_with_variant(source, &[], variant)?;
        assert!(html.contains("\\$x &lt; y &amp; z\\$"), "{html}");
    }
    Ok(())
}

#[test]
fn stem_block_substitution_none_retains_authored_html() -> Result<(), Error> {
    let source = "[stem,subs=none]\n++++\n<i>x</i>\n++++";
    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        let html = convert_string_with_variant(source, &[], variant)?;
        assert!(html.contains("\\$<i>x</i>\\$"), "{html}");
    }
    Ok(())
}

#[test]
fn standalone_description_and_keywords_are_escaped_when_present() -> Result<(), Error> {
    let populated = "= Metadata Test\n:description: Five < six & \"quoted\"\n:keywords: alpha, <beta>, gamma & delta\n\nBody.\n";
    let empty = "= Empty Metadata\n:description:\n:keywords:\n\nBody.\n";
    let unset = "= Unset Metadata\n\nBody.\n";

    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        let html = convert_string_with_variant(populated, &[], variant)?;
        assert!(
            html.contains(
                "<meta name=\"description\" content=\"Five &lt; six &amp; &quot;quoted&quot;\">"
            ),
            "{variant}: {html}"
        );
        assert!(
            html.contains(
                "<meta name=\"keywords\" content=\"alpha, &lt;beta&gt;, gamma &amp; delta\">"
            ),
            "{variant}: {html}"
        );

        let html = convert_string_with_variant(empty, &[], variant)?;
        assert!(
            html.contains("<meta name=\"description\" content=\"\">")
                && html.contains("<meta name=\"keywords\" content=\"\">"),
            "{variant}: {html}"
        );

        let html = convert_string_with_variant(unset, &[], variant)?;
        assert!(
            !html.contains("<meta name=\"description\""),
            "{variant}: {html}"
        );
        assert!(
            !html.contains("<meta name=\"keywords\""),
            "{variant}: {html}"
        );
    }
    Ok(())
}

#[test]
fn deprecated_role_warning_is_returned_in_conversion_result() -> Result<(), Error> {
    let parser_options = ParserOptions::default();
    let parsed = parse("[big]#large#\n", &parser_options)?;
    let doc = parsed.document();
    let converter_options = ConverterOptions::builder().embedded(true).build();
    let converter = Converter::new_with_variant(
        converter_options,
        ParserOptions::builder()
            .with_attributes(acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs()),
        HtmlVariant::Standard,
    )?;
    let output_path = temp_output_path("html-warning", "html");

    let result = converter.convert_to_file(doc, None, &output_path)?;
    let _ = std::fs::remove_file(&output_path);

    assert!(result.warnings().iter().any(|warning| {
        warning.source.converter == "html"
            && warning.source.variant.as_deref() == Some("standard")
            && warning.message.contains("deprecated role `big`")
    }));
    Ok(())
}

#[test]
fn deprecated_role_warning_ignores_roles_joined_by_other_unicode_spaces() -> Result<(), Error> {
    let (html, warnings) = convert_string_with_warnings(
        "[big\u{a0}note]#joined# [small big]#split#\n",
        &[],
        HtmlVariant::Standard,
    )?;

    assert!(html.contains("class=\"big\u{a0}note\""), "{html}");
    let deprecated = warnings
        .iter()
        .filter(|warning| warning.message.contains("deprecated role"))
        .map(|warning| warning.message.as_ref())
        .collect::<Vec<_>>();
    assert_eq!(
        deprecated,
        ["deprecated role `small`", "deprecated role `big`"],
        "{warnings:?}"
    );
    Ok(())
}

#[test]
fn id_only_highlight_renders_as_a_plain_target_span() -> Result<(), Error> {
    let html = convert_string("[#mark-id]#marked text#\n", &[])?;

    assert!(
        html.contains("<span id=\"mark-id\">marked text</span>"),
        "{html}"
    );
    assert!(!html.contains("<mark id=\"mark-id\">"), "{html}");
    Ok(())
}

#[test]
fn reference_label_is_rendered_through_the_inline_pipeline() -> Result<(), Error> {
    // A label is inline content: its markup renders and its characters are
    // escaped, exactly as asciidoctor does.
    let html = convert_string(
        "Some [[bold,*Bold* label]]text.\n\n\
         Some [[unsafe,<script>alert(1)</script>]]text.\n\n\
         Some [[chars,A & B <tag> \"q\"]]text.\n\n\
         Refs: <<bold>>, <<unsafe>>, <<chars>>.\n",
        &[],
    )?;

    assert!(
        html.contains("<a href=\"#bold\"><strong>Bold</strong> label</a>"),
        "{html}"
    );
    assert!(
        html.contains("<a href=\"#unsafe\">&lt;script&gt;alert(1)&lt;/script&gt;</a>"),
        "{html}"
    );
    assert!(
        html.contains("<a href=\"#chars\">A &amp; B &lt;tag&gt; \"q\"</a>"),
        "{html}"
    );
    Ok(())
}

#[test]
fn a_cross_reference_inside_reference_text_is_not_a_nested_link() -> Result<(), Error> {
    // An `<a>` cannot nest, and the resolution must terminate.
    let html = convert_string(
        "[[a]]\n.See <<a>> again\n====\nbody\n====\n\nRef: <<a>>.\n",
        &[],
    )?;

    assert!(
        html.contains("Ref: <a href=\"#a\">See [a] again</a>."),
        "{html}"
    );
    Ok(())
}

#[test]
fn interdocument_xref_macros_do_not_link_to_matching_local_titles() -> Result<(), Error> {
    let input = "Empty: xref:Other.adoc[].\n\nExplicit: xref:Other.adoc[Other].\n\nShorthand: <<Other.adoc>>.\n\nFragment: xref:Foo#Bar[].\n\n== Other.adoc\n\n== Foo#Bar\n";

    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        let parsed = parse(input, &ParserOptions::default())?;
        let doc = parsed.document();
        let converter = Converter::new_with_variant(
            ConverterOptions::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
            ),
            variant,
        )?;
        let mut output = Vec::new();
        let mut warnings = Vec::new();
        let source = WarningSource::new("html");
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        converter.convert_to_writer(
            doc,
            &mut output,
            &RenderOptions::default(),
            &mut diagnostics,
        )?;
        let html = String::from_utf8(output)?;

        for expected in [
            "Empty: <a href=\"Other.html\">Other.html</a>.",
            "Explicit: <a href=\"Other.html\">Other</a>.",
            "Shorthand: <a href=\"#_other_adoc\">Other.adoc</a>.",
            "Fragment: <a href=\"Foo.html#Bar\">Foo.html</a>.",
        ] {
            assert!(html.contains(expected), "expected {expected:?} in {html}");
        }
    }
    Ok(())
}

#[test]
fn xref_macro_role_becomes_the_link_class() -> Result<(), Error> {
    let input = "Auto: xref:fig[role=r].\n\nText: xref:fig[Text,role=\"a b\"].\n\n\
                 Styled: xref:fig[xrefstyle=short,role=r].\n\nEmpty: xref:fig[role=].\n\n\
                 External: xref:other.adoc#sec[role=r].\n\nExternal text: xref:other.adoc#sec[Other,role=r].\n\n\
                 Missing: xref:missing[role=r].\n\nShorthand: <<fig,role=r>>.\n\n\
                 [[fig]]\n.A figure\nimage::f.png[]\n";

    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        let html = convert_string_with_variant(input, &[], variant)?;
        for expected in [
            "Auto: <a href=\"#fig\" class=\"r\">A figure</a>.",
            "Text: <a href=\"#fig\" class=\"a b\">Text</a>.",
            "Styled: <a href=\"#fig\" class=\"r\">Figure 1</a>.",
            // asciidoctor writes `class=""`; an empty class is left out here,
            // as it is for a `link:` macro, which renders the same.
            "Empty: <a href=\"#fig\">A figure</a>.",
            "External: <a href=\"other.html#sec\" class=\"r\">other.html</a>.",
            "External text: <a href=\"other.html#sec\" class=\"r\">Other</a>.",
            "Missing: <a href=\"#missing\" class=\"r\">[missing]</a>.",
            "Shorthand: <a href=\"#fig\">role=r</a>.",
        ] {
            assert!(html.contains(expected), "expected {expected:?} in {html}");
        }
    }
    Ok(())
}

#[test]
fn passthroughs_are_restored_before_natural_xref_resolution() -> Result<(), Error> {
    let input = "Title macro: <<Pass raw Title>>.\nTitle plus: <<Plus raw Title>>.\nTarget macro: <<Target pass:[raw] Title>>.\nTarget plus: <<Target +raw+ Title>>.\nMissing macro: <<Missing pass:[raw] Title>>.\nMissing plus: <<Missing +raw+ Title>>.\nControl: <<Control Title>>.\n\n== Pass pass:[raw] Title\n\n== Plus +raw+ Title\n\n== Target raw Title\n\n== Control Title\n";

    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        let parsed = parse(input, &ParserOptions::default())?;
        let doc = parsed.document();
        let converter = Converter::new_with_variant(
            ConverterOptions::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
            ),
            variant,
        )?;
        let mut output = Vec::new();
        let mut warnings = Vec::new();
        let source = WarningSource::new("html");
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        converter.convert_to_writer(
            doc,
            &mut output,
            &RenderOptions::default(),
            &mut diagnostics,
        )?;
        let html = String::from_utf8(output)?;

        for expected in [
            "Title macro: <a href=\"#_pass_raw_title\">Pass raw Title</a>.",
            "Title plus: <a href=\"#_plus_raw_title\">Plus raw Title</a>.",
            "Target macro: <a href=\"#Target raw Title\">[Target raw Title]</a>.",
            "Target plus: <a href=\"#Target raw Title\">[Target raw Title]</a>.",
            "Missing macro: <a href=\"#Missing raw Title\">[Missing raw Title]</a>.",
            "Missing plus: <a href=\"#Missing raw Title\">[Missing raw Title]</a>.",
            "Control: <a href=\"#_control_title\">Control Title</a>.",
        ] {
            assert!(html.contains(expected), "expected {expected:?} in {html}");
        }
        assert!(!html.contains('\u{fffd}'), "{html}");
    }
    Ok(())
}

#[test]
fn captioned_cross_references_honor_source_order_xrefstyle() -> Result<(), Error> {
    let html = convert_string(
        ":figure-caption: BeforeFigure\n:table-caption: BeforeTable\n:xrefstyle: short\n\nForward short: <<figure-target>> and <<table-target>>.\n\n:xrefstyle: full\n\nForward full: <<figure-target>> and <<table-target>>.\n\n:figure-caption: TargetFigure\n:table-caption: TargetTable\n\n[[figure-target]]\n.A figure title\nimage::figure.svg[]\n\n[[table-target]]\n.A table title\n|===\n|Cell\n|===\n\n:figure-caption: AfterFigure\n:table-caption: AfterTable\n:xrefstyle: short\n\nBackward short: <<figure-target>> and <<table-target>>.\n\n:xrefstyle: full\n\nBackward full: <<figure-target>> and <<table-target>>.\n",
        &[],
    )?;

    for expected in [
        "Forward short: <a href=\"#figure-target\">TargetFigure 1</a> and <a href=\"#table-target\">BeforeTable 1</a>",
        "Forward full: <a href=\"#figure-target\">TargetFigure 1, &#8220;A figure title&#8221;</a> and <a href=\"#table-target\">BeforeTable 1, &#8220;A table title&#8221;</a>",
        "Backward short: <a href=\"#figure-target\">TargetFigure 1</a> and <a href=\"#table-target\">AfterTable 1</a>",
        "Backward full: <a href=\"#figure-target\">TargetFigure 1, &#8220;A figure title&#8221;</a> and <a href=\"#table-target\">AfterTable 1, &#8220;A table title&#8221;</a>",
    ] {
        assert!(html.contains(expected), "expected {expected:?} in {html}");
    }
    Ok(())
}

#[test]
fn ordered_lists_can_start_at_zero() -> Result<(), Error> {
    let html = convert_string("[start=0]\n. zero\n. one\n", &[])?;
    assert!(html.contains(r#"<ol class="arabic" start="0">"#), "{html}");
    Ok(())
}

#[test]
fn explicit_ordered_list_numbering_styles() -> Result<(), Error> {
    // An explicit `[<style>]` on an ordered list sets the CSS class (and `<ol type>`
    // where applicable), overriding the depth-derived default. Matches asciidoctor.
    let cases = [
        ("arabic", "<ol class=\"arabic\">"),
        ("decimal", "<ol class=\"decimal\">"),
        ("loweralpha", "<ol class=\"loweralpha\" type=\"a\">"),
        ("upperalpha", "<ol class=\"upperalpha\" type=\"A\">"),
        ("lowerroman", "<ol class=\"lowerroman\" type=\"i\">"),
        ("upperroman", "<ol class=\"upperroman\" type=\"I\">"),
        ("lowergreek", "<ol class=\"lowergreek\">"),
    ];
    for (style, expected_ol) in cases {
        let html = convert_string(&format!("[{style}]\n. one\n. two\n"), &[])?;
        assert!(
            html.contains(expected_ol),
            "style `{style}` should render `{expected_ol}`:\n{html}"
        );
        assert!(
            html.contains(&format!("<div class=\"olist {style}\">")),
            "style `{style}` should render `<div class=\"olist {style}\">`:\n{html}"
        );
    }
    Ok(())
}

#[test]
fn none_ordered_list_style_suppresses_marker() -> Result<(), Error> {
    let html = convert_string(". numbered\n\n[none]\n. unmarked\n", &[])?;

    assert!(html.contains("<div class=\"olist none\">"), "{html}");
    assert!(html.contains("<ol class=\"none\">"), "{html}");
    Ok(())
}

#[test]
fn markerless_ordered_list_styles_preserve_their_classes() -> Result<(), Error> {
    for style in ["no-bullet", "unstyled", "unnumbered"] {
        let html = convert_string(&format!("[{style}]\n. unmarked\n"), &[])?;

        assert!(
            html.contains(&format!("<div class=\"olist {style}\">")),
            "{html}"
        );
        assert!(html.contains(&format!("<ol class=\"{style}\">")), "{html}");
    }
    Ok(())
}

#[test]
fn unordered_list_styles_preserve_their_classes() -> Result<(), Error> {
    for style in [
        "none",
        "no-bullet",
        "unstyled",
        "unnumbered",
        "disc",
        "circle",
        "square",
    ] {
        let html = convert_string(&format!("[{style}]\n* item\n"), &[])?;

        assert!(
            html.contains(&format!("<div class=\"ulist {style}\">")),
            "{html}"
        );
        assert!(html.contains(&format!("<ul class=\"{style}\">")), "{html}");
    }
    Ok(())
}

#[test]
fn checklist_styles_stay_on_the_wrapper() -> Result<(), Error> {
    for style in ["none", "no-bullet", "unstyled"] {
        let html = convert_string(&format!("[{style}]\n* [ ] task\n"), &[])?;

        assert!(
            html.contains(&format!("<div class=\"ulist checklist {style}\">")),
            "{html}"
        );
        assert!(html.contains("<ul class=\"checklist\">"), "{html}");
    }
    Ok(())
}

#[test]
fn preface_subsections_are_not_numbered() -> Result<(), Error> {
    // Issue #408: with :sectnums:, subsections of a [preface] must stay
    // unnumbered (asciidoctor does not emit "0.1." before them), while a normal
    // chapter after the preface still numbers from 1.
    let input = "= Title\n:sectnums:\n\n[preface]\n== Introduction\n\nintro\n\n=== Features\n\nfeatures\n\n== Real Chapter\n\ntext\n";
    let html = convert_string(input, &[])?;

    assert!(
        html.contains("<h3 id=\"_features\">Features</h3>"),
        "preface subsection should be unnumbered:\n{html}"
    );
    assert!(
        html.contains("<h2 id=\"_introduction\">Introduction</h2>"),
        "preface itself should be unnumbered:\n{html}"
    );
    assert!(
        html.contains("<h2 id=\"_real_chapter\">1. Real Chapter</h2>"),
        "normal chapter after preface should still number from 1:\n{html}"
    );
    Ok(())
}

/// Same document as the parser's `unset_sectids_leave_headings_without_generated_ids`.
const SECTIDS_UNSET: &str = "= Doc\n:sectids!:\n:toc:\n\n== Plain section\n\nSee <<_plain_section>>, <<explicit>> and <<_later_section>>.\n\n[[explicit]]\n== Explicit id\n\n[discrete]\n== Discrete heading\n\n=== Nested plain\n\n:sectids:\n\n== Later section\n\n[discrete]\n== Later discrete\n";

#[rstest::rstest]
fn unset_sectids_leave_headings_without_ids(
    #[values(HtmlVariant::Standard, HtmlVariant::Semantic)] variant: HtmlVariant,
) -> Result<(), Error> {
    let html = convert_string_with_variant(SECTIDS_UNSET, &[], variant)?;

    for id in ["_plain_section", "_discrete_heading", "_nested_plain"] {
        assert!(
            !html.contains(&format!("id=\"{id}\"")),
            "{id} must not be generated with sectids unset:\n{html}"
        );
    }
    for id in ["explicit", "_later_section", "_later_discrete"] {
        assert!(
            html.contains(&format!("id=\"{id}\"")),
            "{id} should be kept:\n{html}"
        );
    }
    // Nothing links to `_nested_plain`, so any link to it would come from the TOC.
    assert!(
        !html.contains("href=\"#_nested_plain\""),
        "the TOC must not link to an ID that doesn't exist:\n{html}"
    );
    // Asciidoctor renders a reference to the would-be ID as unresolved.
    assert!(
        html.contains("<a href=\"#_plain_section\">[_plain_section]</a>"),
        "a reference to a generated ID must stay unresolved:\n{html}"
    );
    assert!(
        html.contains("<a href=\"#explicit\">Explicit id</a>")
            && html.contains("<a href=\"#_later_section\">Later section</a>"),
        "references to existing IDs should resolve:\n{html}"
    );

    if variant == HtmlVariant::Standard {
        for expected in [
            "<h2>Plain section</h2>",
            "<h2 class=\"discrete\">Discrete heading</h2>",
            "<h3>Nested plain</h3>",
            "<h2 id=\"_later_discrete\" class=\"discrete\">Later discrete</h2>",
            "<a href=\"#\">Plain section</a>",
            "<a href=\"#\">Nested plain</a>",
        ] {
            assert!(html.contains(expected), "missing `{expected}`:\n{html}");
        }
    }
    Ok(())
}

#[rstest::rstest]
fn sectanchors_with_sectids_unset_link_only_headings_with_ids(
    #[values(HtmlVariant::Standard, HtmlVariant::Semantic)] variant: HtmlVariant,
) -> Result<(), Error> {
    let html = convert_string_with_variant(
        "= Doc\n:sectids!:\n:sectanchors: after\n\n== No ID\n\nBody.\n\n[id=\"a&b\"]\n== Named\n\nBody.\n",
        &[],
        variant,
    )?;
    assert!(html.contains("<h2>No ID</h2>"), "{html}");
    let named = match variant {
        HtmlVariant::Standard => {
            r##"<h2 id="a&amp;b">Named<a class="anchor" href="#a&amp;b"></a></h2>"##
        }
        HtmlVariant::Semantic => {
            r##"<h2 id="a&amp;b"><a class="anchor" href="#a&amp;b" aria-hidden="true"></a>Named</h2>"##
        }
    };
    assert!(html.contains(named), "{html}");
    Ok(())
}

// SC-614
/// With `sectids` unset, the TOC link of a heading that ends with an anchor
/// (`== Target [[myid]]`) still reaches an ID in the heading. Asciidoctor links
/// it to `#myid`.
#[rstest::rstest]
fn unset_sectids_keep_toc_links_to_headings_with_a_trailing_anchor(
    #[values(HtmlVariant::Standard, HtmlVariant::Semantic)] variant: HtmlVariant,
) -> Result<(), Error> {
    let html = convert_string_with_variant(
        "= Doc\n:toc:\n:sectids!:\n\n== Target [[myid]]\n\nBody.\n",
        &[],
        variant,
    )?;
    let fragment = html
        .split("<a href=\"#")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .ok_or_else(|| format!("missing TOC link:\n{html}"))?;
    let heading = html
        .split("<h2")
        .skip(1)
        .filter_map(|heading| heading.split("</h2>").next())
        .find(|heading| heading.contains("Target"))
        .ok_or_else(|| format!("missing heading:\n{html}"))?;
    assert!(
        !fragment.is_empty() && heading.contains(&format!("id=\"{fragment}\"")),
        "the TOC link `#{fragment}` must reach the heading `<h2{heading}</h2>`"
    );
    Ok(())
}

#[cfg(feature = "highlighting")]
mod syntax_highlighting {
    use super::*;

    #[rstest::rstest]
    fn source_highlighter_fallback_warns_once(
        #[values("rouge", "highlight.js", "syntect", "gialo")] name: &str,
        #[values(HtmlVariant::Standard, HtmlVariant::Semantic)] variant: HtmlVariant,
    ) -> Result<(), Error> {
        let blocks = "[source,rust]\n----\nfn main() {}\n----\n\n".repeat(2);
        let render = |value: &str| {
            convert_string_with_warnings(
                &format!(":source-highlighter: {value}\n\n{blocks}"),
                &[],
                variant,
            )
        };
        let (expected, warnings) = render("giallo")?;
        assert!(warnings.is_empty(), "{warnings:?}");
        let (html, warnings) = render(name)?;
        assert_eq!(html, expected);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        let warning = warnings.first().ok_or("missing fallback warning")?;
        assert!(warning.message.contains(&format!("'{name}'")));
        assert!(warning.message.contains("only supports giallo"));
        assert!(
            warning
                .advice()
                .is_some_and(|text| text.contains(":source-highlighter: giallo"))
        );
        Ok(())
    }

    #[rstest::rstest]
    fn source_highlighter_controls_code_and_styles(
        #[values("inline", "class")] mode: &str,
    ) -> Result<(), Error> {
        let render = |attr: &str| {
            convert_string_with_warnings(
                &format!(
                    "= Test\n:highlight-css: {mode}\n{attr}\n\n[source,rust]\n----\nfn main() {{}}\n----\n"
                ),
                &[],
                HtmlVariant::Standard,
            )
        };
        let (plain, _) = render(":source-highlighter!:")?;
        let (highlighted, _) = render(":source-highlighter: giallo")?;
        assert_ne!(highlighted, plain);
        for (attr, expected) in [
            (":source-highlighter: none", plain),
            (":source-highlighter:", highlighted),
        ] {
            let (html, warnings) = render(attr)?;
            assert!(warnings.is_empty(), "{warnings:?}");
            assert_eq!(html, expected);
        }
        Ok(())
    }

    #[rstest::rstest]
    fn long_source_lines_fall_back_without_losing_text_or_callouts(
        #[values("inline", "class")] mode: &str,
        #[values(HtmlVariant::Standard, HtmlVariant::Semantic)] variant: HtmlVariant,
    ) -> Result<(), Error> {
        let payload = "x".repeat(acdc_converters_core::code::highlighting::MAX_LINE_BYTES);
        let block = format!(
            "[source,javascript,linenums,highlight=2]\n----\nconst value = \"<&> 日本語\";{payload} // <1>\nconst next = true; // <2>\n----\n\n<1> First.\n<2> Second.\n\n"
        );
        let input = format!(":source-highlighter: giallo\n:icons: font\n\n{block}{block}");
        let (html, warnings) = convert_string_with_warnings(
            &input,
            &[("highlight-css", AttributeValue::String(mode.into()))],
            variant,
        )?;
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        let warning = warnings.first().ok_or("missing line-limit warning")?;
        assert_eq!(warning.source.converter, "html");
        assert!(warning.message.contains("16384 bytes"), "{warning:?}");
        assert!(warning.advice().is_some());
        assert!(html.contains(&format!(
            "const value = &quot;&lt;&amp;&gt; 日本語&quot;;{payload}"
        )));
        assert!(html.contains("const next = true;"));
        for number in [1, 2] {
            assert!(html.contains(&format!("data-value=\"{number}\"")));
        }
        assert!(html.contains("class=\"linenotable\""));
        assert!(html.contains("class=\"hll"));
        Ok(())
    }

    #[rstest::rstest]
    fn unused_inline_highlighting_does_not_validate_the_theme_or_write_css(
        #[values(false, true)] linkcss: bool,
        #[values(HtmlVariant::Standard, HtmlVariant::Semantic)] variant: HtmlVariant,
    ) -> Result<(), Error> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("plain.html");
        let options = ParserOptions::builder()
            .with_attribute("source-highlighter", "giallo")
            .with_attribute("highlight-style", "missing-theme")
            .with_attribute("linkcss", linkcss)
            .build()?;
        let parsed = parse("= Plain\n\nA paragraph.\n", &options)?;
        let doc = parsed.document();
        let converter = Converter::new_with_variant(
            ConverterOptions::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
            ),
            variant,
        )?;
        let mut output = Vec::new();
        let mut warnings = Vec::new();
        let source = WarningSource::new("html");
        converter.write_to(
            doc,
            &mut output,
            None,
            Some(&path),
            &mut Diagnostics::new(&source, &mut warnings),
        )?;
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(!temp.path().join("acdc-highlight.css").exists());
        assert!(String::from_utf8(output)?.contains("A paragraph."));
        Ok(())
    }

    #[cfg(feature = "terminal")]
    #[rstest::rstest]
    fn terminal_preview_reports_long_source_line_fallback(
        #[values(HtmlVariant::Standard, HtmlVariant::Semantic)] variant: HtmlVariant,
    ) -> Result<(), Error> {
        let payload = "x".repeat(acdc_converters_core::code::highlighting::MAX_LINE_BYTES + 1);
        let input = format!(":acdc-terminal:\n\n[source,bash]\n----\n{payload}\n----\n");
        let parsed = parse(&input, &ParserOptions::default())?;
        let doc = parsed.document();
        let converter = Converter::new_with_variant(
            ConverterOptions::builder()
                .safe_mode(SafeMode::Unsafe)
                .build(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
            ),
            variant,
        )?;
        let mut output = Vec::new();
        let mut warnings = Vec::new();
        let source = WarningSource::new("html");
        acdc_converters_core::pipeline::Pipeline::new(converter)
            .with_extensions(acdc_converters_html::terminal_extension())
            .write_to(
                doc,
                &mut output,
                None,
                None,
                &mut Diagnostics::new(&source, &mut warnings),
            )?;
        let html = String::from_utf8(output)?;
        assert!(html.contains("terminal-view"));
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        let warning = warnings
            .first()
            .ok_or("missing preview line-limit warning")?;
        assert!(warning.message.contains("16384 bytes"), "{warning:?}");
        assert!(warning.advice().is_some());
        Ok(())
    }

    #[rstest::rstest]
    #[case::light(("github-light", "#24292E", "#FFFFFF", "#D73A49"))]
    #[case::dark(("github-dark", "#E1E4E8", "#24292E", "#F97583"))]
    fn theme_base_colors_apply_to_the_code_block(
        #[case] theme: (&str, &str, &str, &str),
        #[values("inline", "class")] mode: &str,
        #[values(HtmlVariant::Standard, HtmlVariant::Semantic)] variant: HtmlVariant,
        #[values(false, true)] embedded: bool,
        #[values(false, true)] numbered: bool,
    ) -> Result<(), Error> {
        let (theme_name, foreground, background, keyword) = theme;
        let linenums = if numbered { ",linenums" } else { "" };
        let input = format!(
            ":source-highlighter: giallo\n\n[source%nowrap,typescript{linenums}]\n----\ninterface User {{ name: string }}\nconst value = \"<&>\";\n----\n"
        );
        // Select a theme opposite to the page so inheriting page colors fails.
        let options = ParserOptions::builder()
            .with_attribute("dark-mode", theme_name == "github-light")
            .with_attribute("highlight-style", theme_name)
            .with_attribute("highlight-css", mode)
            .build()?;
        let parsed = parse(&input, &options)?;
        let doc = parsed.document();
        let converter = Converter::new_with_variant(
            ConverterOptions::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
            ),
            variant,
        )?;
        let mut output = Vec::new();
        let mut warnings = Vec::new();
        let source = WarningSource::new("html");
        converter.convert_to_writer(
            doc,
            &mut output,
            &RenderOptions {
                embedded,
                ..RenderOptions::default()
            },
            &mut Diagnostics::new(&source, &mut warnings),
        )?;
        let html = String::from_utf8(output)?;
        let pre = html
            .split_once("<pre ")
            .and_then(|(_, rest)| rest.split_once('>'))
            .map(|(attributes, _)| attributes)
            .ok_or("missing code block")?;
        assert!(pre.contains("nowrap"), "{pre}");
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(html.contains("&lt;&amp;&gt;"), "{html}");
        assert_eq!(html.contains("class=\"linenotable\""), numbered);
        if mode == "inline" {
            assert!(pre.contains(&format!("color: {foreground};")), "{pre}");
            assert!(
                pre.contains(&format!("background-color: {background};")),
                "{pre}"
            );
            assert!(
                html.contains(&format!(
                    "<span style=\"color: {keyword};\">interface</span>"
                )),
                "{html}"
            );
        } else {
            assert!(pre.contains("syntax-code"), "{pre}");
            assert!(!pre.contains("style="), "{pre}");
            if !embedded {
                assert!(html.contains("pre.highlight.syntax-code,"), "{html}");
                assert!(
                    html.contains(".listingblock > .content > pre.syntax-code {"),
                    "{html}"
                );
                assert!(html.contains(&format!("  color: {foreground};")), "{html}");
                assert!(
                    html.contains(&format!("  background-color: {background};")),
                    "{html}"
                );
            }
        }
        Ok(())
    }

    #[rstest::rstest]
    fn unknown_themes_warn_without_disabling_highlighting(
        #[values("inline", "class")] mode: &str,
        #[values(HtmlVariant::Standard, HtmlVariant::Semantic)] variant: HtmlVariant,
    ) -> Result<(), Error> {
        let input = format!("{SOURCE_BLOCK}\n{SOURCE_BLOCK}");
        let attributes = [
            (
                "highlight-style",
                AttributeValue::String("missing-theme".into()),
            ),
            ("highlight-css", AttributeValue::String(mode.into())),
        ];
        let (actual, warnings) = convert_string_with_warnings(&input, &attributes, variant)?;
        let expected = convert_string_with_variant(
            &input,
            &[("highlight-css", AttributeValue::String(mode.into()))],
            variant,
        )?;
        assert_eq!(actual, expected);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        let warning = warnings.first().ok_or("missing theme warning")?;
        assert_eq!(warning.source.converter, "html");
        assert!(warning.message.contains("missing-theme"), "{warning:?}");
        assert!(warning.message.contains("github-light"), "{warning:?}");
        assert!(warning.advice().is_some(), "{warning:?}");
        Ok(())
    }

    #[test]
    fn unrecognized_highlighting_attributes_are_ignored() -> Result<(), Error> {
        for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
            let expected = convert_string_with_variant(SOURCE_BLOCK, &[], variant)?;
            let attributes = [
                (
                    "syntect-style",
                    AttributeValue::String("solarized-dark".into()),
                ),
                ("syntect-css", AttributeValue::String("class".into())),
            ];
            let (actual, warnings) =
                convert_string_with_warnings(SOURCE_BLOCK, &attributes, variant)?;
            assert_eq!(actual, expected);
            assert!(warnings.is_empty(), "{warnings:?}");
        }
        Ok(())
    }

    #[test]
    fn unknown_theme_uses_dark_fallback_for_linked_output() -> Result<(), Error> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("document.html");
        let options = ParserOptions::builder()
            .with_attribute("highlight-style", "missing-theme")
            .with_attribute("highlight-css", "class")
            .with_attribute("dark-mode", true)
            .with_attribute("linkcss", true)
            .build()?;
        let parsed = parse(SOURCE_BLOCK, &options)?;
        let doc = parsed.document();
        let converter = Converter::new(
            ConverterOptions::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
            ),
        )?;
        let mut output = Vec::new();
        let mut warnings = Vec::new();
        let source = WarningSource::new("html");
        converter.write_to(
            doc,
            &mut output,
            None,
            Some(&path),
            &mut Diagnostics::new(&source, &mut warnings),
        )?;
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        let css = read_to_string(temp.path().join("acdc-highlight.css"))?;
        assert!(css.contains("background-color: #24292E;"), "{css}");
        assert!(String::from_utf8(output)?.contains("syntax-code"));
        Ok(())
    }

    #[rstest::rstest]
    #[case(
        ":highlight-style: github-light\n:highlight-css: inline\n",
        "github-light",
        "inline"
    )]
    #[case(":highlight-style:\n:highlight-css:\n", "github-light", "inline")]
    #[case(":highlight-style!:\n:highlight-css!:\n", "github-light", "inline")]
    #[case(
        ":!highlight-style:\n:!highlight-css:\n:dark-mode:\n",
        "github-dark",
        "inline"
    )]
    #[case(
        ":highlight-style: solarized-dark\n:highlight-css: class\n",
        "solarized-dark",
        "class"
    )]
    fn highlight_settings_use_defaults_for_empty_or_unset_values(
        #[case] primary: &str,
        #[case] theme: &str,
        #[case] mode: &str,
    ) -> Result<(), Error> {
        let input = format!("{primary}{SOURCE_BLOCK}");
        let (actual, warnings) = convert_string_with_warnings(&input, &[], HtmlVariant::Standard)?;
        let expected = convert_string(
            &input,
            &[
                ("highlight-style", AttributeValue::String(theme.into())),
                ("highlight-css", AttributeValue::String(mode.into())),
            ],
        )?;
        assert_eq!(actual, expected);
        assert!(warnings.is_empty(), "{warnings:?}");
        Ok(())
    }

    const SOURCE_BLOCK: &str = r#":source-highlighter: giallo

[source,rust]
----
fn main() {
    println!("hello");
}
----
"#;

    #[test]
    fn linked_highlight_stylesheet_matches_embedded_theme() -> Result<(), Error> {
        for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
            let attributes = [
                ("highlight-css", AttributeValue::String("class".into())),
                (
                    "highlight-style",
                    AttributeValue::String("solarized-dark".into()),
                ),
            ];
            let canonical = convert_string_with_variant(SOURCE_BLOCK, &attributes, variant)?;
            let temp = tempfile::tempdir()?;
            let path = temp.path().join("document.html");
            let parser_options = ParserOptions::builder()
                .with_attributes(attributes)
                .with_attribute("linkcss", true)
                .with_attribute("stylesdir", "css")
                .build()?;
            let parsed = parse(SOURCE_BLOCK, &parser_options)?;
            let doc = parsed.document();
            let converter = Converter::new_with_variant(
                ConverterOptions::default(),
                ParserOptions::builder().with_attributes(
                    acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
                ),
                variant,
            )?;
            let mut linked = Vec::new();
            let mut warnings = Vec::new();
            let source = WarningSource::new("html");
            let mut diagnostics = Diagnostics::new(&source, &mut warnings);
            converter.write_to(doc, &mut linked, None, Some(&path), &mut diagnostics)?;
            let linked = String::from_utf8(linked)?;
            assert!(
                linked.contains("href=\"css/acdc-highlight.css\""),
                "{linked}"
            );
            let written_css = read_to_string(temp.path().join("css/acdc-highlight.css"))?;
            assert!(
                canonical.contains(&written_css),
                "written theme differs from embedded theme"
            );
            assert!(warnings.is_empty(), "{warnings:?}");
        }
        Ok(())
    }

    #[test]
    fn caller_highlight_unsets_suppress_stylesheet_writes() -> Result<(), Error> {
        let input =
            format!(":highlight-css: class\n:highlight-style: solarized-dark\n{SOURCE_BLOCK}");
        for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
            let temp = tempfile::tempdir()?;
            let path = temp.path().join("document.html");
            let options = ParserOptions::builder()
                .with_attribute("highlight-css", false)
                .with_attribute("highlight-style", false)
                .with_attribute("linkcss", true)
                .build()?;
            let parsed = parse(&input, &options)?;
            let doc = parsed.document();
            let converter = Converter::new_with_variant(
                ConverterOptions::default(),
                ParserOptions::builder().with_attributes(
                    acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
                ),
                variant,
            )?;
            let mut output = Vec::new();
            let mut warnings = Vec::new();
            let source = WarningSource::new("html");
            let mut diagnostics = Diagnostics::new(&source, &mut warnings);
            converter.write_to(doc, &mut output, None, Some(&path), &mut diagnostics)?;
            let output = String::from_utf8(output)?;
            assert!(!output.contains("class=\"syntax-"), "{output}");
            assert!(!output.contains("acdc-highlight.css"), "{output}");
            assert!(!temp.path().join("acdc-highlight.css").exists());
            assert!(warnings.is_empty(), "{warnings:?}");
        }
        Ok(())
    }

    #[test]
    fn class_mode_produces_class_spans() -> Result<(), Error> {
        let html = convert_string(
            SOURCE_BLOCK,
            &[("highlight-css", AttributeValue::String("class".into()))],
        )?;
        assert!(
            html.contains("class=\"syntax-"),
            "Should contain class=\"syntax-\" spans:\n{html}"
        );
        assert!(
            !html.contains("style=\"color:"),
            "Should not contain inline style= color:\n{html}"
        );
        Ok(())
    }

    #[test]
    fn class_mode_embeds_css_in_head() -> Result<(), Error> {
        let html = convert_string(
            SOURCE_BLOCK,
            &[("highlight-css", AttributeValue::String("class".into()))],
        )?;
        assert!(
            html.contains(".syntax-"),
            "Head should contain .syntax- CSS rules:\n{html}"
        );
        Ok(())
    }

    /// Class mode styles highlighted lines through the theme's `hl` class, so
    /// the generated CSS controls their background.
    #[rstest::rstest]
    fn class_mode_highlighted_lines_use_the_theme_class(
        #[values(HtmlVariant::Standard, HtmlVariant::Semantic)] variant: HtmlVariant,
        #[values(
            ("github-light", ".syntax-hl {\n  background-color: #F6F8FA;\n}"),
            // light-plus sets no highlighted-line color.
            ("light-plus", ".syntax-hl {\n  background-color: rgba(255,255,204,1.000);\n}")
        )]
        theme: (&str, &str),
    ) -> Result<(), Error> {
        let (theme, rule) = theme;
        let (html, warnings) = convert_string_with_warnings(
            ":source-highlighter: giallo\n\n[source,rust,highlight=2]\n----\nfn first() {}\nfn second() {}\n----\n",
            &[
                ("highlight-css", AttributeValue::String("class".into())),
                ("highlight-style", AttributeValue::String(theme.into())),
            ],
            variant,
        )?;
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(
            html.contains("<span class=\"hll syntax-hl\" style=\"display:block\">"),
            "{html}"
        );
        assert!(!html.contains("display:block;background-color"), "{html}");
        assert_eq!(html.matches(rule).count(), 1, "{html}");
        Ok(())
    }

    #[test]
    fn inline_mode_uses_style_attributes() -> Result<(), Error> {
        let html = convert_string(SOURCE_BLOCK, &[])?;
        assert!(
            html.contains("style=\""),
            "Inline mode should use style= attributes:\n{html}"
        );
        assert!(
            !html.contains("class=\"syntax-"),
            "Inline mode should not contain syntax- classes:\n{html}"
        );
        Ok(())
    }

    #[test]
    fn highlight_style_overrides_theme() -> Result<(), Error> {
        let html = convert_string(
            SOURCE_BLOCK,
            &[(
                "highlight-style",
                AttributeValue::String("catppuccin-frappe".into()),
            )],
        )?;
        assert!(
            html.contains("<span"),
            "Should produce highlighted spans with custom theme:\n{html}"
        );
        assert_ne!(html, convert_string(SOURCE_BLOCK, &[])?);
        Ok(())
    }

    #[test]
    fn class_mode_with_custom_theme_embeds_that_theme_css() -> Result<(), Error> {
        let html = convert_string(
            SOURCE_BLOCK,
            &[
                ("highlight-css", AttributeValue::String("class".into())),
                (
                    "highlight-style",
                    AttributeValue::String("solarized-dark".into()),
                ),
            ],
        )?;
        // The CSS should be present and the code should have class spans
        assert!(html.contains(".syntax-"), "CSS rules should be in head");
        assert!(
            html.contains("class=\"syntax-"),
            "Code should have class= spans"
        );
        Ok(())
    }

    #[test]
    fn class_mode_with_linkcss_links_stylesheet() -> Result<(), Error> {
        let html = convert_string(
            SOURCE_BLOCK,
            &[
                ("highlight-css", AttributeValue::String("class".into())),
                ("linkcss", AttributeValue::Bool(true)),
            ],
        )?;
        // Should link to the external stylesheet, not embed it
        assert!(
            html.contains(r#"<link rel="stylesheet" href="./acdc-highlight.css">"#),
            "Should link to acdc-highlight.css:\n{html}"
        );
        // Should NOT embed the CSS rules in the page
        assert!(
            !html.contains("<style>\n.syntax-"),
            "Should not embed syntax CSS when linkcss is set:\n{html}"
        );
        // Code should still have class-based spans
        assert!(
            html.contains("class=\"syntax-"),
            "Code should still have class= spans:\n{html}"
        );
        Ok(())
    }

    #[test]
    fn class_mode_with_linkcss_and_stylesdir() -> Result<(), Error> {
        let html = convert_string(
            SOURCE_BLOCK,
            &[
                ("highlight-css", AttributeValue::String("class".into())),
                ("linkcss", AttributeValue::Bool(true)),
                ("stylesdir", AttributeValue::String("css".into())),
            ],
        )?;
        assert!(
            html.contains(r#"<link rel="stylesheet" href="css/acdc-highlight.css">"#),
            "Should link to css/acdc-highlight.css:\n{html}"
        );
        Ok(())
    }

    #[test]
    fn inline_mode_with_linkcss_no_syntax_link() -> Result<(), Error> {
        let html = convert_string(SOURCE_BLOCK, &[("linkcss", AttributeValue::Bool(true))])?;
        // Inline mode should not link to acdc-highlight.css
        assert!(
            !html.contains("acdc-highlight.css"),
            "Inline mode should not reference acdc-highlight.css:\n{html}"
        );
        Ok(())
    }

    #[test]
    fn attribute_substitution_applied_with_highlighting() -> Result<(), Error> {
        let input = r#":source-highlighter: giallo
:version: 1.0

[source,ruby,subs="+attributes"]
----
puts "Version: {version}"
----
"#;
        let html = convert_string(input, &[])?;
        assert!(
            html.contains("Version: 1.0"),
            "Attribute references should be expanded in highlighted code:\n{html}"
        );
        assert!(
            !html.contains("{version}"),
            "Unexpanded attribute reference should not appear in output:\n{html}"
        );
        Ok(())
    }

    /// `highlight-style: <light>,<dark>` follows the reader's color scheme on a
    /// `dark-mode: auto` page. Other pages use one theme of the pair.
    mod color_scheme_pairs {
        use super::*;

        const PAIR: &str = "github-light,github-dark";

        /// A page that follows the reader, the only kind where a pair switches.
        const AUTO: &[(&str, AttributeValue<'static>)] =
            &[("dark-mode", AttributeValue::String(Cow::Borrowed("auto")))];

        /// Class CSS media queries: the dark theme applies on screens only, so
        /// printed code stays light, as the page does.
        const LIGHT_MEDIA: &str = "@media print, (prefers-color-scheme: light) {";
        const DARK_MEDIA: &str = "@media screen and (prefers-color-scheme: dark) {";
        /// Inline `light-dark()` follows the code block's `color-scheme`.
        const PRINT_LIGHT: &str = "<style>\n@media print {\n  pre.highlight {\n    color-scheme: light !important;\n  }\n}\n</style>";
        const DECORATED_BLOCK: &str = ":source-highlighter: giallo\n\n[source,rust,linenums,highlight=2]\n----\nfn first() {}\nlet text = \"two\"; // note\n----\n";

        fn convert(
            style: &str,
            mode: &str,
            extra: &[(&str, AttributeValue<'_>)],
            variant: HtmlVariant,
        ) -> Result<(String, Vec<acdc_converters_core::Warning>), Error> {
            let mut attributes = vec![
                ("highlight-style", AttributeValue::String(style.into())),
                ("highlight-css", AttributeValue::String(mode.into())),
            ];
            attributes.extend(extra.iter().cloned());
            convert_string_with_warnings(DECORATED_BLOCK, &attributes, variant)
        }

        fn pre_attributes(html: &str) -> Result<&str, Error> {
            html.split_once("<pre ")
                .and_then(|(_, rest)| rest.split_once('>'))
                .map(|(attributes, _)| attributes)
                .ok_or_else(|| "missing code block".into())
        }

        /// Split class CSS into its light and dark media blocks.
        fn scheme_blocks(css: &str) -> Result<(&str, &str), Error> {
            let (before, dark) = css
                .split_once(DARK_MEDIA)
                .ok_or("missing dark media block")?;
            let (_, light) = before
                .split_once(LIGHT_MEDIA)
                .ok_or("missing light media block")?;
            Ok((light, dark))
        }

        #[rstest::rstest]
        fn inline_pairs_switch_colors_with_the_color_scheme(
            #[values(HtmlVariant::Standard, HtmlVariant::Semantic)] variant: HtmlVariant,
        ) -> Result<(), Error> {
            let (html, warnings) = convert(PAIR, "inline", AUTO, variant)?;
            assert!(warnings.is_empty(), "{warnings:?}");
            let pre = pre_attributes(&html)?;
            assert!(pre.contains("color-scheme: light dark;"), "{pre}");
            assert!(
                pre.contains("color: light-dark(#24292E, #E1E4E8);"),
                "{pre}"
            );
            assert!(
                pre.contains("background-color: light-dark(#FFFFFF, #24292E);"),
                "{pre}"
            );
            assert!(
                html.contains("style=\"color: light-dark(#D73A49, #F97583);\""),
                "{html}"
            );
            assert!(
                html.contains(
                    "<span class=\"hll\" style=\"display:block;background-color:light-dark(#F6F8FA, #2B3036)\">"
                ),
                "{html}"
            );
            assert!(html.contains(PRINT_LIGHT), "{html}");
            Ok(())
        }

        /// Printed code stays light whatever the reader prefers, as the page
        /// does: the dark theme applies on screens only.
        #[rstest::rstest]
        fn pairs_print_with_the_light_theme(
            #[values("inline", "class")] mode: &str,
            #[values(HtmlVariant::Standard, HtmlVariant::Semantic)] variant: HtmlVariant,
        ) -> Result<(), Error> {
            let (html, warnings) = convert(PAIR, mode, AUTO, variant)?;
            assert!(warnings.is_empty(), "{warnings:?}");
            if mode == "inline" {
                assert!(html.contains(PRINT_LIGHT), "{html}");
            } else {
                assert!(html.contains(LIGHT_MEDIA), "{html}");
                assert!(html.contains(DARK_MEDIA), "{html}");
                assert!(!html.contains("@media (prefers-color-scheme"), "{html}");
            }
            Ok(())
        }

        /// Single themes don't switch, so they need no print rule.
        #[rstest::rstest]
        fn single_themes_add_no_print_rule(
            #[values("inline", "class")] mode: &str,
        ) -> Result<(), Error> {
            let (html, warnings) = convert("github-dark", mode, &[], HtmlVariant::Standard)?;
            assert!(warnings.is_empty(), "{warnings:?}");
            assert!(!html.contains("color-scheme: light !important"), "{html}");
            Ok(())
        }

        #[rstest::rstest]
        fn class_pairs_scope_each_theme_to_its_color_scheme(
            #[values(HtmlVariant::Standard, HtmlVariant::Semantic)] variant: HtmlVariant,
        ) -> Result<(), Error> {
            let (html, warnings) = convert(PAIR, "class", AUTO, variant)?;
            assert!(warnings.is_empty(), "{warnings:?}");
            let pre = pre_attributes(&html)?;
            assert!(pre.contains("syntax-l-code syntax-d-code"), "{pre}");
            assert!(!pre.contains("style="), "{pre}");
            assert!(
                html.contains(
                    "<span class=\"hll syntax-l-hl syntax-d-hl\" style=\"display:block\">"
                ),
                "{html}"
            );
            assert!(!html.contains("background-color:#F6F8FA"), "{html}");
            let (light, dark) = scheme_blocks(&html)?;
            for (block, scheme, own, other, foreground) in [
                (light, "light", "syntax-l-", "syntax-d-", "#24292E"),
                (dark, "dark", "syntax-d-", "syntax-l-", "#E1E4E8"),
            ] {
                assert!(block.contains(&format!(".{own}code")), "{block}");
                assert!(block.contains(&format!(".{own}hl {{")), "{block}");
                assert!(
                    block.contains(&format!(".listingblock > .content > pre.{own}code")),
                    "{block}"
                );
                assert!(block.contains(&format!("color: {foreground};")), "{block}");
                assert!(
                    block.contains(&format!("color-scheme: {scheme};")),
                    "{block}"
                );
                let block = block.split("</style>").next().unwrap_or(block);
                assert!(!block.contains(other), "{block}");
            }
            Ok(())
        }

        /// Pages can style class-mode code blocks through `syntax-code`,
        /// whether one theme or a pair is set.
        #[rstest::rstest]
        fn class_code_blocks_carry_syntax_code_for_one_theme_or_a_pair(
            #[values("github-light", PAIR)] style: &str,
            #[values(HtmlVariant::Standard, HtmlVariant::Semantic)] variant: HtmlVariant,
        ) -> Result<(), Error> {
            let (html, warnings) = convert(style, "class", AUTO, variant)?;
            assert!(warnings.is_empty(), "{warnings:?}");
            let classes = pre_attributes(&html)?
                .split_once("class=\"")
                .and_then(|(_, rest)| rest.split_once('"'))
                .map(|(classes, _)| classes)
                .ok_or("missing code block classes")?;
            assert!(
                classes.split(' ').any(|class| class == "syntax-code"),
                "{classes}"
            );
            Ok(())
        }

        #[rstest::rstest]
        fn highlighted_lines_have_a_background_in_both_schemes(
            #[values("inline", "class")] mode: &str,
        ) -> Result<(), Error> {
            // Neither theme sets a highlighted-line color.
            let (html, warnings) =
                convert("light-plus,dark-plus", mode, AUTO, HtmlVariant::Standard)?;
            assert!(warnings.is_empty(), "{warnings:?}");
            if mode == "inline" {
                assert!(
                    html.contains(
                        "background-color:light-dark(rgba(255,255,204,1.000), #FFFFFF1A)"
                    ),
                    "{html}"
                );
            } else {
                let (light, dark) = scheme_blocks(&html)?;
                assert!(
                    light.contains(
                        ".syntax-l-hl {\n  background-color: rgba(255,255,204,1.000);\n}"
                    ),
                    "{light}"
                );
                assert!(
                    dark.contains(".syntax-d-hl {\n  background-color: #FFFFFF1A;\n}"),
                    "{dark}"
                );
            }
            Ok(())
        }

        #[test]
        fn linked_stylesheet_carries_both_color_schemes() -> Result<(), Error> {
            for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
                let attributes = [
                    ("dark-mode", AttributeValue::String("auto".into())),
                    ("highlight-css", AttributeValue::String("class".into())),
                    ("highlight-style", AttributeValue::String(PAIR.into())),
                ];
                let canonical = convert_string_with_variant(SOURCE_BLOCK, &attributes, variant)?;
                let temp = tempfile::tempdir()?;
                let path = temp.path().join("document.html");
                let parser_options = ParserOptions::builder()
                    .with_attributes(attributes)
                    .with_attribute("linkcss", true)
                    .build()?;
                let parsed = parse(SOURCE_BLOCK, &parser_options)?;
                let doc = parsed.document();
                let converter = Converter::new_with_variant(
                    ConverterOptions::default(),
                    ParserOptions::builder().with_attributes(
                        acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
                    ),
                    variant,
                )?;
                let mut linked = Vec::new();
                let mut warnings = Vec::new();
                let source = WarningSource::new("html");
                let mut diagnostics = Diagnostics::new(&source, &mut warnings);
                converter.write_to(doc, &mut linked, None, Some(&path), &mut diagnostics)?;
                let linked = String::from_utf8(linked)?;
                assert!(linked.contains("href=\"./acdc-highlight.css\""), "{linked}");
                assert!(!linked.contains("prefers-color-scheme"), "{linked}");
                let written = read_to_string(temp.path().join("acdc-highlight.css"))?;
                let (light, dark) = scheme_blocks(&written)?;
                assert!(light.contains(".syntax-l-code"), "{written}");
                assert!(dark.contains(".syntax-d-code"), "{written}");
                assert!(
                    canonical.contains(&written),
                    "linked CSS differs from embedded CSS"
                );
                assert!(warnings.is_empty(), "{warnings:?}");
            }
            Ok(())
        }

        /// A light page uses the light theme and a dark page the dark one, so
        /// neither switches with the reader. Under `auto`, a pair of one theme
        /// has nothing to switch.
        #[rstest::rstest]
        #[case::light_page_uses_the_light_theme(PAIR, "github-light", None)]
        #[case::dark_mode_uses_the_dark_theme(PAIR, "github-dark", Some(""))]
        #[case::same_theme_twice("github-dark,github-dark", "github-dark", Some("auto"))]
        #[case::case_insensitive_same_theme("github-dark,GitHub-Dark", "github-dark", Some("auto"))]
        fn pairs_that_cannot_switch_render_one_theme(
            #[case] pair: &str,
            #[case] single: &str,
            #[case] dark_mode: Option<&str>,
            #[values("inline", "class")] mode: &str,
            #[values(HtmlVariant::Standard, HtmlVariant::Semantic)] variant: HtmlVariant,
        ) -> Result<(), Error> {
            let extra: Vec<_> = dark_mode
                .map(|value| ("dark-mode", AttributeValue::String(value.into())))
                .into_iter()
                .collect();
            let (actual, warnings) = convert(pair, mode, &extra, variant)?;
            let (expected, _) = convert(single, mode, &extra, variant)?;
            assert!(warnings.is_empty(), "{warnings:?}");
            assert_eq!(actual, expected);
            Ok(())
        }

        #[rstest::rstest]
        #[case::spaces(" github-light , github-dark ")]
        #[case::empty_sides_use_defaults(",")]
        #[case::empty_light_side(",github-dark")]
        #[case::empty_dark_side("github-light,")]
        fn pairs_trim_names_and_default_empty_sides(
            #[case] pair: &str,
            #[values("inline", "class")] mode: &str,
        ) -> Result<(), Error> {
            let (actual, warnings) = convert(pair, mode, AUTO, HtmlVariant::Standard)?;
            let (expected, _) = convert(PAIR, mode, AUTO, HtmlVariant::Standard)?;
            assert!(warnings.is_empty(), "{warnings:?}");
            assert_eq!(actual, expected);
            Ok(())
        }

        #[rstest::rstest]
        fn unknown_pair_themes_warn_and_use_that_sides_default(
            #[values("inline", "class")] mode: &str,
            #[values(HtmlVariant::Standard, HtmlVariant::Semantic)] variant: HtmlVariant,
        ) -> Result<(), Error> {
            let (actual, warnings) = convert("missing-light,missing-dark", mode, AUTO, variant)?;
            let (expected, _) = convert(PAIR, mode, AUTO, variant)?;
            assert_eq!(actual, expected);
            assert_eq!(warnings.len(), 2, "{warnings:?}");
            for (warning, (unknown, fallback)) in warnings.iter().zip([
                ("missing-light", "github-light"),
                ("missing-dark", "github-dark"),
            ]) {
                assert_eq!(warning.source.converter, "html");
                assert!(warning.message.contains(unknown), "{warning:?}");
                assert!(warning.message.contains(fallback), "{warning:?}");
                assert!(warning.advice().is_some(), "{warning:?}");
            }
            Ok(())
        }

        #[rstest::rstest]
        fn extra_pair_entries_warn_and_are_ignored(
            #[values("inline", "class")] mode: &str,
        ) -> Result<(), Error> {
            let (actual, warnings) = convert(
                "github-light,github-dark,solarized-dark",
                mode,
                AUTO,
                HtmlVariant::Standard,
            )?;
            let (expected, _) = convert(PAIR, mode, AUTO, HtmlVariant::Standard)?;
            assert_eq!(actual, expected);
            let marker = if mode == "inline" {
                "light-dark("
            } else {
                "syntax-d-code"
            };
            assert!(actual.contains(marker), "{actual}");
            assert_eq!(warnings.len(), 1, "{warnings:?}");
            let warning = warnings.first().ok_or("missing extra-entry warning")?;
            assert!(warning.message.contains("solarized-dark"), "{warning:?}");
            assert!(!warning.message.contains("github-dark"), "{warning:?}");
            assert!(warning.advice().is_some(), "{warning:?}");
            Ok(())
        }
    }
}

mod stylesheet_modes {
    use super::*;

    const BASIC_DOC: &str = "= Title\n\nHello world.\n";

    #[test]
    fn no_stylesheet_mode_suppresses_css_and_fonts() -> Result<(), Error> {
        let html = convert_string(":!stylesheet:\n\nHello world.\n", &[])?;
        // No embedded <style> for the main stylesheet
        assert!(
            !html.contains("<style>"),
            "no-stylesheet mode should not contain <style>:\n{html}"
        );
        // No linked stylesheet
        assert!(
            !html.contains(r#"<link rel="stylesheet""#),
            "no-stylesheet mode should not contain stylesheet <link>:\n{html}"
        );
        // No Google Fonts link
        assert!(
            !html.contains("fonts.googleapis.com"),
            "no-stylesheet mode should not contain Google Fonts link:\n{html}"
        );
        // Body content should still be present
        assert!(
            html.contains("Hello world."),
            "content should still be rendered"
        );
        Ok(())
    }

    #[test]
    fn no_stylesheet_mode_preserves_mathjax() -> Result<(), Error> {
        let html = convert_string(":!stylesheet:\n:stem:\n\nHello world.\n", &[])?;
        assert!(
            html.contains("MathJax"),
            "no-stylesheet mode should still include MathJax when :stem: is set:\n{html}"
        );
        Ok(())
    }

    #[test]
    fn no_stylesheet_mode_preserves_font_awesome() -> Result<(), Error> {
        let html = convert_string(":!stylesheet:\n:icons: font\n\nHello world.\n", &[])?;
        assert!(
            html.contains("fontawesome"),
            "no-stylesheet mode should still include Font Awesome when :icons: font is set:\n{html}"
        );
        Ok(())
    }

    #[test]
    fn asciidoc_cell_attributes_do_not_add_head_resources() -> Result<(), Error> {
        let html = convert_string(
            "= T\n:csp:\n\n[cols=\"1*a\"]\n|===\n|\n:icons: font\n:stem:\n\nNOTE: Nested\n|===\n",
            &[],
        )?;

        assert!(
            !html.contains("fontawesome"),
            "unexpected Font Awesome:\n{html}"
        );
        assert!(!html.contains("MathJax"), "unexpected MathJax:\n{html}");
        assert!(
            !html.contains("cdn.jsdelivr.net"),
            "unexpected Font Awesome CSP source:\n{html}"
        );
        Ok(())
    }

    #[test]
    fn default_mode_includes_embedded_css() -> Result<(), Error> {
        let html = convert_string(BASIC_DOC, &[])?;
        assert!(
            html.contains("<style>"),
            "default mode should embed CSS in <style>:\n{html}"
        );
        assert!(
            html.contains("fonts.googleapis.com"),
            "default mode should include Google Fonts link:\n{html}"
        );
        Ok(())
    }

    #[test]
    fn linkcss_mode_links_stylesheet() -> Result<(), Error> {
        let html = convert_string(BASIC_DOC, &[("linkcss", AttributeValue::Bool(true))])?;
        assert!(
            html.contains(r#"<link rel="stylesheet" href="./"#),
            "linkcss mode should link to stylesheet:\n{html}"
        );
        // Should still have supplementary stem styles
        assert!(
            html.contains(".stemblock .content"),
            "linkcss mode should include supplementary stem styles:\n{html}"
        );
        Ok(())
    }
}

/// `:dark-mode: auto` makes the whole page follow the reader's color scheme.
mod dark_mode_auto {
    use super::*;

    const DARK_BLOCK: &str = "@media screen and (prefers-color-scheme:dark){";

    fn convert(
        input: &str,
        extra: &[(&str, &str)],
        variant: HtmlVariant,
    ) -> Result<(String, Vec<acdc_converters_core::Warning>), Error> {
        let attributes = extra
            .iter()
            .map(|(name, value)| (*name, AttributeValue::String((*value).into())))
            .collect::<Vec<_>>();
        convert_string_with_warnings(input, &attributes, variant)
    }

    /// The first `<style>` element's text.
    fn first_style(html: &str) -> Result<&str, Error> {
        html.split_once("<style>\n")
            .and_then(|(_, rest)| rest.split_once("</style>"))
            .map(|(css, _)| css)
            .ok_or_else(|| "missing <style>".into())
    }

    #[rstest::rstest]
    fn the_page_follows_the_reader_color_scheme(
        #[values(HtmlVariant::Standard, HtmlVariant::Semantic)] variant: HtmlVariant,
        #[values("auto", "Auto", " auto ")] value: &str,
    ) -> Result<(), Error> {
        let (html, warnings) = convert("= Title\n\nHello.\n", &[("dark-mode", value)], variant)?;
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(
            html.contains("<meta name=\"color-scheme\" content=\"light dark\">"),
            "{html}"
        );
        let body = html
            .split_once("<body class=\"")
            .and_then(|(_, rest)| rest.split_once('"'))
            .map(|(classes, _)| classes)
            .ok_or("missing body classes")?;
        assert!(!body.split(' ').any(|class| class == "dark"), "{body}");

        // Light readers get today's stylesheet; the dark colors follow it in a
        // screen-only block, so printing stays light.
        let (light_page, _) = convert("= Title\n\nHello.\n", &[], variant)?;
        let light_css = first_style(&light_page)?;
        let light_css = light_css
            .split_once("\n.stemblock .content")
            .map_or(light_css, |(css, _)| css);
        let auto_css = first_style(&html)?;
        assert!(auto_css.starts_with(light_css), "{auto_css}");
        let (_, dark) = auto_css
            .split_once(DARK_BLOCK)
            .ok_or("missing dark block")?;
        assert!(
            dark.contains("body{background-color:#1a1a1a;color:#d4d4d4}"),
            "{dark}"
        );
        assert!(dark.contains(":root{color-scheme:dark}"), "{dark}");
        assert!(!dark.contains("font-family"), "only colors switch: {dark}");
        assert!(!dark.contains("@media print"), "{dark}");
        Ok(())
    }

    /// Printing an `auto` page stays light whatever the reader prefers,
    /// including colors that follow `color-scheme`, such as terminal previews.
    #[rstest::rstest]
    fn printing_stays_light(
        #[values(HtmlVariant::Standard, HtmlVariant::Semantic)] variant: HtmlVariant,
    ) -> Result<(), Error> {
        let (html, warnings) = convert("= Title\n\nHello.\n", &[("dark-mode", "auto")], variant)?;
        assert!(warnings.is_empty(), "{warnings:?}");
        let (before_dark, _) = first_style(&html)?
            .split_once(DARK_BLOCK)
            .ok_or("missing dark block")?;
        assert!(
            before_dark.contains(
                ":root{color-scheme:light dark}\n@media print{:root{color-scheme:light}}\n"
            ),
            "{before_dark}"
        );
        Ok(())
    }

    #[test]
    fn dark_mode_without_auto_stays_dark() -> Result<(), Error> {
        for value in ["", "dark", "true"] {
            let (html, _) = convert(
                "= Title\n\nHello.\n",
                &[("dark-mode", value)],
                HtmlVariant::Standard,
            )?;
            assert!(
                html.contains("<meta name=\"color-scheme\" content=\"dark\">"),
                "{value}"
            );
            assert!(!html.contains("prefers-color-scheme"), "{value}");
        }
        Ok(())
    }

    #[rstest::rstest]
    fn the_linked_stylesheet_carries_the_dark_block(
        #[values(
            (HtmlVariant::Standard, "asciidoctor-auto-mode.css"),
            (HtmlVariant::Semantic, "html5s-auto-mode.css")
        )]
        variant: (HtmlVariant, &str),
    ) -> Result<(), Error> {
        let (variant, filename) = variant;
        let (embedded, _) = convert("= Title\n\nHello.\n", &[("dark-mode", "auto")], variant)?;
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("document.html");
        let parser_options = ParserOptions::builder()
            .with_attribute("dark-mode", "auto")
            .with_attribute("linkcss", true)
            .with_attribute("copycss", "")
            .build()?;
        let parsed = parse("= Title\n\nHello.\n", &parser_options)?;
        let doc = parsed.document();
        let converter = Converter::new_with_variant(
            ConverterOptions::default(),
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
            ),
            variant,
        )?;
        let mut linked = Vec::new();
        let mut warnings = Vec::new();
        let source = WarningSource::new("html");
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        converter.write_to(doc, &mut linked, None, Some(&path), &mut diagnostics)?;
        let linked = String::from_utf8(linked)?;
        assert!(
            linked.contains(&format!("href=\"./{filename}\"")),
            "{linked}"
        );
        let written = read_to_string(temp.path().join(filename))?;
        assert!(written.contains(DARK_BLOCK), "{written}");
        assert!(first_style(&embedded)?.contains(&written));
        assert!(warnings.is_empty(), "{warnings:?}");
        Ok(())
    }

    /// Code blocks in `auto` pages, and theme pairs anywhere.
    #[cfg(feature = "highlighting")]
    mod code {
        use super::*;

        const SOURCE: &str =
            ":source-highlighter: giallo\n\n[source,rust,highlight=1]\n----\nfn main() {}\n----\n";
        const CALLOUTS: &str = ":source-highlighter: giallo\n:icons: font\n\n[source,rust]\n----\nfn main() {} // <1>\n----\n<1> Entry point.\n";

        /// The attributes of the callout markers inside the first code block.
        fn conum_markers(html: &str) -> Vec<&str> {
            let code = html
                .split_once("<pre")
                .and_then(|(_, rest)| rest.split_once("</pre>"))
                .map_or("", |(code, _)| code);
            code.split("<i class=\"conum\"")
                .skip(1)
                .filter_map(|rest| rest.split_once('>').map(|(attributes, _)| attributes))
                .collect()
        }

        #[rstest::rstest]
        fn code_follows_with_the_default_pair(
            #[values("inline", "class")] mode: &str,
        ) -> Result<(), Error> {
            let (html, warnings) = convert(
                SOURCE,
                &[("dark-mode", "auto"), ("highlight-css", mode)],
                HtmlVariant::Standard,
            )?;
            assert!(warnings.is_empty(), "{warnings:?}");
            let marker = if mode == "inline" {
                "color: light-dark(#24292E, #E1E4E8);"
            } else {
                "syntax-code syntax-l-code syntax-d-code"
            };
            assert!(html.contains(marker), "{html}");
            Ok(())
        }

        #[test]
        fn an_explicit_single_theme_stays_put() -> Result<(), Error> {
            let (html, warnings) = convert(
                SOURCE,
                &[("dark-mode", "auto"), ("highlight-style", "monokai")],
                HtmlVariant::Standard,
            )?;
            assert!(warnings.is_empty(), "{warnings:?}");
            let code = html
                .split_once("<pre")
                .and_then(|(_, rest)| rest.split_once("</pre>"))
                .map(|(code, _)| code)
                .ok_or("missing code block")?;
            assert!(code.contains("background-color: #272822;"), "{code}");
            assert!(!code.contains("light-dark("), "{code}");
            Ok(())
        }

        #[test]
        fn an_unknown_theme_warns_and_uses_the_default_pair() -> Result<(), Error> {
            let (html, warnings) = convert(
                SOURCE,
                &[("dark-mode", "auto"), ("highlight-style", "missing-theme")],
                HtmlVariant::Standard,
            )?;
            let [warning] = warnings.as_slice() else {
                return Err(format!("expected one warning, got {warnings:?}").into());
            };
            assert!(
                warning.message.contains(
                    "unknown highlighting theme 'missing-theme'; using 'github-light,github-dark'"
                ),
                "{warning:?}"
            );
            assert!(
                html.contains("color: light-dark(#24292E, #E1E4E8);"),
                "{html}"
            );
            Ok(())
        }

        /// Highlighted lines contrast with the code block, not the page.
        #[rstest::rstest]
        #[case::auto_dark_theme(&[("dark-mode", "auto"), ("highlight-style", "dracula")], "#FFFFFF1A")]
        #[case::auto_light_theme(&[("dark-mode", "auto"), ("highlight-style", "light-plus")], "rgba(255,255,204,1.000)")]
        #[case::light_page_keeps_the_classic_fallback(&[("highlight-style", "dracula")], "rgba(255,255,204,1.000)")]
        #[case::light_page_pair_keeps_the_classic_fallback(&[("highlight-style", "light-plus,dark-plus")], "rgba(255,255,204,1.000)")]
        fn highlighted_line_fallbacks_suit_the_theme(
            #[case] attributes: &[(&str, &str)],
            #[case] background: &str,
        ) -> Result<(), Error> {
            let (html, warnings) = convert(SOURCE, attributes, HtmlVariant::Standard)?;
            assert!(warnings.is_empty(), "{warnings:?}");
            assert!(
                html.contains(&format!("display:block;background-color:{background}\"")),
                "{html}"
            );
            Ok(())
        }

        /// Callout markers inside code contrast with the code block, not the page.
        #[rstest::rstest]
        #[case::auto_pair(&[("dark-mode", "auto")], "color:light-dark(#fff, #1a1a1a) !important;background-color:light-dark(rgba(0,0,0,.8), rgba(255,255,255,.7))")]
        #[case::auto_dark_theme(&[("dark-mode", "auto"), ("highlight-style", "dracula")], "color:#1a1a1a !important;background-color:rgba(255,255,255,.7)")]
        #[case::auto_light_theme(&[("dark-mode", "auto"), ("highlight-style", "github-light")], "color:#fff !important;background-color:rgba(0,0,0,.8)")]
        fn inline_callout_markers_contrast_with_the_code_block(
            #[case] attributes: &[(&str, &str)],
            #[case] style: &str,
            #[values(HtmlVariant::Standard, HtmlVariant::Semantic)] variant: HtmlVariant,
        ) -> Result<(), Error> {
            let (html, warnings) = convert(CALLOUTS, attributes, variant)?;
            assert!(warnings.is_empty(), "{warnings:?}");
            assert_eq!(
                conum_markers(&html),
                [format!(" data-value=\"1\" style=\"{style}\"").as_str()],
                "{html}"
            );
            Ok(())
        }

        #[test]
        fn markers_outside_auto_keep_the_page_style() -> Result<(), Error> {
            for attributes in [
                &[][..],
                &[("highlight-style", "dracula")][..],
                &[("dark-mode", "")][..],
                &[("highlight-style", "github-light,github-dark")][..],
                &[
                    ("dark-mode", ""),
                    ("highlight-style", "github-light,github-dark"),
                ][..],
            ] {
                let (html, _) = convert(CALLOUTS, attributes, HtmlVariant::Standard)?;
                assert_eq!(conum_markers(&html), [" data-value=\"1\""], "{html}");
            }
            Ok(())
        }

        #[rstest::rstest]
        #[case::auto(&[("dark-mode", "auto")])]
        fn class_callout_markers_contrast_with_the_code_block(
            #[case] attributes: &[(&str, &str)],
        ) -> Result<(), Error> {
            let mut attributes = attributes.to_vec();
            attributes.push(("highlight-css", "class"));
            let (html, warnings) = convert(CALLOUTS, &attributes, HtmlVariant::Standard)?;
            assert!(warnings.is_empty(), "{warnings:?}");
            assert_eq!(conum_markers(&html), [" data-value=\"1\""], "{html}");
            let (_, dark) = html
                .split_once("@media screen and (prefers-color-scheme: dark) {")
                .ok_or("missing dark code block CSS")?;
            assert!(
                dark.contains("pre.syntax-d-code .conum[data-value] {\n  color: #1a1a1a !important;\n  background-color: rgba(255,255,255,.7);\n}"),
                "{dark}"
            );
            Ok(())
        }

        #[test]
        fn class_markers_follow_a_single_theme_in_auto() -> Result<(), Error> {
            let (html, warnings) = convert(
                CALLOUTS,
                &[
                    ("dark-mode", "auto"),
                    ("highlight-style", "dracula"),
                    ("highlight-css", "class"),
                ],
                HtmlVariant::Standard,
            )?;
            assert!(warnings.is_empty(), "{warnings:?}");
            assert!(
                html.contains("pre.syntax-code .conum[data-value] {\n  color: #1a1a1a !important;\n  background-color: rgba(255,255,255,.7);\n}"),
                "{html}"
            );
            Ok(())
        }
    }
}

mod webfonts {
    use super::*;

    #[test]
    fn default_includes_google_fonts() -> Result<(), Error> {
        let html = convert_string("= Title\n\nHello.\n", &[])?;
        assert!(
            html.contains("fonts.googleapis.com/css?family=Open+Sans"),
            "default should include Open Sans font link:\n{html}"
        );
        Ok(())
    }

    #[test]
    fn webfonts_disabled_suppresses_font_link() -> Result<(), Error> {
        let html = convert_string(":!webfonts:\n\nHello.\n", &[])?;
        // No Google Fonts <link> tag (the CSS content itself may mention fonts in comments)
        assert!(
            !html.contains(r#"<link rel="stylesheet" href="https://fonts.googleapis.com"#),
            ":!webfonts: should suppress Google Fonts <link> tag:\n{html}"
        );
        // Should still have stylesheet
        assert!(
            html.contains("<style>"),
            "disabling webfonts should not affect stylesheet:\n{html}"
        );
        Ok(())
    }

    #[test]
    fn webfonts_custom_value_uses_custom_url() -> Result<(), Error> {
        let html = convert_string(":webfonts: Roboto:400,700\n\nHello.\n", &[])?;
        assert!(
            html.contains(r#"<link rel="stylesheet" href="https://fonts.googleapis.com/css?family=Roboto:400,700">"#),
            "custom :webfonts: value should appear in font <link> tag:\n{html}"
        );
        // The default Open Sans font <link> should not be present
        assert!(
            !html.contains(
                r#"<link rel="stylesheet" href="https://fonts.googleapis.com/css?family=Open+Sans"#
            ),
            "custom :webfonts: should replace default Open Sans <link> tag:\n{html}"
        );
        Ok(())
    }
}

mod copycss {
    use super::*;
    use std::fs::write;
    use tempfile::tempdir;

    fn write_with_stylesheets(
        mode: SafeMode,
        base: &Path,
        output: &Path,
        attributes: &[(&str, &str)],
    ) -> Result<(String, Vec<acdc_converters_core::Warning>), Error> {
        let mut builder = ParserOptions::builder()
            .with_base_dir(base)
            .with_safe_mode(mode)
            .with_attribute("linkcss", true)
            .with_default_attribute("copycss", "");
        for &(name, value) in attributes {
            builder = builder.with_attribute(name, value);
        }
        let converter = Converter::new_with_variant(
            ConverterOptions::builder().safe_mode(mode).build(),
            builder.clone(),
            HtmlVariant::Standard,
        )?;
        let parsed = parse("Body.\n", &builder.build()?)?;
        let source = WarningSource::new("html");
        let mut html = Vec::new();
        let mut warnings = Vec::new();
        converter.write_to(
            parsed.document(),
            &mut html,
            None,
            Some(output),
            &mut Diagnostics::new(&source, &mut warnings),
        )?;
        Ok((String::from_utf8(html)?, warnings))
    }

    #[test]
    fn source_highlighter_none_skips_linked_syntax_css() -> Result<(), Error> {
        let temp = tempdir()?;
        let (html, warnings) = write_with_stylesheets(
            SafeMode::Safe,
            temp.path(),
            &temp.path().join("page.html"),
            &[("source-highlighter", "none"), ("highlight-css", "class")],
        )?;
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(!html.contains("acdc-highlight.css"));
        assert!(!temp.path().join("acdc-highlight.css").exists());
        Ok(())
    }

    #[rstest::rstest]
    fn url_stylesdir_links_without_writing_companion_files(
        #[values(SafeMode::Unsafe, SafeMode::Safe)] mode: SafeMode,
    ) -> Result<(), Error> {
        let temp = tempdir()?;
        let (html, warnings) = write_with_stylesheets(
            mode,
            temp.path(),
            &temp.path().join("page.html"),
            &[
                ("stylesdir", "https://cdn.example.org/styles"),
                ("source-highlighter", "giallo"),
                ("highlight-css", "class"),
            ],
        )?;
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(
            html.contains(r#"href="https://cdn.example.org/styles/asciidoctor-light-mode.css""#)
        );
        #[cfg(feature = "highlighting")]
        assert!(html.contains(r#"href="https://cdn.example.org/styles/acdc-highlight.css""#));
        assert!(temp.path().read_dir()?.next().is_none());
        Ok(())
    }

    #[rstest::rstest]
    fn copycss_recovers_source_inside_configured_base(
        #[values(SafeMode::Safe, SafeMode::Server, SafeMode::Secure)] mode: SafeMode,
    ) -> Result<(), Error> {
        let temp = tempdir()?;
        let base = temp.path().join("doc");
        let output = temp.path().join("out");
        std::fs::create_dir(&base)?;
        std::fs::create_dir(&output)?;
        let attrs = [("stylesheet", "site.css"), ("copycss", "../theme.css")];
        let (_, warnings) = write_with_stylesheets(mode, &base, &output.join("page.html"), &attrs)?;
        assert!(warnings.iter().any(|w| w.message.contains("jail")));
        assert!(warnings.iter().any(|w| w.message.contains("theme.css")));
        assert!(!output.join("site.css").exists());

        write(base.join("theme.css"), "body {}")?;
        let (_, warnings) = write_with_stylesheets(mode, &base, &output.join("page.html"), &attrs)?;
        assert!(warnings.iter().any(|w| w.message.contains("jail")));
        assert_eq!(read_to_string(output.join("site.css"))?, "body {}");
        Ok(())
    }

    #[test]
    fn copycss_accepts_an_absolute_source_inside_the_base() -> Result<(), Error> {
        let temp = tempdir()?;
        write(temp.path().join("theme.css"), "body {}")?;
        let source = temp.path().join("styles").join("..").join("theme.css");
        let (_, warnings) = write_with_stylesheets(
            SafeMode::Safe,
            temp.path(),
            &temp.path().join("page.html"),
            &[
                ("stylesheet", "site.css"),
                ("copycss", source.to_str().ok_or("expected UTF-8")?),
            ],
        )?;
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(read_to_string(temp.path().join("site.css"))?, "body {}");
        Ok(())
    }

    #[test]
    fn stylesheet_directory_is_recovered_under_the_output_directory() -> Result<(), Error> {
        let temp = tempdir()?;
        let output = temp.path().join("out");
        std::fs::create_dir(&output)?;
        let absolute = temp.path().join("assets");
        for stylesdir in ["../assets", absolute.to_str().ok_or("expected UTF-8")?] {
            let (_, warnings) = write_with_stylesheets(
                SafeMode::Safe,
                temp.path(),
                &output.join("page.html"),
                &[
                    ("stylesdir", stylesdir),
                    ("source-highlighter", "giallo"),
                    ("highlight-css", "class"),
                ],
            )?;
            assert!(warnings.iter().any(|w| w.message.contains("jail")));
            let mut expected = output.clone();
            for component in Path::new(stylesdir).components() {
                if let std::path::Component::Normal(segment) = component {
                    expected.push(segment);
                }
            }
            assert!(expected.join("asciidoctor-light-mode.css").is_file());
            #[cfg(feature = "highlighting")]
            assert!(expected.join("acdc-highlight.css").is_file());
            assert!(!absolute.exists());
        }
        Ok(())
    }

    #[test]
    fn implicit_copycss_reads_from_base_and_replaces_only_the_output_entry() -> Result<(), Error> {
        let temp = tempdir()?;
        let base = temp.path().join("doc");
        let output = temp.path().join("out");
        std::fs::create_dir_all(base.join("css"))?;
        std::fs::create_dir_all(output.join("css"))?;
        write(base.join("css/site.css"), "body {}")?;
        let original = temp.path().join("original.css");
        write(&original, "old css")?;
        std::fs::hard_link(&original, output.join("css/site.css"))?;
        let (_, warnings) = write_with_stylesheets(
            SafeMode::Safe,
            &base,
            &output.join("page.html"),
            &[("stylesdir", "css"), ("stylesheet", "site.css")],
        )?;
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(read_to_string(output.join("css/site.css"))?, "body {}");
        assert_eq!(read_to_string(original)?, "old css");
        Ok(())
    }

    #[test]
    fn missing_implicit_copycss_source_uses_the_installed_stylesheet() -> Result<(), Error> {
        let temp = tempdir()?;
        let base = temp.path().join("doc");
        let output = temp.path().join("out");
        std::fs::create_dir_all(base.join("css"))?;
        std::fs::create_dir_all(output.join("css"))?;
        let installed = output.join("css/site.css");
        write(&installed, "body {}")?;

        let attributes = [("stylesdir", "css"), ("stylesheet", "site.css")];
        let (_, warnings) = write_with_stylesheets(
            SafeMode::Safe,
            &base,
            &output.join("page.html"),
            &attributes,
        )?;
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(read_to_string(&installed)?, "body {}");

        let (_, warnings) = write_with_stylesheets(
            SafeMode::Safe,
            &base,
            &output.join("page.html"),
            &[
                ("stylesdir", "css"),
                ("stylesheet", "site.css"),
                ("copycss", "missing.css"),
            ],
        )?;
        assert!(warnings.iter().any(|w| w.message.contains("missing.css")));

        let (_, warnings) = write_with_stylesheets(
            SafeMode::Safe,
            &base,
            &output.join("page.html"),
            &[("stylesdir", "../css"), ("stylesheet", "site.css")],
        )?;
        assert!(warnings.iter().any(|w| w.message.contains("jail")));

        std::fs::create_dir(base.join("css/site.css"))?;
        let (_, warnings) = write_with_stylesheets(
            SafeMode::Safe,
            &base,
            &output.join("page.html"),
            &attributes,
        )?;
        assert!(warnings.iter().any(|w| w.message.contains("site.css")));
        assert_eq!(read_to_string(installed)?, "body {}");
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn copycss_preserves_symlinks_inside_source_and_output_directories() -> Result<(), Error> {
        use std::{
            fs::{create_dir_all, read_link},
            os::unix::fs::symlink,
        };

        let temp = tempdir()?;
        let base = temp.path().join("doc");
        let output = temp.path().join("out");
        let source_assets = std::path::absolute(base.join("assets"))?;
        create_dir_all(&source_assets)?;
        create_dir_all(output.join("assets"))?;
        create_dir_all(output.join("css"))?;
        let source_link = base.join("css");
        let output_link = output.join("css/site.css");
        symlink(&source_assets, &source_link)?;
        symlink("../assets/published.css", &output_link)?;
        write(source_assets.join("site.css"), "body {}")?;
        write(output.join("assets/published.css"), "old css")?;

        let (_, warnings) = write_with_stylesheets(
            SafeMode::Safe,
            &base,
            &output.join("page.html"),
            &[("stylesdir", "css"), ("stylesheet", "site.css")],
        )?;
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(read_to_string(source_link.join("site.css"))?, "body {}");
        assert_eq!(read_link(source_link)?, source_assets);
        assert_eq!(
            read_link(output_link)?,
            Path::new("../assets/published.css")
        );
        assert_eq!(
            read_to_string(output.join("assets/published.css"))?,
            "body {}"
        );
        Ok(())
    }

    #[test]
    fn copycss_recovers_the_stylesheet_filename() -> Result<(), Error> {
        let temp = tempdir()?;
        let output = temp.path().join("out");
        std::fs::create_dir(&output)?;
        write(temp.path().join("theme.css"), "p {}")?;
        let (_, warnings) = write_with_stylesheets(
            SafeMode::Safe,
            temp.path(),
            &output.join("page.html"),
            &[("stylesheet", "../published.css"), ("copycss", "theme.css")],
        )?;
        assert!(warnings.iter().any(|w| w.message.contains("jail")));
        assert_eq!(read_to_string(output.join("published.css"))?, "p {}");
        assert!(!temp.path().join("published.css").exists());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn copycss_resolves_the_parent_of_a_symlinked_output_directory() -> Result<(), Error> {
        let temp = tempdir()?;
        let output = temp.path().join("out");
        let nested = output.join("nested");
        std::fs::create_dir_all(&nested)?;
        let linked = temp.path().join("linked");
        std::os::unix::fs::symlink(&nested, &linked)?;

        let (_, warnings) = write_with_stylesheets(
            SafeMode::Safe,
            temp.path(),
            &linked.join("..").join("page.html"),
            &[],
        )?;
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(output.join("asciidoctor-light-mode.css").is_file());
        assert!(!temp.path().join("asciidoctor-light-mode.css").exists());
        Ok(())
    }

    #[test]
    fn embedded_custom_css_uses_the_configured_base() -> Result<(), Error> {
        let temp = tempdir()?;
        write(temp.path().join("theme.css"), "body { color: coral; }")?;
        let builder = ParserOptions::builder()
            .with_base_dir(temp.path())
            .with_attribute("stylesheet", "../theme.css");
        let parsed = parse("Body.\n", &builder.clone().build()?)?;
        let converter = Converter::new_with_variant(
            ConverterOptions::builder()
                .safe_mode(SafeMode::Safe)
                .build(),
            builder,
            HtmlVariant::Standard,
        )?;
        let mut html = Vec::new();
        let mut warnings = Vec::new();
        let source = WarningSource::new("html");
        converter.write_to(
            parsed.document(),
            &mut html,
            None,
            None,
            &mut Diagnostics::new(&source, &mut warnings),
        )?;
        assert!(String::from_utf8(html)?.contains("body { color: coral; }"));
        assert!(warnings.iter().any(|w| w.message.contains("jail")));
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn copycss_skips_symlinks_outside_the_output_directory() -> Result<(), Error> {
        let temp = tempdir()?;
        let output = temp.path().join("out");
        std::fs::create_dir(&output)?;
        std::os::unix::fs::symlink(temp.path(), output.join("assets"))?;
        let (_, warnings) = write_with_stylesheets(
            SafeMode::Safe,
            temp.path(),
            &output.join("page.html"),
            &[("stylesdir", "assets/new")],
        )?;
        assert!(
            warnings
                .iter()
                .any(|w| w.message.contains("outside of jail"))
        );
        assert!(!temp.path().join("new").exists());
        Ok(())
    }

    #[test]
    fn linkcss_with_default_stylesheet_writes_builtin_css() -> Result<(), Error> {
        let tmp = tempdir()?;
        let html_path = tmp.path().join("output.html");

        let input = "= Title\n:linkcss:\n\nHello.\n";
        let mut attrs = HashMap::<Cow<'_, str>, AttributeValue<'_>>::new();
        attrs.insert("linkcss".into(), AttributeValue::Bool(true));
        attrs.insert("copycss".into(), AttributeValue::String(Cow::Borrowed("")));

        let parser_options = ParserOptions::from_attributes(attrs)?;
        let parsed = parse(input, &parser_options)?;
        let doc = parsed.document();

        let converter_options = ConverterOptions::builder()
            .generator_metadata(GeneratorMetadata::new("acdc", "0.1.0"))
            .build();
        let converter = Converter::new_with_variant(
            converter_options,
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
            ),
            HtmlVariant::Standard,
        )?;

        // Run a full file conversion: this writes HTML and copies CSS as
        // companion artifacts in one step.
        let mut html_output = Vec::new();
        let mut warnings = Vec::new();
        let source = WarningSource::new("html");
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        converter.write_to(
            doc,
            &mut html_output,
            None,
            Some(&html_path),
            &mut diagnostics,
        )?;
        write(&html_path, &html_output)?;

        // The built-in stylesheet should have been written to disk
        let css_path = tmp.path().join("asciidoctor-light-mode.css");
        assert!(
            css_path.exists(),
            "built-in stylesheet should be written to disk at {}",
            css_path.display()
        );

        let css_content = read_to_string(&css_path)?;
        assert!(
            !css_content.is_empty(),
            "written CSS file should not be empty"
        );

        Ok(())
    }

    #[test]
    fn copycss_value_used_as_source_path() -> Result<(), Error> {
        let tmp = tempdir()?;
        let html_path = tmp.path().join("output.html");

        // Create a custom CSS file to be used as copycss source
        let custom_css_path = tmp.path().join("my-custom.css");
        write(&custom_css_path, "body { color: red; }")?;

        let input = "= Title\n:linkcss:\n:stylesheet: target.css\n\nHello.\n";
        let mut attrs = HashMap::<Cow<'_, str>, AttributeValue<'_>>::new();
        attrs.insert("linkcss".into(), AttributeValue::Bool(true));
        attrs.insert(
            "copycss".into(),
            AttributeValue::String(custom_css_path.to_string_lossy()),
        );
        attrs.insert(
            "stylesheet".into(),
            AttributeValue::String("target.css".into()),
        );

        let parser_options = ParserOptions::from_attributes(attrs)?;
        let parsed = parse(input, &parser_options)?;
        let doc = parsed.document();

        let converter_options = ConverterOptions::builder()
            .safe_mode(SafeMode::Unsafe)
            .generator_metadata(GeneratorMetadata::new("acdc", "0.1.0"))
            .build();
        let converter = Converter::new_with_variant(
            converter_options,
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
            ),
            HtmlVariant::Standard,
        )?;

        // Run a full file conversion: this writes HTML and copies CSS as
        // companion artifacts in one step.
        let mut html_output = Vec::new();
        let mut warnings = Vec::new();
        let source = WarningSource::new("html");
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        converter.write_to(
            doc,
            &mut html_output,
            None,
            Some(&html_path),
            &mut diagnostics,
        )?;
        write(&html_path, &html_output)?;

        // The custom CSS should have been copied to target.css
        let target_path = tmp.path().join("target.css");
        assert!(
            target_path.exists(),
            "copycss source should be copied to target path at {}",
            target_path.display()
        );

        let content = read_to_string(&target_path)?;
        assert_eq!(
            content, "body { color: red; }",
            "copied file should have the custom CSS content"
        );

        Ok(())
    }

    #[test]
    fn no_stylesheet_mode_skips_copycss() -> Result<(), Error> {
        let tmp = tempdir()?;
        let html_path = tmp.path().join("output.html");

        let input = ":!stylesheet:\n:linkcss:\n\nHello.\n";
        let mut attrs = HashMap::<Cow<'_, str>, AttributeValue<'_>>::new();
        attrs.insert("stylesheet".into(), AttributeValue::Bool(false));
        attrs.insert("linkcss".into(), AttributeValue::Bool(true));
        attrs.insert("copycss".into(), AttributeValue::String(Cow::Borrowed("")));

        let parser_options = ParserOptions::from_attributes(attrs)?;
        let parsed = parse(input, &parser_options)?;
        let doc = parsed.document();

        let converter_options = ConverterOptions::builder()
            .generator_metadata(GeneratorMetadata::new("acdc", "0.1.0"))
            .build();
        let converter = Converter::new_with_variant(
            converter_options,
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
            ),
            HtmlVariant::Standard,
        )?;

        let mut html_output = Vec::new();
        let mut warnings = Vec::new();
        let source = WarningSource::new("html");
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        converter.write_to(
            doc,
            &mut html_output,
            None,
            Some(&html_path),
            &mut diagnostics,
        )?;

        // No CSS files should be written
        let css_files: Vec<_> = std::fs::read_dir(tmp.path())?
            .filter_map(std::result::Result::ok)
            .filter(|e| e.path().extension().is_some_and(|ext| ext == "css"))
            .collect();
        assert!(
            css_files.is_empty(),
            "no CSS files should be written in no-stylesheet mode"
        );

        Ok(())
    }

    #[test]
    fn embedded_mode_skips_copycss() -> Result<(), Error> {
        let tmp = tempdir()?;
        let html_path = tmp.path().join("output.html");

        let input = "= Title\n:linkcss:\n\nHello.\n";
        let mut attrs = HashMap::<Cow<'_, str>, AttributeValue<'_>>::new();
        attrs.insert("linkcss".into(), AttributeValue::Bool(true));
        attrs.insert("copycss".into(), AttributeValue::String(Cow::Borrowed("")));

        let parser_options = ParserOptions::from_attributes(attrs)?;
        let parsed = parse(input, &parser_options)?;
        let doc = parsed.document();

        let converter_options = ConverterOptions::builder()
            .generator_metadata(GeneratorMetadata::new("acdc", "0.1.0"))
            .embedded(true)
            .build();
        let converter = Converter::new_with_variant(
            converter_options,
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
            ),
            HtmlVariant::Standard,
        )?;

        let mut html_output = Vec::new();
        let mut warnings = Vec::new();
        let source = WarningSource::new("html");
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        converter.write_to(
            doc,
            &mut html_output,
            None,
            Some(&html_path),
            &mut diagnostics,
        )?;

        // No CSS files should be written in embedded mode
        let css_files: Vec<_> = std::fs::read_dir(tmp.path())?
            .filter_map(std::result::Result::ok)
            .filter(|e| e.path().extension().is_some_and(|ext| ext == "css"))
            .collect();
        assert!(
            css_files.is_empty(),
            "no CSS files should be written in embedded mode, found: {:?}",
            css_files
                .iter()
                .map(std::fs::DirEntry::path)
                .collect::<Vec<_>>()
        );

        Ok(())
    }
}

mod docinfo {
    use super::*;
    use std::fs::write;
    use tempfile::tempdir;

    /// Helper: create a temp dir with an `.adoc` source file and optional docinfo files,
    /// parse it, and return the converted HTML string.
    fn convert_with_docinfo(
        adoc_content: &str,
        docinfo_files: &[(&str, &str)],
        embedded: bool,
        safe_mode: SafeMode,
    ) -> Result<String, Box<dyn StdError>> {
        let tmp = tempdir()?;
        let adoc_path = tmp.path().join("mydoc.adoc");
        write(&adoc_path, adoc_content)?;

        for (name, content) in docinfo_files {
            write(tmp.path().join(name), content)?;
        }

        let parser_options = ParserOptions::default();
        let parsed = parse_file(&adoc_path, &parser_options)?;
        let doc = parsed.document();

        let converter_options = ConverterOptions::builder()
            .generator_metadata(GeneratorMetadata::new("acdc", "0.1.0"))
            .safe_mode(safe_mode)
            .build();
        let converter = Converter::new_with_variant(
            converter_options,
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
            ),
            HtmlVariant::Standard,
        )?;
        let render_options = RenderOptions {
            embedded,
            source_dir: Some(tmp.path().to_path_buf()),
            docname: Some("mydoc".to_string()),
            ..RenderOptions::default()
        };

        let html = converter.convert_to_string(doc, &render_options)?;
        Ok(html)
    }

    #[test]
    fn shared_head_docinfo_injected() -> Result<(), Box<dyn StdError>> {
        let html = convert_with_docinfo(
            "= Title\n:docinfo: shared\n\nHello.\n",
            &[("docinfo.html", "<style>.custom { color: red; }</style>")],
            false,
            SafeMode::Unsafe,
        )?;

        assert!(
            html.contains("<style>.custom { color: red; }</style>"),
            "shared head docinfo content should be in output"
        );
        // Content should appear before </head>
        let before_head_close = html.split("</head>").next().unwrap_or("");
        assert!(
            before_head_close.contains("<style>.custom { color: red; }</style>"),
            "docinfo head content should appear before </head>"
        );
        Ok(())
    }

    #[test]
    fn private_head_docinfo_injected() -> Result<(), Box<dyn StdError>> {
        let html = convert_with_docinfo(
            "= Title\n:docinfo: private\n\nHello.\n",
            &[(
                "mydoc-docinfo.html",
                "<meta name=\"custom\" content=\"value\">",
            )],
            false,
            SafeMode::Unsafe,
        )?;

        assert!(
            html.contains("<meta name=\"custom\" content=\"value\">"),
            "private head docinfo content should be in output"
        );
        Ok(())
    }

    #[test]
    fn shared_header_docinfo_injected() -> Result<(), Box<dyn StdError>> {
        let html = convert_with_docinfo(
            "= Title\n:docinfo: shared\n\nHello.\n",
            &[(
                "docinfo-header.html",
                "<div id=\"custom-banner\">Banner</div>",
            )],
            false,
            SafeMode::Unsafe,
        )?;

        assert!(
            html.contains("<div id=\"custom-banner\">Banner</div>"),
            "shared header docinfo content should be in output"
        );
        // Content should appear after <body...>
        let after_body_open = html.split("<body").nth(1).unwrap_or("");
        assert!(
            after_body_open.contains("<div id=\"custom-banner\">Banner</div>"),
            "docinfo header content should appear after <body>"
        );
        Ok(())
    }

    #[test]
    fn private_header_docinfo_injected() -> Result<(), Box<dyn StdError>> {
        let html = convert_with_docinfo(
            "= Title\n:docinfo: private\n\nHello.\n",
            &[(
                "mydoc-docinfo-header.html",
                "<nav id=\"private-nav\">Nav</nav>",
            )],
            false,
            SafeMode::Unsafe,
        )?;

        assert!(
            html.contains("<nav id=\"private-nav\">Nav</nav>"),
            "private header docinfo content should be in output"
        );
        Ok(())
    }

    #[test]
    fn shared_footer_docinfo_injected() -> Result<(), Box<dyn StdError>> {
        let html = convert_with_docinfo(
            "= Title\n:docinfo: shared\n\nHello.\n",
            &[(
                "docinfo-footer.html",
                "<script>console.log('analytics');</script>",
            )],
            false,
            SafeMode::Unsafe,
        )?;

        assert!(
            html.contains("<script>console.log('analytics');</script>"),
            "shared footer docinfo content should be in output"
        );
        // Content should appear before </body>
        let before_body_close = html.split("</body>").next().unwrap_or("");
        assert!(
            before_body_close.contains("<script>console.log('analytics');</script>"),
            "docinfo footer content should appear before </body>"
        );
        Ok(())
    }

    #[test]
    fn private_footer_docinfo_injected() -> Result<(), Box<dyn StdError>> {
        let html = convert_with_docinfo(
            "= Title\n:docinfo: private\n\nHello.\n",
            &[(
                "mydoc-docinfo-footer.html",
                "<div id=\"private-footer\">PF</div>",
            )],
            false,
            SafeMode::Unsafe,
        )?;

        assert!(
            html.contains("<div id=\"private-footer\">PF</div>"),
            "private footer docinfo content should be in output"
        );
        Ok(())
    }

    #[test]
    fn combined_shared_and_private() -> Result<(), Box<dyn StdError>> {
        let html = convert_with_docinfo(
            "= Title\n:docinfo: shared,private\n\nHello.\n",
            &[
                ("docinfo.html", "<!-- shared-head -->"),
                ("mydoc-docinfo.html", "<!-- private-head -->"),
                ("docinfo-header.html", "<!-- shared-header -->"),
                ("mydoc-docinfo-header.html", "<!-- private-header -->"),
                ("docinfo-footer.html", "<!-- shared-footer -->"),
                ("mydoc-docinfo-footer.html", "<!-- private-footer -->"),
            ],
            false,
            SafeMode::Unsafe,
        )?;

        // All six should be present
        assert!(html.contains("<!-- shared-head -->"), "shared head missing");
        assert!(
            html.contains("<!-- private-head -->"),
            "private head missing"
        );
        assert!(
            html.contains("<!-- shared-header -->"),
            "shared header missing"
        );
        assert!(
            html.contains("<!-- private-header -->"),
            "private header missing"
        );
        assert!(
            html.contains("<!-- shared-footer -->"),
            "shared footer missing"
        );
        assert!(
            html.contains("<!-- private-footer -->"),
            "private footer missing"
        );

        // Private should appear before shared (within each position)
        let before_shared = html.split("<!-- shared-head -->").next().unwrap_or("");
        assert!(
            before_shared.contains("<!-- private-head -->"),
            "private head should come before shared head"
        );

        Ok(())
    }

    #[test]
    fn embedded_mode_skips_docinfo() -> Result<(), Box<dyn StdError>> {
        let html = convert_with_docinfo(
            "= Title\n:docinfo: shared\n\nHello.\n",
            &[
                ("docinfo.html", "<!-- should-not-appear -->"),
                ("docinfo-footer.html", "<!-- also-hidden -->"),
            ],
            true,
            SafeMode::Unsafe,
        )?;

        assert!(
            !html.contains("<!-- should-not-appear -->"),
            "docinfo head should not appear in embedded mode"
        );
        assert!(
            !html.contains("<!-- also-hidden -->"),
            "docinfo footer should not appear in embedded mode"
        );
        Ok(())
    }

    #[test]
    fn missing_file_no_error() -> Result<(), Box<dyn StdError>> {
        // No docinfo files present, should not error
        let html = convert_with_docinfo(
            "= Title\n:docinfo: shared\n\nHello.\n",
            &[],
            false,
            SafeMode::Unsafe,
        )?;

        // Should still produce valid HTML
        assert!(html.contains("<!DOCTYPE html>"));
        assert!(html.contains("</html>"));
        Ok(())
    }

    #[test]
    fn docinfodir_overrides_source_dir() -> Result<(), Box<dyn StdError>> {
        let tmp = tempdir()?;

        // Create source file in root
        let adoc_path = tmp.path().join("mydoc.adoc");
        write(
            &adoc_path,
            "= Title\n:docinfo: shared\n:docinfodir: custom-docinfo\n\nHello.\n",
        )?;

        // Create docinfo in a subdirectory
        let docinfo_dir = tmp.path().join("custom-docinfo");
        std::fs::create_dir(&docinfo_dir)?;
        write(docinfo_dir.join("docinfo.html"), "<!-- from-custom-dir -->")?;

        // Also create one in source dir (should NOT be picked up)
        write(tmp.path().join("docinfo.html"), "<!-- from-source-dir -->")?;

        let parser_options = ParserOptions::default();
        let parsed = parse_file(&adoc_path, &parser_options)?;
        let doc = parsed.document();

        let converter_options = ConverterOptions::builder()
            .safe_mode(SafeMode::Unsafe)
            .generator_metadata(GeneratorMetadata::new("acdc", "0.1.0"))
            .build();
        let converter = Converter::new_with_variant(
            converter_options,
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
            ),
            HtmlVariant::Standard,
        )?;
        let render_options = RenderOptions {
            source_dir: Some(tmp.path().to_path_buf()),
            docname: Some("mydoc".to_string()),
            ..RenderOptions::default()
        };

        let html = converter.convert_to_string(doc, &render_options)?;

        assert!(
            html.contains("<!-- from-custom-dir -->"),
            "should use docinfo from docinfodir"
        );
        assert!(
            !html.contains("<!-- from-source-dir -->"),
            "should not use docinfo from source dir when docinfodir is set"
        );
        Ok(())
    }

    #[test]
    fn secure_safe_mode_disables_docinfo() -> Result<(), Box<dyn StdError>> {
        let html = convert_with_docinfo(
            "= Title\n:docinfo: shared\n\nHello.\n",
            &[("docinfo.html", "<!-- secret-content -->")],
            false,
            SafeMode::Secure,
        )?;

        assert!(
            !html.contains("<!-- secret-content -->"),
            "docinfo should not appear in secure safe mode"
        );
        Ok(())
    }

    #[test]
    fn attribute_substitution_in_docinfo() -> Result<(), Box<dyn StdError>> {
        let html = convert_with_docinfo(
            "= Title\n:docinfo: shared\n:my-custom-attr: replaced-value\n\nHello.\n",
            &[(
                "docinfo.html",
                "<meta name=\"custom\" content=\"{my-custom-attr}\">",
            )],
            false,
            SafeMode::Unsafe,
        )?;

        assert!(
            html.contains("<meta name=\"custom\" content=\"replaced-value\">"),
            "attribute references in docinfo should be substituted"
        );
        assert!(
            !html.contains("{my-custom-attr}"),
            "raw attribute reference should not remain"
        );
        Ok(())
    }

    #[test]
    fn docinfo_bare_attribute_defaults_to_private() -> Result<(), Box<dyn StdError>> {
        // `:docinfo:` with no value should default to "private"
        let html = convert_with_docinfo(
            "= Title\n:docinfo:\n\nHello.\n",
            &[("mydoc-docinfo.html", "<!-- private-default -->")],
            false,
            SafeMode::Unsafe,
        )?;

        assert!(
            html.contains("<!-- private-default -->"),
            "bare :docinfo: should default to private scope"
        );
        Ok(())
    }

    #[test]
    fn granular_shared_head_only() -> Result<(), Box<dyn StdError>> {
        let html = convert_with_docinfo(
            "= Title\n:docinfo: shared-head\n\nHello.\n",
            &[
                ("docinfo.html", "<!-- head-content -->"),
                ("docinfo-footer.html", "<!-- footer-should-not-appear -->"),
            ],
            false,
            SafeMode::Unsafe,
        )?;

        assert!(
            html.contains("<!-- head-content -->"),
            "shared-head docinfo should appear"
        );
        assert!(
            !html.contains("<!-- footer-should-not-appear -->"),
            "footer docinfo should not appear when only shared-head is set"
        );
        Ok(())
    }
}

mod toc_footnote {
    use super::*;

    /// Helper: convert an `AsciiDoc` string to embedded HTML (mirrors WASM editor path).
    fn convert_embedded(input: &str) -> Result<String, Error> {
        let parser_options = ParserOptions::default();
        let parsed = parse(input, &parser_options)?;
        let doc = parsed.document();
        let converter_options = ConverterOptions::builder()
            .generator_metadata(GeneratorMetadata::new("acdc", "0.1.0"))
            .build();
        let converter = Converter::new_with_variant(
            converter_options,
            ParserOptions::builder().with_attributes(
                acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs(),
            ),
            HtmlVariant::Standard,
        )?;
        let render_options = RenderOptions {
            embedded: true,
            ..RenderOptions::default()
        };
        let mut output = Vec::new();
        let mut warnings = Vec::new();
        let source = WarningSource::new("html");
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        converter.convert_to_writer(doc, &mut output, &render_options, &mut diagnostics)?;
        Ok(String::from_utf8(output)?)
    }

    #[test]
    fn toc_footnote_id_not_duplicated() -> Result<(), Error> {
        // Use a named footnote so the id="_footnote_{name}" path is exercised
        let input = "= Document\n:toc:\n\n== Section with footnotefootnote:fn1[A note]\n\nBody.\n";
        let html = convert_embedded(input)?;

        // TOC should render in embedded mode
        assert!(
            html.contains("id=\"toc\""),
            "TOC should render in embedded mode:\n{html}"
        );

        // The footnote id should appear exactly once (on the heading, not in the TOC)
        let count = html.matches("id=\"_footnote_fn1\"").count();
        assert_eq!(
            count, 1,
            "id=\"_footnote_fn1\" should appear exactly once, found {count}:\n{html}"
        );

        // TOC entry should not contain nested <a> tags inside the TOC link
        let toc_section = html
            .split("id=\"toc\"")
            .nth(1)
            .and_then(|s| s.split("</div>\n</div>").next())
            .unwrap_or("");
        assert!(
            !toc_section.contains("<a class=\"footnote-ref\""),
            "TOC should not contain footnote anchor links:\n{toc_section}"
        );

        // Footnotes section should still render correctly
        assert!(
            html.contains("id=\"footnotes\""),
            "Footnotes section should render:\n{html}"
        );

        Ok(())
    }
}
#[test]
fn table_paragraphs_keep_boundaries_in_both_variants() -> Result<(), Error> {
    let source = "= Table\n\n[cols=\"1,1a\"]\n|===\n|Before.\n////\nInside.\n////\nAfter.\n\nSecond.\n|First nested.\n\nSecond nested.\n|===\n";
    let parsed = acdc_parser::parse(source, &acdc_parser::Options::default())?;
    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        let output = render_fixture_document(parsed.document(), variant, true)?;
        assert!(!output.contains("After.Second."), "{output}");
        assert!(!output.contains("First nested.Second nested."), "{output}");
        assert!(output.contains("After.</p>"), "{output}");
        assert!(output.contains("Second.</p>"), "{output}");
        assert!(output.contains("First nested.</p>"), "{output}");
        assert!(output.contains("Second nested.</p>"), "{output}");
    }
    let parsed = acdc_parser::parse(
        "[cols=\"1a\"]\n|===\n|\n:value: cell\n\nSingle.\n|===\n",
        &acdc_parser::Options::default(),
    )?;
    let output = render_fixture_document(parsed.document(), HtmlVariant::Semantic, true)?;
    assert!(output.contains("<p>Single.</p>"), "{output}");
    let parsed = acdc_parser::parse(
        "[cols=\"1\",options=header]\n|===\n|First.\n\nSecond.\n|Body.\n|===\n",
        &acdc_parser::Options::default(),
    )?;
    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        let output = render_fixture_document(parsed.document(), variant, true)?;
        assert!(output.contains(">First.\nSecond.</th>"), "{output}");
    }
    Ok(())
}

#[test]
fn asciidoc_table_paragraphs_keep_unique_link_targets() -> Result<(), Error> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/source/html/embedded/subs_table_asciidoc_paragraphs.adoc");
    let parsed = parse_file(&path, &ParserOptions::default())?;
    assert_eq!(parsed.document().footnotes().count(), 1);
    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        for embedded in [true, false] {
            let output = render_fixture_document(parsed.document(), variant, embedded)?;
            check_link_structure(&output, "asciidoc table paragraphs")?;
        }
    }
    Ok(())
}

#[test]
fn title_footnotes_keep_unique_link_targets() -> Result<(), Error> {
    for name in ["title_macro_registration", "title_macro_contexts"] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("tests/fixtures/source/html/embedded/{name}.adoc"));
        for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
            for embedded in [true, false] {
                let output = render_fixture(&path, variant, embedded)?;
                check_link_structure(&output, name)?;
            }
        }
    }
    Ok(())
}

#[test]
fn heading_and_title_footnotes_keep_unique_link_targets() -> Result<(), Error> {
    let source = "= T\n:toc:\n\n.Unused footnote:[Unused note.]\n== Heading footnote:[Heading note.]\n\n.Title footnote:named[Title note.]\n[#target]\nParagraph.\n\n[discrete]\n=== Discrete footnote:[Discrete note.]\n\nBody footnote:[Body note.], footnote:named[], and <<target>>.\n";
    let parsed = parse(source, &ParserOptions::default())?;
    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        for embedded in [true, false] {
            let output = render_fixture_document(parsed.document(), variant, embedded)?;
            check_link_structure(&output, "heading_and_title_macro_registration")?;
        }
    }
    Ok(())
}

#[rstest::rstest]
fn table_metadata_reaches_rendered_decoration(
    #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
) -> Result<(), Error> {
    for (declarations, classes) in [
        (
            "[frame=none,grid=none,stripes=none]\n",
            "frame-none grid-none",
        ),
        (
            "[frame=all,grid=cols,stripes=odd]\n",
            "frame-all grid-cols stripes-odd",
        ),
        ("", "frame-sides grid-rows stripes-even"),
    ] {
        let parsed = parse(
            &format!(
                "= Tables\n:table-frame: ends\n:table-grid: cols\n:table-stripes: odd\n\n\
                 :table-frame: sides\n:table-grid: rows\n:table-stripes: even\n\n\
                 {declarations}|===\n|Cell\n|===\n"
            ),
            &ParserOptions::builder()
                .with_compatibility_mode(mode)
                .build()?,
        )?;
        for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
            let output = render_fixture_document(parsed.document(), variant, true)?;
            let prefix = match variant {
                HtmlVariant::Standard => "tableblock ",
                HtmlVariant::Semantic => "",
            };
            assert!(
                output.contains(&format!("<table class=\"{prefix}{classes} stretch\">")),
                "{mode:?} {variant:?}: {output}"
            );
        }
    }
    Ok(())
}

#[test]
fn character_references_render_without_double_escaping() -> Result<(), Error> {
    let parsed = parse("&copy;&#65;\n", &ParserOptions::default())?;
    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        let html = render_fixture_document(parsed.document(), variant, true)?;
        assert!(html.contains("&copy;&#65;"), "{html}");
        assert!(!html.contains("&amp;copy;"), "{html}");
    }
    Ok(())
}

#[test]
fn head_title_keeps_literal_text_inside_the_title_element() -> Result<(), Error> {
    let source = include_str!("fixtures/source/html/standalone/character_reference_head_text.adoc");
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let parsed = parse(
            source,
            &ParserOptions::builder()
                .with_compatibility_mode(mode)
                .build()?,
        )?;
        for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
            let converter = Converter::new_with_variant(
                ConverterOptions::default(),
                ParserOptions::builder().with_compatibility_mode(mode),
                variant,
            )?;
            let mut output = Vec::new();
            let mut warnings = Vec::new();
            converter.convert_to_writer(
                parsed.document(),
                &mut output,
                &RenderOptions::default(),
                &mut Diagnostics::new(&WarningSource::new("html"), &mut warnings),
            )?;
            let output = String::from_utf8(output)?;
            let (head, _) = output.split_once("</head>").ok_or("HTML head")?;
            assert!(head.contains("<title>Active © and &amp;#169; Bold &lt;/title&gt;&lt;script&gt;probe()&lt;/script&gt;: Sub &amp; and &amp;amp;</title>"), "{head}");
            assert_eq!(head.matches("</title>").count(), 1);
            assert!(!head.contains("<script>probe()"));
            assert!(warnings.is_empty(), "{warnings:?}");
        }
    }
    Ok(())
}

#[rstest::rstest]
fn body_attribute_escaping_preserves_caller_values(
    #[values(HtmlVariant::Standard, HtmlVariant::Semantic)] variant: HtmlVariant,
    #[values(false, true)] locked: bool,
) -> Result<(), Error> {
    let source = "= Book\n:doctype: book\n:sectnums:\n:toc:\n:chapter-signifier: A&B\n\n== Chapter\n\n:source-language: A&B\"\n\n[source]\n----\ntext\n----\n";
    let attributes = [
        ("chapter-signifier", AttributeValue::String("A&B".into())),
        ("source-language", AttributeValue::String("A&B\"".into())),
    ];
    let html =
        convert_string_with_variant(source, if locked { &attributes } else { &[] }, variant)?;
    let (signifier, language) = if locked {
        ("A&B", "A&B\"")
    } else {
        ("A&amp;B", "A&amp;B&quot;")
    };
    assert!(html.contains(&format!(r##"href="#_chapter">{signifier} 1. Chapter</a>"##)));
    assert!(html.contains(&format!(
        r#"class="language-{language}" data-lang="{language}""#
    )));
    Ok(())
}

#[rstest::rstest]
fn toc_signifiers_apply_retained_substitutions_before_numbering(
    #[values(HtmlVariant::Standard, HtmlVariant::Semantic)] variant: HtmlVariant,
) -> Result<(), Error> {
    let source = "= Book\n:doctype: book\n:sectnums:\n:partnums:\n:toc:\n:label: A & B\n:chapter-signifier: pass:a,c[{label}]\n:part-signifier: pass:[P&amp;Q]\n:appendix-caption: pass:[A&lt;B]\n\n= Part\n\n== Chapter\n\n[appendix]\n== Notes\n";
    let html = convert_string_with_variant(source, &[], variant)?;
    for link in [
        r##"href="#_part">P&amp;Q I: Part</a>"##,
        r##"href="#_chapter">A &amp;amp; B 1. Chapter</a>"##,
        r##"href="#_notes">A&lt;B A: Notes</a>"##,
    ] {
        assert!(html.contains(link), "missing {link}");
    }
    Ok(())
}

#[rstest::rstest]
fn explicit_source_language_keeps_references_and_escapes_delimiters(
    #[values(HtmlVariant::Standard, HtmlVariant::Semantic)] variant: HtmlVariant,
) -> Result<(), Error> {
    let source = "= Doc\n\n[source]\n----\nx\n----\n\n[source,{source-language}]\n----\ny\n----\n\n[source,{label}]\n----\nz\n----\n";
    let attributes = [
        (
            "source-language",
            AttributeValue::String("c&#43;&#43;".into()),
        ),
        (
            "label",
            AttributeValue::String(r#"x&#x2b;&amp;&"<>"#.into()),
        ),
    ];
    let html = convert_string_with_variant(source, &attributes, variant)?;
    assert_eq!(
        html.matches(r#"class="language-c&#43;&#43;" data-lang="c&#43;&#43;""#)
            .count(),
        2
    );
    assert!(html.contains(r#"data-lang="x&#x2b;&amp;&amp;&quot;&lt;&gt;""#));
    Ok(())
}
