//! Tests for [`acdc_spec_site::GitClone`] against throwaway repositories.
#![allow(clippy::expect_used)]

mod support;

use std::{collections::BTreeSet, fs, path::Path, process::Command};

use acdc_spec_site::{EntryKind, Error, GitClone, TreeEntry, Upstream, collect};
use chrono::NaiveDate;
use support::git::{Content, DEFAULT_DATE, FixtureRepo};
use tempfile::TempDir;

/// A merge request list with one entry per `(iid, sha)`.
fn mrs_json(mrs: &[(u64, &str)]) -> String {
    let entries: Vec<String> = mrs
        .iter()
        .map(|(iid, sha)| {
            format!(
                r#"{{"iid":{iid},"title":"MR","description":null,"draft":false,"labels":["requires SDR"],
"merge_after":null,"blocking_discussions_resolved":true,"author":{{"name":"A"}},
"web_url":"https://example.test/{iid}","sha":"{sha}"}}"#
            )
        })
        .collect();
    format!("[{}]", entries.join(","))
}

fn open(repo: &FixtureRepo, mrs: &[(u64, &str)]) -> (GitClone, TempDir) {
    open_at(repo.path(), mrs)
}

/// Like [`open`], for the repository at `path`.
fn open_at(path: &Path, mrs: &[(u64, &str)]) -> (GitClone, TempDir) {
    let dir = TempDir::new().expect("temp dir");
    let json = dir.path().join("mrs.json");
    fs::write(&json, mrs_json(mrs)).expect("write mrs.json");
    (GitClone::open(path, &json).expect("open"), dir)
}

#[test]
fn main_head_lists_and_reads_files() {
    let repo = FixtureRepo::new();
    let sha = repo.commit_on_main(
        &[
            ("spec/sdrs/sdr-001-a.adoc", "= A"),
            ("spec/sdrs/sdr-002-b.adoc", "= B"),
            ("spec/outline.adoc", "= Outline"),
        ],
        "2025-01-02T00:00:00Z",
    );
    let (clone, _dir) = open(&repo, &[]);
    assert_eq!(clone.main_head().expect("head"), sha);
    assert_eq!(
        clone.list_dir("spec/sdrs").expect("list"),
        ["spec/sdrs/sdr-001-a.adoc", "spec/sdrs/sdr-002-b.adoc"]
    );
    assert_eq!(
        clone.file("spec/sdrs/sdr-001-a.adoc", &sha).expect("file"),
        "= A"
    );
}

#[test]
fn added_on_is_the_commit_that_added_the_file() {
    let repo = FixtureRepo::new();
    repo.commit_on_main(&[("a.adoc", "1")], "2025-01-02T00:00:00Z");
    repo.commit_on_main(&[("b.adoc", "1"), ("a.adoc", "2")], "2025-03-04T00:00:00Z");
    let (clone, _dir) = open(&repo, &[]);
    assert_eq!(
        clone.added_on("b.adoc").expect("date"),
        NaiveDate::from_ymd_opt(2025, 3, 4).expect("date")
    );
    assert_eq!(
        clone.added_on("a.adoc").expect("date"),
        NaiveDate::from_ymd_opt(2025, 1, 2).expect("date")
    );
    assert!(clone.added_on("missing.adoc").is_err());
}

/// Set in the copy of [`added_on_is_the_utc_day`] that runs with `TZ` far from UTC.
const TZ_CHILD: &str = "ACDC_SPEC_SITE_TZ_CHILD";

#[test]
fn added_on_is_the_utc_day() {
    // `format-local` follows `TZ`, so the runner must pin it. The check runs again in a child of
    // this test binary, in New York, where the late commit falls on the day before its UTC day.
    if std::env::var_os(TZ_CHILD).is_none() {
        let child = Command::new(std::env::current_exe().expect("the test binary"))
            .args(["--exact", "added_on_is_the_utc_day"])
            .env("TZ", "America/New_York")
            .env(TZ_CHILD, "1")
            .output()
            .expect("run the child");
        let stdout = String::from_utf8_lossy(&child.stdout);
        assert!(
            child.status.success() && stdout.contains("1 passed"),
            "{stdout}\n{}",
            String::from_utf8_lossy(&child.stderr)
        );
        return;
    }
    let repo = FixtureRepo::new();
    // 23:30 at -05:00 is 04:30 the next day in UTC; 01:00 at +14:00 is 11:00 the day before.
    repo.commit_on_main(&[("late.adoc", "1")], "2025-03-04T23:30:00-05:00");
    repo.commit_on_main(&[("early.adoc", "1")], "2025-03-10T01:00:00+14:00");
    let (clone, _dir) = open(&repo, &[]);
    assert_eq!(
        clone.added_on("late.adoc").expect("date"),
        NaiveDate::from_ymd_opt(2025, 3, 5).expect("date")
    );
    assert_eq!(
        clone.added_on("early.adoc").expect("date"),
        NaiveDate::from_ymd_opt(2025, 3, 9).expect("date")
    );
}

