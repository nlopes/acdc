//! Block and inline parsing.
//!
//! The block, inline and inline preprocessing parsers share a byte cursor.
//! Each keeps its own recognition and construction helpers. Shared helpers,
//! parser state, and source mapping stay here.

pub(crate) mod attributes;
mod brackets;
mod character_references;
mod document;
#[cfg(test)]
mod footnote_repair_tests;
pub(crate) mod footnotes;
pub(crate) mod helpers;
mod inline_boundaries;
mod inline_preprocessor;
mod inline_processing;
pub(crate) mod inlines;
mod line_map;
mod location_mapping;
mod location_walk;
pub(crate) use location_walk::{expand_document_inlines, try_walk_document_inline_nodes_mut};
mod marked_text;
mod passthrough_processing;
pub(crate) mod reference_normalization;
pub(crate) mod reference_text;
pub(crate) mod reference_walk;
pub(crate) mod setext;
mod source;
mod source_remap;
mod state;
mod utf8_utils;

pub(crate) use attributes::{
    BlockAttributeMode, block_attribute_line, block_attribute_style, style_overrides_block_form,
};
#[cfg(test)]
pub(crate) use document::document as parse_document;
pub(crate) use document::{
    GeneratedContext, SourceAssignments, SourceHandler, document_from_source, document_parser,
    document_with_storage as parse_document_with_storage, order_block_prefix_events,
    prepare_generated, replace_generated_source,
};
pub(crate) use inline_preprocessor::{
    InlinePreprocessorParserState, ProcessedContent, inline_preprocessing,
};
pub(crate) use inline_processing::process_inlines;
pub(crate) use inlines::inline_parser;
pub(crate) use line_map::{DenseLines, LineMap};
pub(crate) use location_walk::{walk_document_inline_nodes_mut, walk_inline_nodes_mut};
pub use passthrough_processing::{parse_inline_formatting, parse_inline_formatting_with_limits};
pub(crate) use source_remap::{Origins, remap_document_to_source, remap_inlines_to_source};
pub(crate) use state::{InlineRules, ParserScope, ParserState};

/// Header authors and inline autolinks accept the same address syntax.
/// Each separator in the domain needs another alphanumeric segment so
/// trailing sentence punctuation stays outside the address.
fn email_address<'a>(reader: &mut crate::cursor::Cursor<'a>) -> Option<&'a str> {
    fn segment(reader: &mut crate::cursor::Cursor<'_>) -> Option<()> {
        reader.skip(1, usize::MAX, |r| {
            r.character(
                |ch| ch.is_ascii_alphanumeric(),
                "['a'..='z' | 'A'..='Z' | '0'..='9']",
            )
        })
    }

    reader.capture(|reader| {
        if reader.rest().starts_with('"') {
            reader.literal("\"")?;
            reader.until(1, "[^'\"']", |bytes| memchr::memchr(b'"', bytes))?;
            reader.literal("\"")?;
        } else {
            reader.skip(1, usize::MAX, |r| {
                r.character(
                    |ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '%' | '+' | '-'),
                    "['a'..='z' | 'A'..='Z' | '0'..='9' | '.' | '_' | '%' | '+' | '-']",
                )
            })?;
        }
        reader.literal("@")?;
        let domain = reader.capture(|reader| {
            segment(reader)?;
            reader.skip(0, usize::MAX, |r| {
                r.character(|ch| matches!(ch, '.' | '-'), "['.' | '-']")?;
                segment(r)
            })
        })?;
        reader.check(
            domain
                .contains('.')
                .then_some(())
                .ok_or("email domain must have TLD (contain a dot)"),
        )
    })
}

/// URL path bytes accepted by both block and inline macro targets.
/// Brackets start the label, and non-ASCII placeholders have their own rule.
#[inline]
fn url_character(reader: &mut crate::cursor::Cursor<'_>) -> Option<()> {
    const EXPECTED: &str = "['A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '.' | '_' | '~' | ':' | '/' | '?' |\n'#' | '@' | '!' | '$' | '&' | '\\'' | '(' | ')' | '*' | '+' | ',' | ';' | '=' |\n'%' | '\\\\']";
    if let Some(byte) = reader.rest().as_bytes().first()
        && (byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'.'
                    | b'_'
                    | b'~'
                    | b':'
                    | b'/'
                    | b'?'
                    | b'#'
                    | b'@'
                    | b'!'
                    | b'$'
                    | b'&'
                    | b'\''
                    | b'('
                    | b')'
                    | b'*'
                    | b'+'
                    | b','
                    | b';'
                    | b'='
                    | b'%'
                    | b'\\'
            ))
    {
        reader.pos += 1;
        Some(())
    } else {
        reader.reject(EXPECTED)
    }
}
