//! Tests for [`acdc_spec_site::stage`] and the escaping it relies on.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::expect_used,
    clippy::indexing_slicing
)]

mod support;

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use acdc_spec_site::{
    Annotation, GitClone, IndexRow, PageEntry, PageKind, collect, escape_attribute, passthrough,
    stage,
};
use chrono::NaiveDate;
use serde_json::json;
use support::{
    acdc_bin, check_snapshot,
    git::{Content, FixtureRepo},
};
use tempfile::TempDir;

const PAGES_SNAPSHOT: &str = "tests/fixtures/expected/stage/pages.json";
const TEMPLATE_SNAPSHOT: &str = "tests/fixtures/expected/stage/sdr-template.adoc";

#[test]
fn escape_attribute_covers_markup_quotes_at_sign_and_breaks() {
    assert_eq!(
        escape_attribute("<b>\"Jo\" & 'Al'</b>@\r\n{x}"),
        "&lt;b&gt;&quot;Jo&quot; &amp; &#39;Al&#39;&lt;/b&gt;&#64;  {x}"
    );
    assert_eq!(escape_attribute("a\tb"), "a b");
}

#[test]
fn escape_attribute_turns_every_control_character_into_a_space() {
    assert_eq!(escape_attribute("a\0b\u{7f}c\u{85}d"), "a b c d");
}

#[test]
fn passthrough_escapes_closing_brackets() {
    assert_eq!(passthrough("a]b"), "pass:[a&#93;b]");
    assert_eq!(passthrough("plain"), "pass:[plain]");
}

#[test]
fn passthrough_output_for_hostile_text() {
    let cases = [
        ("x\ny", "pass:[x y]"),
        ("x\r\n\r\ny", "pass:[x    y]"),
        (
            "x\n\n++++\n<script>\n++++\ny",
            "pass:[x  &#43;&#43;&#43;&#43; &lt;script&gt; &#43;&#43;&#43;&#43; y]",
        ),
        ("trail\\", "pass:[trail&#92;]"),
        ("{doctitle}", "pass:[&#123;doctitle&#125;]"),
        (">>", "pass:[&gt;&gt;]"),
        (
            "link:javascript:x[y]",
            "pass:[link:javascript:x&#91;y&#93;]",
        ),
        ("<b>", "pass:[&lt;b&gt;]"),
        ("+++x+++", "pass:[&#43;&#43;&#43;x&#43;&#43;&#43;]"),
        ("a\0b", "pass:[a b]"),
        ("\"'&", "pass:[&quot;&#39;&amp;]"),
        ("", "pass:[]"),
    ];
    for (input, expected) in cases {
        assert_eq!(passthrough(input), expected, "{input:?}");
    }
}

/// Renders `source` with the real `acdc`, the way `build.sh` renders the index: merge request
/// text reaches a page through [`passthrough`] there. Only the safe mode matters for how body
/// text renders, so no other `build.sh` flag is copied here to drift.
fn render_index_page(source: &str) -> String {
    let dir = TempDir::new().unwrap();
    let input = dir.path().join("index.adoc");
    let output = dir.path().join("index.html");
    fs::write(&input, source).unwrap();
    let run = Command::new(acdc_bin())
        .args(["convert", "-S", "safe", "-o"])
        .arg(&output)
        .arg(&input)
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "acdc failed\n{}",
        String::from_utf8_lossy(&run.stderr)
    );
    fs::read_to_string(&output).unwrap()
}

