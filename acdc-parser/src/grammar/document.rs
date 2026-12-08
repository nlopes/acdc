//! Document grammar and its supporting modules.

mod author;
mod block_macros;
mod callouts;
mod coordinator;
mod delimited;
mod doctype;
mod finish;
mod generated;
mod header;
pub(super) mod lists;
mod manpage;
mod metadata;
mod paragraph;
mod peg;
mod quotes;
mod references;
mod revision;
mod sections;
mod table;
mod verbatim;

pub(crate) use coordinator::document;
pub(crate) use generated::{
    Context as GeneratedContext, prepare as prepare_generated,
    replace_source as replace_generated_source,
};
pub(crate) use peg::document_parser;

type RecognitionError = ::peg::error::ParseError<::peg::str::LineCol>;

#[cfg(test)]
#[allow(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::unreachable
)]
mod tests;
