#![allow(clippy::expect_used)]

use acdc_parser::{
    CaptionKind, ElementAttributes,
    ast::BlockKind,
    extensions::{
        BlockBuilder, BlockMacro, BlockMacroOutput, BlockMacroProcessor, DocumentEditor, Extension,
        MacroInvocation, ProcessorError, Registry, TreeProcessor,
    },
};

#[derive(Clone, Default)]
struct Record {
    calls: usize,
}

impl BlockMacroProcessor for Record {
    fn process(
        &mut self,
        invocation: &MacroInvocation<'_>,
        _: &mut acdc_parser::extensions::MacroExecutionContext,
    ) -> Result<BlockMacroOutput, ProcessorError> {
        self.calls += 1;
        let text = serde_json::json!({
            "call": self.calls,
            "target": invocation.target,
            "positional": invocation.positional,
            "attributes": invocation.attributes,
            "mode": invocation.document_attributes.get("mode").and_then(acdc_parser::DocumentAttributeValue::as_str),
        });
        Ok(BlockMacroOutput::Paragraph(text.to_string()))
    }
}

#[derive(Clone)]
pub(super) struct Defer;

impl BlockMacroProcessor for Defer {
    fn process(
        &mut self,
        _: &MacroInvocation<'_>,
        _: &mut acdc_parser::extensions::MacroExecutionContext,
    ) -> Result<BlockMacroOutput, ProcessorError> {
        Ok(BlockMacroOutput::Deferred)
    }
}

pub(super) fn registry() -> Registry {
    let mut defaults = ElementAttributes::default();
    defaults.set("first".into(), "fallback".into());
    let mut builder = Registry::builder();
    builder
        .register(
            BlockMacro::new("record", Record::default())
                .with_positional_attributes(["first", "second", "third"])
                .with_defaults(defaults),
        )
        .expect("valid fixture macro");
    builder
        .register(Extension::block_macro("defer", Defer))
        .expect("valid fixture macro");
    builder
        .register(BlockMacro::new("configure", configure).with_positional_attributes(["value"]))
        .expect("valid fixture macro");
    builder
        .register(Extension::block_macro("query", Defer))
        .expect("valid query fixture macro");
    builder
        .register(Extension::block_macro("fixture-build", Defer))
        .expect("valid construction fixture macro");
    builder
        .register(Extension::deferred_processor("fixture-build", Construct))
        .expect("valid construction fixture processor");
    builder
        .register(Extension::deferred_processor("query", Query))
        .expect("valid query fixture processor");
    builder.build()
}

#[derive(Clone)]
struct Construct;

impl TreeProcessor for Construct {
    fn process(&mut self, editor: &mut DocumentEditor<'_>) -> Result<(), ProcessorError> {
        let requests: Vec<_> = editor
            .deferred_blocks()
            .map(|request| {
                (
                    request.target().clone(),
                    request.invocation.target.to_string(),
                )
            })
            .collect();
        for (target, format) in requests {
            let content = if format == "image" {
                BlockBuilder::image("generated.svg").with_attributes("'Alt {label}',320,200")
            } else {
                BlockBuilder::literal("<&>\n*literal*\n  spaces")
                    .with_caption_kind(CaptionKind::Figure)
            };
            editor.replace_placeholder(&target, content)?;
        }
        Ok(())
    }
}

#[derive(Clone)]
struct Query;

impl TreeProcessor for Query {
    fn process(&mut self, editor: &mut DocumentEditor<'_>) -> Result<(), ProcessorError> {
        let requests: Vec<_> = editor
            .deferred_blocks()
            .map(|request| request.target().clone())
            .collect();
        if requests.is_empty() {
            return Ok(());
        }
        let targets: Vec<_> = editor
            .query()
            .blocks()
            .filter(|view| {
                !matches!(
                    view.block().kind(),
                    BlockKind::Comment(_) | BlockKind::DocumentAttribute(_)
                ) && !requests.contains(view.target())
            })
            .map(|view| view.target().clone())
            .collect();
        for target in &targets {
            let id = editor.ensure_id(target)?.to_owned();
            assert_eq!(editor.ensure_id(target)?, id);
        }
        let query = editor.query();
        let observations: Vec<_> = query.blocks()
            .filter(|view| !requests.contains(view.target()))
            .map(|view| {
                let title = view.title_source();
                serde_json::json!({
                    "context": format!("{:?}", view.context()),
                    "id": view.output_id(),
                    "section": view.containing_section().and_then(|target| query.get(target)).and_then(|section| section.output_id()),
                    "raw_title": title.map(acdc_parser::extensions::TitleSource::raw_source),
                    "title_line": title.map(|title| title.source_location().location.start.line),
                    "substitutions": title.map(acdc_parser::extensions::TitleSource::substitutions),
                    "label": title.and_then(|title| title.attributes().get("label")).and_then(acdc_parser::DocumentAttributeValue::as_str),
                    "caption": view.metadata().caption().map(caption_observation),
                })
            }).collect();
        let text = serde_json::Value::Array(observations).to_string();
        for request in requests {
            editor.replace_placeholder(&request, BlockBuilder::paragraph(text.clone()))?;
        }
        Ok(())
    }
}

/// Record a caption for a fixture.
///
/// Custom content is recorded as its serialized inlines rather than Rust debug
/// output, which would change whenever internal type names do.
fn caption_observation(caption: acdc_parser::ast::CaptionRef<'_>) -> serde_json::Value {
    if let acdc_parser::ast::CaptionRef::CustomContent(content) = caption {
        serde_json::json!({ "CustomContent": content })
    } else {
        format!("{caption:?}").into()
    }
}

pub(super) fn configure(
    invocation: &MacroInvocation<'_>,
    context: &mut acdc_parser::extensions::MacroExecutionContext,
) -> Result<BlockMacroOutput, ProcessorError> {
    if invocation.target.is_empty() {
        return Err("configure requires an attribute name".into());
    }
    let name = invocation.target.to_string();
    if invocation.attributes.get("unset").is_some() {
        context.unset_attribute(name);
    } else {
        let value = invocation
            .attributes
            .get("value")
            .and_then(|value| {
                if let acdc_parser::AttributeValue::String(text) = value {
                    Some(text.as_ref())
                } else {
                    None
                }
            })
            .unwrap_or("");
        context.set_attribute(name, value.to_owned());
    }
    Ok(BlockMacroOutput::None)
}
