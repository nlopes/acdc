//! Tests for [`acdc_spec_site::collect`].
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::expect_used,
    clippy::indexing_slicing
)]

mod support;

use acdc_spec_site::{Status, collect, sdr_number};
use chrono::NaiveDate;
use support::{FakeUpstream, MAIN_SHA, default_added_on, mr};

const OUTLINE: &str = "spec/outline.adoc";
const PROCESS: &str = "process/sdr-process.adoc";
const GOVERNANCE: &str = "process/governance.adoc";
const REVIEW: &str = "requires SDR";

fn base() -> FakeUpstream {
    FakeUpstream::new()
        .with_main_file(OUTLINE, "= Outline")
        .with_main_file(PROCESS, "= Process")
        .with_main_file(GOVERNANCE, "= Governance")
}

fn today() -> NaiveDate {
    NaiveDate::from_ymd_opt(2025, 6, 1).expect("valid date")
}

#[test]
fn sdr_number_parses_only_numbered_sdrs() {
    assert_eq!(sdr_number("spec/sdrs/sdr-001-a.adoc"), Some(1));
    assert_eq!(sdr_number("spec/sdrs/sdr-template.adoc"), None);
    assert_eq!(sdr_number("spec/sdr-021-y.adoc"), None);
    assert_eq!(sdr_number("spec/sdrs/sdr-12-.adoc"), None);
    assert_eq!(sdr_number("spec/sdrs/sdr-12-x.md"), None);
    assert_eq!(sdr_number("spec/sdrs/sdr-1-a/b.adoc"), None);
    assert_eq!(sdr_number("spec/sdrs/sdr-1/a-b.adoc"), None);
}

#[test]
fn accepted_sdrs_exclude_the_template() {
    let up = base()
        .with_main_file("spec/sdrs/sdr-001-a.adoc", "= A")
        .with_main_file("spec/sdrs/sdr-template.adoc", "= T");
    let got = collect(&up, today()).expect("collect");
    assert_eq!(got.main_sha, MAIN_SHA);
    assert_eq!(got.sdrs.len(), 1);
    let sdr = &got.sdrs[0];
    assert_eq!(sdr.number, 1);
    assert_eq!(sdr.stem, "sdr-001-a");
    assert_eq!(sdr.text, "= A");
    assert_eq!(
        sdr.status,
        Status::Accepted {
            merged_on: default_added_on()
        }
    );
    assert_eq!(got.outline.text, "= Outline");
    assert_eq!(got.process.text, "= Process");
}

#[test]
fn in_review_gates() {
    let new = "spec/sdrs/sdr-020-x.adoc";
    let up = base()
        .with_main_file("spec/sdrs/sdr-005-old.adoc", "= Old")
        .with_mr(mr(1, &[REVIEW]), &[new])
        .with_mr_file(1, new, "= X")
        .with_mr(mr(2, &[]), &[new])
        .with_mr_file(2, new, "= X2")
        .with_mr(mr(3, &[REVIEW, "status::hold"]), &[new])
        .with_mr_file(3, new, "= X3")
        .with_mr(mr(4, &[REVIEW]), &["spec/sdr-021-y.adoc"])
        .with_mr(mr(5, &[REVIEW]), &["spec/sdrs/sdr-005-old.adoc"]);
    let got = collect(&up, today()).expect("collect");
    let review: Vec<_> = got
        .sdrs
        .iter()
        .filter(|s| s.mr.is_some())
        .map(|s| s.stem.as_str())
        .collect();
    assert_eq!(review, ["sdr-020-x"]);
    let sdr = got.sdrs.iter().find(|s| s.mr.is_some()).expect("in review");
    assert_eq!(sdr.git_ref, "sha1");
    assert_eq!(sdr.text, "= X");
}

#[test]
fn stem_collision_gets_mr_suffix() {
    let path = "spec/sdrs/sdr-030-z.adoc";
    let up = base()
        .with_mr(mr(9, &[REVIEW]), &[path])
        .with_mr_file(9, path, "= Nine")
        .with_mr(mr(7, &[REVIEW]), &[path])
        .with_mr_file(7, path, "= Seven");
    let got = collect(&up, today()).expect("collect");
    let stems: Vec<_> = got.sdrs.iter().map(|s| s.stem.as_str()).collect();
    assert_eq!(stems, ["sdr-030-z", "sdr-030-z-mr9"]);
    assert_eq!(got.sdrs[0].text, "= Seven");
    assert_eq!(got.sdrs[1].text, "= Nine");
}

