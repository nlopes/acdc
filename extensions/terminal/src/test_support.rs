//! Parsed and extension-generated inputs for unit tests.

use acdc_parser::{
    ElementAttributes, Options, ParseResult,
    ast::{AttributesRef, BlockRef},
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
        .and_then(BlockRef::attributes)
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
    Ok(registry
        .build()
        .parse("[defaulted]\n----\ncode\n----\n", &Options::default())?
        .finish()?)
}
