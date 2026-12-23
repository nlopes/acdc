use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

use acdc_parser::{
    CompatibilityMode, ErrorKind, FormatKind, Options, SafeMode, WarningKind,
    ast::{AttributeValueRef, BlockKind, BlockRef, InlineKind, InlineRef},
    extensions::{
        BlockBuilder, BlockContext, BlockStyle, BlockStyleOutput, DocumentEditor, Extension,
        MAX_STYLE_NESTING, MacroExecutionContext, MacroInvocation, ProcessorError, RawBlockContext,
        RawBlockInput, Registry, TreeProcessor,
    },
};

use super::TestResult;

#[test]
fn same_style_reenters_after_return_and_child_macros_keep_their_source() -> TestResult {
    let directory = tempfile::tempdir()?;
    let snippet = directory.path().join("panel.adoc");
    std::fs::write(
        &snippet,
        ".Outer\n[panel#outer.wide]\n-----\n[panel#inner]\n----\nlogo::acme[]\n----\n-----",
    )?;
    for mode in [CompatibilityMode::Draft, CompatibilityMode::Asciidoctor] {
        let events = Arc::new(Mutex::new(Vec::new()));
        let mut registry = Registry::builder();
        let style_events = Arc::clone(&events);
        registry.register(Extension::compound_block_with_factory(
            "panel",
            [RawBlockContext::Listing],
            move || {
                let events = Arc::clone(&style_events);
                let mut count = 0;
                move |_: RawBlockInput<'_>| {
                    count += 1;
                    events
                        .lock()
                        .map_err(|e| e.to_string())?
                        .push(format!("panel {count}"));
                    Ok(BlockStyleOutput::ParseChildren)
                }
            },
        ))?;
        let macro_events = Arc::clone(&events);
        registry.register(Extension::block_macro(
            "logo",
            move |call: &MacroInvocation<'_>, ctx: &mut MacroExecutionContext| {
                macro_events
                    .lock()
                    .map_err(|e| e.to_string())?
                    .push(call.target.to_string());
                assert_eq!(call.location.location.start.line, 6);
                ctx.set_attribute("seen", "yes");
                Ok(BlockBuilder::image("acme.svg").into())
            },
        ))?;
        let options = Options::builder()
            .with_compatibility_mode(mode)
            .with_base_dir(directory.path())
            .with_safe_mode(SafeMode::Safe)
            .build()?;
        let parsed = registry
            .build()
            .start_session(
                "include::panel.adoc[]\n\nifdef::seen[]\nAfter.\nendif::[]",
                &options,
            )?
            .finish()?;
        assert_eq!(
            *events.lock().map_err(|e| e.to_string())?,
            ["panel 1", "panel 2", "acme"]
        );
        let mut top = parsed.document().blocks();
        let Some(BlockKind::DelimitedOpen(outer)) = top.next().map(BlockRef::kind) else {
            return Err("missing outer open block".into());
        };
        assert_eq!(outer.metadata().id().ok_or("outer ID")?.as_str(), "outer");
        assert!(outer.metadata().roles().contains("wide"));
        assert!(outer.metadata().title().is_some());
        let Some(BlockKind::DelimitedOpen(inner)) = outer.blocks().next().map(BlockRef::kind)
        else {
            return Err("missing inner open block".into());
        };
        assert_eq!(inner.metadata().id().ok_or("inner ID")?.as_str(), "inner");
        let mut children = inner.blocks().map(BlockRef::kind);
        assert!(matches!(
            children.next(),
            Some(BlockKind::DocumentAttribute(_))
        ));
        let Some(BlockKind::Image(image)) = children.next() else {
            return Err("missing nested logo".into());
        };
        assert_eq!(image.source().to_string(), "acme.svg");
        assert_eq!(
            parsed.resolve_location(image.location()).file.as_deref(),
            Some(snippet.as_path())
        );
        assert_eq!(
            top.any(|block| matches!(block.kind(), BlockKind::Paragraph(_))),
            mode == CompatibilityMode::Asciidoctor
        );
        assert_eq!(parsed.warnings(), []);
    }
    Ok(())
}

#[derive(Clone)]
struct RewriteParagraph;

impl TreeProcessor for RewriteParagraph {
    fn process(&mut self, editor: &mut DocumentEditor<'_>) -> Result<(), ProcessorError> {
        let targets: Vec<_> = editor
            .query()
            .select(BlockContext::Paragraph)
            .map(|view| view.target().clone())
            .collect();
        assert_eq!(targets.len(), 1);
        for target in targets {
            editor.replace_source(&target, "*{label}*")?;
        }
        Ok(())
    }
}

