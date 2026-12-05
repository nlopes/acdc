//! Checked export of caller-built and edited trees the parser does not produce.
//!
//! The public API no longer edits whole documents, so these guards build
//! `crate::Document` from its fields.

mod anchors;
mod block_forms;
mod block_stem;
mod blocks;
mod caller_inlines;
mod caller_references;
mod callouts;
mod checklists;
mod content;
mod description_groups;
mod diagnostics;
mod document;
mod header;
mod icons;
mod inline_metadata;
mod inline_stem;
mod line_breaks;
mod substitutions;
mod support;
mod table_footnotes;
mod table_spans;
mod tables;
mod typography;
mod ui;
mod video;

use super::{Error, Profile, validate};

#[test]
fn invalid_projection_is_not_reported_as_unsupported_source() {
    let value = serde_json::json!({"name":"document", "type":"block", "blocks":[{
        "name":"paragraph", "type":"block", "inlines":"wrong shape"
    }]});
    assert!(
        matches!(validate(&value, "", Profile::Upstream), Err(Error::Projection { path, .. }) if path == "/blocks/0")
    );
}
