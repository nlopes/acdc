use std::{error::Error as _, io};

use acdc_parser::{
    CompatibilityMode, ErrorKind, FormatKind, Options, ParseResult,
    ast::{
        BlockKind, CaptionRef, ElementIdRef, FootnoteDefinitionRef, InlineKind, ReferenceTargetRef,
    },
    extensions::{
        BlockBuilder, BlockContext, BlockMacroOutput, BlockMacroProcessor, DocumentEditor,
        Extension, ExtensionKind, MacroExecutionContext, MacroInvocation, ProcessorError, Registry,
        TitleSource, TreeProcessor,
    },
};

use super::{ObserveLogo, TestResult};

#[test]
fn processor_errors_keep_their_source_and_invocation_location() -> TestResult {
    let mut builder = Registry::builder();
    builder.register(Extension::block_macro(
        "read",
        |_: &MacroInvocation<'_>, context: &mut MacroExecutionContext| {
            let (_, text) = context.read_local_target()?;
            Ok(BlockMacroOutput::paragraph(text))
        },
    ))?;
    builder.register(Extension::tree_processor(
        "check",
        |_: &mut DocumentEditor<'_>| Err(io::Error::other("tree failure").into()),
    ))?;
    let registry = builder.build();
    let options = Options::builder()
        .with_safe_mode(acdc_parser::SafeMode::Secure)
        .build()?;
    for (input, line, message) in [
        (
            "Intro.\n\nread::example.txt[]",
            Some(3),
            "require unsafe mode",
        ),
        ("Intro.", None, "tree failure"),
    ] {
        let Err(error) = registry.start_session(input, &options) else {
            return Err("processor should fail".into());
        };
        assert_eq!(error.kind(), ErrorKind::Extension);
        assert_eq!(
            error.location().map(|origin| origin.location.start.line),
            line
        );
        let cause = error
            .source()
            .and_then(|source| source.downcast_ref::<io::Error>())
            .ok_or("missing I/O error")?;
        assert!(cause.to_string().contains(message), "{error}");
    }
    Ok(())
}

#[derive(Clone)]
struct Defer;
impl BlockMacroProcessor for Defer {
    fn process(
        &mut self,
        _: &MacroInvocation<'_>,
        _: &mut MacroExecutionContext,
    ) -> Result<BlockMacroOutput, ProcessorError> {
        Ok(BlockMacroOutput::Deferred)
    }
}

