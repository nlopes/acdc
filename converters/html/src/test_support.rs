//! Parsed and extension-generated inputs for unit tests.

use acdc_parser::{
    ElementAttributes, Options, ParseResult,
    ast::{AttributesRef, BlockKind, ContentRef, InlineRef},
    extensions::{
        BlockBuilder, BlockContext, BlockStyle, DocumentEditor, Extension, InlineSpec,
        ProcessorError, RawBlockContext, RawBlockInput, Registry, TreeProcessor,
    },
};

pub(crate) type TestError = Box<dyn std::error::Error>;

/// Parse `source` with default options.
pub(crate) fn parse(source: &str) -> Result<ParseResult, TestError> {
    Ok(acdc_parser::parse(source, &Options::default())?)
}

/// The attributes of the document's first block.
pub(crate) fn first_attributes(parsed: &ParseResult) -> Result<AttributesRef<'_>, TestError> {
    Ok(parsed
        .document()
        .blocks()
        .next()
        .map(|block| block.metadata().attributes())
        .ok_or("expected block attributes")?)
}

/// The inline content of the document's first block, which must be a
/// paragraph, listing, or literal block.
pub(crate) fn first_content(parsed: &ParseResult) -> Result<ContentRef<'_>, TestError> {
    let block = parsed
        .document()
        .blocks()
        .next()
        .ok_or("expected a block")?;
    let kind = block.kind();
    if let BlockKind::Paragraph(paragraph) = kind {
        return Ok(paragraph.content());
    }
    if let BlockKind::DelimitedListing(listing) = kind {
        return Ok(listing.content());
    }
    if let BlockKind::DelimitedLiteral(literal) = kind {
        return Ok(literal.content());
    }
    Err(format!("expected a paragraph or verbatim block, got {kind:?}").into())
}

/// The inlines of the document's first block; see [`first_content`].
pub(crate) fn first_inlines(parsed: &ParseResult) -> Result<Vec<InlineRef<'_>>, TestError> {
    Ok(first_content(parsed)?.inlines().collect())
}

/// Replaces the document's first paragraph with generated inline content.
#[derive(Clone)]
struct ReplaceParagraph(Vec<InlineSpec>);

impl TreeProcessor for ReplaceParagraph {
    fn process(&mut self, editor: &mut DocumentEditor<'_>) -> Result<(), ProcessorError> {
        let target = editor
            .query()
            .select(BlockContext::Paragraph)
            .next()
            .map(|paragraph| paragraph.target().clone());
        if let Some(target) = target {
            let content = std::mem::take(&mut self.0);
            editor.replace_block(&target, BlockBuilder::paragraph_inlines(content))?;
        }
        Ok(())
    }
}

/// Parse a document whose only paragraph holds `content`, as an extension
/// generates it: each text fragment stays a separate plain-text inline, even
/// an empty one.
pub(crate) fn generated_paragraph(
    content: impl IntoIterator<Item = InlineSpec>,
) -> Result<ParseResult, TestError> {
    let content: Vec<_> = content.into_iter().collect();
    let mut registry = Registry::builder();
    registry.register(Extension::tree_processor(
        "generated",
        ReplaceParagraph(content),
    ))?;
    let options = Options::builder()
        .with_extension_registry(registry.build())
        .build()?;
    Ok(acdc_parser::parse("Placeholder.", &options)?)
}

/// Parse a block that `build` makes for a style whose attribute defaults are
/// `defaults`. Defaults can hold values no attribute list spells, such as an
/// attribute set to [`acdc_parser::AttributeValue::None`] or `Bool(false)`.
pub(crate) fn defaulted_block(
    defaults: ElementAttributes<'static>,
    build: impl Fn() -> BlockBuilder + Clone + Send + Sync + 'static,
) -> Result<ParseResult, TestError> {
    let mut registry = Registry::builder();
    registry.register(
        BlockStyle::raw(
            "defaulted",
            [RawBlockContext::Listing],
            move |_: RawBlockInput<'_>| Ok(Some(build())),
        )
        .with_defaults(defaults),
    )?;
    let options = Options::builder()
        .with_extension_registry(registry.build())
        .build()?;
    Ok(acdc_parser::parse(
        "[defaulted]\n----\ncode\n----\n",
        &options,
    )?)
}

/// A listing for [`defaulted_block`], with `style` as its style when given.
pub(crate) fn defaulted_listing(
    defaults: ElementAttributes<'static>,
    style: Option<&'static str>,
) -> Result<ParseResult, TestError> {
    defaulted_block(defaults, move || {
        let listing = BlockBuilder::listing("code");
        match style {
            Some(style) => listing.with_attributes(style),
            None => listing,
        }
    })
}