#[test]
#[ignore = "needs ACDC_BIN; run with --run-ignored all"]
fn passthrough_text_renders_as_literal_text() {
    let hostile = [
        "x\n\n++++\n<script>alert(1)</script>\n++++\ny",
        "trail\\",
        "a]b [c] {doctitle} >> link:javascript:x[y] <b>bold</b> +++<i>+++",
        "",
    ];
    let line: String = hostile
        .iter()
        .map(|t| passthrough(t))
        .collect::<Vec<_>>()
        .join(" ");
    let source = format!("= T\n\n{line} *bold* end\n");
    let page = render_index_page(&source);
    // No docinfo here, so nothing after the content opens loads the site's script.
    let start = page.find(r#"<div id="content">"#).expect("the content");
    let html = &page[start..];
    assert!(!html.contains("<script"), "{html}");
    assert!(!html.contains("<b>"), "{html}");
    assert!(!html.contains("<i>"), "{html}");
    assert!(
        html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"),
        "{html}"
    );
    assert!(html.contains("&#123;doctitle&#125;"), "{html}");
    assert!(html.contains("link:javascript:x&#91;y&#93;"), "{html}");
    assert!(html.contains("&lt;b&gt;bold&lt;/b&gt;"), "{html}");
    assert!(html.contains("trail&#92;"), "{html}");
    assert!(html.contains("<strong>bold</strong> end"), "{html}");
}

struct Staged {
    _repo: FixtureRepo,
    _work: TempDir,
    out: PathBuf,
    annotations: Vec<Annotation>,
}

fn fixture() -> Staged {
    let repo = FixtureRepo::new();
    repo.commit_on_main(
        &[
            (
                "spec/sdrs/sdr-001-first.adoc",
                "= SDR-1: First *thing*\n\nBody.\n",
            ),
            ("spec/sdrs/sdr-template.adoc", "= Upstream template\n"),
            (
                "spec/outline.adoc",
                "= Outline\nAda Lovelace; Grace Hopper\n\nText.\n",
            ),
            ("process/sdr-process.adoc", "= Process\n"),
            ("process/governance.adoc", "= Governance\n"),
        ],
        "2026-10-01T00:00:00Z",
    );
    repo.commit_on_main(
        &[("spec/sdrs/sdr-002-second.adoc", "= SDR-2: Second\n")],
        "2026-11-20T00:00:00Z",
    );
    let in_review = repo.mr_commit(
        61,
        &[("spec/sdrs/sdr-020-review.adoc", "= SDR-20: In review\n")],
    );
    let draft = repo.mr_commit(62, &[("spec/sdrs/sdr-021-draft.adoc", "= SDR-21: Draft\n")]);
    let hold = repo.mr_commit(63, &[("spec/sdrs/sdr-022-hold.adoc", "= SDR-22: Hold\n")]);
    let submitted = repo.mr_commit(64, &[("spec/sdrs/sdr-030-same.adoc", "= SDR-30: One\n")]);
    let blocked = repo.mr_commit(65, &[("spec/sdrs/sdr-030-same.adoc", "= SDR-30: Two\n")]);

    let mr = |iid: u64, sha: &str, labels: &[&str], draft: bool, after: Option<&str>, ok: bool| {
        json!({
            "iid": iid, "title": format!("MR {iid}"), "description": null, "draft": draft,
            "labels": labels, "merge_after": after, "blocking_discussions_resolved": ok,
            "author": {"name": if iid == 61 { "Ann <b>\"O'Neil\"</b> & @x" } else { "Bob" }},
            "web_url": format!("https://evil.example/{iid}"), "sha": sha,
        })
    };
    let review = ["requires SDR"];
    let mut in_review_mr = mr(
        61,
        &in_review,
        &review,
        false,
        Some("2026-12-08T12:00:00Z"),
        true,
    );
    in_review_mr["description"] = json!("Intro\nReview window opened: 2026-11-24\n");
    let mrs = json!([
        in_review_mr,
        mr(62, &draft, &review, true, None, true),
        mr(
            63,
            &hold,
            &["requires SDR", "status::hold"],
            false,
            None,
            true
        ),
        mr(64, &submitted, &review, false, None, true),
        mr(
            65,
            &blocked,
            &review,
            false,
            Some("2026-12-09T12:00:00Z"),
            false
        ),
    ]);

    stage_repo(repo, &mrs)
}

/// Collects `repo` with the merge requests `mrs` and stages it.
fn stage_repo(repo: FixtureRepo, mrs: &serde_json::Value) -> Staged {
    let work = TempDir::new().expect("temp dir");
    let mrs_path = work.path().join("mrs.json");
    fs::write(&mrs_path, mrs.to_string()).expect("write mrs.json");
    let clone = GitClone::open(repo.path(), &mrs_path).expect("open");
    let today = NaiveDate::from_ymd_opt(2026, 12, 4).expect("date");
    let collected = collect(&clone, today).expect("collect");
    let out = work.path().join("staged");
    stage(&collected, &out, today).expect("stage");
    Staged {
        _repo: repo,
        _work: work,
        out,
        annotations: collected.annotations,
    }
}

/// The files under `dir`, relative to it and spelled with `/` on every platform.
fn files(dir: &Path) -> BTreeSet<String> {
    fn walk(root: &Path, dir: &Path, found: &mut BTreeSet<String>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(root, &path, found);
            } else {
                let relative = path.strip_prefix(root).unwrap();
                found.insert(
                    relative
                        .iter()
                        .map(|part| part.to_string_lossy())
                        .collect::<Vec<_>>()
                        .join("/"),
                );
            }
        }
    }
    let mut found = BTreeSet::new();
    walk(dir, dir, &mut found);
    found
}

