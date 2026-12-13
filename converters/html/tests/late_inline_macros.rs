//! Exercise the public inline registration and conversion boundary.
use acdc_converters_core::{
    Converter as _, Diagnostics, Options, OutputDestination,
    docinfo::{DocinfoContext, DocinfoHook},
    pipeline::{Extensions, Pipeline},
};
use acdc_converters_html::{Converter, HtmlVariant};
use acdc_parser::{
    Options as ParserOptions,
    extensions::{
        Extension, InlineConversionContext, InlineInvocation, InlineMacroProcessor, InlineMatcher,
        InlineSpec, ProcessorError, Registry,
    },
};

#[derive(Clone)]
struct Count(usize);
impl InlineMacroProcessor for Count {
    fn process(
        &mut self,
        call: &InlineInvocation<'_>,
        ctx: &mut InlineConversionContext<'_>,
    ) -> Result<InlineSpec, ProcessorError> {
        if call.body == "fail" {
            return Err("processor failed".into());
        }
        self.0 += 1;
        let count = ctx.increment("all");
        let configured = ctx
            .attribute("setting")
            .and_then(|v| v.as_str())
            .unwrap_or("-");
        let authored = ctx
            .attribute("audience")
            .and_then(|v| v.as_str())
            .unwrap_or("-");
        ctx.warn(format!(
            "{} {}",
            call.location.location.start.line, call.location.location.start.column
        ));
        Ok(InlineSpec::Strong(format!(
            "{} {} {} {}/{} {} {} <{}>",
            ctx.backend,
            configured,
            authored,
            self.0,
            count,
            call.target,
            call.body,
            ctx.document.blocks().count()
        )))
    }
}

fn registry() -> Result<Registry, Box<dyn std::error::Error>> {
    let mut builder = Registry::builder();
    for (name, matcher) in [
        ("label", InlineMatcher::Full),
        ("tag", InlineMatcher::Short),
        (
            "delim",
            InlineMatcher::Delimited {
                open: "@(".into(),
                close: ")".into(),
            },
        ),
    ] {
        builder.register(Extension::inline_macro(name, matcher, Count(0)))?;
    }
    Ok(builder.build())
}

#[test]
fn repeated_and_parallel_conversions_expand_eligible_inline_macros()
-> Result<(), Box<dyn std::error::Error>> {
    let registry = registry()?;
    let source = ":audience: old\n\nπ label:rust[A & B] and tag:[short].\n\n:audience: new\n\n@(other) and pass:[tag:[skip]] and \\tag:[escaped].\n\n[subs=-macros]\ntag:[skip]\n\n----\ntag:[literal]\n----";
    let config = ParserOptions::builder()
        .with_extension_registry(registry.clone())
        .build()?;
    let parsed = acdc_parser::parse(source, &config)?;
    assert!(parsed.document().has_inline_macros());
    let document = parsed.document();
    let render = |variant, setting: &'static str| -> Result<String, String> {
        let converter = Converter::new_with_variant(
            Options::builder().embedded(true).build(),
            ParserOptions::builder().with_attribute("setting", setting),
            variant,
        )
        .map_err(|e| e.to_string())?;
        let pipeline = Pipeline::new(converter).with_extensions(registry.clone());
        let mut output = Vec::new();
        let mut warnings = Vec::new();
        pipeline
            .write_to(
                document,
                &mut output,
                None,
                None,
                &mut Diagnostics::new(&pipeline.converter().warning_source(), &mut warnings),
            )
            .map_err(|e| e.to_string())?;
        assert_eq!(warnings.len(), 3, "{warnings:?}");
        assert_eq!(warnings.first().map(|w| w.message.as_ref()), Some("3 3"));
        String::from_utf8(output).map_err(|e| e.to_string())
    };
    let (first, other) = std::thread::scope(|scope| {
        let one = scope.spawn(|| render(HtmlVariant::Standard, "first"));
        let two = scope.spawn(|| render(HtmlVariant::Semantic, "other"));
        (one.join(), two.join())
    });
    let first = first.map_err(|_| "first conversion panicked")??;
    let other = other.map_err(|_| "second conversion panicked")??;
    assert_eq!(first, render(HtmlVariant::Standard, "first")?);
    assert!(
        first.contains("html first old 1/1 rust A &amp; B &lt;"),
        "{first}"
    );
    assert!(first.contains("html first old 1/2 short short"));
    assert!(first.contains("html first new 1/3  other"));
    assert!(other.contains("html5s other old 1/1"));
    assert!(first.contains("tag:[escaped]"));
    assert!(first.contains("tag:[literal]"));
    Ok(())
}