/// Set in the copy of [`inherited_repository_variables_are_ignored`] that runs with `GIT_DIR` set.
const GIT_DIR_CHILD: &str = "ACDC_SPEC_SITE_GIT_DIR_CHILD";

#[test]
fn inherited_repository_variables_are_ignored() {
    // Under a git hook, git sets `GIT_DIR` and friends for its children, and they'd redirect
    // every `git -C <repo>`. The check runs again in a child with a bogus `GIT_DIR` and `GIT_INDEX_FILE`.
    if std::env::var_os(GIT_DIR_CHILD).is_none() {
        let child = Command::new(std::env::current_exe().expect("the test binary"))
            .args(["--exact", "inherited_repository_variables_are_ignored"])
            .env("GIT_DIR", "/nonexistent/acdc-spec-site")
            .env("GIT_INDEX_FILE", "/nonexistent/acdc-spec-site-index")
            .env(GIT_DIR_CHILD, "1")
            .output()
            .expect("run the child");
        let stdout = String::from_utf8_lossy(&child.stdout);
        assert!(
            child.status.success() && stdout.contains("1 passed"),
            "{stdout}\n{}",
            String::from_utf8_lossy(&child.stderr)
        );
        return;
    }
    let repo = FixtureRepo::new();
    repo.commit_on_main(&[("a.adoc", "1")], "2025-01-02T00:00:00Z");
    let (clone, _dir) = open(&repo, &[]);
    assert_eq!(
        clone.added_on("a.adoc").expect("date"),
        NaiveDate::from_ymd_opt(2025, 1, 2).expect("date")
    );
}

#[test]
fn new_files_lists_only_files_the_mr_adds() {
    let repo = FixtureRepo::new();
    repo.commit_on_main(&[("old.adoc", "1")], "2025-01-02T00:00:00Z");
    let sha = repo.mr_commit(7, &[("old.adoc", "changed"), ("new.adoc", "n")]);
    // Main moves on after the branch point; its additions aren't the MR's.
    repo.commit_on_main(&[("later.adoc", "l")], "2025-02-02T00:00:00Z");
    let (clone, _dir) = open(&repo, &[(7, &sha)]);
    assert_eq!(clone.new_files(7).expect("new files"), ["new.adoc"]);
}

#[test]
fn new_files_counts_a_moved_file_as_added() {
    let repo = FixtureRepo::new();
    repo.commit_entries_on_main(
        &[
            ("spec/sdrs/figure.png", Content::Bytes(BINARY)),
            (
                "spec/sdrs/sdr-001-a.adoc",
                Content::Text("= A\n\nA decision, unchanged by the move.\n"),
            ),
        ],
        DEFAULT_DATE,
    );
    // Unchanged content: git's rename detection would report both moves as renames.
    let sha = repo.mr_moves(
        7,
        &[
            ("spec/sdrs/figure.png", "spec/sdrs/sdr-001/figure.png"),
            ("spec/sdrs/sdr-001-a.adoc", "spec/sdrs/sdr-002-a.adoc"),
        ],
    );
    let (clone, _dir) = open(&repo, &[(7, &sha)]);
    assert_eq!(
        clone.new_files(7).expect("new files"),
        ["spec/sdrs/sdr-001/figure.png", "spec/sdrs/sdr-002-a.adoc"]
    );
}

#[test]
fn file_reads_the_mr_version() {
    let repo = FixtureRepo::new();
    let main = repo.commit_on_main(&[("a.adoc", "main")], "2025-01-02T00:00:00Z");
    let sha = repo.mr_commit(3, &[("a.adoc", "mr")]);
    let (clone, _dir) = open(&repo, &[(3, &sha)]);
    assert_eq!(clone.file("a.adoc", &sha).expect("mr"), "mr");
    assert_eq!(clone.file("a.adoc", &main).expect("main"), "main");
}