fn entries(staged: &Staged) -> Vec<PageEntry> {
    serde_json::from_str(&fs::read_to_string(staged.out.join("pages.json")).unwrap()).unwrap()
}

#[test]
fn stage_writes_the_layout_and_snapshots() {
    let staged = fixture();
    let expected: BTreeSet<String> = [
        "governance.adoc",
        "index.adoc",
        "index.json",
        "mr/61/sdrs/sdr-020-review.adoc",
        "mr/62/sdrs/sdr-021-draft.adoc",
        "mr/64/sdrs/sdr-030-same.adoc",
        "mr/65/sdrs/sdr-030-same-mr65.adoc",
        "pages.json",
        "sdr-process.adoc",
        "sdrs/sdr-001-first.adoc",
        "sdrs/sdr-002-second.adoc",
        "sdrs/sdr-template.adoc",
    ]
    .map(String::from)
    .into();
    assert_eq!(files(&staged.out), expected);

    let outs: Vec<(String, String)> = entries(&staged)
        .into_iter()
        .map(|e| (e.source, e.out))
        .collect();
    assert!(outs.contains(&("sdrs/index.adoc".into(), "sdrs/index.html".into())));
    assert!(outs.contains(&("index.adoc".into(), "index.html".into())));

    let pages = fs::read_to_string(staged.out.join("pages.json")).unwrap();
    check_snapshot(&pages, PAGES_SNAPSHOT);
    let template = fs::read_to_string(staged.out.join("sdrs/sdr-template.adoc")).unwrap();
    check_snapshot(&template, TEMPLATE_SNAPSHOT);

    let rows: Vec<IndexRow> =
        serde_json::from_str(&fs::read_to_string(staged.out.join("index.json")).unwrap()).unwrap();
    let first = &rows[0];
    assert_eq!((first.number, first.stem.as_str()), (1, "sdr-001-first"));
    assert_eq!(first.title, "First thing");
    assert!(first.review.is_none());
    let review = rows.iter().find(|r| r.number == 20).unwrap();
    assert_eq!(
        review.review.as_ref().unwrap().author,
        "Ann <b>\"O'Neil\"</b> & @x"
    );
}

#[test]
fn every_entry_carries_exactly_its_kinds_attributes() {
    let staged = fixture();
    let entries = entries(&staged);
    let kinds: BTreeSet<_> = entries.iter().map(|e| format!("{:?}", e.kind)).collect();
    assert_eq!(kinds.len(), 5, "{kinds:?}");
    for entry in &entries {
        let have: BTreeSet<&str> = entry.attributes.keys().map(String::as_str).collect();
        let want: BTreeSet<&str> = entry.kind.attribute_names().iter().copied().collect();
        assert_eq!(have, want, "{} ({:?})", entry.source, entry.kind);
    }
    let review = entries
        .iter()
        .find(|e| e.source == "mr/61/sdrs/sdr-020-review.adoc")
        .unwrap();
    assert_eq!(review.kind, PageKind::InReview);
    let author = &review.attributes["proposed-by"];
    assert_eq!(
        author,
        "Ann &lt;b&gt;&quot;O&#39;Neil&quot;&lt;/b&gt; &amp; &#64;x"
    );
    assert_eq!(
        review.attributes["merge-request"],
        "https://gitlab.eclipse.org/eclipse/asciidoc-lang/asciidoc-lang/-/merge_requests/61"
    );
}

