//! Tests for [`acdc_spec_site::index_source`] and `write_index`.
#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]

use std::{collections::BTreeSet, fs};

mod support;

use acdc_converters_core::{Converter as _, Diagnostics, Options, WarningSource};
use acdc_converters_html::{Converter, HtmlVariant, RenderOptions};
use acdc_parser::{CompatibilityMode, SafeMode};
use acdc_spec_site::{IndexRow, ReviewRow, Window, index_source, write_index};
use chrono::NaiveDate;
use support::check_snapshot;
use tempfile::TempDir;

const SNAPSHOT: &str = "tests/fixtures/expected/stage/sdrs-index.adoc";

fn date(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

#[allow(clippy::unnecessary_wraps)]
fn review(author: &str, iid: u64, window: Option<Window>, key: &str) -> Option<ReviewRow> {
    Some(ReviewRow {
        author: author.into(),
        iid,
        window,
        status_key: key.into(),
    })
}

fn row(number: u32, stem: &str, title: &str) -> IndexRow {
    IndexRow {
        number,
        stem: stem.into(),
        title: title.into(),
        review: None,
        accepted_on: None,
    }
}

fn fixture_rows() -> Vec<IndexRow> {
    vec![
        IndexRow {
            review: review(
                "Ada Lovelace",
                65,
                Some(Window {
                    opened: date(2026, 11, 30),
                    closes: date(2026, 12, 14),
                }),
                "in-review",
            ),
            ..row(20, "sdr-020-review", "Review me")
        },
        IndexRow {
            review: review("Grace Hopper", 66, None, "submitted"),
            ..row(21, "sdr-021-draft", "Not scheduled")
        },
        IndexRow {
            review: review(
                "Broken Author",
                67,
                Some(Window {
                    opened: date(2026, 12, 1),
                    closes: date(2026, 12, 15),
                }),
                "in-review",
            ),
            ..row(22, "sdr-022-broken", "Failed to render")
        },
        IndexRow {
            accepted_on: Some(date(2026, 12, 2)),
            ..row(1, "sdr-001-first", "First decision")
        },
        IndexRow {
            accepted_on: Some(date(2026, 3, 9)),
            ..row(2, "sdr-002-second", "Second decision")
        },
    ]
}

fn to_html(source: &str) -> String {
    let converter = Converter::new_with_variant(
        Options::builder()
            .embedded(true)
            .safe_mode(SafeMode::Secure)
            .build(),
        acdc_parser::Options::builder()
            .with_compatibility_mode(CompatibilityMode::Asciidoctor)
            .with_safe_mode(SafeMode::Secure),
        HtmlVariant::Standard,
    )
    .unwrap();
    let parsed = acdc_parser::parse(source, converter.parser_options()).unwrap();
    let mut output = Vec::new();
    let mut warnings = Vec::new();
    let origin = WarningSource::new("html");
    converter
        .convert_to_writer(
            parsed.document(),
            &mut output,
            &RenderOptions {
                embedded: true,
                ..RenderOptions::default()
            },
            &mut Diagnostics::new(&origin, &mut warnings),
        )
        .unwrap();
    String::from_utf8(output).unwrap()
}

#[test]
fn index_lists_in_review_before_accepted_and_skips_failed() {
    let skip = BTreeSet::from(["sdrs/sdr-022-broken.html".to_string()]);
    let source = index_source(&fixture_rows(), &skip);
    assert!(!source.contains("sdr-022-broken"));
    check_snapshot(&source, SNAPSHOT);
}

#[test]
fn review_window_holds_iso_dates() {
    let rows = [IndexRow {
        review: review(
            "Ada Lovelace",
            9,
            Some(Window {
                opened: date(2026, 11, 24),
                closes: date(2026, 12, 8),
            }),
            "review",
        ),
        ..row(9, "sdr-009-x", "X")
    }];
    let source = index_source(&rows, &BTreeSet::new());
    assert!(
        source.contains("[.review-window.st-review]#2026-11-24 \u{2013} 2026-12-08#"),
        "{source}"
    );
}

#[test]
fn index_leaves_out_empty_sections() {
    let source = index_source(&[row(1, "sdr-001-first", "First")], &BTreeSet::new());
    assert!(!source.contains("== In review"));
    assert!(source.contains("== Accepted"));
    let source = index_source(&[], &BTreeSet::new());
    assert!(!source.contains("== Accepted"));
    // The "Also here" links live in the index's docinfo header now.
    assert!(!source.contains("Also here"), "{source}");
}

#[test]
fn hostile_text_stays_literal_in_the_index() {
    let title = "T] <b>x</b> >> {doctitle} link:javascript:alert(1)[y] \\";
    let author = "Mallory@\n\n++++\n<script>x</script>\n++++";
    let rows = [IndexRow {
        review: review(author, 7, None, "submitted"),
        ..row(5, "sdr-005-x", title)
    }];
    let html = to_html(&index_source(&rows, &BTreeSet::new()));
    assert!(!html.contains("<script"), "{html}");
    assert!(!html.contains("href=\"javascript:"), "{html}");
    assert!(!html.contains("<b>x"), "{html}");
    let expected_title = "T&#93; &lt;b&gt;x&lt;/b&gt; &gt;&gt; &#123;doctitle&#125; link:javascript:alert(1)&#91;y&#93; &#92;";
    let link = format!("<a href=\"sdr-005-x.html\">{expected_title}</a>");
    assert!(html.contains(&link), "{html}");
    let mr = "<a href=\"https://gitlab.eclipse.org/eclipse/asciidoc-lang/asciidoc-lang/-/merge_requests/7\">!7</a>";
    let after_author = html.split("Mallory@").nth(1).unwrap();
    assert!(after_author.contains(mr), "{html}");
}

#[test]
fn write_index_reads_skip_file_and_tolerates_a_missing_one() {
    let dir = TempDir::new().unwrap();
    let rows = fixture_rows();
    fs::write(
        dir.path().join("index.json"),
        serde_json::to_string(&rows).unwrap(),
    )
    .unwrap();
    let skip = dir.path().join("skip.txt");
    let target = dir.path().join("sdrs/index.adoc");

    write_index(dir.path(), &skip).unwrap();
    assert!(
        fs::read_to_string(&target)
            .unwrap()
            .contains("sdr-022-broken")
    );

    fs::write(&skip, "\n  sdrs/sdr-022-broken.html  \n\n").unwrap();
    write_index(dir.path(), &skip).unwrap();
    assert!(
        !fs::read_to_string(&target)
            .unwrap()
            .contains("sdr-022-broken")
    );

    // A directory can't be read as a file: any error but "missing" is fatal.
    assert!(write_index(dir.path(), dir.path()).is_err());
}
