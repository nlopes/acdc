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

use serde_json::json;

use super::{ACDC_SCHEMA_ID, Error, Profile, validate};

#[test]
fn only_the_acdc_schema_accepts_and_requires_the_profile_marker() {
    let upstream = json!({"name":"document", "type":"block"});
    let named = json!({"name":"document", "type":"block", "profile":ACDC_SCHEMA_ID});
    for profile in [Profile::Upstream, Profile::Tck] {
        assert!(validate(&upstream, "", profile).is_ok());
        assert!(matches!(
            validate(&named, "", profile),
            Err(Error::Projection { .. })
        ));
    }
    assert!(validate(&named, "", Profile::Acdc).is_ok());
    assert!(matches!(
        validate(&upstream, "", Profile::Acdc),
        Err(Error::Projection { .. })
    ));
}

#[test]
fn invalid_projection_is_not_reported_as_unsupported_source() {
    let blocks = json!([{"name":"paragraph", "type":"block", "inlines":"wrong shape"}]);
    let upstream = json!({"name":"document", "type":"block", "blocks":blocks});
    let named =
        json!({"name":"document", "type":"block", "profile":ACDC_SCHEMA_ID, "blocks":blocks});
    for (profile, value) in [
        (Profile::Upstream, &upstream),
        (Profile::Tck, &upstream),
        (Profile::Acdc, &named),
    ] {
        assert!(
            matches!(validate(value, "", profile), Err(Error::Projection { path, .. }) if path == "/blocks/0")
        );
    }
}