#[test]
fn failed_processor_reports_its_location_before_writing() -> Result<(), Box<dyn std::error::Error>>
{
    let pipeline = Pipeline::new(Converter::new_with_variant(
        Options::default(),
        ParserOptions::builder(),
        HtmlVariant::Standard,
    )?)
    .with_extensions(registry()?);
    let parsed = pipeline.parse("ordinary text")?;
    assert!(!parsed.document().has_inline_macros());
    let parsed = pipeline.parse("tag:[before]\n\ntag:[fail]")?;
    let mut warnings = Vec::new();
    let mut output = Vec::new();
    let error = pipeline
        .write_to(
            parsed.document(),
            &mut output,
            None,
            None,
            &mut Diagnostics::new(&pipeline.converter().warning_source(), &mut warnings),
        )
        .err()
        .ok_or("macro should fail")?;
    let message = acdc_parser::error_message(&error);
    assert!(message.contains("processor failed"), "{message}");
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings.first().map(|w| w.message.as_ref()), Some("1 1"));
    assert_eq!(output.as_slice(), b"");
    Ok(())
}

#[derive(Clone)]
struct RemoveSection;
impl acdc_parser::extensions::TreeProcessor for RemoveSection {
    fn process(
        &mut self,
        editor: &mut acdc_parser::extensions::DocumentEditor<'_>,
    ) -> Result<(), ProcessorError> {
        let target = editor
            .query()
            .select(acdc_parser::extensions::BlockContext::Section)
            .find(|section| section.output_id() == Some("omit"))
            .map(|section| section.target().clone());
        if let Some(target) = target {
            editor.remove_section(&target)?;
        }
        Ok(())
    }
}

#[test]
fn late_title_uses_source_context_and_runs_once_after_tree_edits()
-> Result<(), Box<dyn std::error::Error>> {
    let mut builder = Registry::builder();
    builder.extend(&registry()?)?;
    builder.register(acdc_parser::extensions::Extension::tree_processor(
        "remove",
        RemoveSection,
    ))?;
    let registry = builder.build();
    let source = "= Doc\n:audience: early\n:setting: parsed\n:toc:\n\n[#omit]\n== Removed\n\ntag:[fail]\n\n[#keep]\n== label:section[{audience}/{setting}]\n\n:audience: later\n\nSee <<keep>>.";
    let config = ParserOptions::builder()
        .with_extension_registry(registry.clone())
        .build()?;
    let parsed = acdc_parser::parse(source, &config)?;
    let converter = Converter::new_with_variant(
        Options::builder().embedded(true).build(),
        ParserOptions::builder().with_attribute("setting", "converted"),
        HtmlVariant::Standard,
    )?;
    let pipeline = Pipeline::new(converter).with_extensions(registry);
    let mut output = Vec::new();
    let mut warnings = Vec::new();
    pipeline.write_to(
        parsed.document(),
        &mut output,
        None,
        None,
        &mut Diagnostics::new(&pipeline.converter().warning_source(), &mut warnings),
    )?;
    let html = String::from_utf8(output)?;
    assert_eq!(warnings.len(), 1, "{warnings:?} {html}");
    assert!(html.contains("early 1/1 section early/converted"), "{html}");
    assert!(!html.contains("Removed"));
    Ok(())
}

