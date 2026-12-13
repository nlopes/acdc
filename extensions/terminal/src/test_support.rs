//! Parsed and extension-generated inputs for unit tests.

use acdc_parser::{
    ElementAttributes, Options, ParseResult,
    ast::AttributesRef,
    extensions::{BlockBuilder, BlockStyle, RawBlockContext, RawBlockInput, Registry},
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

/// Parse a listing generated for a style whose attribute defaults are
/// `defaults`. Defaults can hold values no attribute list spells, such as an
/// attribute set to [`acdc_parser::AttributeValue::None`] or `Bool(false)`.
pub(crate) fn defaulted_listing(
    defaults: ElementAttributes<'static>,
) -> Result<ParseResult, TestError> {
    let mut registry = Registry::builder();
    registry.register(
        BlockStyle::raw(
            "defaulted",
            [RawBlockContext::Listing],
            |_: RawBlockInput<'_>| Ok(Some(BlockBuilder::listing("code"))),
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