#[test]
fn symlink_arrives_as_text() {
    let repo = FixtureRepo::new();
    repo.commit_on_main(&[("a.adoc", "x")], "2025-01-02T00:00:00Z");
    let sha = repo.symlink_in_mr(4, "spec/sdrs/sdr-009-s.adoc", "/etc/passwd");
    let (clone, _dir) = open(&repo, &[(4, &sha)]);
    assert_eq!(
        clone.file("spec/sdrs/sdr-009-s.adoc", &sha).expect("file"),
        "/etc/passwd"
    );
}

#[test]
fn non_hex_sha_is_never_passed_to_git() {
    let repo = FixtureRepo::new();
    repo.commit_on_main(&[("a.adoc", "x")], "2025-01-02T00:00:00Z");
    let (clone, _dir) = open(&repo, &[(5, "--output=/tmp/x")]);
    let leaked = Path::new("/tmp/x");
    let _ = fs::remove_file(leaked);
    assert!(matches!(clone.new_files(5), Err(Error::Git(_))));
    assert!(!leaked.exists());
}

#[test]
fn file_takes_only_a_full_sha() {
    let repo = FixtureRepo::new();
    let sha = repo.commit_on_main(&[("a.adoc", "x")], DEFAULT_DATE);
    let (clone, _dir) = open(&repo, &[]);
    assert_eq!(clone.file("a.adoc", &sha).expect("full sha"), "x");
    let short: String = sha.chars().take(7).collect();
    for git_ref in ["main", "HEAD", &short, &sha.to_uppercase(), "--output=x"] {
        assert!(
            matches!(clone.file("a.adoc", git_ref), Err(Error::Git(_))),
            "{git_ref} was passed to git"
        );
    }
}

#[test]
fn non_ascii_paths_come_back_as_written() {
    let repo = FixtureRepo::new();
    repo.commit_on_main(&[("spec/sdrs/sdr-012-café.adoc", "= Café")], DEFAULT_DATE);
    let sha = repo.mr_commit(8, &[("spec/sdrs/sdr-013-naïve.adoc", "= Naïve")]);
    let (clone, _dir) = open(&repo, &[(8, &sha)]);
    assert_eq!(
        clone.list_dir("spec/sdrs").expect("list"),
        ["spec/sdrs/sdr-012-café.adoc"]
    );
    assert_eq!(
        clone.new_files(8).expect("new files"),
        ["spec/sdrs/sdr-013-naïve.adoc"]
    );
}

#[test]
fn a_non_utf8_path_is_listed_lossily() {
    let repo = FixtureRepo::new();
    repo.commit_on_main(&[("spec/sdrs/sdr-001-a.adoc", "= A")], DEFAULT_DATE);
    repo.commit_raw_path_on_main(b"spec/sdrs/sdr-014-caf\xe9.adoc", "= L", DEFAULT_DATE);
    let (clone, _dir) = open(&repo, &[]);
    assert_eq!(
        clone.list_dir("spec/sdrs").expect("list"),
        [
            "spec/sdrs/sdr-001-a.adoc",
            "spec/sdrs/sdr-014-caf\u{fffd}.adoc"
        ]
    );
}

#[test]
fn sdrs_with_unsupported_names_are_skipped_with_a_warning() {
    let repo = FixtureRepo::new();
    repo.commit_on_main(
        &[
            ("spec/outline.adoc", "= Outline"),
            ("process/sdr-process.adoc", "= Process"),
            ("process/governance.adoc", "= Governance"),
            ("spec/sdrs/sdr-012-café.adoc", "= Café"),
        ],
        DEFAULT_DATE,
    );
    repo.commit_raw_path_on_main(b"spec/sdrs/sdr-014-caf\xe9.adoc", "= L", DEFAULT_DATE);
    let sha = repo.mr_commit(8, &[("spec/sdrs/sdr-013-naïve.adoc", "= Naïve")]);
    let (clone, _dir) = open(&repo, &[(8, &sha)]);
    let today = NaiveDate::from_ymd_opt(2025, 6, 1).expect("date");
    let got = collect(&clone, today).expect("collect");
    assert!(got.sdrs.is_empty(), "{:?}", got.sdrs);
    let skipped: Vec<(&str, &str)> = got
        .annotations
        .iter()
        .map(|a| (a.file.as_str(), a.message.as_str()))
        .collect();
    assert_eq!(
        skipped,
        [
            (
                "spec/sdrs/sdr-012-café.adoc",
                "skipped spec/sdrs/sdr-012-café.adoc: unsupported file name"
            ),
            (
                "spec/sdrs/sdr-014-caf\u{fffd}.adoc",
                "skipped spec/sdrs/sdr-014-caf\u{fffd}.adoc: unsupported file name"
            ),
            (
                "spec/sdrs/sdr-013-naïve.adoc",
                "skipped spec/sdrs/sdr-013-naïve.adoc: unsupported file name"
            ),
        ]
    );
}

