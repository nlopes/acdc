//! Measure preparation and tree edits separately from parsing.
use std::fmt::Write;

use acdc_parser::{
    CompatibilityMode, Options,
    ast::BlockKind,
    extensions::{
        BlockBuilder, BlockContext, DisplayIntent, DisplayLabel, DocumentEditor, Extension,
        InlineConversionContext, InlineInvocation, InlineMatcher, InlineSpec, PrepareOptions,
        PreparedDocument, ProcessorError, Registry,
    },
    parse,
};
use stats_alloc::Region;

use super::ALLOCATOR;

type Error = Box<dyn std::error::Error>;

fn sparse_preparation(mode: CompatibilityMode) -> Result<(), Error> {
    let mut builder = Registry::builder();
    builder.register(Extension::inline_macro(
        "tag",
        InlineMatcher::Short,
        |_: &InlineInvocation<'_>, _: &mut InlineConversionContext<'_>| Ok(InlineSpec::LineBreak),
    ))?;
    let registry = builder.build();
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .with_extension_registry(registry.clone())
        .build()?;
    let settings = PrepareOptions::new("html").with_registry(&registry);
    let prose = "A *short* paragraph with ordinary text.\n\n".repeat(2048);
    let parsed = parse(&prose, &options)?;
    let region = Region::new(ALLOCATOR);
    let (unchanged, _) =
        PreparedDocument::prepare(parsed.document(), &settings, |_| DisplayLabel::Title)?;
    let stats = region.change();
    assert_eq!((stats.allocations, stats.reallocations), (0, 0));
    assert_eq!(unchanged.document().blocks().count(), 2048);

    let source = format!("== One\n\n{prose}tag:[break]\n\n{prose}");
    let parsed = parse(&source, &options)?;
    assert!(parsed.document().has_inline_macros());
    let region = Region::new(ALLOCATOR);
    let (prepared, _) =
        PreparedDocument::prepare(parsed.document(), &settings, |_| DisplayLabel::Title)?;
    let stats = region.change();
    assert!(!prepared.document().has_inline_macros());
    // A heading, a single replacement and fixed conversion state fit easily.
    // Even a vector of full block slots for the 4096 siblings would not.
    assert!(
        stats.allocations < 128 && stats.bytes_allocated < 32 * 1024,
        "{stats:?}"
    );
    Ok(())
}

fn sparse_display(mode: CompatibilityMode) -> Result<(), Error> {
    let mut builder = Registry::builder();
    builder.register(Extension::tree_processor(
        "titles",
        |editor: &mut DocumentEditor<'_>| -> Result<(), ProcessorError> {
            let target = editor
                .query()
                .select(BlockContext::Image)
                .next()
                .ok_or("image")?
                .target()
                .clone();
            let label = editor.capture(&target)?.display(DisplayIntent::Title);
            editor.insert_before(&target, BlockBuilder::paragraph_inlines([label]))?;
            Ok(())
        },
    ))?;
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .with_extension_registry(builder.build())
        .build()?;
    // Tree processors retain source context even for otherwise bare paragraphs.
    let prose = "Just text.\n\n".repeat(2048);
    let parsed = parse(
        &format!("{prose}.Figure\n[#figure]\nimage::example.svg[]\n\n{prose}"),
        &options,
    )?;
    assert!(parsed.document().has_deferred_displays());
    let region = Region::new(ALLOCATOR);
    let prepared = PreparedDocument::new(parsed.document(), |_| DisplayLabel::Title)?;
    let stats = region.change();
    assert_eq!(prepared.document().blocks().count(), 4098);
    assert!(!prepared.document().has_deferred_displays());
    assert!(
        stats.allocations < 128 && stats.bytes_allocated < 32 * 1024,
        "{stats:?}"
    );
    Ok(())
}

