//! Parsed inputs for unit tests.

use acdc_parser::{
    Options, ParseResult,
    ast::{AttributesRef, BlockKind, ContentRef, InlineRef},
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
        .and_then(acdc_parser::ast::BlockRef::attributes)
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