#[test]
fn unknown_sha_is_an_error() {
    let repo = FixtureRepo::new();
    repo.commit_on_main(&[("a.adoc", "x")], "2025-01-02T00:00:00Z");
    let (clone, _dir) = open(&repo, &[(6, &"a".repeat(40))]);
    assert!(matches!(clone.new_files(6), Err(Error::Git(_))));
    assert!(matches!(clone.new_files(99), Err(Error::Git(_))));
}

/// Bytes that are neither text nor UTF-8: a PNG signature, a NUL and invalid sequences.
const BINARY: &[u8] = b"\x89PNG\r\n\x1a\n\0\xff\xfe\xc3(\0end";

#[test]
fn tree_reports_kinds_and_sizes() {
    let repo = FixtureRepo::new();
    let submodule = "a".repeat(40);
    let sha = repo.commit_entries_on_main(
        &[
            ("spec/sdrs/a.png", Content::Bytes(BINARY)),
            ("spec/sdrs/nested/b.svg", Content::Text("<svg/>")),
            ("spec/sdrs/link.png", Content::Symlink("a.png")),
            ("spec/sdrs/sub", Content::Gitlink(&submodule)),
            ("spec/sdrsx/c.png", Content::Text("outside")),
            ("spec/outline.adoc", Content::Text("= Outline")),
        ],
        DEFAULT_DATE,
    );
    let (clone, _dir) = open(&repo, &[]);
    let entry = |path: &str, kind, size| TreeEntry {
        path: path.to_string(),
        kind,
        size,
    };
    let png_size = u64::try_from(BINARY.len()).expect("small");
    let expected = [
        entry("spec/sdrs/a.png", EntryKind::Regular, Some(png_size)),
        entry("spec/sdrs/link.png", EntryKind::Symlink, Some(5)),
        entry("spec/sdrs/nested/b.svg", EntryKind::Regular, Some(6)),
        entry("spec/sdrs/sub", EntryKind::Submodule, None),
    ];
    let every = |_: &str| true;
    assert_eq!(
        clone.tree(&sha, "spec/sdrs", &every).expect("tree"),
        expected
    );
    assert_eq!(
        clone.tree(&sha, "spec/sdrs/", &every).expect("tree"),
        expected
    );
    assert_eq!(clone.tree(&sha, "spec/missing", &every).expect("tree"), []);
    let [png, link, ..] = expected.clone();
    assert_eq!(
        clone
            .tree(&sha, "spec/sdrs", &|path| {
                ["spec/sdrs/a.png", "spec/sdrs/link.png"].contains(&path)
            })
            .expect("tree"),
        [png, link]
    );
    let short: String = sha.chars().take(7).collect();
    for git_ref in ["main", "HEAD", &short, &sha.to_uppercase(), "--output=x"] {
        assert!(
            matches!(clone.tree(git_ref, "spec/sdrs", &every), Err(Error::Git(_))),
            "{git_ref} was passed to git"
        );
    }
}

/// Runs `git -C <repo> <args>` without user or system configuration, and returns its output.
fn git_in(repo: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("run git");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).expect("utf-8")
}

/// The objects reachable from `rev` that the partial clone at `clone` doesn't hold. Listing them
/// fetches nothing.
fn missing_objects(clone: &Path, rev: &str) -> BTreeSet<String> {
    git_in(clone, &["rev-list", "--objects", "--missing=print", rev])
        .lines()
        .filter_map(|line| line.strip_prefix('?'))
        .map(String::from)
        .collect()
}

/// The blob limit of the partial clones below: `big` blobs are left out, `BINARY` isn't.
const BLOB_LIMIT: usize = 64;

/// A blob one byte too big for a partial clone with [`BLOB_LIMIT`], filled with `fill`.
fn big(fill: u8) -> Vec<u8> {
    vec![fill; BLOB_LIMIT + 1]
}