fn dense_inline_preparation(mode: CompatibilityMode) -> Result<(), Error> {
    let mut builder = Registry::builder();
    builder.register(Extension::inline_macro(
        "tag",
        InlineMatcher::Short,
        |call: &InlineInvocation<'_>, _: &mut InlineConversionContext<'_>| {
            Ok(InlineSpec::Strong(call.body.to_owned()))
        },
    ))?;
    let registry = builder.build();
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .with_extension_registry(registry.clone())
        .build()?;
    let source = "Before *bold* tag:[one] and _italic_ after.\n\n".repeat(512);
    let parsed = parse(&source, &options)?;
    let settings = PrepareOptions::new("html").with_registry(&registry);
    assert!(parsed.document().has_inline_macros());
    let region = Region::new(ALLOCATOR);
    let (prepared, _) =
        PreparedDocument::prepare(parsed.document(), &settings, |_| DisplayLabel::Title)?;
    let stats = region.change();
    assert_eq!(prepared.document().blocks().count(), 512);
    assert!(!prepared.document().has_inline_macros());
    // Each paragraph needs new bold text. Keep the existing formatted spans
    // and their surrounding text in the parsed document.
    assert!(
        stats.allocations < 3500 && stats.bytes_allocated < 256 * 1024,
        "{stats:?}"
    );
    Ok(())
}

fn bulk_paragraph_edits(mode: CompatibilityMode) -> Result<(), Error> {
    let mut builder = Registry::builder();
    builder.register(Extension::tree_processor(
        "replace",
        |editor: &mut DocumentEditor<'_>| -> Result<(), ProcessorError> {
            let targets = editor
                .query()
                .select(BlockContext::Paragraph)
                .map(|view| view.target().clone())
                .collect::<Vec<_>>();
            assert_eq!(targets.len(), 256);
            let region = Region::new(ALLOCATOR);
            for target in &targets {
                editor.replace_block(target, BlockBuilder::paragraph("New text."))?;
            }
            let stats = region.change();
            // Allow one full validation. Copying all handles or rebuilding the
            // heading catalog for every paragraph exceeds this by a wide margin.
            assert!(stats.bytes_allocated < 6 * 1024 * 1024, "{stats:?}");
            Ok(())
        },
    ))?;
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .with_extension_registry(builder.build())
        .build()?;
    let mut source = String::new();
    for i in 0..256 {
        writeln!(source, "== Topic {i}\n\nBody.\n")?;
    }
    let parsed = parse(&source, &options)?;
    assert_eq!(parsed.document().toc_entries().len(), 256);
    Ok(())
}

fn generated_paragraph_fragments(mode: CompatibilityMode) -> Result<(), Error> {
    let mut builder = Registry::builder();
    builder.register(Extension::tree_processor(
        "fragments",
        |editor: &mut DocumentEditor<'_>| -> Result<(), ProcessorError> {
            let target = editor
                .query()
                .select(BlockContext::Paragraph)
                .next()
                .ok_or("paragraph")?
                .target()
                .clone();
            let content =
                BlockBuilder::paragraph_inlines((0..256).map(|_| InlineSpec::Text("x".into())));
            let region = Region::new(ALLOCATOR);
            editor.replace_block(&target, content)?;
            let stats = region.change();
            // The input strings are already owned. Neither copying those strings
            // nor allocating a vector for each inline fits in this budget.
            assert!(stats.allocations < 64, "{stats:?}");
            Ok(())
        },
    ))?;
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .with_extension_registry(builder.build())
        .build()?;
    let parsed = parse("Replace me.", &options)?;
    let block = parsed.document().blocks().next().ok_or("paragraph")?;
    let BlockKind::Paragraph(paragraph) = block.kind() else {
        return Err("expected paragraph".into());
    };
    assert_eq!(paragraph.content().inlines().count(), 256);
    Ok(())
}

pub(super) fn trials() -> Vec<libtest_mimic::Trial> {
    trials! { modes: [sparse_preparation, sparse_display, dense_inline_preparation, bulk_paragraph_edits, generated_paragraph_fragments], }
}