#[derive(Clone)]
struct ResolveOwn(&'static str);

impl TreeProcessor for ResolveOwn {
    fn process(&mut self, editor: &mut DocumentEditor<'_>) -> Result<(), ProcessorError> {
        let own: Vec<_> = editor
            .deferred_blocks()
            .map(|request| {
                assert_eq!(request.invocation.name, self.0);
                (
                    request.target().clone(),
                    request.invocation.target.to_string(),
                )
            })
            .collect();
        assert_eq!(
            own.iter()
                .map(|(_, value)| value.as_str())
                .collect::<Vec<_>>(),
            ["one", "two"]
        );
        let others: Vec<_> = editor
            .query()
            .select(BlockContext::Extension)
            .map(|view| view.target().clone())
            .filter(|target| own.iter().all(|(owned, _)| owned != target))
            .collect();
        for target in others {
            assert!(
                editor
                    .replace_placeholder(&target, BlockBuilder::literal("wrong"))
                    .is_err()
            );
            assert!(
                editor
                    .replace_block(&target, BlockBuilder::literal("wrong"))
                    .is_err()
            );
            assert!(editor.discard_placeholder(&target).is_err());
        }
        for (target, value) in own {
            editor.replace_placeholder(&target, BlockBuilder::paragraph(value))?;
        }
        Ok(())
    }
}

#[test]
fn deferred_handlers_only_resolve_their_own_interleaved_requests() -> TestResult {
    for order in [["alpha", "beta"], ["beta", "alpha"]] {
        let mut builder = Registry::builder();
        builder.register(Extension::tree_processor("alpha", RemoveFirst))?;
        for name in order {
            let mut package = Registry::builder();
            package.register(Extension::block_macro(name, Defer))?;
            package.register(Extension::deferred_processor(name, ResolveOwn(name)))?;
            builder.extend(&package.build())?;
        }
        let parsed = builder
            .build()
            .start_session(
                "alpha::one[]\n\nbeta::one[]\n\nalpha::two[]\n\nbeta::two[]\n\n[#gone]\n== Removed\n\nalpha::cancel[]\n\nbeta::cancel[]",
                &Options::default(),
            )?
            .finish()?;
        assert_eq!(parsed.document().blocks().count(), 4);
    }
    Ok(())
}

#[test]
fn a_deferred_processor_requires_one_registered_macro() -> TestResult {
    use acdc_parser::extensions::RegistrationError;

    let mut builder = Registry::builder();
    let resolve = Extension::deferred_processor("alpha", ResolveOwn("alpha"));
    assert!(matches!(
        builder.register(resolve.clone()),
        Err(RegistrationError::UnknownName(name)) if name == "alpha"
    ));
    builder.register(Extension::block_macro("alpha", Defer))?;
    builder.register(resolve.clone())?;
    assert!(matches!(
        builder.register(resolve),
        Err(RegistrationError::Duplicate { kind: ExtensionKind::DeferredProcessor, name }) if name == "alpha"
    ));
    Ok(())
}

#[derive(Clone)]
struct Fill;
impl TreeProcessor for Fill {
    fn process(&mut self, editor: &mut DocumentEditor<'_>) -> Result<(), ProcessorError> {
        let targets: Vec<_> = editor
            .deferred_blocks()
            .map(|request| request.target().clone())
            .collect();
        for target in targets {
            assert!(matches!(
                editor.query().get(&target).map(|view| view.block().kind()),
                Some(BlockKind::Extension(_))
            ));
            editor.replace_placeholder(
                &target,
                BlockBuilder::unordered_list(["*literal* <&>", "{counter:x}"]),
            )?;
            assert!(matches!(
                editor.query().get(&target).map(|view| view.block().kind()),
                Some(BlockKind::UnorderedList(_))
            ));
        }
        Ok(())
    }
}

#[test]
fn extensions_finish_checks_pending_requests_and_returns_normal_parse_result() -> TestResult {
    fn require_send(_: impl Send) {}
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        let mut builder = Registry::builder();
        builder.register(Extension::block_macro("request", Defer))?;
        let registry = builder.build();
        let pending = registry.start_session("request::[]", &options)?;
        assert_eq!(pending.deferred_blocks().len(), 1);
        let options = options
            .into_builder()
            .with_extension_registry(registry)
            .build()?;
        let automatic = acdc_parser::parse("request::[]", &options)
            .err()
            .ok_or("expected unresolved request")?;
        let error = pending
            .finish()
            .err()
            .ok_or("expected unresolved request")?;
        assert_eq!(automatic.kind(), error.kind());
        assert_eq!(automatic.location(), error.location());
        assert_eq!(error.kind(), ErrorKind::Extension);
        assert_eq!(
            error.location().map(|source| source.location.start.line),
            Some(1)
        );

        let mut builder = Registry::builder();
        builder.register(Extension::block_macro("request", Defer))?;
        builder.register(Extension::deferred_processor("request", Fill))?;
        let options = options
            .into_builder()
            .with_extension_registry(builder.build())
            .build()?;
        let parsed: ParseResult = acdc_parser::parse(".A *title*\n[#list]\nrequest::[]", &options)?;
        let block = parsed.document().blocks().next().ok_or("list")?;
        assert_eq!(
            block.metadata().id().map(ElementIdRef::as_str),
            Some("list")
        );
        assert!(block.metadata().title().is_some_and(|title| {
            title
                .inlines()
                .any(|inline| matches!(inline.kind(), InlineKind::Formatted(span) if span.kind() == FormatKind::Bold))
        }));
        let BlockKind::UnorderedList(list) = block.kind() else {
            return Err("list kind".into());
        };
        let texts: Vec<_> = list
            .items()
            .filter_map(|item| {
                item.principal().inlines().find_map(|inline| {
                    if let InlineKind::Plain(text) = inline.kind() {
                        Some(text.text())
                    } else {
                        None
                    }
                })
            })
            .collect();
        assert_eq!(texts, ["*literal* <&>", "{counter:x}"]);
        require_send(parsed);
    }
    Ok(())
}