/// The largest image the site embeds.
const TWO_MIB: usize = 2 * 1024 * 1024;
const MAIN_DIAGRAM: &[u8] = b"main diagram\0\xff";
const MAIN_FIGURE: &str = "<svg>main figure</svg>";
const MAIN_LATE: &[u8] = b"main late";
const MAIN_ART: &[u8] = b"main art";
const MR61_PROPOSAL: &[u8] = b"mr61 proposal\0";
const MR61_FLOW: &str = "<svg>mr61 flow</svg>";
const MR61_LATE: &[u8] = b"mr61 late";
const MR61_INNER: &[u8] = b"mr61 inner";
const MR62_PROPOSAL: &[u8] = b"mr62 proposal\0";
const MR63_ONLY: &[u8] = b"mr63 only";
const MR64_HOLD: &[u8] = b"mr64 hold";

/// A merge request with the review label and any `extra` labels.
fn review_mr(iid: u64, sha: &str, extra: &[&str]) -> serde_json::Value {
    let mut labels = vec!["requires SDR"];
    labels.extend_from_slice(extra);
    json!({
        "iid": iid, "title": format!("MR {iid}"), "description": null, "draft": false,
        "labels": labels, "merge_after": null, "blocking_discussions_resolved": true,
        "author": {"name": "Bob"}, "web_url": format!("https://example.test/{iid}"), "sha": sha,
    })
}