#[test]
fn renamed_stem_never_takes_a_stem_already_used() {
    let path = "spec/sdrs/sdr-030-x.adoc";
    let literal = "spec/sdrs/sdr-030-x-mr65.adoc";
    let other = "spec/sdrs/sdr-031-y.adoc";
    let up = base()
        // Accepted, under the name the second sdr-031-y below would be renamed to.
        .with_main_file("spec/sdrs/sdr-031-y-mr7.adoc", "= Main")
        .with_mr(mr(6, &[REVIEW]), &[other])
        .with_mr_file(6, other, "= Six")
        .with_mr(mr(7, &[REVIEW]), &[other])
        .with_mr_file(7, other, "= Seven")
        // Literally named like the rename that MR 65 below would get.
        .with_mr(mr(40, &[REVIEW]), &[literal])
        .with_mr_file(40, literal, "= Forty")
        .with_mr(mr(50, &[REVIEW]), &[path])
        .with_mr_file(50, path, "= Fifty")
        .with_mr(mr(65, &[REVIEW]), &[path])
        .with_mr_file(65, path, "= Sixty-five");
    let got = collect(&up, today()).expect("collect");
    let stems: Vec<(&str, &str)> = got
        .sdrs
        .iter()
        .map(|s| (s.stem.as_str(), s.text.as_str()))
        .collect();
    assert_eq!(
        stems,
        [
            ("sdr-030-x", "= Fifty"),
            ("sdr-030-x-mr65", "= Forty"),
            ("sdr-030-x-mr65-2", "= Sixty-five"),
            ("sdr-031-y", "= Six"),
            ("sdr-031-y-mr7", "= Main"),
            ("sdr-031-y-mr7-2", "= Seven"),
        ]
    );
    assert!(got.annotations.is_empty(), "{:?}", got.annotations);
}

#[test]
fn unfetchable_file_is_skipped() {
    let path = "spec/sdrs/sdr-020-x.adoc";
    let up = base()
        .with_main_file("spec/sdrs/sdr-001-a.adoc", "= A")
        .with_mr(mr(1, &[REVIEW]), &[path])
        .failing_file(1, path);
    let got = collect(&up, today()).expect("collect");
    assert_eq!(got.sdrs.len(), 1);
    assert_eq!(got.sdrs[0].stem, "sdr-001-a");
    assert_eq!(got.annotations.len(), 1);
    assert!(got.annotations[0].message.contains("!1"));
    assert_eq!(got.annotations[0].file, path);
}

#[test]
fn missing_outline_is_fatal() {
    let up = FakeUpstream::new().with_main_file(PROCESS, "= Process");
    assert!(collect(&up, today()).is_err());
}

#[test]
fn failing_new_files_skips_only_that_mr() {
    let path = "spec/sdrs/sdr-020-x.adoc";
    let other = "spec/sdrs/sdr-021-y.adoc";
    let up = base()
        .with_mr(mr(1, &[REVIEW]), &[path])
        .failing_new_files(1)
        .with_mr(mr(2, &[REVIEW]), &[other])
        .with_mr_file(2, other, "= Y");
    let got = collect(&up, today()).expect("collect");
    let stems: Vec<_> = got.sdrs.iter().map(|s| s.stem.as_str()).collect();
    assert_eq!(stems, ["sdr-021-y"]);
    assert_eq!(got.annotations.len(), 1);
    assert!(got.annotations[0].message.contains("!1"));
}

#[test]
fn governance_is_collected() {
    let got = collect(&base(), today()).expect("collect");
    assert_eq!(got.governance.path, GOVERNANCE);
    assert_eq!(got.governance.text, "= Governance");
    assert_eq!(got.governance.git_ref, MAIN_SHA);
}

#[test]
fn missing_governance_is_fatal() {
    let up = FakeUpstream::new()
        .with_main_file(OUTLINE, "= Outline")
        .with_main_file(PROCESS, "= Process");
    assert!(collect(&up, today()).is_err());
}

#[test]
fn odd_stem_is_skipped() {
    let path = "spec/sdrs/sdr-7-a\"b.adoc";
    let up = base()
        .with_mr(mr(3, &[REVIEW]), &[path])
        .with_mr_file(3, path, "= Odd");
    let got = collect(&up, today()).expect("collect");
    assert!(got.sdrs.is_empty());
    assert_eq!(got.annotations.len(), 1);
    assert!(got.annotations[0].message.contains("unsupported file name"));
    assert_eq!(got.annotations[0].file, path);
}