#[test]
fn included_macro_warnings_identify_the_file_and_column() -> Result<(), Box<dyn std::error::Error>>
{
    let directory = tempfile::tempdir()?;
    let entry = directory.path().join("entry.adoc");
    let chapter = directory.path().join("chapter.adoc");
    std::fs::write(&entry, "= Entry\n\ninclude::chapter.adoc[]")?;
    std::fs::write(&chapter, "π tag:[two]")?;
    let pipeline = Pipeline::new(Converter::new_with_variant(
        Options::builder().embedded(true).build(),
        ParserOptions::builder().with_safe_mode(acdc_parser::SafeMode::Unsafe),
        HtmlVariant::Standard,
    )?)
    .with_extensions(registry()?);
    let parsed = pipeline.parse_file(&entry)?;
    let mut warnings = Vec::new();
    pipeline.write_to(
        parsed.document(),
        Vec::new(),
        Some(&entry),
        None,
        &mut Diagnostics::new(&pipeline.converter().warning_source(), &mut warnings),
    )?;
    let origin = warnings
        .first()
        .and_then(acdc_converters_core::Warning::source_location)
        .ok_or("expected a located inline warning")?;
    assert_eq!(origin.file.as_deref(), Some(chapter.as_path()));
    assert_eq!(
        (origin.location.start.line, origin.location.start.column),
        (1, 3)
    );
    Ok(())
}

#[derive(Clone)]
struct Settings;
impl InlineMacroProcessor for Settings {
    fn process(
        &mut self,
        call: &InlineInvocation<'_>,
        ctx: &mut InlineConversionContext<'_>,
    ) -> Result<InlineSpec, ProcessorError> {
        let read = |name| {
            ctx.attribute(name)
                .and_then(|value| value.as_str())
                .unwrap_or("-")
        };
        Ok(InlineSpec::Text(format!(
            "[{} | {} | flavor={} doctype={} garnish={}]",
            call.target,
            call.body,
            read("flavor"),
            read("doctype"),
            read("garnish")
        )))
    }
}

#[test]
fn inline_macros_read_document_values_before_backend_defaults()
-> Result<(), Box<dyn std::error::Error>> {
    let mut builder = Registry::builder();
    builder.register(Extension::inline_macro(
        "flav",
        InlineMatcher::Full,
        Settings,
    ))?;
    let registry = builder.build();
    let source = ":doctype: book\n:flavor: from-doc\n\nflav:{flavor}[{doctype}]";
    let render = |parser_options| -> Result<String, Box<dyn std::error::Error>> {
        let converter = Converter::new_with_variant(
            Options::builder().embedded(true).build(),
            parser_options,
            HtmlVariant::Standard,
        )?;
        let pipeline = Pipeline::new(converter).with_extensions(registry.clone());
        let config = ParserOptions::builder()
            .with_extension_registry(registry.clone())
            .build()?;
        let parsed = acdc_parser::parse(source, &config)?;
        let mut output = Vec::new();
        pipeline.write_to(
            parsed.document(),
            &mut output,
            None,
            None,
            &mut Diagnostics::new(&pipeline.converter().warning_source(), &mut Vec::new()),
        )?;
        Ok(String::from_utf8(output)?)
    };

    // Backend defaults never hide the value in effect at the invocation.
    let html = render(
        ParserOptions::builder()
            .with_default_attribute("flavor", "backend-default")
            .with_default_attribute("garnish", "backend-default"),
    )?;
    assert!(
        html.contains("[from-doc | book | flavor=from-doc doctype=book garnish=backend-default]"),
        "{html}"
    );

    // An explicit conversion attribute still overrides the document.
    let html = render(ParserOptions::builder().with_attribute("flavor", "caller"))?;
    assert!(
        html.contains("[caller | book | flavor=caller doctype=book garnish=-]"),
        "{html}"
    );
    Ok(())
}