#[test]
fn tree_edit_of_compound_child_uses_local_attributes_and_clears_stale_warning() -> TestResult {
    let source = "= Document\n:label: Header\n\n:label: Early\n\n[panel]\n----\n<<missing>>\n----\n\n:label: Late";
    let calls = Arc::new(AtomicUsize::new(0));
    let panel_calls = Arc::clone(&calls);
    let mut builder = Registry::builder();
    builder.register(Extension::compound_block(
        "panel",
        [RawBlockContext::Listing],
        move |_: RawBlockInput<'_>| {
            panel_calls.fetch_add(1, Ordering::Relaxed);
            Ok(BlockStyleOutput::ParseChildren)
        },
    ))?;
    let panel = builder.build();
    let mut builder = Registry::builder();
    builder.extend(&panel)?;
    builder.register(Extension::tree_processor("rewrite", RewriteParagraph))?;
    let with_edit = builder.build();

    for mode in [CompatibilityMode::Draft, CompatibilityMode::Asciidoctor] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        let original = panel.start_session(source, &options)?.finish()?;
        assert_eq!(calls.swap(0, Ordering::Relaxed), 1);
        assert!(original.warnings().iter().any(|warning| matches!(
            &warning.kind, WarningKind::UnresolvedReference { target } if target == "missing"
        )));

        let edited = with_edit.start_session(source, &options)?.finish()?;
        assert_eq!(calls.swap(0, Ordering::Relaxed), 1);
        assert_eq!(edited.warnings(), []);
        let open = edited
            .document()
            .blocks()
            .find_map(|block| {
                if let BlockKind::DelimitedOpen(open) = block.kind() {
                    Some(open)
                } else {
                    None
                }
            })
            .ok_or("missing panel")?;
        let Some(BlockKind::Paragraph(paragraph)) = open.blocks().next().map(BlockRef::kind) else {
            return Err("missing panel paragraph".into());
        };
        assert_eq!(paragraph.source_text(), Some("*{label}*"));
        let mut inlines = paragraph.content().inlines().map(InlineRef::kind);
        let Some(InlineKind::Formatted(bold)) = inlines.next() else {
            return Err("expected bold replacement".into());
        };
        assert_eq!(bold.kind(), FormatKind::Bold);
        assert_eq!(inlines.len(), 0);
        let mut content = bold.content().inlines().map(InlineRef::kind);
        assert!(matches!(content.next(), Some(InlineKind::Plain(text)) if text.text() == "Early"));
        assert_eq!(content.len(), 0);
    }
    Ok(())
}

fn nested(depth: usize) -> String {
    let mut body = "Text.".to_owned();
    for level in 0..depth {
        let delimiter = ".".repeat(4 + level);
        body = format!("[panel]\n{delimiter}\n{body}\n{delimiter}");
    }
    body
}

#[test]
fn nesting_limit_is_per_active_child_parse_and_errors_at_the_included_invocation() -> TestResult {
    let mut builder = Registry::builder();
    builder.register(Extension::compound_block(
        "panel",
        [RawBlockContext::Literal],
        |_: RawBlockInput<'_>| Ok(BlockStyleOutput::ParseChildren),
    ))?;
    let registry = builder.build();
    let allowed = nested(MAX_STYLE_NESTING);
    let parsed = registry
        .start_session(&format!("{allowed}\n\n{allowed}"), &Options::default())?
        .finish()?;
    assert_eq!(parsed.document().blocks().count(), 2);
    let directory = tempfile::tempdir()?;
    let file = directory.path().join("nested.adoc");
    let options = Options::builder()
        .with_base_dir(directory.path())
        .with_safe_mode(SafeMode::Safe)
        .build()?;
    let excessive = nested(MAX_STYLE_NESTING + 1);
    for prefix in ["", "* Item\n+\n"] {
        std::fs::write(&file, format!("{prefix}{excessive}"))?;
        let Err(error) = registry.start_session("include::nested.adoc[]", &options) else {
            return Err("expected a located depth error".into());
        };
        assert_eq!(error.kind(), ErrorKind::Extension);
        let origin = error.location().ok_or("missing depth error location")?;
        assert!(error.to_string().contains("nesting limit"));
        assert_eq!(origin.file.as_deref(), Some(file.as_path()));
        assert_eq!(
            origin.location.start.line as usize,
            prefix.lines().count() + MAX_STYLE_NESTING * 2 + 1
        );
    }
    Ok(())
}

#[test]
fn only_requested_bodies_execute_children() -> TestResult {
    let mut builder = Registry::builder();
    builder.register(
        BlockStyle::compound(
            "panel",
            [RawBlockContext::Listing],
            |input: RawBlockInput<'_>| {
                let action = input
                    .attributes()
                    .get("action")
                    .and_then(AttributeValueRef::as_str);
                Ok(match action {
                    Some("replace") => {
                        BlockStyleOutput::Block(BlockBuilder::paragraph("Replacement"))
                    }
                    Some("drop") => BlockStyleOutput::None,
                    Some(_) | None => BlockStyleOutput::ParseChildren,
                })
            },
        )
        .with_positional_attributes(["action"]),
    )?;
    builder.register(Extension::block_macro(
        "fail",
        |_: &MacroInvocation<'_>, _: &mut MacroExecutionContext| Err("child ran".into()),
    ))?;
    let registry = builder.build();
    let parsed = registry.start_session("[panel,drop]\n----\nfail::[]\n----\n\n[panel,replace]\n----\nfail::[]\n----\n\n[panel]\n----\n----", &Options::default())?.finish()?;
    let kinds: Vec<_> = parsed.document().blocks().map(BlockRef::kind).collect();
    assert!(
        matches!(kinds.as_slice(), [BlockKind::Paragraph(_), BlockKind::DelimitedOpen(empty)] if empty.blocks().count() == 0)
    );
    let error = registry
        .start_session("[panel]\n----\nfail::[]\n----", &Options::default())
        .err()
        .ok_or("processor should fail")?;
    assert_eq!(error.kind(), ErrorKind::Extension);
    let origin = error.location().ok_or("missing processor location")?;
    assert_eq!(origin.location.start.line, 3);
    assert_eq!(error.to_string(), format!("Extension error at {origin}"));
    assert_eq!(
        std::error::Error::source(&error).map(ToString::to_string),
        Some("child ran".into())
    );
    Ok(())
}
