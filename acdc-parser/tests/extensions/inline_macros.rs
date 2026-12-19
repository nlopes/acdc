//! Registered inline macros expand once per conversion, outside the parsed document.

use std::{error::Error as _, io};

use acdc_parser::{
    CompatibilityMode, FormatKind, Options, SafeMode, Warning,
    ast::{BlockKind, ContentRef, InlineKind, ReferenceTargetRef, TocEntryRef},
    extensions::{
        DisplayLabel, Extension, ExtensionKind, InlineConversionContext, InlineInvocation,
        InlineMacroProcessor, InlineMatcher, InlineSpec, PrepareOptions, PreparedDocument,
        ProcessorError, RegistrationError, Registry,
    },
};

use super::TestResult;

#[derive(Clone)]
struct Count(usize);

impl InlineMacroProcessor for Count {
    fn process(
        &mut self,
        call: &InlineInvocation<'_>,
        ctx: &mut InlineConversionContext<'_>,
    ) -> Result<InlineSpec, ProcessorError> {
        if call.body == "fail" {
            return Err(io::Error::other("processor failed").into());
        }
        self.0 += 1;
        let count = ctx.increment("all");
        let read = |name| {
            ctx.attribute(name)
                .and_then(|value| value.as_str())
                .unwrap_or("-")
        };
        let text = format!(
            "{} {} {} {}/{} {} {}",
            ctx.backend,
            read("setting"),
            read("audience"),
            self.0,
            count,
            call.target,
            call.body
        );
        ctx.warn(format!(
            "{} {}",
            call.location.location.start.line, call.location.location.start.column
        ));
        Ok(InlineSpec::Strong(text))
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
fn rejects_empty_delimiters_and_duplicate_inline_names() -> TestResult {
    let mut builder = Registry::builder();
    for (open, close) in [("", ")"), ("(", "")] {
        let matcher = InlineMatcher::Delimited {
            open: open.into(),
            close: close.into(),
        };
        assert_eq!(
            builder
                .register(Extension::inline_macro("tag", matcher, Count(0)))
                .err(),
            Some(RegistrationError::EmptyInlineDelimiter)
        );
    }
    builder.register(Extension::inline_macro(
        "tag",
        InlineMatcher::Short,
        Count(0),
    ))?;
    assert_eq!(
        builder
            .register(Extension::inline_macro(
                "tag",
                InlineMatcher::Full,
                Count(0)
            ))
            .err(),
        Some(RegistrationError::Duplicate {
            kind: ExtensionKind::InlineMacro,
            name: "tag".into()
        })
    );
    Ok(())
}

/// Bold text in `*...*`, plain and raw text as is, and `?` for anything else.
fn text(content: ContentRef<'_>) -> String {
    content
        .inlines()
        .map(|inline| {
            let kind = inline.kind();
            if let InlineKind::Plain(plain) = kind {
                plain.text().to_owned()
            } else if let InlineKind::Raw(raw) = kind {
                raw.text().to_owned()
            } else if let InlineKind::Formatted(span) = kind
                && span.kind() == FormatKind::Bold
            {
                format!("*{}*", text(span.content()))
            } else {
                String::from("?")
            }
        })
        .collect()
}

fn paragraphs(prepared: &PreparedDocument<'_>) -> Vec<String> {
    prepared
        .document()
        .blocks()
        .filter_map(|block| {
            let BlockKind::Paragraph(paragraph) = block.kind() else {
                return None;
            };
            Some(text(paragraph.content()))
        })
        .collect()
}

fn prepare<'doc>(
    document: acdc_parser::ast::DocumentRef<'doc>,
    registry: &Registry,
    backend: &str,
    options: &Options,
) -> Result<(PreparedDocument<'doc>, Vec<Warning>), acdc_parser::extensions::EditError> {
    let settings = PrepareOptions::new(backend)
        .with_registry(registry)
        .with_attributes(options.document_attributes());
    PreparedDocument::prepare(document, &settings, |_| DisplayLabel::Title)
}

#[test]
fn each_preparation_expands_eligible_calls_with_fresh_instances() -> TestResult {
    let registry = registry()?;
    let source = ":audience: old\n\nπ label:rust[A & B] and tag:[short].\n\n:audience: new\n\n@(other) and \\tag:[escaped].\n\n[subs=-macros]\ntag:[skip]";
    let config = Options::builder()
        .with_extension_registry(registry.clone())
        .build()?;
    let parsed = acdc_parser::parse(source, &config)?;
    assert!(parsed.document().has_inline_macros());
    let options = Options::builder()
        .with_attribute("setting", "first")
        .build()?;
    for backend in ["html", "html5s"] {
        let (prepared, warnings) = prepare(parsed.document(), &registry, backend, &options)?;
        assert_eq!(
            paragraphs(&prepared),
            [
                format!(
                    "π *{backend} first old 1/1 rust A & B* and *{backend} first old 1/2 short short*."
                ),
                format!("*{backend} first new 1/3  other* and tag:[escaped]."),
                "tag:[skip]".to_owned(),
            ]
        );
        let positions: Vec<_> = warnings
            .iter()
            .map(|warning| warning.kind.to_string())
            .collect();
        assert_eq!(positions, ["3 3", "3 25", "7 1"]);
    }
    Ok(())
}

#[test]
fn preparation_can_use_only_the_attributes_at_each_invocation() -> TestResult {
    let registry = registry()?;
    let config = Options::builder()
        .with_extension_registry(registry.clone())
        .build()?;
    let parsed = acdc_parser::parse(
        ":audience: old\n\ntag:[one]\n\n:audience: new\n\ntag:[two]",
        &config,
    )?;
    let options = PrepareOptions::new("html");
    let (unchanged, warnings) =
        PreparedDocument::prepare(parsed.document(), &options, |_| DisplayLabel::Title)?;
    assert!(unchanged.document().has_inline_macros());
    assert_eq!(warnings, []);

    let (expanded, warnings) =
        PreparedDocument::prepare(parsed.document(), &options.with_registry(&registry), |_| {
            DisplayLabel::Title
        })?;
    assert_eq!(
        paragraphs(&expanded),
        ["*html - old 1/1 one one*", "*html - new 2/2 two two*"]
    );
    assert_eq!(warnings.len(), 2);
    assert!(!expanded.document().has_inline_macros());
    assert!(parsed.document().has_inline_macros());
    Ok(())
}

#[test]
fn a_failed_processor_reports_its_location() -> TestResult {
    let registry = registry()?;
    let config = Options::builder()
        .with_extension_registry(registry.clone())
        .build()?;
    let parsed = acdc_parser::parse("ordinary text", &config)?;
    assert!(!parsed.document().has_inline_macros());
    let parsed = acdc_parser::parse("before\n\ntag:[fail]", &config)?;
    let error = prepare(parsed.document(), &registry, "html", &Options::default())
        .err()
        .ok_or("macro should fail")?;
    assert!(
        error.to_string().starts_with("Extension error in tag at "),
        "{error}"
    );
    assert_eq!(
        error
            .location()
            .ok_or("missing location")?
            .location
            .start
            .line,
        3
    );
    let cause = error.source().ok_or("missing processor error")?;
    assert!(cause.is::<io::Error>());
    assert_eq!(cause.to_string(), "processor failed");
    let mut timings = Vec::new();
    let result = PreparedDocument::prepare_timed_into(
        parsed.document(),
        &PrepareOptions::new("html").with_registry(&registry),
        |_| DisplayLabel::Title,
        &mut Vec::new(),
        &mut timings,
    );
    assert!(result.is_err());
    let [failed] = timings.as_slice() else {
        return Err("missing inline timing".into());
    };
    assert_eq!(failed.name, "tag");
    assert_eq!(failed.calls, 1);
    Ok(())
}

#[test]
fn included_calls_warn_at_their_own_file_and_column() -> TestResult {
    let directory = tempfile::tempdir()?;
    let entry = directory.path().join("entry.adoc");
    let chapter = directory.path().join("chapter.adoc");
    std::fs::write(&entry, "= Entry\n\ninclude::chapter.adoc[]")?;
    std::fs::write(&chapter, "π tag:[two]")?;
    let registry = registry()?;
    let options = Options::builder()
        .with_safe_mode(SafeMode::Unsafe)
        .with_extension_registry(registry.clone())
        .build()?;
    let parsed = acdc_parser::parse_file(&entry, &options)?;
    let (_, warnings) = prepare(parsed.document(), &registry, "html", &options)?;
    let origin = warnings
        .first()
        .and_then(Warning::source_location)
        .ok_or("expected a located warning")?;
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
fn calls_read_document_values_before_backend_defaults() -> TestResult {
    let mut builder = Registry::builder();
    builder.register(Extension::inline_macro(
        "flav",
        InlineMatcher::Full,
        Settings,
    ))?;
    let registry = builder.build();
    let source = ":doctype: book\n:flavor: from-doc\n\nflav:{flavor}[{doctype}]";
    let render = |options: Options| -> Result<Vec<String>, Box<dyn std::error::Error>> {
        let config = Options::builder()
            .with_extension_registry(registry.clone())
            .build()?;
        let parsed = acdc_parser::parse(source, &config)?;
        let (prepared, _) = prepare(parsed.document(), &registry, "html", &options)?;
        Ok(paragraphs(&prepared))
    };

    // Backend defaults never hide the value in effect at the invocation.
    let defaults = Options::builder()
        .with_default_attribute("flavor", "backend-default")
        .with_default_attribute("garnish", "backend-default")
        .build()?;
    assert_eq!(
        render(defaults)?,
        ["[from-doc | book | flavor=from-doc doctype=book garnish=backend-default]"]
    );

    // An explicit conversion attribute still overrides the document.
    let explicit = Options::builder()
        .with_attribute("flavor", "caller")
        .build()?;
    assert_eq!(
        render(explicit)?,
        ["[caller | book | flavor=caller doctype=book garnish=-]"]
    );
    Ok(())
}

#[test]
fn sparse_expansion_preserves_order_and_resolves_catalog_copies_once() -> TestResult {
    let registry = registry()?;
    let source = "= Document\n:toc:\n\nBefore.\n\n[#part]\n== Part tag:[title]\n\nSome *ordinary* text.\n\n=== Child\n\nStart.\n\nMiddle tag:[body].\n\nEnd.\n\nA footnote:n[tag:[note]] here.\n\nSee <<part>> and footnote:n[].\n\nLast.";
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder()
            .with_extension_registry(registry.clone())
            .with_compatibility_mode(mode)
            .build()?;
        let parsed = acdc_parser::parse(source, &options)?;
        let before = serde_json::to_value(parsed.document())?;
        for backend in ["html", "markdown"] {
            let (prepared, warnings) = prepare(parsed.document(), &registry, backend, &options)?;
            let doc = prepared.document();
            let title = format!("Part *{backend} - - 1/1 title title*");
            assert_eq!(
                text(
                    doc.toc_entries()
                        .next()
                        .and_then(TocEntryRef::title)
                        .ok_or("toc")?
                ),
                title
            );
            assert_eq!(
                text(
                    doc.references()
                        .get("part")
                        .and_then(ReferenceTargetRef::title)
                        .ok_or("reference")?
                ),
                title
            );
            let BlockKind::Section(part) = doc.blocks().nth(1).ok_or("part")?.kind() else {
                return Err("part kind".into());
            };
            assert_eq!(text(part.title().ok_or("title")?), title);
            let BlockKind::Section(child) = part.blocks().nth(1).ok_or("child")?.kind() else {
                return Err("child kind".into());
            };
            let paragraphs: Vec<_> = child
                .blocks()
                .filter_map(|block| {
                    if let BlockKind::Paragraph(p) = block.kind() {
                        Some(text(p.content()))
                    } else {
                        None
                    }
                })
                .collect();
            assert_eq!(paragraphs.len(), 6);
            assert_eq!(
                paragraphs.get(..3).ok_or("paragraphs")?,
                [
                    "Start.",
                    &format!("Middle *{backend} - - 2/2 body body*."),
                    "End."
                ]
            );
            assert_eq!(paragraphs.last().ok_or("last")?, "Last.");
            assert_eq!(
                text(doc.footnotes().next().ok_or("note")?.content()),
                format!("*{backend} - - 3/3 note note*")
            );
            assert_eq!(
                warnings
                    .iter()
                    .map(|w| w.kind.to_string())
                    .collect::<Vec<_>>(),
                ["7 9", "15 8", "19 14"]
            );
            let json = serde_json::to_string(&doc)?;
            for value in ["Before.", "Start.", "body body", "End.", "Last."] {
                assert!(json.contains(value), "{value}");
            }
            #[cfg(feature = "asg")]
            {
                use acdc_parser::asg::{Profile, export_document_with_profile};
                // Only the acdc profile supports a footnote catalog.
                let exported = export_document_with_profile(doc, Profile::Acdc)?.to_string();
                assert!(exported.contains("note note") && exported.contains("Last."));
            }
        }
        assert_eq!(serde_json::to_value(parsed.document())?, before);
    }
    Ok(())
}

#[test]
#[cfg(feature = "asg")]
fn sparse_preparation_exports_both_profiles() -> TestResult {
    use acdc_parser::asg::{Profile, export_document_with_profile};
    let registry = registry()?;
    let options = Options::builder()
        .with_extension_registry(registry.clone())
        .build()?;
    let parsed = acdc_parser::parse("== Section\n\nBefore.\n\ntag:[middle]\n\nAfter.", &options)?;
    let (prepared, _) = prepare(parsed.document(), &registry, "html", &options)?;
    for profile in [Profile::Upstream, Profile::Acdc] {
        let exported = export_document_with_profile(prepared.document(), profile)?.to_string();
        let before = exported.find("Before.").ok_or("before")?;
        let middle = exported.find("middle middle").ok_or("expansion")?;
        let after = exported.find("After.").ok_or("after")?;
        assert!(before < middle && middle < after);
    }
    Ok(())
}

#[test]
fn preparing_displays_before_macros_keeps_the_same_resolved_document() -> TestResult {
    use acdc_parser::extensions::{BlockBuilder, BlockContext, DisplayIntent, DocumentEditor};

    let mut builder = Registry::builder();
    builder.register(Extension::inline_macro(
        "tag",
        InlineMatcher::Short,
        Count(0),
    ))?;
    builder.register(Extension::tree_processor(
        "titles",
        |editor: &mut DocumentEditor<'_>| -> Result<(), ProcessorError> {
            let image = editor
                .query()
                .select(BlockContext::Image)
                .next()
                .ok_or("image")?
                .target()
                .clone();
            let title = editor.capture(&image)?.display(DisplayIntent::Title);
            editor.insert_before(&image, BlockBuilder::paragraph_inlines([title]))?;
            Ok(())
        },
    ))?;
    let registry = builder.build();
    let options = Options::builder()
        .with_extension_registry(registry.clone())
        .build()?;
    let parsed = acdc_parser::parse(
        "Before.\n\n.Picture tag:[title]\n[#figure]\nimage::a.svg[]\n\nMiddle.\n\ntag:[body]\n\nAfter.",
        &options,
    )?;
    let doc = parsed.document();
    assert!(doc.has_deferred_displays() && doc.has_inline_macros());
    let titles = PreparedDocument::new(doc, |_| DisplayLabel::Title)?;
    assert!(!titles.document().has_deferred_displays());
    assert!(titles.document().has_inline_macros());

    let (staged, warnings) = prepare(titles.document(), &registry, "html", &options)?;
    let (together, all_warnings) = prepare(doc, &registry, "html", &options)?;
    assert_eq!(warnings.len(), 2);
    assert_eq!(all_warnings.len(), 2);
    assert!(!staged.document().has_inline_macros());
    assert_eq!(
        serde_json::to_value(staged.document())?,
        serde_json::to_value(together.document())?
    );
    Ok(())
}