#[test]
fn direct_conversion_with_extensions_expands_registered_inline_macros()
-> Result<(), Box<dyn std::error::Error>> {
    let registry = registry()?;
    let config = ParserOptions::builder()
        .with_extension_registry(registry.clone())
        .build()?;
    let parsed = acdc_parser::parse("Before tag:[short] after.", &config)?;
    assert!(parsed.document().has_inline_macros());
    let converter = Converter::new_with_variant(
        Options::builder().embedded(true).build(),
        ParserOptions::builder(),
        HtmlVariant::Standard,
    )?;
    let mut output = Vec::new();
    let mut warnings = Vec::new();
    converter.convert_to_writer_with_extensions(
        parsed.document(),
        &mut output,
        &acdc_converters_html::RenderOptions {
            embedded: true,
            ..acdc_converters_html::RenderOptions::default()
        },
        &registry.into(),
        &mut Diagnostics::new(&converter.warning_source(), &mut warnings),
    )?;
    let html = String::from_utf8(output)?;
    assert!(
        html.contains("<strong>html - - 1/1 short short &lt;1&gt;</strong>"),
        "{html}"
    );
    assert!(!html.contains("tag:[short]"), "{html}");
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    Ok(())
}

#[test]
fn failed_inline_macro_preserves_existing_file_with_render_hooks()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let output = dir.path().join("document.html");
    std::fs::write(&output, b"previous HTML")?;
    let options = Options::builder()
        .output_destination(OutputDestination::File(output.clone()))
        .build();
    let hook = DocinfoHook::new("html", || {
        |_: DocinfoContext<'_>, _: &mut Diagnostics<'_>| Ok(None)
    });
    let pipeline = Pipeline::new(Converter::new(options, ParserOptions::builder())?)
        .with_extensions(Extensions::from(registry()?).with_docinfo(hook));
    let parsed = pipeline.parse("tag:[fail]")?;
    let error = pipeline
        .convert(parsed.document(), None)
        .err()
        .ok_or("expected inline macro failure")?;
    let message = acdc_parser::error_message(&error);
    assert!(message.contains("processor failed"), "{message}");
    assert_eq!(std::fs::read(output)?, b"previous HTML");
    Ok(())
}

#[test]
fn inline_sequences_preserve_order_escaping_and_empty_expansions()
-> Result<(), Box<dyn std::error::Error>> {
    let mut builder = Registry::builder();
    builder.register(Extension::inline_macro(
        "parts",
        InlineMatcher::Short,
        |call: &InlineInvocation<'_>, ctx: &mut InlineConversionContext<'_>| {
            if call.body.is_empty() {
                return Ok(InlineSpec::Sequence(Vec::new()));
            }
            Ok(InlineSpec::from([
                InlineSpec::Strong(format!("{} <{}>", ctx.increment("calls"), call.body)),
                InlineSpec::from([InlineSpec::LineBreak, InlineSpec::Emphasis("A & B".into())]),
            ]))
        },
    ))?;
    let pipeline = Pipeline::new(Converter::new_with_variant(
        Options::builder().embedded(true).build(),
        ParserOptions::builder(),
        HtmlVariant::Standard,
    )?)
    .with_extensions(builder.build());
    let parsed = pipeline.parse("Before parts:[first] + parts:[] / parts:[last] after.")?;
    let mut output = Vec::new();
    pipeline.write_to(
        parsed.document(),
        &mut output,
        None,
        None,
        &mut Diagnostics::new(&pipeline.converter().warning_source(), &mut Vec::new()),
    )?;
    let html = String::from_utf8(output)?;
    assert!(
        html.contains("Before <strong>1 &lt;first&gt;</strong><br"),
        "{html}"
    );
    assert!(
        html.contains("<em>A &amp; B</em> +  / <strong>2 &lt;last&gt;</strong>"),
        "{html}"
    );
    assert!(html.contains("<em>A &amp; B</em> after."), "{html}");
    assert!(parsed.document().has_inline_macros());
    Ok(())
}
