mod ast_highlight;
mod editor;

#[cfg(test)]
mod test_sources;

use std::time::Duration;

use wasm_bindgen::prelude::*;

use acdc_converters_core::{Converter as _, Diagnostics, Options, WarningSource};
use acdc_converters_html::{Converter, HtmlVariant, RenderOptions};
use acdc_parser::{AttributeValue, CompatibilityMode};

/// Highlighted source, rendered preview, and diagnostics for an editor update.
pub struct EditorRenderResult {
    /// Source text with `<span class="adoc-*">` highlighting.
    pub highlight_html: String,
    /// Rendered HTML preview. This output is not sanitized.
    /// Sanitize or isolate it before displaying documents you do not trust.
    pub preview_html: String,
    /// Whether STEM is enabled in the document, including body and nested content.
    pub has_stem: bool,
    /// Non-fatal warnings from both the parser and the converter, normalized
    /// into a single editor-facing shape so the UI does not need to care
    /// which layer produced them.
    pub warnings: Vec<EditorWarning>,
}

/// A non-fatal parser or converter warning with its original source position.
pub struct EditorWarning {
    pub message: String,
    pub advice: Option<String>,
    /// Source filename, when known. `None` for unnamed input.
    pub file: Option<String>,
    /// One-based line number in the source file.
    pub line: Option<u32>,
    /// One-based column counted in Unicode scalar values.
    pub column: Option<u32>,
}

impl EditorWarning {
    fn new(
        message: String,
        advice: Option<String>,
        location: Option<&acdc_parser::SourceLocation>,
        parsed: &acdc_parser::ParseResult,
    ) -> Self {
        let resolved = location.map(|loc| parsed.source_location(&loc.location));
        let file = location
            .and_then(|loc| loc.file.as_ref())
            .or_else(|| resolved.as_ref().and_then(|loc| loc.file.as_ref()))
            .map(|file| file.to_string_lossy().into_owned());
        Self {
            message,
            advice,
            file,
            line: location.map(|loc| loc.location.start.line),
            column: location.map(|loc| loc.location.start.column),
        }
    }
}

/// Initialize panic hook and set up the editor DOM orchestration.
///
/// # Errors
///
/// Returns a `JsValue` error if any required DOM element is missing.
#[wasm_bindgen(start)]
pub fn init() -> Result<(), JsValue> {
    console_error_panic_hook::set_once();
    editor::setup()
}

/// Parse `AsciiDoc` source once and produce both the syntax-highlighted source
/// HTML and the rendered preview HTML.
///
/// # Errors
///
/// Returns an error string if parsing or conversion fails.
pub fn parse_and_render(input: &str) -> Result<EditorRenderResult, String> {
    parse_and_render_with_mode(input, CompatibilityMode::default())
}

/// Render highlighted source and a preview using the selected parser compatibility mode.
/// Include loading remains disabled.
///
/// # Errors
///
/// Returns an error string if parsing or conversion fails.
pub fn parse_and_render_with_mode(
    input: &str,
    mode: CompatibilityMode,
) -> Result<EditorRenderResult, String> {
    parse_and_render_timed(input, mode, &mut Timings::default())
}

#[derive(Default)]
struct Timings<'a> {
    clock: Option<&'a dyn Fn() -> f64>,
    parse: Option<Duration>,
    highlight: Option<Duration>,
    render: Option<Duration>,
}

impl Timings<'_> {
    fn total(&self) -> Option<Duration> {
        Some(self.parse? + self.render.unwrap_or_default())
    }

    fn now_ms(&self) -> Option<f64> {
        self.clock.map(|now| now())
    }

    fn elapsed(&self, start: Option<f64>) -> Option<Duration> {
        Duration::try_from_secs_f64((self.now_ms()? - start?) / 1000.0).ok()
    }
}

fn parse_and_render_timed(
    input: &str,
    mode: CompatibilityMode,
    timings: &mut Timings<'_>,
) -> Result<EditorRenderResult, String> {
    parse_and_render_with_attributes(
        input,
        mode,
        [("source-highlighter", AttributeValue::Bool(true))],
        timings,
    )
}

fn parse_and_render_with_attributes<'a, N, V>(
    input: &str,
    mode: CompatibilityMode,
    document_attributes: impl IntoIterator<Item = (N, V)>,
    timings: &mut Timings<'_>,
) -> Result<EditorRenderResult, String>
where
    N: Into<std::borrow::Cow<'a, str>>,
    V: Into<AttributeValue<'a>>,
{
    let converter = Converter::new_with_variant(
        Options::builder().embedded(true).build(),
        acdc_parser::Options::builder()
            .with_compatibility_mode(mode)
            .with_attributes(document_attributes),
        HtmlVariant::Semantic,
    )
    .map_err(|e| acdc_parser::error_message(&e))?;
    let start = timings.now_ms();
    let parsed = acdc_parser::parse(input, converter.parser_options());
    timings.parse = timings.elapsed(start);
    let parsed = parsed.map_err(|e| acdc_parser::error_message(&e))?;

    render_parsed(input, parsed, &converter, timings)
}