/// `main` with images, odd entries and files that aren't images, and merge requests that add
/// their own. After the merge requests branch, `main` adds two images at paths `!61` adds too.
fn image_fixture() -> Staged {
    let repo = FixtureRepo::new();
    let big = vec![0_u8; TWO_MIB + 1];
    let edge = vec![1_u8; TWO_MIB];
    let submodule = "b".repeat(40);
    repo.commit_entries_on_main(
        &[
            ("spec/outline.adoc", Content::Text("= Outline\n")),
            ("process/sdr-process.adoc", Content::Text("= Process\n")),
            ("process/governance.adoc", Content::Text("= Governance\n")),
            (
                "spec/sdrs/sdr-001-first.adoc",
                Content::Text("= SDR-1: First\n"),
            ),
            ("spec/sdrs/diagram.png", Content::Bytes(MAIN_DIAGRAM)),
            ("spec/sdrs/sdr-001/figure.SVG", Content::Text(MAIN_FIGURE)),
            ("spec/sdrs/edge.png", Content::Bytes(&edge)),
            // Images that are skipped with a warning.
            ("spec/sdrs/big.png", Content::Bytes(&big)),
            ("spec/sdrs/link.png", Content::Symlink("diagram.png")),
            ("spec/sdrs/sub.png", Content::Gitlink(&submodule)),
            ("spec/sdrs/-dash.png", Content::Text("dash")),
            ("spec/sdrs/a b.png", Content::Text("space")),
            ("spec/sdrs/café.png", Content::Text("accent")),
            (
                "spec/sdrs/index.adoc/x.png",
                Content::Text("clashes with the index"),
            ),
            // Files that aren't images, skipped silently.
            ("spec/sdrs/run.sh", Content::Text("echo run")),
            ("spec/sdrs/page.html", Content::Text("<p>page</p>")),
            ("spec/sdrs/diagram.png.sh", Content::Text("echo png")),
            (
                "spec/sdrs/shot.png/readme.txt",
                Content::Text("a folder named like an image"),
            ),
        ],
        "2026-10-01T00:00:00Z",
    );
    let mr61 = repo.mr_commit_entries(
        61,
        &[
            (
                "spec/sdrs/sdr-020-review.adoc",
                Content::Text("= SDR-20: Review\n"),
            ),
            ("spec/sdrs/proposal.png", Content::Bytes(MR61_PROPOSAL)),
            ("spec/sdrs/sdr-020/flow.svg", Content::Text(MR61_FLOW)),
            ("spec/sdrs/late.png", Content::Bytes(MR61_LATE)),
            ("spec/sdrs/art.png/inner.png", Content::Bytes(MR61_INNER)),
            ("spec/sdrs/evil.png", Content::Symlink("/etc/passwd")),
            ("spec/sdrs/tool.sh", Content::Text("echo tool")),
        ],
    );
    let mr62 = repo.mr_commit_entries(
        62,
        &[
            (
                "spec/sdrs/sdr-021-other.adoc",
                Content::Text("= SDR-21: Other\n"),
            ),
            ("spec/sdrs/proposal.png", Content::Bytes(MR62_PROPOSAL)),
        ],
    );
    // An image without an SDR, and an SDR on hold: neither merge request stages anything.
    let mr63 = repo.mr_commit_entries(63, &[("spec/sdrs/only63.png", Content::Bytes(MR63_ONLY))]);
    let mr64 = repo.mr_commit_entries(
        64,
        &[
            (
                "spec/sdrs/sdr-022-hold.adoc",
                Content::Text("= SDR-22: Hold\n"),
            ),
            ("spec/sdrs/hold.png", Content::Bytes(MR64_HOLD)),
        ],
    );
    repo.commit_entries_on_main(
        &[
            ("spec/sdrs/late.png", Content::Bytes(MAIN_LATE)),
            ("spec/sdrs/art.png", Content::Bytes(MAIN_ART)),
        ],
        "2026-11-20T00:00:00Z",
    );
    let mrs = json!([
        review_mr(61, &mr61, &[]),
        review_mr(62, &mr62, &[]),
        review_mr(63, &mr63, &[]),
        review_mr(64, &mr64, &["status::hold"]),
    ]);
    stage_repo(repo, &mrs)
}

/// The staged files under `prefix`, relative to it.
fn files_under(staged: &Staged, prefix: &str) -> BTreeSet<String> {
    files(&staged.out)
        .into_iter()
        .filter_map(|path| path.strip_prefix(prefix).map(String::from))
        .collect()
}

fn staged_bytes(staged: &Staged, relative: &str) -> Vec<u8> {
    fs::read(staged.out.join(relative)).unwrap_or_else(|e| panic!("{relative}: {e}"))
}

/// The image warnings, as `(file, message)`.
fn image_warnings(staged: &Staged) -> BTreeSet<(String, String)> {
    staged
        .annotations
        .iter()
        .map(|a| (a.file.clone(), a.message.clone()))
        .collect()
}

/// Main's images as staged beside the SDRs, relative to the folder.
const MAIN_IMAGES: [&str; 5] = [
    "art.png",
    "diagram.png",
    "edge.png",
    "late.png",
    "sdr-001/figure.SVG",
];

#[test]
fn main_images_are_staged_beside_accepted_sdrs() {
    let staged = image_fixture();
    let mut expected: BTreeSet<String> = MAIN_IMAGES.map(String::from).into();
    expected.extend(["sdr-001-first.adoc", "sdr-template.adoc"].map(String::from));
    assert_eq!(files_under(&staged, "sdrs/"), expected);
    assert_eq!(staged_bytes(&staged, "sdrs/diagram.png"), MAIN_DIAGRAM);
    assert_eq!(
        staged_bytes(&staged, "sdrs/sdr-001/figure.SVG"),
        MAIN_FIGURE.as_bytes()
    );
    assert_eq!(staged_bytes(&staged, "sdrs/late.png"), MAIN_LATE);
    // Exactly 2 MiB is still embedded.
    assert_eq!(staged_bytes(&staged, "sdrs/edge.png"), vec![1_u8; TWO_MIB]);
}