#[test]
fn extensions_typed_queries_preserve_prepared_reference_labels() -> TestResult {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        let mut result = Registry::default().start_session(":label: Early\n\n.A *formatted* title\n[reftext='{label} *label*']\nimage::one.svg[]\n\n:label: Late", &options)?;
        let target = result
            .query()
            .select(BlockContext::Image)
            .next()
            .ok_or("image")?
            .target()
            .clone();
        let id = result.ensure_id(&target)?.to_owned();
        let query = result.query();
        let image = query.get(&target).ok_or("target")?;
        assert!(matches!(image.block().kind(), BlockKind::Image(_)));
        assert!(image.metadata().title().is_some_and(|title| {
            title
                .inlines()
                .any(|inline| matches!(inline.kind(), InlineKind::Formatted(span) if span.kind() == FormatKind::Bold))
        }));
        assert!(!image.metadata().attributes().is_empty());
        let parsed = result.finish()?;
        let label = parsed
            .document()
            .references()
            .get(&id)
            .ok_or("reference")?
            .xreflabel()
            .ok_or("label")?;
        assert!(
            label
                .inlines()
                .any(|inline| matches!(inline.kind(), InlineKind::Formatted(span) if span.kind() == FormatKind::Bold))
        );
        assert_eq!(parsed.warnings(), []);
    }
    Ok(())
}

#[derive(Clone)]
struct RemoveFirst;
impl TreeProcessor for RemoveFirst {
    fn process(&mut self, editor: &mut DocumentEditor<'_>) -> Result<(), ProcessorError> {
        let target = editor
            .query()
            .select(BlockContext::Section)
            .find(|view| view.output_id() == Some("gone"))
            .map(|view| view.target().clone());
        if let Some(target) = target {
            editor.remove_section(&target)?;
        }
        Ok(())
    }
}

#[test]
fn removing_a_section_clears_only_its_duplicate_ids() -> TestResult {
    let source = "[discrete]\n== Heading\n\n[#_heading]\nKept.\n\n[#gone]\n== Removed\n\n[#_heading]\nRemoved too.";
    let mut builder = Registry::builder();
    builder.register(Extension::tree_processor("remove", RemoveFirst))?;
    let registry = builder.build();
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        let original = acdc_parser::parse(source, &options)?;
        let [kept, removed] = original.warnings() else {
            return Err("expected two duplicate ID warnings".into());
        };
        for warning in [kept, removed] {
            assert!(
                matches!(&warning.kind, acdc_parser::WarningKind::DuplicateId { id, .. } if id == "_heading")
            );
        }
        let result = registry.start_session(source, &options)?;
        assert_eq!(result.warnings(), std::slice::from_ref(kept));
    }
    Ok(())
}

#[test]
fn extensions_removal_preserves_cell_footnote_owners_and_prepared_numbers() -> TestResult {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        let mut builder = Registry::builder();
        builder.register(Extension::tree_processor("remove", RemoveFirst))?;
        let source = "= Notes\n:sectnums:\n\n[#gone]\n== Removed\n\nfootnote:same[Outer definition <<gone>> [[inside]]]\n\n[#keep]\n== Kept\n\nfootnote:same[] and <<inside>>.\n\n[cols=a]\n|===\n|Cell footnote:same[Cell definition]\n|===\n";
        assert!(
            acdc_parser::parse(source, &options)?
                .document()
                .references()
                .get("inside")
                .is_some()
        );
        let parsed = builder.build().start_session(source, &options)?.finish()?;
        assert!(parsed.warnings().iter().any(|warning| matches!(
            &warning.kind,
            acdc_parser::WarningKind::UnresolvedReference { target } if target == "gone"
        )));
        let document = parsed.document();
        assert_eq!(document.footnotes().count(), 1);
        assert!(document.references().get("inside").is_some());
        assert_eq!(
            document
                .references()
                .get("keep")
                .and_then(ReferenceTargetRef::section_number),
            Some("2")
        );
        let section = document
            .blocks()
            .find_map(|block| {
                if let BlockKind::Section(section) = block.kind() {
                    Some(section)
                } else {
                    None
                }
            })
            .ok_or("kept section")?;
        assert_eq!(section.number(), Some("2"));
        let table = section
            .blocks()
            .find_map(|block| {
                if let BlockKind::DelimitedTable(table) = block.kind() {
                    Some(table)
                } else {
                    None
                }
            })
            .ok_or("table")?;
        let cell = table
            .rows()
            .next()
            .and_then(|row| row.cells().next())
            .ok_or("cell")?;
        assert_eq!(cell.footnotes().count(), 1);
        assert_ne!(
            cell.footnotes().next().map(FootnoteDefinitionRef::number),
            document
                .footnotes()
                .next()
                .map(FootnoteDefinitionRef::number)
        );
    }
    Ok(())
}