fn render_parsed(
    input: &str,
    mut parsed: acdc_parser::ParseResult,
    converter: &Converter,
    timings: &mut Timings<'_>,
) -> Result<EditorRenderResult, String> {
    let mut warnings: Vec<EditorWarning> = parsed
        .take_warnings()
        .into_iter()
        .map(|w| {
            let advice = w.advice().map(str::to_owned);
            EditorWarning::new(w.kind.to_string(), advice, w.source_location(), &parsed)
        })
        .collect();

    let document = parsed.document();
    let start = timings.now_ms();
    let highlight_html = ast_highlight::highlight_from_ast(input, document);
    timings.highlight = timings.elapsed(start);

    let render_options = RenderOptions {
        embedded: true,
        ..RenderOptions::default()
    };

    let source = WarningSource::new("html").with_variant(HtmlVariant::Semantic.as_str());
    let mut converter_warnings = Vec::new();
    let mut diagnostics = Diagnostics::new(&source, &mut converter_warnings);
    let mut output = Vec::new();
    let start = timings.now_ms();
    let rendered =
        converter.convert_to_writer(document, &mut output, &render_options, &mut diagnostics);
    timings.render = timings.elapsed(start);
    rendered.map_err(|e| acdc_parser::error_message(&e))?;
    let preview_html = String::from_utf8(output).map_err(|e| format!("{e}"))?;

    warnings.extend(converter_warnings.into_iter().map(|w| {
        EditorWarning::new(
            w.message.to_string(),
            w.advice.map(std::borrow::Cow::into_owned),
            w.location.as_ref(),
            &parsed,
        )
    }));

    let has_stem = acdc_converters_html::uses_stem(document);

    Ok(EditorRenderResult {
        highlight_html,
        preview_html,
        has_stem,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use acdc_parser::DocumentAttributeValue;

    use super::*;

    #[test]
    fn editor_timings_stop_at_the_failed_stage() -> Result<(), String> {
        let tick = Cell::new(0.0);
        let now = || {
            tick.set(tick.get() + 0.25);
            tick.get()
        };
        let measure = |input: &str| {
            let mut timings = Timings {
                clock: Some(&now),
                ..Timings::default()
            };
            let result = parse_and_render_timed(input, CompatibilityMode::default(), &mut timings);
            (result, timings)
        };
        let elapsed = Some(Duration::from_micros(250));
        let (result, success) = measure("Hello");
        result?;
        assert_eq!(success.parse, elapsed);
        assert_eq!(success.highlight, elapsed);
        assert_eq!(success.render, elapsed);
        assert_eq!(success.total(), Some(Duration::from_micros(500)));

        let nested = (4..20).fold("Nested".to_owned(), |body, width| {
            let delimiter = "=".repeat(width);
            format!("{delimiter}\n{body}\n{delimiter}")
        });
        let (result, failure) = measure(&nested);
        assert!(result.is_err());
        assert_eq!(failure.parse, elapsed);
        assert_eq!(failure.highlight, None);
        assert_eq!(failure.render, None);
        assert_eq!(failure.total(), elapsed);
        Ok(())
    }

    #[test]
    fn source_fixtures_preserve_highlighting_and_preview_in_both_modes() -> Result<(), String> {
        for (source, mode, highlight, preview) in [
            (
                include_str!("../fixtures/source_inlines.adoc"),
                CompatibilityMode::Asciidoctor,
                include_str!("../fixtures/source_inlines.asciidoctor.highlight.html"),
                include_str!("../fixtures/source_inlines.asciidoctor.preview.html"),
            ),
            (
                include_str!("../fixtures/source_inlines.adoc"),
                CompatibilityMode::Draft,
                include_str!("../fixtures/source_inlines.draft.highlight.html"),
                include_str!("../fixtures/source_inlines.draft.preview.html"),
            ),
            (
                include_str!("../fixtures/source_blocks.adoc"),
                CompatibilityMode::Asciidoctor,
                include_str!("../fixtures/source_blocks.asciidoctor.highlight.html"),
                include_str!("../fixtures/source_blocks.asciidoctor.preview.html"),
            ),
            (
                include_str!("../fixtures/source_blocks.adoc"),
                CompatibilityMode::Draft,
                include_str!("../fixtures/source_blocks.draft.highlight.html"),
                include_str!("../fixtures/source_blocks.draft.preview.html"),
            ),
        ] {
            let result = parse_and_render_with_mode(source, mode)?;
            assert_eq!(result.highlight_html, highlight, "{mode:?} highlight");
            assert_eq!(result.preview_html, preview, "{mode:?} preview");
        }
        Ok(())
    }

    #[test]
    fn repeated_edits_keep_mode_source_math_and_warnings_independent() -> Result<(), String> {
        let source = ":word: *Selected*\n\n== {word}\n\n:stem: latexmath\n\nstem:[x^2]\n\nπ 😀 image:diagram.svg[alt='_Diagram_',title='*Hover*'] <<cycle-missing>>\n";
        let clean = "== Clean\n\nπ 😀 Plain.\n";
        for _ in 0..2 {
            for mode in [CompatibilityMode::Draft, CompatibilityMode::Asciidoctor] {
                let before = parse_and_render_with_mode(source, mode)?;
                assert!(before.has_stem);
                assert!(before.highlight_html.contains("adoc-heading"));
                assert!(before.highlight_html.contains("π 😀"));
                assert!(before.preview_html.contains("alt=\"Diagram\""));
                assert!(before.preview_html.contains("title=\"Hover\""));
                assert!(before.warnings.iter().any(|warning| {
                    warning.message.contains("cycle-missing")
                        && warning.line == Some(9)
                        && warning.column.is_some()
                }));
                let heading = if mode == CompatibilityMode::Draft {
                    "<strong>Selected</strong>"
                } else {
                    "*Selected*"
                };
                assert!(before.preview_html.contains(&format!(">{heading}</h2>")));

                let reset = parse_and_render_with_mode(clean, mode)?;
                assert!(!reset.has_stem);
                assert!(reset.warnings.is_empty());
                assert!(reset.preview_html.contains(">Clean</h2>"));
                assert!(!reset.preview_html.contains("Selected"));
                assert!(!reset.highlight_html.contains("{word}"));

                let after = parse_and_render_with_mode(source, mode)?;
                assert_eq!(after.preview_html, before.preview_html);
                assert_eq!(after.highlight_html, before.highlight_html);
                assert_eq!(after.has_stem, before.has_stem);
                let warnings = |result: &EditorRenderResult| {
                    result
                        .warnings
                        .iter()
                        .map(|warning| {
                            (
                                warning.message.clone(),
                                warning.advice.clone(),
                                warning.file.clone(),
                                warning.line,
                                warning.column,
                            )
                        })
                        .collect::<Vec<_>>()
                };
                assert_eq!(warnings(&after), warnings(&before));
            }
        }
        Ok(())
    }

    #[test]
    fn warnings_keep_nested_source_files_and_unicode_positions()
    -> Result<(), Box<dyn std::error::Error>> {
        let input = "= Entry\n\ninclude::chapters/outer.adoc[]\n\nπ 😀 <<entry-missing>>\n";
        let options = test_sources::options(&[
            (
                "chapters/outer.adoc",
                "include::inner.adoc[lines=2..4,indent=0]\n",
            ),
            (
                "chapters/inner.adoc",
                "Not selected.\n    Selected paragraph.\n\n    π 😀 <<included-missing>>\n",
            ),
        ])?;
        let converter = Converter::new_with_variant(
            Options::builder().embedded(true).build(),
            options.into_builder(),
            HtmlVariant::Semantic,
        )?;
        let parsed = acdc_parser::parse(input, converter.parser_options())?;
        let result = render_parsed(input, parsed, &converter, &mut Timings::default())?;
        let included = result
            .warnings
            .iter()
            .find(|warning| warning.message.contains("included-missing"))
            .ok_or("missing included warning")?;
        assert!(
            included
                .file
                .as_deref()
                .is_some_and(|file| file.ends_with("inner.adoc"))
        );
        assert_eq!((included.line, included.column), (Some(4), Some(9)));
        let entry = result
            .warnings
            .iter()
            .find(|warning| warning.message.contains("entry-missing"))
            .ok_or("missing entry warning")?;
        assert_eq!(entry.file, None);
        assert_eq!((entry.line, entry.column), (Some(5), Some(5)));
        Ok(())
    }

    #[test]
    fn warning_locations_resolve_include_chains() -> Result<(), Box<dyn std::error::Error>> {
        let parsed = acdc_parser::parse(
            "include::part.adoc[]",
            &test_sources::options(&[("part.adoc", "π 😀 <<missing>>\n")])?,
        )?;
        let location = parsed
            .document()
            .blocks()
            .next()
            .ok_or("missing block")?
            .location();
        let unresolved =
            acdc_parser::SourceLocation::at_location(None, acdc_parser::Location::from(location));
        let warning = EditorWarning::new(
            "Converter warning".to_string(),
            None,
            Some(&unresolved),
            &parsed,
        );
        assert!(
            warning
                .file
                .as_deref()
                .is_some_and(|file| file.ends_with("part.adoc"))
        );
        assert_eq!((warning.line, warning.column), (Some(1), Some(1)));
        let unlocated = EditorWarning::new("Global warning".to_string(), None, None, &parsed);
        assert_eq!(
            (unlocated.file, unlocated.line, unlocated.column),
            (None, None, None)
        );
        Ok(())
    }

    #[test]
    fn single_document_parsing_keeps_includes_disabled() -> Result<(), String> {
        let result = parse_and_render("include::part.adoc[]")?;
        assert!(result.preview_html.contains("part.adoc"));
        assert!(result.warnings.iter().all(|warning| warning.file.is_none()));
        Ok(())
    }

    #[test]
    fn editor_uses_resolved_flags() -> Result<(), String> {
        assert!(parse_and_render(":stem:\n\n$x$")?.has_stem);
        assert!(!parse_and_render(":stem!:\n\n$x$")?.has_stem);
        Ok(())
    }

    #[test]
    fn editor_enables_math_after_body_and_cell_assignments() -> Result<(), String> {
        for source in [
            "= Math\n\nBefore.\n\n:stem: latexmath\n\nstem:[x^2]\n",
            "= Math\n\n[cols=a]\n|===\n|\n:stem: latexmath\n\nstem:[x^2]\n|===\n",
        ] {
            let rendered = parse_and_render(source)?;
            assert!(rendered.has_stem);
            assert!(rendered.preview_html.contains("x^2"));
        }
        Ok(())
    }

    #[test]
    fn editor_preserves_original_numeric_text() -> Result<(), String> {
        let attributes = acdc_parser::Options::from_attributes([("max-include-depth", "064")])
            .map_err(|e| e.to_string())?
            .into_document_attributes();
        assert_eq!(
            attributes
                .get("max-include-depth")
                .and_then(DocumentAttributeValue::as_integer),
            Some(64)
        );
        assert_eq!(
            attributes
                .get("max-include-depth")
                .and_then(DocumentAttributeValue::text),
            Some("064")
        );

        let result = parse_and_render_with_attributes(
            "depth={max-include-depth}",
            CompatibilityMode::default(),
            attributes.into_inputs(),
            &mut Timings::default(),
        )?;
        assert!(result.preview_html.contains("depth=064"));
        Ok(())
    }
    #[test]
    fn editor_parsing_uses_the_selected_backend() -> Result<(), String> {
        let result = parse_and_render(
            "ifdef::backend-html5s[]\nSemantic preview.\nendif::[]\n\nbackend={backend}\n",
        )?;
        assert!(result.preview_html.contains("Semantic preview."));
        assert!(result.preview_html.contains("backend=html5s"));
        Ok(())
    }
    #[test]
    fn compatibility_mode_keeps_preview_highlighting_and_diagnostics_together() -> Result<(), String>
    {
        let source = ":word: *Selected*\n:compatibility-mode: draft\n\n== {word}\n\n[cols=\"a\"]\n|===\n|\n== {word} Cell\n|===\n\ninclude::missing.adoc[]\n";
        let default = parse_and_render(source)?;
        let explicit = parse_and_render_with_mode(source, CompatibilityMode::Asciidoctor)?;
        assert_eq!(default.preview_html, explicit.preview_html);
        assert_eq!(default.highlight_html, explicit.highlight_html);
        for (mode, expected, unexpected) in [
            (
                CompatibilityMode::Asciidoctor,
                "*Selected*",
                "<strong>Selected</strong>",
            ),
            (
                CompatibilityMode::Draft,
                "<strong>Selected</strong>",
                "*Selected*",
            ),
        ] {
            let result = parse_and_render_with_mode(source, mode)?;
            assert!(
                result.preview_html.contains(&format!(">{expected}</h2>")),
                "{}",
                result.preview_html
            );
            assert!(
                result
                    .preview_html
                    .contains(&format!(">{expected} Cell</h2>")),
                "{}",
                result.preview_html
            );
            assert!(!result.preview_html.contains(unexpected));
            assert!(result.highlight_html.contains("adoc-heading"));
            assert!(
                result
                    .warnings
                    .iter()
                    .any(|warning| warning.message.contains("include"))
            );
        }
        Ok(())
    }
}