#[test]
fn mr_folder_holds_main_images_and_its_own() {
    let staged = image_fixture();
    let with = |own: &[&str]| -> BTreeSet<String> {
        MAIN_IMAGES
            .iter()
            .chain(own)
            .map(|p| (*p).to_string())
            .collect()
    };
    assert_eq!(
        files_under(&staged, "mr/61/sdrs/"),
        with(&["sdr-020-review.adoc", "proposal.png", "sdr-020/flow.svg"])
    );
    assert_eq!(
        files_under(&staged, "mr/62/sdrs/"),
        with(&["sdr-021-other.adoc", "proposal.png"])
    );
    assert_eq!(
        staged_bytes(&staged, "mr/61/sdrs/proposal.png"),
        MR61_PROPOSAL
    );
    assert_eq!(
        staged_bytes(&staged, "mr/62/sdrs/proposal.png"),
        MR62_PROPOSAL
    );
    for iid in [61, 62] {
        assert_eq!(
            staged_bytes(&staged, &format!("mr/{iid}/sdrs/diagram.png")),
            MAIN_DIAGRAM
        );
    }
    let pages: Vec<(String, String)> = entries(&staged)
        .into_iter()
        .filter(|e| e.kind == PageKind::InReview)
        .map(|e| (e.source, e.out))
        .collect();
    assert_eq!(
        pages,
        [
            (
                "mr/61/sdrs/sdr-020-review.adoc".to_string(),
                "sdrs/sdr-020-review.html".to_string()
            ),
            (
                "mr/62/sdrs/sdr-021-other.adoc".to_string(),
                "sdrs/sdr-021-other.html".to_string()
            ),
        ]
    );
}

#[test]
fn mr_image_reaches_no_other_folder() {
    let staged = image_fixture();
    let owners: [(&[u8], &str); 6] = [
        (MR61_PROPOSAL, "mr/61/"),
        (MR61_FLOW.as_bytes(), "mr/61/"),
        (MR61_LATE, "nowhere"),
        (MR61_INNER, "nowhere"),
        (MR62_PROPOSAL, "mr/62/"),
        (MR63_ONLY, "nowhere"),
    ];
    let mut seen = BTreeSet::new();
    for path in files(&staged.out) {
        let bytes = staged_bytes(&staged, &path);
        for (image, owner) in owners {
            if bytes == image {
                assert!(path.starts_with(owner), "{path} holds an image of {owner}");
                seen.insert(owner);
            }
        }
        assert_ne!(
            bytes, MR64_HOLD,
            "{path} holds the held merge request's image"
        );
    }
    assert_eq!(seen, BTreeSet::from(["mr/61/", "mr/62/"]));
    let folders: BTreeSet<String> = files_under(&staged, "mr/")
        .iter()
        .filter_map(|path| path.split('/').next().map(String::from))
        .collect();
    assert_eq!(
        folders,
        BTreeSet::from(["61".to_string(), "62".to_string()])
    );
}

#[test]
fn mr_image_at_a_main_path_loses_with_a_warning() {
    let staged = image_fixture();
    assert_eq!(staged_bytes(&staged, "mr/61/sdrs/late.png"), MAIN_LATE);
    assert_eq!(staged_bytes(&staged, "mr/61/sdrs/art.png"), MAIN_ART);
    let warnings = image_warnings(&staged);
    for (file, reason) in [
        ("spec/sdrs/late.png", "main has spec/sdrs/late.png"),
        ("spec/sdrs/art.png/inner.png", "main has spec/sdrs/art.png"),
    ] {
        let warning = (
            file.to_string(),
            format!("skipped {file} from !61: {reason}"),
        );
        assert!(warnings.contains(&warning), "{warning:?} in {warnings:#?}");
    }
}

