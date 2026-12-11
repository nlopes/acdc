use std::{fmt::Write as _, fs, path::Path};

use acdc_converters_core::{Diagnostics, Options as ConverterOptions, WarningSource};
use acdc_parser::{AttributeValue, CompatibilityMode, Options, SafeMode, parse};

use super::resolve_custom_css;
use crate::{Converter, HtmlVariant, RenderOptions};

type Error = Box<dyn std::error::Error>;

#[test]
fn custom_stylesheet_paths_respect_the_source_directory_and_absolute_paths() -> Result<(), Error> {
    let temp = tempfile::tempdir()?;
    let stylesdir = temp.path().join("css");
    fs::create_dir(&stylesdir)?;
    let stylesheet = stylesdir.join("custom.css");
    let contents = "body { color: purple; }";
    fs::write(&stylesheet, contents)?;
    let source = WarningSource::new("html");
    for (file, directory, source_dir) in [
        ("custom.css".into(), "css".into(), Some(temp.path())),
        ("custom.css".into(), stylesdir.to_string_lossy(), None),
        (
            stylesheet.to_string_lossy(),
            "unused".into(),
            Some(temp.path()),
        ),
    ] {
        let options = Options::builder()
            .with_attribute("stylesheet", AttributeValue::String(file))
            .with_attribute("stylesdir", AttributeValue::String(directory))
            .build()?;
        let parsed = parse("Body.\n", &options)?;
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        let actual = resolve_custom_css(
            parsed.document().attributes(),
            source_dir.unwrap_or(Path::new(".")),
            SafeMode::Unsafe,
            &mut diagnostics,
        );
        assert_eq!(actual.as_deref(), Some(contents));
        assert!(warnings.is_empty(), "{warnings:?}");
    }
    Ok(())
}

#[test]
fn missing_custom_stylesheet_returns_a_structured_fallback_warning() -> Result<(), Error> {
    let temp = tempfile::tempdir()?;
    let options = Options::builder()
        .with_attribute("stylesheet", "missing.css")
        .with_attribute("stylesdir", "css")
        .build()?;
    let parsed = parse("Body.\n", &options)?;
    let source = WarningSource::new("html");
    let mut warnings = Vec::new();
    let mut diagnostics = Diagnostics::new(&source, &mut warnings);
    assert!(
        resolve_custom_css(
            parsed.document().attributes(),
            temp.path(),
            SafeMode::Safe,
            &mut diagnostics,
        )
        .is_none()
    );
    assert_eq!(warnings.len(), 1);
    let warning = warnings.first().ok_or("expected a warning")?;
    assert!(warning.message.contains("falling back to default"));
    let expected_path = temp.path().canonicalize()?.join("css").join("missing.css");
    assert!(
        warning
            .message
            .contains(&expected_path.display().to_string()),
        "expected {} in {}",
        expected_path.display(),
        warning.message
    );
    assert_eq!(warning.advice(), Some(crate::STYLESHEET_ADVICE));
    Ok(())
}

#[test]
fn absent_empty_and_unset_stylesheets_do_not_attempt_a_custom_file_read() -> Result<(), Error> {
    let source = WarningSource::new("html");
    for value in [
        None,
        Some(AttributeValue::String("".into())),
        Some(AttributeValue::Bool(false)),
    ] {
        let mut builder = Options::builder();
        if let Some(value) = value {
            builder = builder.with_attribute("stylesheet", value);
        }
        let parsed = parse("Body.\n", &builder.build()?)?;
        let mut warnings = Vec::new();
        let mut diagnostics = Diagnostics::new(&source, &mut warnings);
        assert!(
            resolve_custom_css(
                parsed.document().attributes(),
                Path::new("."),
                SafeMode::Safe,
                &mut diagnostics
            )
            .is_none()
        );
        assert!(warnings.is_empty(), "{warnings:?}");
    }
    Ok(())
}

#[rstest::rstest]
#[case::document(true, false)]
#[case::caller_override(true, true)]
#[case::caller_default(false, false)]
fn head_attribute_escaping_follows_the_winning_assignment(
    #[case] document_entry: bool,
    #[case] locked: bool,
    #[values(HtmlVariant::Standard, HtmlVariant::Semantic)] variant: HtmlVariant,
    #[values(CompatibilityMode::Draft, CompatibilityMode::Asciidoctor)] mode: CompatibilityMode,
) -> Result<(), Error> {
    let value = r#"A&B < C > D"E"#;
    let mut builder = Options::builder().with_compatibility_mode(mode);
    let mut source = String::from("= Doc\n:linkcss:\n");
    for name in ["max-width", "lang", "webfonts"] {
        builder = if locked {
            builder.with_attribute(name, value)
        } else {
            builder.with_default_attribute(name, value)
        };
        if document_entry {
            writeln!(source, ":{name}: {value}")?;
        }
    }
    source.push_str(":body-text: A&B < C > D\n\nBody has {body-text}.\n");
    let parsed = parse(&source, &builder.build()?)?;
    let converter =
        Converter::new_with_variant(ConverterOptions::default(), Options::builder(), variant)?;
    let html = converter.convert_to_string(parsed.document(), &RenderOptions::default())?;
    let (style, quoted) = if document_entry && !locked {
        (r#"A&amp;B &lt; C &gt; D"E"#, "A&amp;B &lt; C &gt; D&quot;E")
    } else {
        (value, value)
    };
    assert!(html.contains(&format!("  max-width: {style};")));
    assert!(html.contains(&format!(r#"<html lang="{quoted}">"#)));
    assert!(html.contains(&format!(
        r#"href="https://fonts.googleapis.com/css?family={quoted}">"#
    )));
    assert!(html.contains("Body has A&amp;B &lt; C &gt; D."));
    Ok(())
}

#[cfg(feature = "highlighting")]
#[test]
fn head_stylesheet_links_escape_document_paths() -> Result<(), Error> {
    let parsed = parse(
        "= Doc\n:linkcss:\n:stylesdir: A&B\"\n:stylesheet: C&D\".css\n:source-highlighter: giallo\n:highlight-css: class\n\nBody.\n",
        &Options::default(),
    )?;
    let converter = Converter::new_with_variant(
        ConverterOptions::default(),
        Options::builder(),
        HtmlVariant::Standard,
    )?;
    let html = converter.convert_to_string(parsed.document(), &RenderOptions::default())?;
    for name in ["C&amp;D&quot;.css", "acdc-highlight.css"] {
        assert!(html.contains(&format!(r#"href="A&amp;B&quot;/{name}""#)));
    }
    Ok(())
}

#[test]
fn head_settings_keep_prepared_references_inside_quoted_attributes() -> Result<(), Error> {
    let source = r#"= Doc
:webfonts: pass:[Merriweather&amp;display=swap]
:fragment: pass:[&amp;"<>]
:lang: before&amp; {fragment}
:linkcss:
:stylesdir: pass:[A&amp;B/]
:stylesheet: pass:[C&amp;D.css]

Body.
"#;
    let parsed = parse(source, &Options::default())?;
    let converter = Converter::new_with_variant(
        ConverterOptions::default(),
        Options::builder(),
        HtmlVariant::Standard,
    )?;
    let html = converter.convert_to_string(parsed.document(), &RenderOptions::default())?;
    assert!(html.contains(
        r#"href="https://fonts.googleapis.com/css?family=Merriweather&amp;display=swap""#
    ));
    assert!(html.contains(r#"<html lang="before&amp;amp; &amp;&quot;&lt;&gt;">"#));
    assert!(html.contains(r#"href="A&amp;B/C&amp;D.css""#));
    Ok(())
}
