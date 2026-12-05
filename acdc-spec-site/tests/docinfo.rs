//! Tests for the docinfo files `build.sh` hands to `acdc convert`.
#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]

use std::{collections::BTreeSet, fs, path::Path};

use acdc_spec_site::PageKind;

const FILES: [&str; 2] = ["docinfo.html", "docinfo-header.html"];

const KINDS: [(&str, PageKind); 5] = [
    ("in-review", PageKind::InReview),
    ("accepted", PageKind::Accepted),
    ("outline", PageKind::Outline),
    ("document", PageKind::Document),
    ("index", PageKind::Index),
];

/// Every `{name}` in `text`. Panics on any other `{`: when docinfo references an attribute the
/// command line doesn't set, the document's own value lands in the page as raw HTML.
fn references(text: &str, file: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        let after = &rest[start + 1..];
        let end = after
            .find('}')
            .unwrap_or_else(|| panic!("{file}: unclosed `{{`"));
        let name = &after[..end];
        assert!(
            !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
            "{file}: `{{{name}}}` isn't an attribute reference"
        );
        found.insert(name.to_string());
        rest = &after[end + 1..];
    }
    found
}

#[test]
fn docinfo_references_only_manifest_attributes() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/docinfo");
    for (dir, kind) in KINDS {
        let allowed: BTreeSet<String> = kind
            .attribute_names()
            .iter()
            .map(ToString::to_string)
            .collect();
        for file in FILES {
            let path = root.join(dir).join(file);
            let text =
                fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            let used = references(&text, &path.display().to_string());
            let extra: Vec<_> = used.difference(&allowed).collect();
            assert!(
                extra.is_empty(),
                "{dir}/{file} references {extra:?}, which the {dir} manifest entry doesn't set"
            );
        }
    }
}