#[test]
fn extensions_preserve_main_recovery_and_header_semantics() -> TestResult {
    let marker = ".".repeat(256);
    let sources = [
        ":toc:\n\n= Title\n\nBody.".to_owned(),
        "Before.\n\n|===\n|Cell\n|====\n\nLater cell.\n|===\n\nAfter.".to_owned(),
        "Before.\n\n|===\n|Cell\n|====\n\nLater cell.".to_owned(),
        "Before.\n\n[cols=4294967296a]\n|===\n|Cell\n|===\n\nAfter.".to_owned(),
        format!("Before.\n\n.Kept title\n[id=overflow]\n{marker} Literal item.\n\nAfter."),
        "Before.\n\nifeval::[1 = 1]\nHidden.\nendif::[]\n\nAfter.".to_owned(),
    ];
    let mut builder = Registry::builder();
    builder.register(Extension::block_macro("unused", Defer))?;
    let registry = builder.build();
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        for source in &sources {
            // Force the registered-name reader path without executing a callback.
            let source = format!("{source}\n\n\\unused::[]");
            let native = acdc_parser::parse(&source, &options)?;
            let extended = registry.start_session(&source, &options)?.finish()?;
            assert_eq!(
                serde_json::to_value(extended.document())?,
                serde_json::to_value(native.document())?,
                "{mode:?}: {source}"
            );
            assert_eq!(extended.warnings(), native.warnings(), "{mode:?}: {source}");
        }
    }
    Ok(())
}

#[test]
fn extensions_preserve_scoped_include_assignments_and_origins() -> TestResult {
    let directory = tempfile::tempdir()?;
    std::fs::write(
        directory.path().join("outer.adoc"),
        "== Outer\n\ninclude::inner.adoc[leveloffset=+1]\n\nOuter after.",
    )?;
    std::fs::write(
        directory.path().join("inner.adoc"),
        "== Inner\n\nInner body.",
    )?;
    let source = "= Title\n:leveloffset: +1\n\ninclude::outer.adoc[leveloffset=+1]\n\n== After\n\nFinal body.";
    let mut builder = Registry::builder();
    builder.register(Extension::block_macro("unused", Defer))?;
    let registry = builder.build();
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder()
            .with_base_dir(directory.path())
            .with_safe_mode(acdc_parser::SafeMode::Unsafe)
            .with_compatibility_mode(mode)
            .build()?;
        let native = acdc_parser::parse(source, &options)?;
        let extended = registry.start_session(source, &options)?.finish()?;
        assert_eq!(
            serde_json::to_value(extended.document())?,
            serde_json::to_value(native.document())?,
            "{mode:?}"
        );
        assert_eq!(extended.warnings(), native.warnings(), "{mode:?}");
    }
    Ok(())
}

