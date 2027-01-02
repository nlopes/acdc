//! Document grammar and its supporting modules.

mod author;
mod block_macros;
mod callouts;
mod compound;
mod construction;
mod coordinator;
mod delimited;
mod doctype;
mod finish;
mod generated;
mod header;
mod input;
mod lines;
pub(super) mod lists;
mod manpage;
mod metadata;
mod paragraph;
mod peg;
mod quotes;
mod references;
mod revision;
mod sections;
mod source;
mod table;
mod verbatim;

pub(crate) use author::authors_from_attribute;
#[cfg(test)]
pub(crate) use coordinator::document;
pub(crate) use coordinator::document_with_storage;
pub(crate) use generated::{
    Context as GeneratedContext, prepare as prepare_generated,
    replace_source as replace_generated_source,
};
pub(crate) use metadata::{HeadingStyle, order_block_prefix_events};
pub(crate) use peg::document_parser;
pub(crate) use source::{Assignments as SourceAssignments, SourceHandler, document_from_source};

type RecognitionError = ::peg::error::ParseError<::peg::str::LineCol>;

#[cfg(test)]
#[allow(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::unreachable
)]
mod tests;