#[test]
fn odd_images_are_skipped_with_a_warning() {
    let staged = image_fixture();
    let expected: BTreeSet<(String, String)> = [
        ("spec/sdrs/big.png", "on main", "larger than 2 MiB"),
        (
            "spec/sdrs/link.png",
            "on main",
            "a symlink, not a regular file",
        ),
        (
            "spec/sdrs/sub.png",
            "on main",
            "a submodule, not a regular file",
        ),
        ("spec/sdrs/-dash.png", "on main", "unsupported file name"),
        ("spec/sdrs/a b.png", "on main", "unsupported file name"),
        ("spec/sdrs/café.png", "on main", "unsupported file name"),
        (
            "spec/sdrs/index.adoc/x.png",
            "on main",
            "unsupported file name",
        ),
        (
            "spec/sdrs/evil.png",
            "from !61",
            "a symlink, not a regular file",
        ),
        (
            "spec/sdrs/late.png",
            "from !61",
            "main has spec/sdrs/late.png",
        ),
        (
            "spec/sdrs/art.png/inner.png",
            "from !61",
            "main has spec/sdrs/art.png",
        ),
    ]
    .iter()
    .map(|(file, origin, reason)| {
        (
            (*file).to_string(),
            format!("skipped {file} {origin}: {reason}"),
        )
    })
    .collect();
    assert_eq!(image_warnings(&staged), expected);
    let staged_names: BTreeSet<String> = files(&staged.out)
        .iter()
        .filter_map(|path| path.rsplit('/').next().map(String::from))
        .collect();
    for name in [
        "big.png",
        "link.png",
        "sub.png",
        "-dash.png",
        "a b.png",
        "café.png",
        "x.png",
        "evil.png",
    ] {
        assert!(!staged_names.contains(name), "{name} was staged");
    }
}

/// A file name that fits the file system's 255 bytes on its own but not once staged.
#[test]
fn over_long_names_are_skipped_with_a_warning() {
    let long_stem = format!("sdr-051-{}", "a".repeat(192));
    let long_folder = "f".repeat(200);
    let long_sdr = format!("spec/sdrs/{long_stem}.adoc");
    let long_image = format!("spec/sdrs/{long_folder}/x.png");
    let repo = FixtureRepo::new();
    repo.commit_entries_on_main(
        &[
            ("spec/outline.adoc", Content::Text("= Outline\n")),
            ("process/sdr-process.adoc", Content::Text("= Process\n")),
            ("process/governance.adoc", Content::Text("= Governance\n")),
        ],
        "2026-10-01T00:00:00Z",
    );
    let mr = repo.mr_commit_entries(
        70,
        &[
            ("spec/sdrs/sdr-050-ok.adoc", Content::Text("= SDR-50: Ok\n")),
            (&long_sdr, Content::Text("= SDR-51: Long\n")),
            (&long_image, Content::Bytes(b"long")),
        ],
    );
    let staged = stage_repo(repo, &json!([review_mr(70, &mr, &[])]));
    let warnings = image_warnings(&staged);
    for (file, origin) in [(&long_sdr, ""), (&long_image, " from !70")] {
        let warning = (
            file.clone(),
            format!("skipped {file}{origin}: unsupported file name"),
        );
        assert!(warnings.contains(&warning), "{warning:?} in {warnings:#?}");
    }
    let staged_files = files(&staged.out);
    assert!(
        staged_files
            .iter()
            .all(|f| !f.contains(&long_folder) && !f.contains(&long_stem)),
        "{staged_files:#?}"
    );
    assert!(staged_files.iter().any(|f| f.contains("sdr-050-ok")));
}

#[test]
fn non_images_are_not_staged() {
    let staged = image_fixture();
    for path in files(&staged.out) {
        for name in [
            "run.sh",
            "page.html",
            "diagram.png.sh",
            "readme.txt",
            "tool.sh",
        ] {
            assert!(!path.ends_with(name), "{path} was staged");
        }
    }
    for (file, _) in image_warnings(&staged) {
        assert!(
            [".png", ".SVG", ".svg"]
                .iter()
                .any(|ext| file.ends_with(ext)),
            "{file} isn't an image but has a warning"
        );
    }
}