#[test]
fn committed_macro_returns_an_ordinary_image_at_its_include_location() -> TestResult {
    let directory = tempfile::tempdir()?;
    let included = directory.path().join("branding.adoc");
    std::fs::write(&included, ".The *logo*\n[#brand.wide]\nlogo::acme[]\n")?;
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder()
            .with_compatibility_mode(mode)
            .with_safe_mode(acdc_parser::SafeMode::Safe)
            .with_base_dir(directory.path())
            .build()?;
        for observe in [false, true] {
            let mut registry = Registry::builder();
            registry.register(Extension::block_macro_with_factory("logo", || {
                let mut called = false;
                move |call: &MacroInvocation<'_>, _: &mut MacroExecutionContext| {
                    assert!(!std::mem::replace(&mut called, true));
                    assert_eq!(call.target, "acme");
                    Ok(BlockBuilder::image(format!("{}.svg", call.target)).into())
                }
            }))?;
            if observe {
                registry.register(Extension::tree_processor("observe", ObserveLogo))?;
            }
            let result = registry
                .build()
                .start_session("Intro.\n\ninclude::branding.adoc[]", &options)?;
            assert!(result.deferred_blocks().is_empty());
            let logo = result
                .query()
                .select(BlockContext::Image)
                .next()
                .ok_or("missing image")?;
            assert_eq!(logo.output_id(), Some("brand"));
            assert_eq!(
                logo.source_location().file.as_deref(),
                Some(included.as_path())
            );
            // A block span starts at its first attached metadata line.
            assert_eq!(logo.source_location().location.start.line, 1);
            assert_eq!(logo.source_location().location.end.line, 3);
            assert_eq!(
                logo.title_source().map(TitleSource::raw_source),
                Some("The *logo*")
            );
            assert!(logo.metadata().title().is_some_and(|title| {
                title
                    .inlines()
                    .any(|inline| matches!(inline.kind(), InlineKind::Formatted(span) if span.kind() == FormatKind::Bold))
            }));
            let BlockKind::Image(image) = logo.block().kind() else {
                return Err("missing image".into());
            };
            assert!(image.metadata().roles().contains("wide"));
            assert_eq!(image.source().to_string(), "acme.svg");
            assert!(
                matches!(logo.metadata().caption(), Some(CaptionRef::Numbered { number: Some(n), .. }) if n.get() == 1)
            );
            let parsed = result.finish()?;
            assert_eq!(parsed.warnings(), []);
        }
    }
    Ok(())
}

#[test]
fn committed_macro_interprets_builder_attributes_at_the_invocation() -> TestResult {
    let mut registry = Registry::builder();
    registry.register(Extension::block_macro(
        "logo",
        |_: &MacroInvocation<'_>, _: &mut MacroExecutionContext| {
            Ok(BlockBuilder::image("brand.svg")
                .with_attributes("alt={label},width=120")
                .into())
        },
    ))?;
    let registry = registry.build();
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        let result = registry.start_session(
            ":label: Early\n\n[#brand.wide]\nlogo::acme[]\n\n:label: Late",
            &options,
        )?;
        let logo = result
            .query()
            .select(BlockContext::Image)
            .next()
            .ok_or("missing image")?;
        let BlockKind::Image(image) = logo.block().kind() else {
            return Err("missing image".into());
        };
        assert!(image.metadata().roles().contains("wide"));
        assert_eq!(logo.output_id(), Some("brand"));
        let alt = image
            .alt()
            .and_then(|alt| alt.inlines().next())
            .ok_or("missing alt")?;
        assert!(
            matches!(alt.kind(), InlineKind::Plain(plain) if plain.text() == "Early")
                || matches!(alt.kind(), InlineKind::Raw(raw) if raw.text() == "Early")
        );
        assert_eq!(alt.location().start().line(), 3);
        assert_eq!(alt.location().end().line(), 4);
    }
    Ok(())
}

#[test]
fn invalid_direct_macro_output_reports_the_included_invocation() -> TestResult {
    let directory = tempfile::tempdir()?;
    let included = directory.path().join("branding.adoc");
    std::fs::write(&included, "First.\n\nlogo::acme[]")?;
    let options = Options::builder()
        .with_safe_mode(acdc_parser::SafeMode::Safe)
        .with_base_dir(directory.path())
        .build()?;
    for invalid in [
        BlockBuilder::image("http://[invalid"),
        BlockBuilder::paragraph("text").with_id(""),
        BlockBuilder::literal("text").with_attributes("role=one\nrole=two"),
    ] {
        let mut registry = Registry::builder();
        registry.register(Extension::block_macro(
            "logo",
            move |_: &MacroInvocation<'_>, _: &mut MacroExecutionContext| {
                Ok(invalid.clone().into())
            },
        ))?;
        let error = registry
            .build()
            .start_session("include::branding.adoc[]", &options)
            .err()
            .ok_or("expected invalid builder to fail")?;
        assert_eq!(error.kind(), ErrorKind::Extension);
        let origin = error.location().ok_or("missing builder error location")?;
        assert_eq!(origin.file.as_deref(), Some(included.as_path()));
        assert_eq!(origin.location.start.line, 3);
    }
    Ok(())
}
