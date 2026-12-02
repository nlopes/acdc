//! Parser integration tests for editing.

mod author_attribute_repair;
mod caption_repair;
mod detached_edit_contract;
mod footnote_rebuild;
mod generated_text_edits;
mod index_registration_edits;
mod owned_body_edits;
mod owned_boundary_edits;
mod owned_document_edits;
mod owned_getters;
mod owned_header_edits;
mod owned_list_edits;
mod owned_media_edits;
mod owned_paragraph_edits;
mod owned_section_edits;
mod owned_structural_copies;
mod reference_repair;
mod repair_composition;
mod table_metadata_edits;

use std::collections::BTreeMap;

use acdc_parser::{ast::DocumentRef, edit::FootnoteDefinition};

/// Catalog values a reader sees, keyed for comparison.
///
/// A rebuild gives sections private identity tokens, so a rebuilt document is not
/// `==` to a fresh copy even when every read agrees.
#[derive(Debug, PartialEq)]
pub(crate) struct Catalogs<'a> {
    pub(crate) footnotes: Vec<FootnoteDefinition<'a>>,
    pub(crate) toc: Vec<(String, u8, Option<String>)>,
    pub(crate) references: BTreeMap<String, (String, Option<String>)>,
}

pub(crate) fn catalogs<'a>(document: &acdc_parser::edit::Document<'a>) -> Catalogs<'a> {
    let read = DocumentRef::from(document);
    Catalogs {
        footnotes: document.footnotes().to_vec(),
        toc: read
            .toc_entries()
            .map(|entry| {
                (
                    entry.id().to_owned(),
                    entry.level(),
                    entry.number().map(str::to_owned),
                )
            })
            .collect(),
        references: read
            .references()
            .iter()
            .map(|(id, reference)| {
                (
                    id.to_owned(),
                    (
                        reference.target().to_owned(),
                        reference.section_number().map(str::to_owned),
                    ),
                )
            })
            .collect(),
    }
}