#[test]
fn tree_in_a_partial_clone_sizes_only_what_it_holds() {
    let repo = FixtureRepo::new();
    let (png, notes) = (big(b'p'), big(b'n'));
    let sha = repo.commit_entries_on_main(
        &[
            ("spec/sdrs/big.png", Content::Bytes(&png)),
            ("spec/sdrs/notes.txt", Content::Bytes(&notes)),
            ("spec/sdrs/small.png", Content::Bytes(BINARY)),
        ],
        DEFAULT_DATE,
    );
    let blob = |path: &str| repo.object_id(&format!("{sha}:{path}"));
    let clone_dir = repo.partial_clone(BLOB_LIMIT);
    let left_out: BTreeSet<String> = ["spec/sdrs/big.png", "spec/sdrs/notes.txt"]
        .map(blob)
        .into();
    assert_eq!(missing_objects(clone_dir.path(), &sha), left_out);

    let (clone, _dir) = open_at(clone_dir.path(), &[]);
    let entry = |path: &str, size| TreeEntry {
        path: path.to_string(),
        kind: EntryKind::Regular,
        size,
    };
    let png_size = u64::try_from(BINARY.len()).expect("small");
    assert_eq!(
        clone
            .tree(&sha, "spec/sdrs", &|path| {
                ["spec/sdrs/big.png", "spec/sdrs/small.png"].contains(&path)
            })
            .expect("tree"),
        [
            entry("spec/sdrs/big.png", None),
            entry("spec/sdrs/small.png", Some(png_size)),
        ]
    );
    assert_eq!(
        missing_objects(clone_dir.path(), &sha),
        left_out,
        "sizing fetched a blob the clone left out"
    );
}

#[test]
fn reading_what_a_partial_clone_left_out_fails_without_fetching() {
    let repo = FixtureRepo::new();
    let (png, doc) = (big(b'p'), big(b'd'));
    let sha = repo.commit_entries_on_main(
        &[
            ("spec/sdrs/big.png", Content::Bytes(&png)),
            ("spec/sdrs/sdr-001-big.adoc", Content::Bytes(&doc)),
            ("spec/sdrs/small.png", Content::Bytes(BINARY)),
        ],
        DEFAULT_DATE,
    );
    let clone_dir = repo.partial_clone(BLOB_LIMIT);
    let left_out = missing_objects(clone_dir.path(), &sha);
    assert_eq!(left_out.len(), 2);

    let (clone, _dir) = open_at(clone_dir.path(), &[]);
    assert_eq!(
        clone.blob("spec/sdrs/small.png", &sha).expect("blob"),
        BINARY
    );
    assert!(matches!(
        clone.blob("spec/sdrs/big.png", &sha),
        Err(Error::Git(_))
    ));
    assert!(matches!(
        clone.file("spec/sdrs/sdr-001-big.adoc", &sha),
        Err(Error::Git(_))
    ));
    assert_eq!(
        missing_objects(clone_dir.path(), &sha),
        left_out,
        "reading fetched a blob the clone left out"
    );
}

#[test]
fn blob_returns_exact_bytes() {
    let repo = FixtureRepo::new();
    let main =
        repo.commit_entries_on_main(&[("spec/sdrs/a.png", Content::Bytes(BINARY))], DEFAULT_DATE);
    let mr = repo.mr_commit_entries(
        9,
        &[
            ("spec/sdrs/a.png", Content::Bytes(b"mr\0bytes")),
            ("spec/sdrs/link.png", Content::Symlink("/etc/passwd")),
        ],
    );
    let (clone, _dir) = open(&repo, &[(9, &mr)]);
    assert_eq!(clone.blob("spec/sdrs/a.png", &main).expect("main"), BINARY);
    assert_eq!(
        clone.blob("spec/sdrs/a.png", &mr).expect("mr"),
        b"mr\0bytes"
    );
    // A symlink's blob is its target, never the file it points at.
    assert_eq!(
        clone.blob("spec/sdrs/link.png", &mr).expect("link"),
        b"/etc/passwd"
    );
    assert!(matches!(
        clone.blob("spec/sdrs/missing.png", &main),
        Err(Error::Git(_))
    ));
    let short: String = main.chars().take(7).collect();
    for git_ref in ["main", "HEAD", &short, &main.to_uppercase(), "--output=x"] {
        assert!(
            matches!(clone.blob("spec/sdrs/a.png", git_ref), Err(Error::Git(_))),
            "{git_ref} was passed to git"
        );
    }
}
