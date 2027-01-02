//! Block and inline parsing.
//!
//! Each grammar has a `peg.rs` module: `document`, `inlines`, and
//! `inline_preprocessor`. Helpers used by one grammar live beside its PEG rules,
//! grouped by purpose. Shared helpers, parser state, and source mapping stay here.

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
    GeneratedContext, HeadingStyle, SourceAssignments, SourceHandler, authors_from_attribute,
    document_from_source, document_parser, document_with_storage as parse_document_with_storage,
    order_block_prefix_events, prepare_generated, replace_generated_source,
};
pub(crate) use inline_preprocessor::{
    InlinePreprocessorParserState, ProcessedContent, attribute_passthroughs, inline_preprocessing,
    passthrough_markers,
};
pub(crate) use inline_processing::process_inlines;
pub(crate) use inlines::inline_parser;
pub(crate) use line_map::{DenseLines, LineMap};
pub(crate) use location_walk::{walk_document_inline_nodes_mut, walk_inline_nodes_mut};
pub(crate) use passthrough_processing::replace_passthrough_placeholders;
pub use passthrough_processing::{parse_inline_formatting, parse_inline_formatting_with_limits};
pub(crate) use source_remap::{Origins, remap_document_to_source, remap_inlines_to_source};
pub(crate) use state::{InlineRules, ParserScope, ParserState};
