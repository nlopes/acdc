use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use acdc_converters_core::{
    Converter as _, Diagnostics, GeneratorMetadata, Options as ConverterOptions, Warning,
    WarningSource, xref::ReferenceResolution,
};
use acdc_converters_dev::output::remove_lines_trailing_whitespace;
use acdc_converters_html as html;
use acdc_converters_markdown::{Converter, MarkdownVariant};
use acdc_parser::{CompatibilityMode, Options as ParserOptions, parse};
use pulldown_cmark::{
    Alignment, CodeBlockKind, Event, Options as MarkdownParserOptions, Parser as MarkdownParser,
    Tag, TagEnd,
};

mod support;

type Error = Box<dyn std::error::Error>;

#[test]
fn decoded_media_links_keep_literal_values_in_markdown() -> Result<(), Error> {
    let input = include_str!("fixtures/source/decoded_output_controls.adoc");
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let parsed = parse(
            input,
            &ParserOptions::builder()
                .with_compatibility_mode(mode)
                .build()?,
        )?;
        for variant in [MarkdownVariant::GitHubFlavored, MarkdownVariant::CommonMark] {
            let converter = Converter::new(
                ConverterOptions::default(),
                ParserOptions::builder().with_compatibility_mode(mode),
            )?
            .with_variant(variant);
            let mut output = Vec::new();
            let mut warnings = Vec::new();
            converter.write_to(
                parsed.document(),
                &mut output,
                None,
                None,
                &mut Diagnostics::new(&WarningSource::new("markdown"), &mut warnings),
            )?;
            let output = String::from_utf8(output)?;
            let events = parse_markdown(&output, variant);
            let links = events
                .iter()
                .filter_map(|event| {
                    if let Event::Start(Tag::Link { dest_url, .. }) = event {
                        Some(dest_url.as_ref())
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>();
            for target in [
                "'https://example.org/block'",
                "'https://example.org/icon'",
                "'https://example.org/inline'",
            ] {
                assert!(links.contains(&target), "{mode:?} {variant:?}: {output}");
            }
            assert!(events.iter().any(|event| matches!(event, Event::Start(Tag::Image { dest_url, .. }) if dest_url.as_ref() == "'literal.svg")), "{output}");
            assert!(output.contains("width=\"&#39;40&#39;\""), "{output}");
            assert!(output.contains("height=\"&#39;&#39;\""), "{output}");
        }
    }
    Ok(())
}

#[test]
fn literal_caption_markup_stays_text_in_both_markdown_variants() -> Result<(), Error> {
    let input = format!(
        "{}\nExtra <span>literal</span> and &lt;encoded&gt;.\n\npass:[<b>Raw</b>].\n",
        include_str!("fixtures/source/caption_families.adoc")
    );
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let parsed = parse(
            &input,
            &ParserOptions::builder()
                .with_compatibility_mode(mode)
                .build()?,
        )?;
        for variant in [MarkdownVariant::GitHubFlavored, MarkdownVariant::CommonMark] {
            let converter = Converter::new(
                ConverterOptions::default(),
                ParserOptions::builder().with_compatibility_mode(mode),
            )?
            .with_variant(variant);
            let mut output = Vec::new();
            let mut warnings = Vec::new();
            converter.write_to(
                parsed.document(),
                &mut output,
                None,
                None,
                &mut Diagnostics::new(&WarningSource::new("markdown"), &mut warnings),
            )?;
            let output = String::from_utf8(output)?;
            let mut text = String::new();
            let mut markup = String::new();
            for event in parse_markdown(&output, variant) {
                if let Event::Text(value) = event {
                    text.push_str(&value);
                } else if let Event::Html(value) | Event::InlineHtml(value) = event {
                    markup.push_str(&value);
                }
            }
            assert_eq!(text.matches("<tag>").count(), 8, "{output}");
            assert!(
                text.contains("Extra <span>literal</span> and <encoded>."),
                "{output}"
            );
            assert!(
                markup.contains("<b>") && markup.contains("</b>"),
                "{output}"
            );
        }
    }
    Ok(())
}

#[test]
fn link_tooltips_preserve_parser_selected_text() -> Result<(), Error> {
    let input = include_str!("fixtures/source/inline_text_projections.adoc");
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let parsed = parse(
            input,
            &ParserOptions::builder()
                .with_compatibility_mode(mode)
                .build()?,
        )?;
        for variant in [MarkdownVariant::GitHubFlavored, MarkdownVariant::CommonMark] {
            let converter = Converter::new(
                ConverterOptions::default(),
                ParserOptions::builder().with_compatibility_mode(mode),
            )?
            .with_variant(variant);
            let mut output = Vec::new();
            let mut warnings = Vec::new();
            converter.write_to(
                parsed.document(),
                &mut output,
                None,
                None,
                &mut Diagnostics::new(&WarningSource::new("markdown"), &mut warnings),
            )?;
            let output = String::from_utf8(output)?;
            let events = parse_markdown(&output, variant);
            let titles = events
                .iter()
                .filter_map(|event| {
                    if let Event::Start(Tag::Link { title, .. }) = event {
                        Some(title.as_ref())
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>();
            assert_eq!(
                titles.iter().filter(|&&title| title == "© → --").count(),
                4,
                "{output}"
            );
            assert_eq!(
                titles.iter().filter(|&&title| title.is_empty()).count(),
                2,
                "{output}"
            );
            assert!(
                output.contains("[Empty](https://example.org \"\")"),
                "{output}"
            );
            assert!(output.contains("[Absent](https://example.org)"), "{output}");
            assert!(titles.contains(&"© ->\u{2009}—\u{2009}"), "{output}");
            assert!(warnings.is_empty(), "{warnings:?}");
        }
    }
    Ok(())
}

#[test]
fn curved_quotes_preserve_punctuation_and_inline_identity() -> Result<(), Error> {
    let input = include_str!("fixtures/source/resolved_curved_quotes.adoc");
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let parsed = parse(
            input,
            &ParserOptions::builder()
                .with_compatibility_mode(mode)
                .build()?,
        )?;
        for variant in [MarkdownVariant::GitHubFlavored, MarkdownVariant::CommonMark] {
            let converter = Converter::new(
                ConverterOptions::default(),
                ParserOptions::builder().with_compatibility_mode(mode),
            )?
            .with_variant(variant);
            let mut output = Vec::new();
            let mut warnings = Vec::new();
            let source = WarningSource::new("markdown");
            converter.write_to(
                parsed.document(),
                &mut output,
                None,
                None,
                &mut Diagnostics::new(&source, &mut warnings),
            )?;
            let output = String::from_utf8(output)?;
            let events = parse_markdown(&output, variant);
            let text: String = events
                .iter()
                .filter_map(|event| {
                    if let Event::Text(text) | Event::Code(text) = event {
                        Some(text.as_ref())
                    } else {
                        None
                    }
                })
                .collect();
            assert!(text.contains("Q01 “double” and ‘single’ and ’."), "{text}");
            assert!(text.contains("Q02 “bold emphasis” and ‘nested’."), "{text}");
            assert!(text.contains("Q03 “identity” and ‘identity’."), "{text}");
            assert!(
                text.contains(r#"Q05 "`literal`" and '`literal`' and `'."#),
                "{text}"
            );
            assert!(output.contains(r#"id="quoted""#), "{output}");
            assert!(output.contains(r#"id="single""#), "{output}");
            assert!(output.contains(r#"class="role""#), "{output}");
            assert!(
                output.contains("![“alt”](bird.svg \"“tooltip”\")"),
                "{output}"
            );
            assert!(warnings.is_empty(), "{warnings:?}");
        }
    }
    Ok(())
}

#[test]
fn remaining_passthrough_profiles_keep_disabled_formatting_escapes() -> Result<(), Error> {
    let input = include_str!("fixtures/source/resolved_passthrough_profiles.adoc");
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let parsed = parse(
            input,
            &ParserOptions::builder()
                .with_compatibility_mode(mode)
                .build()?,
        )?;
        for variant in [MarkdownVariant::GitHubFlavored, MarkdownVariant::CommonMark] {
            let converter = Converter::new(
                ConverterOptions::default(),
                ParserOptions::builder().with_compatibility_mode(mode),
            )?
            .with_variant(variant);
            let mut output = Vec::new();
            let mut warnings = Vec::new();
            let source = WarningSource::new("markdown");
            converter.write_to(
                parsed.document(),
                &mut output,
                None,
                None,
                &mut Diagnostics::new(&source, &mut warnings),
            )?;
            let output = String::from_utf8(output)?;
            let events = parse_markdown(&output, variant);
            let text = parsed_text(&events);
            for expected in [
                r"P03 (C) (R) (TM) ....",
                r"P04 \*literal* \'word\' © →.",
                r"P05 \*literal* \'word\' © ->.",
                r"P06 \*literal* \'word\' (C) ->.",
            ] {
                assert!(text.contains(expected), "missing {expected}: {text}");
            }
            assert!(
                output.contains(r"P02 \*literal* \_literal_ \`literal` \#literal#."),
                "{output}"
            );
            assert!(output.contains(r#"<i data-label="_keep*">"#), "{output}");
            assert!(warnings.is_empty(), "{warnings:?}");
        }
    }
    Ok(())
}

#[test]
fn resolved_escapes_survive_markdown_parsing_in_both_modes() -> Result<(), Error> {
    let input = include_str!("fixtures/source/resolved_escapes.adoc");
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let parsed = parse(
            input,
            &ParserOptions::builder()
                .with_compatibility_mode(mode)
                .build()?,
        )?;
        for variant in [MarkdownVariant::GitHubFlavored, MarkdownVariant::CommonMark] {
            let converter = Converter::new(
                ConverterOptions::default(),
                ParserOptions::builder().with_compatibility_mode(mode),
            )?
            .with_variant(variant);
            let mut output = Vec::new();
            let mut warnings = Vec::new();
            let source = WarningSource::new("markdown");
            converter.write_to(
                parsed.document(),
                &mut output,
                None,
                None,
                &mut Diagnostics::new(&source, &mut warnings),
            )?;
            let output = String::from_utf8(output)?;
            let events = parse_markdown(&output, variant);
            let text = parsed_text(&events);
            for expected in [
                r"R01 X *word*.",
                r"R03 X **word**.",
                r"R05 X \*word* \[link] \(C) \->.",
                r"R06 \*word*",
                r"R07 X \*word.",
                r"R08 X \*word.",
                r"R09 \*writer",
            ] {
                assert!(text.contains(expected), "missing {expected}: {text}");
            }
            assert!(!output.contains('\u{e000}'), "{output}");
            assert!(warnings.is_empty(), "{warnings:?}");
        }
    }
    Ok(())
}

#[test]
fn legacy_substitution_fixtures_keep_their_source_and_active_expectation() -> Result<(), Error> {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut count = 0;
    for entry in std::fs::read_dir(fixtures.join("expected"))? {
        let path = entry?.path();
        let Some(stem) = path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name.strip_suffix(".no-subs.md"))
        else {
            continue;
        };
        for expected in [
            fixtures.join("source").join(format!("{stem}.adoc")),
            fixtures.join("expected").join(format!("{stem}.md")),
        ] {
            assert!(expected.is_file(), "missing {}", expected.display());
        }
        count += 1;
    }
    assert!(count > 0, "no legacy substitution fixtures checked");
    Ok(())
}

// Markdown source snapshots cannot prove that empty delimiters stay invisible.
#[test]
fn empty_quoted_attributes_remain_empty_after_markdown_parsing() -> Result<(), Error> {
    let input = include_str!("fixtures/source/empty_quoted_attributes.adoc");
    for variant in [MarkdownVariant::GitHubFlavored, MarkdownVariant::CommonMark] {
        let (output, _) = convert_str_with_variant(input, variant)?;
        let events = parse_markdown(&output, variant);
        let text = parsed_text(&events);
        for number in [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 14, 21, 24] {
            let expected = format!("Q{number:02} Before after.");
            assert!(text.contains(&expected), "missing {expected:?}: {text}");
        }
        assert!(text.contains("Q20 Before *introduced* after."), "{text}");
        assert!(has_parsed_anchor(&events, "empty-id"));
        assert!(has_parsed_link(&events, "https://example.com"));
    }
    Ok(())
}

#[test]
fn roles_split_only_on_spaces_tabs_and_line_breaks() -> Result<(), Error> {
    let input = "[red\u{a0}underline]#R01# [big\u{2003}note]#R02# [line-through\u{a0}x]#R03# \
                 [red\tunderline]#R04#\n";
    for variant in [MarkdownVariant::GitHubFlavored, MarkdownVariant::CommonMark] {
        let (output, _) = convert_str_with_variant(input, variant)?;
        for expected in [
            "<span class=\"red\u{a0}underline\">R01</span>",
            "<span class=\"big\u{2003}note\">R02</span>",
            "<span class=\"line-through\u{a0}x\">R03</span>",
            "<u class=\"red underline\">R04</u>",
        ] {
            assert!(output.contains(expected), "missing {expected:?}: {output}");
        }
        assert!(!output.contains("~~"), "{output}");
    }
    Ok(())
}

// Source snapshots cannot prove that a Markdown renderer preserves literal escapes.
#[test]
fn escaped_macro_labels_remain_literal_after_markdown_parsing() -> Result<(), Error> {
    let input = include_str!("fixtures/source/escaped_macro_labels.adoc");
    for variant in [MarkdownVariant::GitHubFlavored, MarkdownVariant::CommonMark] {
        let (output, _) = convert_str_with_variant(input, variant)?;
        let mut text = String::new();
        let mut links = Vec::new();
        let mut raw_html = false;
        for event in MarkdownParser::new_ext(&output, markdown_parser_options(variant)) {
            if let Event::Text(value) = event {
                text.push_str(&value);
            } else if let Event::Start(Tag::Link { dest_url, .. }) = event {
                links.push(dest_url.to_string());
            } else if let Event::InlineHtml(value) = event {
                raw_html |= value.as_ref() == "<em>";
            } else if matches!(event, Event::SoftBreak | Event::HardBreak | Event::End(_)) {
                text.push(' ');
            }
        }
        for expected in [
            r"E01 indexterm2:[One \] term]",
            r"E02 indexterm:[Hidden \\] term]",
            r"E11 indexterm2:[Repeated \\\] term]",
            r"E12 Ordinary \] and \[ and \\] text.",
            "E14 Active ] term",
            r"E17 Short active \] term",
            r"E18 Repeated \] label",
            "E19 Nested active ] term",
            r"E21 *literal* \] text",
            r"E22 Quoted \] term",
            r"and *literal* \] text",
        ] {
            assert!(text.contains(expected), "missing {expected:?}: {text}");
        }
        assert_eq!(
            links
                .iter()
                .filter(|url| *url == "https://example.org")
                .count(),
            3
        );
        assert!(!links.iter().any(|url| url.starts_with("mailto:")));
        assert!(raw_html, "explicit raw passthrough must remain raw HTML");
    }
    Ok(())
}

#[test]
fn index_relationships_target_their_own_catalog() -> Result<(), Error> {
    let input = include_str!("fixtures/source/index_multiple_catalogs.adoc");
    for variant in [MarkdownVariant::GitHubFlavored, MarkdownVariant::CommonMark] {
        let (output, _) = convert_str_with_variant(input, variant)?;
        let mut links = 0;
        for tail in output.split("](#_indextermdef_").skip(1) {
            let (suffix, _) = tail.split_once(')').ok_or("missing link terminator")?;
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

#[test]
fn index_catalog_links_resolve_to_unique_occurrences() -> Result<(), Error> {
    let input = include_str!("fixtures/source/index_placement.adoc");
    for variant in [MarkdownVariant::GitHubFlavored, MarkdownVariant::CommonMark] {
        let (output, _) = convert_str_with_variant(input, variant)?;
        let mut links = 0;
        for tail in output.split("](#_indexterm_").skip(1) {
            let (number, _) = tail.split_once(')').ok_or("missing link terminator")?;
            let anchor = format!("id=\"_indexterm_{number}\"");
            assert_eq!(output.matches(&anchor).count(), 1, "{output}");
            links += 1;
        }
        assert!(links > 0, "the fixture must contain catalog links");
    }
    Ok(())
}

#[test]
fn footnotes_in_footnote_text_keep_their_definitions() -> Result<(), Error> {
    let input = "= Doc\n\nOuter.footnote:[Outer text footnote:[Inner text]]\n";

    let (gfm, _) = convert_str(input)?;
    let events = parse_markdown(&gfm, MarkdownVariant::GitHubFlavored);
    let references = events
        .iter()
        .filter_map(|event| {
            if let Event::FootnoteReference(label) = event {
                Some(label.as_ref())
            } else {
                None
            }
        })
        .collect::<BTreeSet<_>>();
    let definitions = events
        .iter()
        .filter_map(|event| {
            if let Event::Start(Tag::FootnoteDefinition(label)) = event {
                Some(label.as_ref())
            } else {
                None
            }
        })
        .collect::<BTreeSet<_>>();
    assert_eq!(references, BTreeSet::from(["1", "2"]), "{gfm}");
    assert_eq!(definitions, references, "{gfm}");
    assert!(gfm.contains("Inner text"), "{gfm}");

    let (commonmark, _) = convert_str_with_variant(input, MarkdownVariant::CommonMark)?;
    for number in [1, 2] {
        assert!(
            commonmark.contains(&format!("](#_footnote_{number})")),
            "{commonmark}"
        );
        let anchor = format!("<a id=\"_footnote_{number}\"></a>");
        assert_eq!(commonmark.matches(&anchor).count(), 1, "{commonmark}");
    }
    assert!(commonmark.contains("Inner text"), "{commonmark}");
    Ok(())
}

#[test]
fn index_content_keeps_one_media_fallback_warning() -> Result<(), Error> {
    let (_, warnings) = convert_str(
        "= Media\n:acdc-index:\n\naudio::before.ogg[]\n\n[index]\n== Index\n\nvideo::after.mp4[]\n",
    )?;
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(
        warnings
            .iter()
            .all(|warning| warning.message.contains("audio and video playback"))
    );
    Ok(())
}

const ACCEPTANCE_SEMANTICS: &str = include_str!("fixtures/source/acceptance_semantics.adoc");
const ACCEPTANCE_DESTINATIONS: &[&str] = &[
    "_generated_section",
    "explicit-section",
    "discrete-id",
    "paragraph-id",
    "list-id",
    "ordered-list-id",
    "description-list-id",
    "admonition-id",
    "listing-id",
    "image-id",
    "audio-id",
    "video-id",
    "table-id",
    "toc-id",
    "callout-list-id",
    "page-id",
    "thematic-id",
];

fn assert_canonical_final_newline(output: &str, fixture: &str) {
    assert!(
        output.ends_with('\n'),
        "Markdown output must end with a newline for fixture: {fixture}",
    );
    assert!(
        !output.ends_with("\n\n"),
        "Markdown output must not end with a blank line for fixture: {fixture}",
    );
}

fn run_markdown_fixture(path: &Path, label: &str) -> Result<(), Error> {
    let file_name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or("Invalid fixture file name")?;
    let expected_path = Path::new("tests/fixtures/expected").join(format!("{file_name}.md"));
    let rendered = support::render(path)?;
    let actual = String::from_utf8(rendered.output)?;
    let expected = std::fs::read_to_string(expected_path)?;
    assert_canonical_final_newline(&actual, file_name);
    pretty_assertions::assert_eq!(
        remove_lines_trailing_whitespace(&expected),
        remove_lines_trailing_whitespace(&actual),
        "{label} output mismatch for fixture: {file_name}",
    );
    Ok(())
}

/// Parses the input `.adoc` file, converts to Markdown (GFM), and compares with expected output.
/// Excludes `commonmark_*` files during discovery; they have their own test function.
#[rstest::rstest]
#[tracing_test::traced_test]
fn test_gfm_fixtures(
    #[files("tests/fixtures/source/*.adoc")]
    #[exclude(r"/commonmark_[^/]+\.adoc$")]
    path: PathBuf,
) -> Result<(), Error> {
    run_markdown_fixture(&path, "Markdown")
}

/// Test `CommonMark` variant separately for features that differ.
#[rstest::rstest]
#[tracing_test::traced_test]
fn test_commonmark_variant(
    #[files("tests/fixtures/source/commonmark_*.adoc")] path: PathBuf,
) -> Result<(), Error> {
    run_markdown_fixture(&path, "CommonMark")
}

#[rstest::rstest]
#[case::gfm("fixture")]
#[case::commonmark("commonmark_fixture")]
fn fixture_adapter_resolves_includes_with_the_generator_configuration(
    #[case] stem: &str,
) -> Result<(), Error> {
    let directory = tempfile::tempdir()?;
    std::fs::create_dir(directory.path().join("includes"))?;
    std::fs::write(directory.path().join("includes/part.adoc"), "*Included*.\n")?;
    let path = directory.path().join(format!("{stem}.adoc"));
    std::fs::write(&path, "include::includes/part.adoc[]\n")?;
    let rendered = support::render(&path)?;
    assert_eq!(String::from_utf8(rendered.output)?, "**Included**.\n");
    assert!(rendered.warnings.is_empty(), "{:?}", rendered.warnings);
    Ok(())
}

fn convert_str_with_variant(
    input: &str,
    variant: MarkdownVariant,
) -> Result<(String, Vec<Warning>), Error> {
    let parser_options = ParserOptions::default();
    let parsed = parse(input, &parser_options)?;
    let doc = parsed.document();

    let mut output = Vec::new();
    let converter_options = ConverterOptions::builder()
        .generator_metadata(GeneratorMetadata::new("acdc", "0.1.0"))
        .build();
    let converter = Converter::new(
        converter_options,
        ParserOptions::builder()
            .with_attributes(acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs()),
    )?
    .with_variant(variant);
    let mut warnings = Vec::new();
    let source = WarningSource::new("markdown");
    let mut diagnostics = Diagnostics::new(&source, &mut warnings);
    converter.write_to(doc, &mut output, None, None, &mut diagnostics)?;

    Ok((String::from_utf8(output)?, warnings))
}

fn convert_str(input: &str) -> Result<(String, Vec<Warning>), Error> {
    convert_str_with_variant(input, MarkdownVariant::GitHubFlavored)
}

fn convert_html_str(input: &str) -> Result<(String, Vec<Warning>), Error> {
    let parser_options = ParserOptions::default();
    let parsed = parse(input, &parser_options)?;
    let doc = parsed.document();

    let mut output = Vec::new();
    let converter_options = ConverterOptions::builder()
        .embedded(false)
        .generator_metadata(GeneratorMetadata::new("acdc", "0.1.0"))
        .build();
    let converter = html::Converter::new(
        converter_options,
        ParserOptions::builder()
            .with_attributes(acdc_parser::DocumentAttributes::from(doc.attributes()).into_inputs()),
    )?;
    let mut warnings = Vec::new();
    let source = WarningSource::new("html");
    let mut diagnostics = Diagnostics::new(&source, &mut warnings);
    converter.write_to(doc, &mut output, None, None, &mut diagnostics)?;

    Ok((String::from_utf8(output)?, warnings))
}

#[test]
fn document_title_uses_last_stacked_anchor_as_destination() -> Result<(), Error> {
    let (output, warnings) = convert_str(
        "[[unused-header-anchor]]\n[[document-header]]\n= Main *Title*: Subtitle _Details_\n\nSee <<document-header>>.\n",
    )?;

    assert!(
        output.starts_with("<a id=\"document-header\"></a>\n"),
        "{output}"
    );
    assert!(!output.contains("id=\"unused-header-anchor\""), "{output}");
    assert!(
        output.contains("[Main **Title**: Subtitle *Details*](#document-header)"),
        "{output}"
    );
    assert!(warnings.is_empty(), "{warnings:?}");
    Ok(())
}

#[test]
fn book_chapter_signifier_labels_headings_and_toc_entries() -> Result<(), Error> {
    let (output, warnings) = convert_str(
        "= Book Title\n:doctype: book\n:toc:\n:sectnums:\n:chapter-signifier: Unit\n\n== First Chapter\n\n=== Detail\n",
    )?;

    assert_eq!(
        output.matches("Unit 1. First Chapter").count(),
        2,
        "{output}"
    );
    assert_eq!(output.matches("1.1. Detail").count(), 2, "{output}");
    assert!(!output.contains("Unit 1.1. Detail"), "{output}");
    assert!(warnings.is_empty(), "{warnings:?}");
    Ok(())
}

fn markdown_parser_options(variant: MarkdownVariant) -> MarkdownParserOptions {
    let mut options = MarkdownParserOptions::empty();
    if variant == MarkdownVariant::GitHubFlavored {
        options.insert(MarkdownParserOptions::ENABLE_GFM);
        options.insert(MarkdownParserOptions::ENABLE_TABLES);
        options.insert(MarkdownParserOptions::ENABLE_FOOTNOTES);
        options.insert(MarkdownParserOptions::ENABLE_STRIKETHROUGH);
        options.insert(MarkdownParserOptions::ENABLE_TASKLISTS);
    }
    options
}

fn parse_markdown(output: &str, variant: MarkdownVariant) -> Vec<Event<'_>> {
    MarkdownParser::new_ext(output, markdown_parser_options(variant)).collect()
}

fn parsed_text(events: &[Event<'_>]) -> String {
    let mut text = String::new();
    for event in events {
        match event {
            Event::Text(content) | Event::Code(content) => text.push_str(content),
            Event::End(_) | Event::SoftBreak | Event::HardBreak => text.push(' '),
            Event::Start(_)
            | Event::InlineMath(_)
            | Event::DisplayMath(_)
            | Event::Html(_)
            | Event::InlineHtml(_)
            | Event::FootnoteReference(_)
            | Event::Rule
            | Event::TaskListMarker(_) => {}
        }
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn has_parsed_link(events: &[Event<'_>], destination: &str) -> bool {
    events.iter().any(|event| {
        matches!(
            event,
            Event::Start(Tag::Link { dest_url, .. }) if dest_url.as_ref() == destination
        )
    })
}

fn has_parsed_anchor(events: &[Event<'_>], id: &str) -> bool {
    let attribute = format!("id=\"{id}\"");
    events.iter().any(|event| {
        matches!(event, Event::Html(html) | Event::InlineHtml(html) if html.contains(&attribute))
    })
}

fn maximum_list_depth(events: &[Event<'_>]) -> usize {
    let mut depth: usize = 0;
    let mut maximum = 0;
    for event in events {
        match event {
            Event::Start(Tag::List(_)) => {
                depth += 1;
                maximum = maximum.max(depth);
            }
            Event::End(TagEnd::List(_)) => depth = depth.saturating_sub(1),
            Event::Start(_)
            | Event::End(_)
            | Event::Text(_)
            | Event::Code(_)
            | Event::InlineMath(_)
            | Event::DisplayMath(_)
            | Event::Html(_)
            | Event::InlineHtml(_)
            | Event::FootnoteReference(_)
            | Event::SoftBreak
            | Event::HardBreak
            | Event::Rule
            | Event::TaskListMarker(_) => {}
        }
    }
    maximum
}

fn has_numbering_style_warning(warnings: &[Warning]) -> bool {
    warnings.iter().any(|warning| {
        warning
            .message
            .contains("non-numeric ordered list numbering styles not natively supported")
    })
}

#[test]
fn markdown_block_spacing_and_final_newline_are_canonical() -> Result<(), Error> {
    for (input, expected) in [
        ("", "\n"),
        ("Paragraph.\n", "Paragraph.\n"),
        ("First.\n\nSecond.\n", "First.\n\nSecond.\n"),
        ("= Title\n", "# Title\n"),
        ("= Title\n\nBody.\n", "# Title\n\nBody.\n"),
        (
            "[discrete]\n== Heading\n",
            "<a id=\"_heading\"></a>\n## Heading\n",
        ),
    ] {
        let (output, _warnings) = convert_str(input)?;
        pretty_assertions::assert_eq!(output, expected, "input: {input:?}");
    }
    Ok(())
}

#[test]
fn ordered_list_with_non_numeric_style_warns_and_renders_numerically() -> Result<(), Error> {
    let (output, warnings) = convert_str("[upperalpha]\n. First\n. Second\n")?;

    assert!(
        has_numbering_style_warning(&warnings),
        "expected a numbering-style warning, got: {warnings:?}"
    );
    assert!(output.contains("1. First"), "output was: {output}");
    assert!(output.contains("2. Second"), "output was: {output}");
    Ok(())
}

/// Count, while reading `markdown` as `CommonMark`: lists, list items, and the
/// paragraphs and code blocks that sit inside a list item.
fn list_item_contents(markdown: &str) -> (usize, usize, usize, usize) {
    let (mut lists, mut items, mut paragraphs, mut code_blocks) = (0, 0, 0, 0);
    let mut item_depth = 0_usize;
    for event in MarkdownParser::new_ext(markdown, MarkdownParserOptions::empty()) {
        if let Event::Start(Tag::List(_)) = event {
            lists += 1;
        } else if let Event::Start(Tag::Item) = event {
            items += 1;
            item_depth += 1;
        } else if let Event::End(TagEnd::Item) = event {
            item_depth -= 1;
        } else if let Event::Start(Tag::Paragraph) = event
            && item_depth > 0
        {
            paragraphs += 1;
        } else if let Event::Start(Tag::CodeBlock(_)) = event
            && item_depth > 0
        {
            code_blocks += 1;
        }
    }
    (lists, items, paragraphs, code_blocks)
}

#[test]
fn list_item_attachments_stay_separate_blocks_inside_the_item() -> Result<(), Error> {
    let input = ". First\n+\nAttached paragraph\nover two lines.\n+\n----\nfn main() {\n    run();\n}\n----\n. Second\n";
    for variant in [MarkdownVariant::GitHubFlavored, MarkdownVariant::CommonMark] {
        let (output, _) = convert_str_with_variant(input, variant)?;
        // One list of two items. The first item holds its text, the attached
        // paragraph, and the code block; the second holds its text.
        assert_eq!(
            list_item_contents(&output),
            (1, 2, 3, 1),
            "{variant}: {output}"
        );
        assert!(
            output.contains("        run();"),
            "code keeps its indent inside the item: {output}"
        );
    }
    Ok(())
}

#[test]
fn reversed_ordered_list_warns_and_counts_up_from_start() -> Result<(), Error> {
    for (input, expected_start) in [
        ("[%reversed]\n. Three\n. Two\n. One\n", 1),
        ("[%reversed,start=5]\n. Five\n. Four\n", 5),
    ] {
        let (output, warnings) = convert_str(input)?;
        assert!(
            warnings.iter().any(|warning| warning
                .message
                .contains("reversed ordered lists not natively supported")),
            "expected a reversed-list warning for {input:?}, got: {warnings:?}"
        );
        // CommonMark takes only the first number, so it must be the start.
        let starts: Vec<u64> = MarkdownParser::new_ext(&output, MarkdownParserOptions::empty())
            .filter_map(|event| {
                if let Event::Start(Tag::List(Some(start))) = event {
                    Some(start)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(starts, [expected_start], "output was: {output}");
    }

    let (_output, warnings) = convert_str("[unnumbered%reversed]\n. Hidden\n")?;
    assert!(
        warnings.is_empty(),
        "markerless lists show no numbers to reverse: {warnings:?}"
    );
    Ok(())
}

#[test]
fn ordered_list_without_style_does_not_warn() -> Result<(), Error> {
    let (output, warnings) = convert_str(". First\n. Second\n")?;

    assert!(
        !has_numbering_style_warning(&warnings),
        "did not expect a numbering-style warning, got: {warnings:?}"
    );
    assert!(output.contains("1. First"), "output was: {output}");
    Ok(())
}

#[test]
fn ordered_list_with_arabic_style_does_not_warn() -> Result<(), Error> {
    let (_output, warnings) = convert_str("[arabic]\n. First\n. Second\n")?;

    assert!(
        !has_numbering_style_warning(&warnings),
        "did not expect a numbering-style warning, got: {warnings:?}"
    );
    Ok(())
}

#[test]
fn cross_references_render_as_links_to_the_target_anchor() -> Result<(), Error> {
    let (output, _warnings) = convert_str(
        "[[titled]]\n.A *title*\n====\nbody\n====\n\n\
         Some [[labelled,A label]]text.\n\n\
         [[untitled]]\n====\nbody\n====\n\n\
         See <<titled>>, <<labelled>>, <<untitled>>, <<missing>>, and <<titled,own text>>.\n",
    )?;

    assert!(
        output.contains(
            "See [A **title**](#titled), [A label](#labelled), [[untitled]](#untitled), \
             [[missing]](#missing), and [own text](#titled)."
        ),
        "output was: {output}"
    );
    Ok(())
}

#[test]
fn block_cross_references_have_stable_destinations_in_both_variants() -> Result<(), Error> {
    for variant in [MarkdownVariant::GitHubFlavored, MarkdownVariant::CommonMark] {
        let (output, _warnings) = convert_str_with_variant(ACCEPTANCE_SEMANTICS, variant)?;
        let events = parse_markdown(&output, variant);

        for id in ACCEPTANCE_DESTINATIONS {
            let anchor = format!(r#"<a id="{id}"></a>"#);
            assert_eq!(
                output.matches(&anchor).count(),
                1,
                "expected one {anchor:?} in {output}"
            );
            assert!(
                has_parsed_anchor(&events, id),
                "Markdown parser did not retain anchor {id:?}: {events:?}"
            );
            let destination = format!("#{id}");
            assert!(
                has_parsed_link(&events, &destination),
                "Markdown parser did not retain link to {destination:?}: {events:?}"
            );
        }
    }
    Ok(())
}

#[test]
fn gfm_output_parses_with_expected_extended_structure() -> Result<(), Error> {
    let (table_output, _warnings) =
        convert_str(include_str!("fixtures/source/table_fallbacks.adoc"))?;
    let table_events = parse_markdown(&table_output, MarkdownVariant::GitHubFlavored);
    assert!(
        table_events.iter().any(|event| {
            matches!(
                event,
                Event::Start(Tag::Table(alignments))
                    if alignments == &[Alignment::Left, Alignment::Center, Alignment::Right]
            )
        }),
        "missing parsed aligned table: {table_events:?}"
    );
    assert!(
        table_events
            .iter()
            .filter(|event| matches!(event, Event::Start(Tag::TableCell)))
            .count()
            >= 15,
        "missing parsed table cells: {table_events:?}"
    );
    let table_text = parsed_text(&table_events);
    for text in [
        "Table 1. Aligned records",
        "Nested one",
        "Second paragraph.",
    ] {
        assert!(
            table_text.contains(text),
            "missing {text:?}: {table_events:?}"
        );
    }

    let (inline_output, _warnings) =
        convert_str(include_str!("fixtures/source/inline_meaning_links.adoc"))?;
    let inline_events = parse_markdown(&inline_output, MarkdownVariant::GitHubFlavored);
    assert_eq!(
        inline_events
            .iter()
            .filter(|event| {
                matches!(event, Event::FootnoteReference(label) if label.as_ref() == "named")
            })
            .count(),
        2,
        "missing parsed footnote references: {inline_events:?}"
    );
    assert_eq!(
        inline_events
            .iter()
            .filter(|event| {
                matches!(
                    event,
                    Event::Start(Tag::FootnoteDefinition(label)) if label.as_ref() == "named"
                )
            })
            .count(),
        1,
        "missing parsed footnote definition: {inline_events:?}"
    );
    assert!(
        inline_events
            .iter()
            .any(|event| matches!(event, Event::Code(code) if code.as_ref() == "tick ` inside")),
        "hostile code delimiters did not parse: {inline_events:?}"
    );
    assert!(
        has_parsed_link(&inline_events, "https://example.com/a_(b)"),
        "hostile link destination did not parse: {inline_events:?}"
    );

    let (list_output, _warnings) =
        convert_str(include_str!("fixtures/source/checklist_contexts.adoc"))?;
    let list_events = parse_markdown(&list_output, MarkdownVariant::GitHubFlavored);
    assert!(
        maximum_list_depth(&list_events) >= 3,
        "nested GFM lists did not parse: {list_events:?}"
    );
    assert!(
        list_events
            .iter()
            .any(|event| matches!(event, Event::TaskListMarker(true))),
        "GFM task-list state did not parse: {list_events:?}"
    );
    Ok(())
}

#[test]
fn commonmark_output_parses_with_expected_portable_structure() -> Result<(), Error> {
    let (inline_output, _warnings) = convert_str_with_variant(
        include_str!("fixtures/source/commonmark_inline_meaning_links.adoc"),
        MarkdownVariant::CommonMark,
    )?;
    let inline_events = parse_markdown(&inline_output, MarkdownVariant::CommonMark);
    assert_eq!(
        inline_events
            .iter()
            .filter(|event| {
                matches!(
                    event,
                    Event::Start(Tag::Link { dest_url, .. })
                        if dest_url.as_ref() == "#_footnote_named"
                )
            })
            .count(),
        2,
        "CommonMark footnote links did not parse: {inline_events:?}"
    );
    assert!(
        inline_events
            .iter()
            .any(|event| matches!(event, Event::Code(code) if code.as_ref() == "tick ` inside")),
        "hostile code delimiters did not parse: {inline_events:?}"
    );
    assert!(
        has_parsed_link(&inline_events, "https://example.com/a_(b)"),
        "hostile link destination did not parse: {inline_events:?}"
    );
    assert!(
        parsed_text(&inline_events).contains("Body with bold and code"),
        "CommonMark footnote body was not retained: {inline_events:?}"
    );

    let (list_output, _warnings) = convert_str_with_variant(
        include_str!("fixtures/source/commonmark_checklist_contexts.adoc"),
        MarkdownVariant::CommonMark,
    )?;
    let list_events = parse_markdown(&list_output, MarkdownVariant::CommonMark);
    assert!(
        maximum_list_depth(&list_events) >= 3,
        "nested CommonMark lists did not parse: {list_events:?}"
    );
    assert!(
        !list_events
            .iter()
            .any(|event| matches!(event, Event::TaskListMarker(_))),
        "CommonMark unexpectedly parsed GFM task-list syntax: {list_events:?}"
    );
    assert!(
        parsed_text(&list_events).contains("[x] Checked sibling"),
        "CommonMark checklist state was not visible: {list_events:?}"
    );

    let (caption_output, _warnings) = convert_str_with_variant(
        include_str!("fixtures/source/header_titles_captions.adoc"),
        MarkdownVariant::CommonMark,
    )?;
    let caption_events = parse_markdown(&caption_output, MarkdownVariant::CommonMark);
    let caption_text = parsed_text(&caption_events);
    for text in [
        "Figure 1. Image Title",
        "Table 1. Table Title",
        "Example 1. Example Title",
        "Listing 1. Listing Title",
    ] {
        assert!(
            caption_text.contains(text),
            "missing {text:?}: {caption_events:?}"
        );
    }

    let (table_output, warnings) = convert_str_with_variant(
        include_str!("fixtures/source/commonmark_no_tables.adoc"),
        MarkdownVariant::CommonMark,
    )?;
    let table_events = parse_markdown(&table_output, MarkdownVariant::CommonMark);
    assert!(
        !table_events
            .iter()
            .any(|event| matches!(event, Event::Start(Tag::Table(_)))),
        "CommonMark unexpectedly parsed a table: {table_events:?}"
    );
    assert!(
        parsed_text(&table_events).contains("Table 1. Skipped Table Title"),
        "CommonMark lost the table caption: {table_events:?}"
    );
    assert_eq!(
        warnings
            .iter()
            .filter(|warning| warning.message.contains("tables not natively supported"))
            .count(),
        1,
        "unexpected CommonMark table diagnostics: {warnings:?}"
    );
    Ok(())
}

#[test]
fn markdown_and_html_preserve_shared_source_meaning() -> Result<(), Error> {
    let (markdown, markdown_warnings) = convert_str(ACCEPTANCE_SEMANTICS)?;
    let (html, html_warnings) = convert_html_str(ACCEPTANCE_SEMANTICS)?;

    for visible in [
        "Acceptance Semantics",
        "Generated Section",
        "Explicit Section",
        "Overview image",
        "Scenic view",
        "Records",
        "Name",
        "Value",
        "Ada",
        "Parent",
        "Child",
        "Footnote body.",
        "Concept",
        "Details",
    ] {
        assert!(
            markdown.contains(visible),
            "Markdown lost {visible:?}: {markdown}"
        );
        assert!(html.contains(visible), "HTML lost {visible:?}: {html}");
    }
    for id in ["_generated_section", "image-id", "table-id", "_index"] {
        assert!(markdown.contains(&format!("id=\"{id}\"")), "{markdown}");
        assert!(html.contains(&format!("id=\"{id}\"")), "{html}");
    }
    for destination in ["#image-id", "#table-id"] {
        assert!(
            markdown.contains(&format!("]({destination})")),
            "{markdown}"
        );
        assert!(html.contains(&format!("href=\"{destination}\"")), "{html}");
    }

    assert!(markdown.contains("![Scenic view](photo.png)"), "{markdown}");
    assert!(
        html.contains("<img src=\"photo.png\" alt=\"Scenic view\""),
        "{html}"
    );
    assert!(markdown.contains("| Name | Value |"), "{markdown}");
    assert!(html.contains("<table"), "{html}");
    assert!(markdown.contains("[^1]"), "{markdown}");
    assert!(html.contains("class=\"footnote\""), "{html}");
    assert!(markdown.contains("_indexterm_0"), "{markdown}");
    assert!(html.contains("_indexterm_0"), "{html}");
    for message in [
        "audio and video playback are not supported",
        "page breaks not natively supported",
    ] {
        assert!(
            markdown_warnings
                .iter()
                .any(|warning| warning.message.contains(message)),
            "missing {message:?}: {markdown_warnings:?}"
        );
    }
    assert!(
        markdown_warnings
            .iter()
            .all(|warning| warning.advice().is_some()),
        "{markdown_warnings:?}"
    );
    assert!(html_warnings.is_empty(), "{html_warnings:?}");
    Ok(())
}

#[test]
fn interdocument_xref_macros_link_to_other_markdown_documents() -> Result<(), Error> {
    let (output, _warnings) = convert_str(
        "Empty: xref:Other.adoc[].\n\nExplicit: xref:Other.adoc[Other].\n\nShorthand: <<Other.adoc>>.\n\nFragment: xref:Foo#Bar[].\n\n== Other.adoc\n\n== Foo#Bar\n",
    )?;

    for expected in [
        "Empty: [Other.md](Other.md).",
        "Explicit: [Other](Other.md).",
        "Shorthand: [Other.adoc](#_other_adoc).",
        "Fragment: [Foo.md](Foo.md#Bar).",
    ] {
        assert!(
            output.contains(expected),
            "expected {expected:?} in {output}"
        );
    }
    Ok(())
}

/// Markdown follows the HTML backend's file paths, which match Asciidoctor.
#[rstest::rstest]
#[case::defaults("", "", ".md")]
#[case::prefix(":relfileprefix: ../\n", "../", ".md")]
#[case::suffix(":relfilesuffix: /\n", "", "/")]
#[case::prefix_and_suffix(":relfileprefix: ../\n:relfilesuffix: /\n", "../", "/")]
#[case::empty(":relfileprefix:\n:relfilesuffix:\n", "", "")]
#[case::unset(
    ":relfileprefix: ../\n:relfileprefix!:\n:relfilesuffix: /\n:relfilesuffix!:\n",
    "",
    ".md"
)]
fn interdocument_xrefs_apply_relfileprefix_and_relfilesuffix(
    #[case] settings: &str,
    #[case] prefix: &str,
    #[case] suffix: &str,
) -> Result<(), Error> {
    let (output, warnings) = convert_str(&format!(
        "= Files\n{settings}\nA: xref:other.adoc#sec[]\n\nB: xref:other.adoc[]\n\nC: <<other.adoc#sec,text>>\n\nD: xref:other.adoc#sec[Label]\n\nE: xref:sub/other.adoc[]\n\nF: xref:other.pdf#sec[PDF]\n\nG: xref:https://example.org/other.adoc#sec[Remote]\n\nI: xref:guide.asciidoc#setup[]\n\nJ: <<guide.asciidoc#setup,Shorthand>>\n"
    ))?;

    for expected in [
        format!("A: [{prefix}other{suffix}]({prefix}other{suffix}#sec)"),
        format!("B: [{prefix}other{suffix}]({prefix}other{suffix})"),
        format!("C: [text]({prefix}other{suffix}#sec)"),
        format!("D: [Label]({prefix}other{suffix}#sec)"),
        format!("E: [{prefix}sub/other{suffix}]({prefix}sub/other{suffix})"),
        format!("F: [PDF]({prefix}other.pdf#sec)"),
        format!("I: [{prefix}guide.asciidoc]({prefix}guide.asciidoc#setup)"),
        format!("J: [Shorthand]({prefix}guide{suffix}#setup)"),
        format!("G: [Remote](https://example.org/other{suffix}#sec)"),
    ] {
        assert!(
            output.contains(&expected),
            "expected {expected:?} in {output}"
        );
    }
    assert!(warnings.is_empty(), "{warnings:?}");
    Ok(())
}

#[test]
fn passthroughs_are_restored_before_natural_xref_resolution() -> Result<(), Error> {
    let (output, _warnings) = convert_str(
        "Title macro: <<Pass raw Title>>.\nTitle plus: <<Plus raw Title>>.\nTarget macro: <<Target pass:[raw] Title>>.\nTarget plus: <<Target +raw+ Title>>.\nMissing macro: <<Missing pass:[raw] Title>>.\nMissing plus: <<Missing +raw+ Title>>.\nControl: <<Control Title>>.\n\n== Pass pass:[raw] Title\n\n== Plus +raw+ Title\n\n== Target raw Title\n\n== Control Title\n",
    )?;

    for expected in [
        "Title macro: [Pass raw Title](#_pass_raw_title).",
        "Title plus: [Plus raw Title](#_plus_raw_title).",
        "Target macro: [[Target raw Title]](#Target%20raw%20Title).",
        "Target plus: [[Target raw Title]](#Target%20raw%20Title).",
        "Missing macro: [[Missing raw Title]](#Missing%20raw%20Title).",
        "Missing plus: [[Missing raw Title]](#Missing%20raw%20Title).",
        "Control: [Control Title](#_control_title).",
    ] {
        assert!(
            output.contains(expected),
            "expected {expected:?} in {output}"
        );
    }
    assert!(!output.contains('\u{fffd}'), "{output}");
    Ok(())
}

#[test]
fn a_cross_reference_inside_reference_text_is_not_a_nested_link() -> Result<(), Error> {
    // Markdown links do not nest, and the resolution must terminate.
    let (output, _warnings) =
        convert_str("[[a]]\n.See <<a>> again\n====\nbody\n====\n\nRef: <<a>>.\n")?;

    assert!(
        output.contains("Ref: [See [a] again](#a)."),
        "output was: {output}"
    );
    Ok(())
}

#[test]
fn captioned_cross_references_honor_source_order_xrefstyle() -> Result<(), Error> {
    let (output, _warnings) = convert_str(
        ":figure-caption: BeforeFigure\n:table-caption: BeforeTable\n:xrefstyle: short\n\nForward short: <<figure-target>> and <<table-target>>.\n\n:xrefstyle: full\n\nForward full: <<figure-target>> and <<table-target>>.\n\n:figure-caption: TargetFigure\n:table-caption: TargetTable\n\n[[figure-target]]\n.A figure title\nimage::figure.svg[]\n\n[[table-target]]\n.A table title\n|===\n|Cell\n|===\n\n:figure-caption: AfterFigure\n:table-caption: AfterTable\n:xrefstyle: short\n\nBackward short: <<figure-target>> and <<table-target>>.\n\n:xrefstyle: full\n\nBackward full: <<figure-target>> and <<table-target>>.\n",
    )?;

    for expected in [
        "Forward short: [TargetFigure 1](#figure-target) and [BeforeTable 1](#table-target)",
        "Forward full: [TargetFigure 1, “A figure title”](#figure-target) and [BeforeTable 1, “A table title”](#table-target)",
        "Backward short: [TargetFigure 1](#figure-target) and [AfterTable 1](#table-target)",
        "Backward full: [TargetFigure 1, “A figure title”](#figure-target) and [AfterTable 1, “A table title”](#table-target)",
    ] {
        assert!(
            output.contains(expected),
            "expected {expected:?} in {output}"
        );
    }
    Ok(())
}

#[test]
fn source_presentation_fallback_warnings_are_deduplicated() -> Result<(), Error> {
    let input = "[source,rust,linenums,highlight=2]\n----\none\ntwo\n----\n\n[source,rust,linenums,highlight=2]\n----\nrepeat one\nrepeat two\n----\n\n[source,php,options=mixed]\n----\n<?php echo 'one'; ?>\n----\n\n[source,php,options=mixed]\n----\n<?php echo 'two'; ?>\n----\n";
    let (output, warnings) = convert_str(input)?;

    for message in [
        "source line numbering is not supported",
        "selected source-line highlighting is not supported",
        "PHP source block mixed-mode highlighting is not supported",
    ] {
        assert_eq!(
            warnings
                .iter()
                .filter(|warning| warning.message.contains(message))
                .count(),
            1,
            "{warnings:?}"
        );
    }
    assert_eq!(warnings.len(), 3, "{warnings:?}");
    assert!(
        warnings.iter().all(|warning| {
            warning.source.converter == "markdown" && warning.advice().is_some()
        })
    );
    for source_line in [
        "one",
        "two",
        "repeat one",
        "repeat two",
        "<?php echo 'one'; ?>",
    ] {
        assert!(
            output.contains(source_line),
            "missing {source_line:?} in {output}"
        );
    }
    Ok(())
}

#[test]
fn gfm_table_fallbacks_report_each_unsupported_capability() -> Result<(), Error> {
    let input = include_str!("fixtures/source/table_fallbacks.adoc");
    let (_output, warnings) = convert_str(input)?;

    for message in [
        "headerless tables are not supported",
        "table footers are not supported",
        "table cell spans are not supported",
        "non-default table cell styles are not fully supported",
        "nested table cell blocks are not supported",
        "table width metadata is not supported",
        "table-level and per-cell alignment are not supported",
    ] {
        assert_eq!(
            warnings
                .iter()
                .filter(|warning| warning.message.contains(message))
                .count(),
            1,
            "expected one {message:?} warning, got: {warnings:?}"
        );
    }
    assert_eq!(warnings.len(), 7, "unexpected warnings: {warnings:?}");
    Ok(())
}

#[test]
fn static_media_playback_warning_is_deduplicated() -> Result<(), Error> {
    let input = include_str!("fixtures/source/static_media_fallbacks.adoc");
    let (_output, warnings) = convert_str(input)?;

    assert_eq!(warnings.len(), 1, "unexpected warnings: {warnings:?}");
    let warning = warnings.first().ok_or("missing playback warning")?;
    assert!(
        warning
            .message
            .contains("audio and video playback are not supported"),
        "unexpected warning: {warnings:?}"
    );
    assert!(warning.advice().is_some(), "missing advice: {warnings:?}");
    Ok(())
}

#[test]
fn stem_fixtures_preserve_expressions_and_structured_warnings() -> Result<(), Error> {
    for variant in [MarkdownVariant::GitHubFlavored, MarkdownVariant::CommonMark] {
        let (inline_output, inline_warnings) = convert_str_with_variant(
            include_str!("fixtures/source/inline_meaning_links.adoc"),
            variant,
        )?;
        let inline_stem_warnings = inline_warnings
            .iter()
            .filter(|warning| warning.message.contains("inline STEM is not supported"))
            .collect::<Vec<_>>();
        assert_eq!(
            inline_stem_warnings.len(),
            1,
            "{variant}: {inline_warnings:?}"
        );
        assert!(
            inline_stem_warnings
                .iter()
                .all(|warning| warning.advice().is_some()),
            "{variant}: {inline_warnings:?}"
        );
        for expected in [
            "<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd>",
            "<strong>[Save]</strong>",
            "File > Open > Recent",
            "[Back]",
            "`x < y`",
            "`a_b`",
        ] {
            assert!(
                inline_output.contains(expected),
                "expected {expected:?} for {variant} in {inline_output}"
            );
        }

        let (block_output, block_warnings) = convert_str_with_variant(
            include_str!("fixtures/source/block_attribute_parity.adoc"),
            variant,
        )?;
        let block_stem_warnings = block_warnings
            .iter()
            .filter(|warning| warning.message.contains("block STEM is not supported"))
            .collect::<Vec<_>>();
        assert_eq!(
            block_stem_warnings.len(),
            1,
            "{variant}: {block_warnings:?}"
        );
        assert!(
            block_stem_warnings
                .iter()
                .all(|warning| warning.advice().is_some()),
            "{variant}: {block_warnings:?}"
        );
        assert!(
            block_output.contains("sqrt(4) = 2"),
            "{variant}: {block_output}"
        );

        let events = parse_markdown(&block_output, variant);
        assert!(
            events.iter().any(|event| {
                matches!(
                    event,
                    Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info)))
                        if info.as_ref() == "asciimath"
                )
            }),
            "missing parsed asciimath block for {variant}: {events:?}"
        );
    }
    Ok(())
}

#[test]
fn linked_index_catalog_requires_both_opt_ins() -> Result<(), Error> {
    let body = "== Terms\n\nVisible ((Cats)) and concealed (((Animals, Mammals))).\n";
    let index = "\n[index]\n== Index\n";

    let (section_only, _) = convert_str(&format!("= Doc\n\n{body}{index}"))?;
    let (attribute_only, _) = convert_str(&format!("= Doc\n:acdc-index:\n\n{body}"))?;
    for output in [&section_only, &attribute_only] {
        assert!(!output.contains("_indexterm_"), "{output}");
        assert!(!output.contains("### A"), "{output}");
    }

    for variant in [MarkdownVariant::GitHubFlavored, MarkdownVariant::CommonMark] {
        let (enabled, _) =
            convert_str_with_variant(&format!("= Doc\n:acdc-index:\n\n{body}{index}"), variant)?;
        for expected in [
            "<a id=\"_indexterm_0\"></a>Cats",
            "<a id=\"_indexterm_1\"></a>",
            "### A",
            "- Animals",
            "  - Mammals — [Terms](#_indexterm_1)",
            "### C",
            "- Cats — [Terms](#_indexterm_0)",
        ] {
            assert!(
                enabled.contains(expected),
                "missing {expected:?} for {variant}: {enabled}"
            );
        }
    }
    Ok(())
}

#[test]
fn document_wide_fallback_warnings_are_deduplicated_across_subvisitors() -> Result<(), Error> {
    let input = "stem:[body]\n\nFootnotes footnote:[stem:[first]] and footnote:[stem:[second]].\n\n<<<\n\n<<<\n\n[upperalpha]\n. One\n\nParagraph.\n\n[lowerroman]\n. Two\n";
    let (_output, warnings) = convert_str(input)?;

    for message in [
        "inline STEM is not supported",
        "page breaks not natively supported",
        "non-numeric ordered list numbering styles not natively supported",
    ] {
        assert_eq!(
            warnings
                .iter()
                .filter(|warning| warning.message.contains(message))
                .count(),
            1,
            "{warnings:?}"
        );
    }
    assert_eq!(warnings.len(), 3, "{warnings:?}");
    assert!(
        warnings.iter().all(|warning| warning.advice().is_some()),
        "{warnings:?}"
    );
    Ok(())
}

#[test]
fn character_references_render_in_plain_and_formatted_content() -> Result<(), Error> {
    let parsed = parse(
        "&#169;&amp;&unknown; *&#169;&amp;&unknown;*\n",
        &ParserOptions::default(),
    )?;
    let converter = Converter::new(
        ConverterOptions::builder().embedded(true).build(),
        ParserOptions::builder(),
    )?;
    let mut output = Vec::new();
    let mut warnings = Vec::new();
    let warning_source = WarningSource::new("markdown");
    converter.write_to(
        parsed.document(),
        &mut output,
        None,
        None,
        &mut Diagnostics::new(&warning_source, &mut warnings),
    )?;
    let output = String::from_utf8(output)?;
    assert!(output.contains(r"&#169;&amp;&unknown;"), "{output}");
    assert!(warnings.is_empty(), "{warnings:?}");
    Ok(())
}

#[test]
fn resolved_reference_display_text_preserves_escaped_literals() -> Result<(), Error> {
    let input = include_str!("fixtures/source/subs_character_reference_labels.adoc");
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = ParserOptions::builder()
            .with_compatibility_mode(mode)
            .build()?;
        let parsed = parse(input, &options)?;
        for variant in [MarkdownVariant::CommonMark, MarkdownVariant::GitHubFlavored] {
            let converter = Converter::new(
                ConverterOptions::default(),
                ParserOptions::builder().with_compatibility_mode(mode),
            )?
            .with_variant(variant);
            let mut output = Vec::new();
            let mut warnings = Vec::new();
            converter.write_to(
                parsed.document(),
                &mut output,
                None,
                None,
                &mut Diagnostics::new(&WarningSource::new("markdown"), &mut warnings),
            )?;
            let output = String::from_utf8(output)?;
            let events = parse_markdown(&output, variant);
            let text = events
                .iter()
                .filter_map(|event| {
                    if let Event::Text(text) = event {
                        Some(text.as_ref())
                    } else {
                        None
                    }
                })
                .collect::<String>();
            for expected in [
                "Audio: Audio © and &#169;",
                "Video: Video © and &#169;",
                "Alt © and &#169;",
                "P04 Passthrough © and &#169;.",
            ] {
                assert!(
                    text.contains(expected),
                    "missing {expected}: {mode:?} {variant:?}: {output}"
                );
            }
            for expected in ["&", "©", "&amp;"] {
                assert!(
                    events.iter().any(
                        |event| matches!(event, Event::Code(text) if text.as_ref() == expected)
                    ),
                    "{output}"
                );
            }
            let titles = events
                .iter()
                .filter_map(|event| {
                    if let Event::Start(Tag::Link { title, .. } | Tag::Image { title, .. }) = event
                    {
                        Some(title.as_ref())
                    } else {
                        None
                    }
                })
                .filter(|title| *title == "Tip © and &#169;")
                .count();
            assert_eq!(titles, 2, "{mode:?} {variant:?}: {output}");
        }
    }
    Ok(())
}

#[test]
fn site_references_keep_author_labels_and_literal_text() -> Result<(), Error> {
    let parsed = parse(
        "See <<knuth84>> and xref:guide.adoc[Chosen].",
        &ParserOptions::default(),
    )?;
    let options = ConverterOptions::builder()
        .embedded(true)
        .reference_resolver(|_| {
            Some(ReferenceResolution {
                url: Some("https://example.org/books".into()),
                text: Some("*Knuth* &amp;".into()),
            })
        })
        .build();
    let converter = Converter::new(options, ParserOptions::builder())?;
    let mut output = Vec::new();
    let mut warnings = Vec::new();
    converter.write_to(
        parsed.document(),
        &mut output,
        None,
        None,
        &mut Diagnostics::new(&WarningSource::new("markdown"), &mut warnings),
    )?;

    let output = String::from_utf8(output)?;
    let events = parse_markdown(&output, MarkdownVariant::CommonMark);
    let links: Vec<_> = events
        .iter()
        .filter_map(|event| {
            if let Event::Start(Tag::Link { dest_url, .. }) = event {
                Some(dest_url.as_ref())
            } else {
                None
            }
        })
        .collect();
    assert_eq!(
        links,
        ["https://example.org/books", "https://example.org/books"]
    );
    let text = events
        .iter()
        .filter_map(|event| {
            if let Event::Text(text) = event {
                Some(text.as_ref())
            } else {
                None
            }
        })
        .collect::<String>();
    assert_eq!(text, "See *Knuth* &amp; and Chosen.");
    Ok(())
}
