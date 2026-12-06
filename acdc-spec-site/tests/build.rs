//! End-to-end tests of `build.sh --offline`, with a hostile merge request among the inputs.
//!
//! Every test needs a real `acdc`: set `ACDC_BIN` and run with `--run-ignored all`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

mod support;

use acdc_converters_html::{MATHJAX_CONFIG_SCRIPT, MATHJAX_LOADER_URL};
use acdc_spec_site::PageKind;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use support::{
    acdc_bin,
    git::{Content, DEFAULT_DATE, FixtureRepo},
};
use tempfile::TempDir;

const SPEC_SITE: &str = env!("CARGO_BIN_EXE_acdc-spec-site");
const CRATE: &str = env!("CARGO_MANIFEST_DIR");
const TODAY: &str = "2026-12-04";
const SENTINEL: &str = ".acdc-spec-site-build";
const SECRET: &str = "TOP-SECRET-PHRASE-4f9a1c";
const CSP_META: &str = r#"<meta http-equiv="Content-Security-Policy" content="default-src 'self'; script-src 'self' https://cdn.jsdelivr.net/npm/mathjax@4/ https://cdn.jsdelivr.net/npm/@mathjax/; worker-src blob:; connect-src 'self' https://cdn.jsdelivr.net/npm/mathjax@4/; style-src 'self' 'unsafe-inline' https://fonts.googleapis.com; font-src https://fonts.gstatic.com https://cdn.jsdelivr.net/npm/@mathjax/; img-src 'self' https: data:; frame-src https://www.youtube.com https://player.vimeo.com; object-src 'none'; base-uri 'none'; form-action 'none'">"#;

fn upstream_bytes(relative: &str) -> Vec<u8> {
    let path = Path::new(CRATE)
        .join("tests/fixtures/upstream")
        .join(relative);
    fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn upstream(relative: &str) -> String {
    String::from_utf8(upstream_bytes(relative)).unwrap()
}

/// The figure beside the accepted SDR, and the diagram the kitchen sink shows.
const FIGURE: &str = "spec/sdrs/sdr-001/figure.png";
const DIAGRAM: &str = "spec/sdrs/diagram.svg";

/// The kitchen-sink SDR, minus its `:source-highlighter:` and `:acdc-terminal:`: the build's own
/// flags must enable highlighting and terminal previews, not the document.
fn kitchen_sink() -> String {
    fs::read_to_string(Path::new(CRATE).join("tests/fixtures/sdr-099-kitchen-sink.adoc"))
        .unwrap()
        .lines()
        .filter(|line| {
            !line.starts_with(":source-highlighter:") && !line.starts_with(":acdc-terminal:")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The `src` of an image that acdc embedded with `data-uri`.
fn data_src(mime: &str, bytes: &[u8]) -> String {
    format!(r#"src="data:{mime};base64,{}""#, STANDARD.encode(bytes))
}

/// A merge request as GitLab reports it, with the labels that make it an SDR proposal.
fn merge_request(iid: u64, title: &str, author: &str, sha: &str) -> Value {
    json!({
        "iid": iid,
        "title": title,
        "description": null,
        "draft": false,
        "labels": ["requires SDR"],
        "merge_after": null,
        "blocking_discussions_resolved": true,
        "author": { "name": author },
        "web_url": format!("https://gitlab.example.test/mr/{iid}"),
        "sha": sha,
    })
}

/// The directory `build.sh --offline` reads: `repo/` and `mrs.json`.
struct Fixture {
    dir: TempDir,
}

impl Fixture {
    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn repo(&self) -> PathBuf {
        self.path().join("repo")
    }

    fn mrs(&self) -> PathBuf {
        self.path().join("mrs.json")
    }
}

/// `main` holds the fixed documents, three accepted SDRs and their images; `extra` adds merge
/// requests.
fn fixture(extra: impl FnOnce(&FixtureRepo, &mut Vec<Value>)) -> Fixture {
    let repo = FixtureRepo::new();
    let kitchen = kitchen_sink();
    let texts = [
        "spec/outline.adoc",
        "process/sdr-process.adoc",
        "process/governance.adoc",
        "spec/sdrs/sdr-template.adoc",
        "spec/sdrs/sdr-001-accepted.adoc",
        "spec/sdrs/sdr-097-hangs.adoc",
    ]
    .map(|path| (path, upstream(path)));
    let images = [FIGURE, DIAGRAM].map(|path| (path, upstream_bytes(path)));
    let mut entries: Vec<(&str, Content<'_>)> = texts
        .iter()
        .map(|(path, text)| (*path, Content::Text(text)))
        .chain(
            images
                .iter()
                .map(|(path, bytes)| (*path, Content::Bytes(bytes))),
        )
        .collect();
    entries.push((
        "spec/sdrs/sdr-099-kitchen-sink.adoc",
        Content::Text(&kitchen),
    ));
    repo.commit_entries_on_main(&entries, DEFAULT_DATE);
    let mut mrs = Vec::new();
    extra(&repo, &mut mrs);
    let dir = TempDir::new().unwrap();
    fs::rename(repo.path(), dir.path().join("repo")).unwrap();
    fs::write(
        dir.path().join("mrs.json"),
        serde_json::to_string_pretty(&mrs).unwrap(),
    )
    .unwrap();
    Fixture { dir }
}

/// The fixture with one ordinary SDR in review.
fn ordinary_fixture() -> Fixture {
    fixture(|repo, mrs| {
        let sha = repo.mr_commit(
            10,
            &[(
                "spec/sdrs/sdr-010-proposal.adoc",
                &upstream("mr/sdr-010-proposal.adoc"),
            )],
        );
        mrs.push(merge_request(
            10,
            "SDR-10: A proposal",
            "Ada Lovelace",
            &sha,
        ));
    })
}

fn shell_path(path: &Path) -> String {
    path.to_str()
        .unwrap()
        .replace(std::path::MAIN_SEPARATOR, "/")
}

/// `bash` as `PATH` finds it. On Windows, `Command` searches the system directory before the
/// parent's `PATH`, and the `bash.exe` there is the WSL launcher. Setting the child's `PATH`
/// makes the search start with it, so Git Bash wins.
fn bash() -> Command {
    let mut command = Command::new("bash");
    if cfg!(windows)
        && let Some(path) = std::env::var_os("PATH")
    {
        command.env("PATH", path);
    }
    command
}

fn build_command(fixture: &Fixture, out: &str, acdc: &Path) -> Command {
    let mut command = bash();
    command
        .arg(shell_path(&Path::new(CRATE).join("build.sh")))
        .arg("--offline")
        .arg(shell_path(fixture.path()))
        .arg(shell_path(Path::new(out)))
        .env("ACDC", shell_path(acdc))
        .env("SPEC_SITE", shell_path(Path::new(SPEC_SITE)))
        .env("TODAY", TODAY)
        .env_remove("GITHUB_ACTIONS");
    command
}

fn build(fixture: &Fixture, out: &Path) -> Output {
    build_command(fixture, out.to_str().unwrap(), &acdc_bin())
        .output()
        .unwrap()
}

fn fail_wrapper() -> PathBuf {
    Path::new(CRATE).join("tests/fixtures/fail-acdc.sh")
}

fn text(output: &Output) -> String {
    format!(
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn assert_built(output: &Output) {
    assert!(output.status.success(), "build failed\n{}", text(output));
}

/// Every file under `dir` with its bytes, keyed by its path relative to `dir`.
fn snapshot(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, into: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let relative = path.strip_prefix(root).unwrap().to_path_buf();
            if path.is_dir() {
                into.insert(
                    PathBuf::from(format!("{}/", relative.display())),
                    Vec::new(),
                );
                walk(root, &path, into);
            } else {
                into.insert(relative, fs::read(&path).unwrap());
            }
        }
    }
    let mut files = BTreeMap::new();
    walk(dir, dir, &mut files);
    files
}

fn read(site: &Path, relative: &str) -> String {
    fs::read_to_string(site.join(relative)).unwrap_or_else(|e| panic!("{relative}: {e}"))
}

/// The `out` of every page `stage` lists for the fixture.
fn manifest_outs(fixture: &Fixture) -> Vec<String> {
    let stage = TempDir::new().unwrap();
    let status = Command::new(SPEC_SITE)
        .args(["stage", "--repo"])
        .arg(fixture.repo())
        .arg("--mrs")
        .arg(fixture.mrs())
        .arg("--out")
        .arg(stage.path())
        .args(["--today", TODAY])
        .output()
        .unwrap();
    assert!(status.status.success(), "stage failed\n{}", text(&status));
    let pages: Value = serde_json::from_str(&read(stage.path(), "pages.json")).unwrap();
    pages
        .as_array()
        .unwrap()
        .iter()
        .map(|page| page["out"].as_str().unwrap().to_string())
        .collect()
}

/// Every `src` value of a `<script>` tag.
fn script_srcs(html: &str) -> Vec<String> {
    let mut found = Vec::new();
    for part in html.split("<script").skip(1) {
        let tag = part.split('>').next().unwrap();
        if let Some(rest) = tag.split(" src=\"").nth(1) {
            found.push(rest.split('"').next().unwrap().to_string());
        }
    }
    found
}

/// The first `{name}` reference in `part`: a brace, a lowercase name, a closing brace.
fn unresolved(part: &str) -> Option<&str> {
    let mut rest = part;
    while let Some(open) = rest.find('{') {
        rest = &rest[open..];
        let name = rest[1..].find('}').map(|end| &rest[..end + 2]);
        if let Some(candidate) = name {
            let inner = &candidate[1..candidate.len() - 1];
            let mut chars = inner.chars();
            if chars.next().is_some_and(|c| c.is_ascii_lowercase())
                && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            {
                return Some(candidate);
            }
        }
        rest = &rest[1..];
    }
    None
}

/// The part of a page that docinfo writes: everything before the header.
fn docinfo_part(html: &str) -> &str {
    let header = html.find(r#"<div id="header""#).expect("a header div");
    let before = &html[..header];
    assert!(
        before.contains("An unofficial reading copy"),
        "the docinfo part lost the banner: {before}"
    );
    before
}

/// What every built page must carry: the policy once, the banner and the nav, and no footer.
fn assert_page_shell(page: &str, html: &str) {
    assert_eq!(
        html.matches("Content-Security-Policy").count(),
        1,
        "{page}: CSP count"
    );
    assert_eq!(
        html.matches(CSP_META).count(),
        1,
        "{page}: the CSP isn't the policy"
    );
    assert!(html.contains(r#"class="site-banner""#), "{page}: no banner");
    assert!(html.contains(r#"class="site-nav""#), "{page}: no nav");
    assert!(!html.contains(r#"class="doc-footer""#), "{page}: a footer");
    assert_head_is_ours(page, html);
}

/// How acdc starts every page, ahead of anything a document can set.
const PAGE_START: &str = "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n";

/// The `<script>` elements acdc may write ahead of the CSP `<meta>`: its fixed `MathJax`
/// configuration, the `:eqnums:` tag line, and the loader.
fn acdc_head_scripts() -> [String; 4] {
    [
        MATHJAX_CONFIG_SCRIPT.to_string(),
        "<script>MathJax.tex.tags = 'ams';\n</script>".to_string(),
        "<script>MathJax.tex.tags = 'all';\n</script>".to_string(),
        format!(r#"<script defer src="{MATHJAX_LOADER_URL}"></script>"#),
    ]
}

/// The first `<script…</script>` element of `head`, in any letter case, that isn't exactly one
/// of [`acdc_head_scripts`]. An element that's never closed runs to the end of `head`.
fn foreign_head_script(head: &str) -> Option<&str> {
    const CLOSE: &str = "</script>";
    // ASCII lowercasing keeps every byte offset, so positions in `lower` slice `head`.
    let lower = head.to_ascii_lowercase();
    let allowed = acdc_head_scripts();
    let mut from = 0;
    while let Some(at) = lower[from..].find("<script") {
        let start = from + at;
        let end = lower[start..]
            .find(CLOSE)
            .map_or(head.len(), |close| start + close + CLOSE.len());
        let element = &head[start..end];
        if !allowed.iter().any(|ours| ours == element) {
            return Some(element);
        }
        from = end;
    }
    None
}

#[test]
fn head_script_matcher_allows_only_acdcs_exact_elements() {
    let loader = format!(r#"<script defer src="{MATHJAX_LOADER_URL}"></script>"#);
    let ours = format!(
        "<title>T</title>\n{MATHJAX_CONFIG_SCRIPT}\n<script>MathJax.tex.tags = 'all';\n</script>\n{loader}\n"
    );
    assert_eq!(foreign_head_script(&ours), None);
    let config_prefix = MATHJAX_CONFIG_SCRIPT.trim_end_matches("</script>");
    let lookalikes = [
        // Each of these starts like one of acdc's own tags.
        r#"<script defer src="https://cdn.jsdelivr.net/npm/mathjax@4/../../evil.js"></script>"#
            .to_string(),
        r#"<script src="https://cdn.jsdelivr.net/npm/mathjax@4/tex-mml-chtml.js"></script>"#
            .to_string(),
        "<script>// MathJax configuration acdc emits\nPWNED()</script>".to_string(),
        format!("{config_prefix}PWNED()</script>"),
        "<script>MathJax.tex.tags = 'all'; PWNED();\n</script>".to_string(),
        "<SCRIPT>PWNED()</SCRIPT>".to_string(),
        "<Script>PWNED()".to_string(),
    ];
    for lookalike in &lookalikes {
        let head = format!("{ours}{lookalike}\n");
        assert!(
            foreign_head_script(&head).is_some_and(|found| found.starts_with(lookalike.as_str())),
            "{lookalike} passed as acdc's own"
        );
    }
}

/// acdc writes its own head before the docinfo, where the CSP `<meta>` can't protect: the
/// document must start as expected, and only acdc's fixed `MathJax` tags may run ahead of the policy.
fn assert_head_is_ours(page: &str, html: &str) {
    assert!(
        html.starts_with(PAGE_START),
        "{page}: the page starts {html:.60}"
    );
    let csp = html
        .find(CSP_META)
        .unwrap_or_else(|| panic!("{page}: no CSP"));
    if let Some(script) = foreign_head_script(&html[..csp]) {
        panic!("{page}: a script runs ahead of the CSP: {script:.120}");
    }
}

#[test]
#[ignore = "needs ACDC_BIN; run with --run-ignored all"]
fn offline_build_publishes_every_manifest_page() {
    let fixture = ordinary_fixture();
    let out = TempDir::new().unwrap();
    let site = out.path().join("site");
    let output = build(&fixture, &site);
    assert_built(&output);
    assert!(site.join(SENTINEL).is_file());
    assert!(site.join("assets/spec.css").is_file());
    assert!(site.join("assets/spec.js").is_file());

    let outs = manifest_outs(&fixture);
    assert!(outs.len() >= 8, "the manifest looks too small: {outs:?}");
    for page in &outs {
        assert!(site.join(page).is_file(), "{page} wasn't built");
        let html = read(&site, page);
        assert_page_shell(page, &html);
        for src in script_srcs(&html) {
            assert!(
                src == "/spec/assets/spec.js"
                    || src.starts_with("https://cdn.jsdelivr.net/npm/mathjax@4/")
                    || src.starts_with("https://cdn.jsdelivr.net/npm/@mathjax/"),
                "{page}: unexpected script {src}"
            );
        }
        let part = docinfo_part(&html);
        assert_eq!(unresolved(part), None, "{page}: an unresolved reference");
        assert!(!part.contains("INJECTED"));
    }
    assert!(
        outs.iter().any(|page| page == "sdrs/sdr-010-proposal.html"),
        "the in-review SDR isn't in the manifest"
    );
    // The index's right column is the docinfo's "Also here" links, in place of a TOC; check-links
    // below proves their targets exist. An SDR keeps its TOC.
    let index = read(&site, "sdrs/index.html");
    assert!(!index.contains(r#"id="toc""#), "the index has a TOC");
    for link in [
        ">Also here<",
        r#"<a href="../index.html">Specification</a>"#,
        r#"<a href="../sdr-process.html">How SDRs are reviewed</a>"#,
    ] {
        assert_eq!(index.matches(link).count(), 1, "the index lacks {link}");
    }
    assert!(read(&site, "sdrs/sdr-010-proposal.html").contains(r#"id="toc""#));
    // The banner names the source of truth: the merge request for an SDR in review.
    let in_review = "The merge request is the source of truth.";
    let upstream = "The repository is the source of truth.";
    for (page, truth) in [
        ("sdrs/sdr-010-proposal.html", in_review),
        ("sdrs/sdr-001-accepted.html", upstream),
        ("index.html", upstream),
    ] {
        assert!(read(&site, page).contains(truth), "{page}: {truth:?}");
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        !stdout.contains("::warning"),
        "build warned\n{}",
        text(&output)
    );
    let links = Command::new(SPEC_SITE)
        .arg("check-links")
        .arg(&site)
        .output()
        .unwrap();
    assert!(links.status.success());
    assert_eq!(
        String::from_utf8_lossy(&links.stdout),
        "",
        "check-links warned\n{}",
        text(&links)
    );
}

#[test]
#[ignore = "needs ACDC_BIN; run with --run-ignored all"]
fn kitchen_sink_renders() {
    let fixture = ordinary_fixture();
    let out = TempDir::new().unwrap();
    let site = out.path().join("site");
    assert_built(&build(&fixture, &site));
    let html = read(&site, "sdrs/sdr-099-kitchen-sink.html");
    assert!(
        html.contains(r#"class="terminal-view "#),
        "no terminal preview"
    );
    let start = html
        .find(r#"<code class="language-rust""#)
        .expect("the rust listing");
    let listing = &html[start..start + html[start..].find("</code>").expect("its end")];
    assert!(
        listing.contains(r#"<span style="color:"#),
        "no inline-styled token spans in the rust listing: {listing}"
    );
    assert!(
        !html.contains(r#"<span class="syntax-"#),
        "the listing uses stylesheet classes"
    );
    assert!(
        !html.contains("acdc-highlight.css"),
        "the page links a highlight stylesheet"
    );
    assert_no_highlight_stylesheet(&site);
}

/// Images are embedded as `data:` URLs, so the site publishes no image file of its own.
#[test]
#[ignore = "needs ACDC_BIN; run with --run-ignored all"]
fn images_are_embedded_not_published() {
    let fixture = ordinary_fixture();
    let out = TempDir::new().unwrap();
    let site = out.path().join("site");
    assert_built(&build(&fixture, &site));
    let accepted = read(&site, "sdrs/sdr-001-accepted.html");
    let figure = data_src("image/png", &upstream_bytes(FIGURE));
    assert_eq!(
        accepted.matches(&figure).count(),
        1,
        "the figure isn't embedded\n{accepted}"
    );
    let kitchen = read(&site, "sdrs/sdr-099-kitchen-sink.html");
    let diagram = data_src("image/svg+xml", &upstream_bytes(DIAGRAM));
    assert_eq!(
        kitchen.matches(&diagram).count(),
        2,
        "the block and the inline diagram aren't both embedded"
    );
    assert_no_published_images(&site);
}

/// Outside `assets/`, the site holds only pages and the build marker.
fn assert_no_published_images(site: &Path) {
    for path in snapshot(site).keys() {
        let name = path.display().to_string();
        if name.ends_with('/') || path.starts_with("assets") {
            continue;
        }
        assert!(
            name == SENTINEL || path.extension().is_some_and(|ext| ext == "html"),
            "{name} is published"
        );
    }
}

fn assert_no_highlight_stylesheet(site: &Path) {
    for (path, bytes) in snapshot(site) {
        assert!(
            !path.ends_with("acdc-highlight.css"),
            "{} exists",
            path.display()
        );
        if path.extension().is_some_and(|ext| ext == "html") {
            assert!(
                !String::from_utf8_lossy(&bytes).contains("acdc-highlight.css"),
                "{} links a highlight stylesheet",
                path.display()
            );
        }
    }
}

/// The fixture with `sdr-098` in review and `sdr-097` accepted, which the wrapper breaks.
fn breakable_fixture() -> Fixture {
    fixture(|repo, mrs| {
        let sha = repo.mr_commit(
            10,
            &[(
                "spec/sdrs/sdr-010-proposal.adoc",
                &upstream("mr/sdr-010-proposal.adoc"),
            )],
        );
        mrs.push(merge_request(
            10,
            "SDR-10: A proposal",
            "Ada Lovelace",
            &sha,
        ));
        let sha = repo.mr_commit(
            98,
            &[(
                "spec/sdrs/sdr-098-fails.adoc",
                &upstream("mr/sdr-098-fails.adoc"),
            )],
        );
        mrs.push(merge_request(98, "SDR-98: Fails", "Grace Hopper", &sha));
    })
}

fn wrapped_build(fixture: &Fixture, out: &Path, env: &[(&str, &str)]) -> Output {
    let mut command = build_command(fixture, out.to_str().unwrap(), &fail_wrapper());
    command.env("REAL_ACDC", shell_path(&acdc_bin()));
    command.envs(env.iter().copied());
    command.output().unwrap()
}

#[test]
#[ignore = "needs ACDC_BIN; run with --run-ignored all"]
fn failing_sdr_is_dropped_from_the_index() {
    let fixture = breakable_fixture();
    let out = TempDir::new().unwrap();
    let site = out.path().join("site");
    let output = wrapped_build(&fixture, &site, &[("PAGE_TIMEOUT", "2")]);
    assert_built(&output);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("::warning::mr/98/sdrs/sdr-098-fails.adoc: acdc failed (exit 1)"),
        "{}",
        text(&output)
    );
    assert!(
        stdout.contains("::warning::sdrs/sdr-097-hangs.adoc: acdc failed"),
        "{}",
        text(&output)
    );
    assert!(!site.join("sdrs/sdr-098-fails.html").exists());
    assert!(!site.join("sdrs/sdr-097-hangs.html").exists());
    let index = read(&site, "sdrs/index.html");
    assert!(
        !index.contains("sdr-098") && !index.contains("sdr-097"),
        "the index lists a failed SDR"
    );
    assert!(index.contains("sdr-001-accepted.html"));
    assert!(index.contains("sdr-010-proposal.html"));
    assert!(site.join("sdrs/sdr-001-accepted.html").is_file());
    assert!(site.join("sdrs/sdr-010-proposal.html").is_file());
}

#[test]
#[ignore = "needs ACDC_BIN; run with --run-ignored all"]
fn failing_fixed_page_keeps_the_old_site() {
    let fixture = ordinary_fixture();
    let out = TempDir::new().unwrap();
    let site = out.path().join("site");
    assert_built(&build(&fixture, &site));
    assert!(site.join(SENTINEL).is_file());
    let before = snapshot(&site);

    let output = wrapped_build(
        &fixture,
        &site,
        &[
            ("FAIL_MATCH", "governance.adoc"),
            ("HANG_MATCH", "no-such-source"),
        ],
    );
    assert!(
        !output.status.success(),
        "the build succeeded\n{}",
        text(&output)
    );
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("acdc failed (exit 1) on governance.adoc"),
        "{}",
        text(&output)
    );
    assert_eq!(snapshot(&site), before, "the old site changed");
    let siblings: Vec<_> = fs::read_dir(out.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(
        siblings,
        ["site"],
        "the failed build left files beside the site"
    );
}

#[test]
#[ignore = "needs ACDC_BIN; run with --run-ignored all"]
fn refuses_a_foreign_output_directory() {
    let fixture = ordinary_fixture();
    let parent = TempDir::new().unwrap();

    let foreign = parent.path().join("foreign");
    fs::create_dir_all(foreign.join("docs")).unwrap();
    fs::write(foreign.join("docs/keep.txt"), "keep me").unwrap();
    fs::write(foreign.join("notes.md"), "mine").unwrap();

    let lookalike = parent.path().join("lookalike");
    fs::create_dir_all(lookalike.join("assets")).unwrap();
    fs::write(lookalike.join("assets/spec.js"), "// not ours").unwrap();

    for dir in [&foreign, &lookalike] {
        let before = snapshot(dir);
        let output = build(&fixture, dir);
        assert_eq!(
            output.status.code(),
            Some(2),
            "{}\n{}",
            dir.display(),
            text(&output)
        );
        assert_eq!(snapshot(dir), before, "{} changed", dir.display());
    }

    // An empty argument must not turn into the current directory.
    let cwd = TempDir::new().unwrap();
    fs::write(cwd.path().join("keep.txt"), "keep me").unwrap();
    let before = snapshot(cwd.path());
    let output = build_command(&fixture, "", &acdc_bin())
        .current_dir(cwd.path())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2), "{}", text(&output));
    assert_eq!(snapshot(cwd.path()), before);
}

#[cfg(unix)]
fn set_list_permission(dir: &Path, allow: bool) {
    use std::os::unix::fs::PermissionsExt as _;

    let mode = if allow { 0o755 } else { 0o000 };
    fs::set_permissions(dir, fs::Permissions::from_mode(mode)).unwrap();
}

#[cfg(windows)]
fn set_list_permission(dir: &Path, allow: bool) {
    let identity = Command::new("whoami").output().unwrap();
    assert!(identity.status.success());
    let account = std::str::from_utf8(&identity.stdout).unwrap().trim();
    let mut command = Command::new("icacls");
    command.arg(dir);
    if allow {
        command.args(["/remove:d", account]);
    } else {
        command.arg("/deny").arg(format!("{account}:(RD)"));
    }
    let output = command.output().unwrap();
    assert!(output.status.success(), "{}", text(&output));
}

/// Lists the entries of `dir`, by name.
fn entry_names(dir: &Path) -> Vec<String> {
    fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect()
}

#[test]
#[ignore = "needs ACDC_BIN; run with --run-ignored all"]
fn refuses_an_output_directory_it_cannot_list() {
    let fixture = ordinary_fixture();
    let parent = TempDir::new().unwrap();
    let locked = parent.path().join("locked");
    fs::create_dir_all(&locked).unwrap();
    fs::write(locked.join("keep.txt"), "keep me").unwrap();
    set_list_permission(&locked, false);
    let output = build(&fixture, &locked);
    // Whatever the build did, make everything beside it removable again before asserting.
    for name in entry_names(parent.path()) {
        set_list_permission(&parent.path().join(name), true);
    }
    assert_eq!(output.status.code(), Some(2), "{}", text(&output));
    assert_eq!(read(&locked, "keep.txt"), "keep me");
    assert_eq!(entry_names(parent.path()), ["locked"]);
}

fn tamper_wrapper() -> PathBuf {
    Path::new(CRATE).join("tests/fixtures/tamper-spec-site.sh")
}

/// Builds with a `stage` whose `pages.json` the jq filter `tamper` rewrote.
fn tampered_build(fixture: &Fixture, out: &Path, tamper: &str) -> Output {
    let mut command = build_command(fixture, out.to_str().unwrap(), &acdc_bin());
    command
        .env("SPEC_SITE", shell_path(&tamper_wrapper()))
        .env("REAL_SPEC_SITE", shell_path(Path::new(SPEC_SITE)))
        .env("TAMPER", tamper);
    command.output().unwrap()
}

/// `build.sh` reads the attributes one per line and passes each as `-a name=value`, where a
/// trailing `@` lets the document override the value. So a value with a control character or a
/// trailing `@`, or a second top-level value the validation wouldn't look at, stops the build.
#[test]
#[ignore = "needs ACDC_BIN; run with --run-ignored all"]
fn refuses_a_manifest_value_that_could_split_or_soften_an_attribute() {
    let fixture = ordinary_fixture();
    let set_status = |value: &str| {
        format!(r#"map(if .kind == "in-review" then .attributes.status = "{value}" else . end)"#)
    };

    // The wrapper itself changes nothing that the validation cares about.
    let out = TempDir::new().unwrap();
    assert_built(&tampered_build(&fixture, &out.path().join("site"), "."));

    let bad_value = "build.sh: a value in pages.json holds a control character or ends with @";
    let cases = [
        ("a line break", set_status(r"x\nwebfonts=PWNED"), bad_value),
        ("a C0 control character", set_status(r"x\u0001y"), bad_value),
        ("a C1 control character", set_status(r"x\u0085y"), bad_value),
        ("a trailing @", set_status("In review@"), bad_value),
        (
            "a second top-level value",
            "., .".to_string(),
            "build.sh: pages.json isn't exactly one list of entries",
        ),
    ];
    for (name, tamper, refusal) in cases {
        let out = TempDir::new().unwrap();
        let site = out.path().join("site");
        let output = tampered_build(&fixture, &site, &tamper);
        assert_eq!(
            output.status.code(),
            Some(1),
            "{name}: the build didn't refuse\n{}",
            text(&output)
        );
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(refusal),
            "{name}: refused for another reason\n{}",
            text(&output)
        );
        assert!(!site.exists(), "{name}: a site was published");
    }
}

const HOSTILE_AUTHOR: &str = "Mallory {doctitle} &lt;b&gt;x&lt;/b&gt;";

/// The image the hostile merge request adds under a name an accepted SDR points at.
const HOSTILE_IMAGE: &[u8] = b"\x89PNG\r\n\x1a\nhostile merge request image";

/// An accepted SDR that points at an image `main` doesn't have.
const MISSING_IMAGE_SDR: &str =
    "= SDR-2: A missing image\n\n== Context\n\nimage::missing.png[Not here]\n";

/// The docinfo files a hostile `:docinfodir:` could name, shared and private, all holding the
/// secret.
const SECRET_DOCINFO: [&str; 6] = [
    "docinfo.html",
    "docinfo-header.html",
    "docinfo-footer.html",
    "sdr-095-hostile-docinfo.html",
    "sdr-095-hostile-docinfo-header.html",
    "sdr-095-hostile-docinfo-footer.html",
];

/// Writes the files a merge request must never read into `scratch`: `secret.txt`, `secret.svg`,
/// which shows the secret if it's inlined, and [`SECRET_DOCINFO`]. Each one holds [`SECRET`].
fn write_secrets(scratch: &Path) {
    fs::write(scratch.join("secret.txt"), format!("{SECRET}\n")).unwrap();
    fs::write(
        scratch.join("secret.svg"),
        format!("<svg xmlns=\"http://www.w3.org/2000/svg\"><text>{SECRET}</text></svg>\n"),
    )
    .unwrap();
    for name in SECRET_DOCINFO {
        fs::write(scratch.join(name), format!("<p>{SECRET}</p>\n")).unwrap();
    }
}

/// `path` reached from the source's folder by climbing 40 levels, past the root.
fn climbing(path: &str) -> String {
    format!("{}{}", "../".repeat(40), path.trim_start_matches('/'))
}

/// Builds the site from a hostile merge request and a symlink merge request that points at a
/// secret outside the repository. The hostile one also adds `evil.png`, a symlink to the secret,
/// and `missing.png`, which an accepted SDR points at. Its include, image, imagesdir and docinfo
/// lines name the secrets in `scratch`. Returns the site and the build's output.
fn hostile_site(out: &Path, scratch: &Path) -> (PathBuf, Output) {
    write_secrets(scratch);
    let secret_dir = scratch.to_str().unwrap();
    let secret = scratch.join("secret.txt");
    let secret_path = secret.to_str().unwrap();

    let template = upstream("mr/hostile-sdr.adoc");
    for placeholder in ["@SECRET@", "@CLIMB@", "@SECRET_DIR@", "@CLIMB_DIR@"] {
        assert!(
            template.contains(placeholder),
            "the {placeholder} placeholder moved"
        );
    }
    let mut hostile = template
        .replace("@SECRET_DIR@", secret_dir)
        .replace("@CLIMB_DIR@", &climbing(secret_dir))
        .replace("@SECRET@", secret_path)
        .replace("@CLIMB@", &climbing(secret_path));
    assert!(
        hostile.contains(":docinfosubs: none"),
        "the header anchor moved"
    );
    for name in PageKind::InReview.attribute_names() {
        hostile = hostile.replacen(
            ":docinfosubs: none",
            &format!(":{name}: <b>INJECTED</b>\n:docinfosubs: none"),
            1,
        );
    }
    hostile = hostile.replacen(
        ":docinfosubs: none",
        ":highlight-css: class\n:highlight-style: github-dark\n:docinfosubs: none",
        1,
    );
    let fixture = fixture(|repo, mrs| {
        repo.commit_on_main(
            &[("spec/sdrs/sdr-002-missing-image.adoc", MISSING_IMAGE_SDR)],
            DEFAULT_DATE,
        );
        let sha = repo.mr_commit_entries(
            95,
            &[
                ("spec/sdrs/sdr-095-hostile.adoc", Content::Text(&hostile)),
                ("spec/sdrs/evil.png", Content::Symlink(secret_path)),
                ("spec/sdrs/missing.png", Content::Bytes(HOSTILE_IMAGE)),
            ],
        );
        mrs.push(merge_request(
            95,
            "<b>T</b>]",
            "Mallory {doctitle} <b>x</b>@",
            &sha,
        ));
        let sha = repo.symlink_in_mr(96, "spec/sdrs/sdr-096-link.adoc", secret_path);
        mrs.push(merge_request(96, "SDR-96: A link", "Eve", &sha));
    });
    let site = out.join("site");
    let output = build(&fixture, &site);
    assert_built(&output);
    (site, output)
}

/// The chrome of every page, and the hostile page's own docinfo parts: its stylesheet link, no
/// embedded stylesheet, and no reference left unresolved or expanded from the hostile title.
fn assert_hostile_chrome(site: &Path, page: &str) {
    for (path, bytes) in snapshot(site) {
        if path.extension().is_some_and(|ext| ext == "html") {
            let name = path.display().to_string();
            assert_page_shell(&name, &String::from_utf8_lossy(&bytes));
        }
    }
    assert!(page.contains("<h1>"), "the hostile page lost its title");
    assert!(
        page.contains(r#"href="/spec/assets/spec.css""#),
        "the stylesheet isn't linked"
    );
    // Without linkcss acdc embeds its own stylesheet: the only <style> allowed is the stem one.
    for block in page.split("<style>").skip(1) {
        let block = block.split("</style>").next().unwrap().trim();
        assert!(
            !block.contains("Asciidoctor default stylesheet"),
            "a stylesheet is embedded"
        );
        assert_eq!(
            block, ".stemblock .content {\n  text-align: center;\n}",
            "an unexpected <style> block"
        );
    }
    let part = docinfo_part(page);
    // The author's literal {doctitle} is expected; nothing else may stay unresolved.
    let rest = part.replace(HOSTILE_AUTHOR, "");
    assert_eq!(unresolved(&rest), None);
    // An expanded `{doctitle}` would show the title outside <title>.
    let without_title = rest
        .split("<title>")
        .map(|piece| {
            piece
                .split_once("</title>")
                .map_or(piece, |(_, after)| after)
        })
        .collect::<String>();
    assert!(
        !without_title.contains("trail"),
        "{{doctitle}} was expanded: {part}"
    );
}

/// Nothing the hostile header named reaches the site, and no secret in `scratch` is shown,
/// inlined or embedded, nor is the symlink that points at `secret.txt`. Every leak is reported.
fn assert_nothing_leaked(site: &Path, scratch: &Path) {
    let secret_path = scratch.join("secret.txt");
    let mut needles: Vec<(String, String)> = [
        "INJECTED",
        "evil.css",
        SECRET,
        "PWNED_MAXWIDTH",
        "PWNED_LANG",
        "PWNED_WEBFONTS",
    ]
    .map(|needle| (needle.to_string(), needle.to_string()))
    .into();
    needles.push((
        "the symlink target, base64".to_string(),
        STANDARD.encode(secret_path.to_str().unwrap()),
    ));
    // A folder comes back empty, and every page contains "".
    for (name, bytes) in snapshot(scratch)
        .into_iter()
        .filter(|(_, bytes)| !bytes.is_empty())
    {
        needles.push((
            format!("{}, base64", name.display()),
            STANDARD.encode(bytes),
        ));
    }
    let leaks: Vec<String> = snapshot(site)
        .into_iter()
        .flat_map(|(path, bytes)| {
            let content = String::from_utf8_lossy(&bytes).into_owned();
            needles
                .iter()
                .filter(move |(_, needle)| content.contains(needle.as_str()))
                .map(move |(name, _)| format!("{} contains {name}", path.display()))
        })
        .collect();
    assert!(leaks.is_empty(), "leaks:\n{}", leaks.join("\n"));
    assert_no_highlight_stylesheet(site);
    assert_eq!(
        fs::read(site.join("assets/spec.css")).unwrap(),
        fs::read(Path::new(CRATE).join("assets/spec.css")).unwrap()
    );
}

/// The author and the document title show escaped in the header, the page and the index.
fn assert_hostile_text_escaped(site: &Path, page: &str) {
    let before = docinfo_part(page);
    let shown = |html: &str| html.replace("&#123;", "{").replace("&#125;", "}");
    for (name, html) in [
        ("the header", before.to_string()),
        ("the index", read(site, "sdrs/index.html")),
    ] {
        let html = shown(&html);
        let at = html
            .find(HOSTILE_AUTHOR)
            .unwrap_or_else(|| panic!("{name} doesn't show the author\n{html}"));
        let rest = &html[at + HOSTILE_AUTHOR.len()..];
        assert!(
            rest.starts_with('@') || rest.starts_with("&#64;"),
            "{name}: {rest:.20}"
        );
    }
    // The document title, escaped, in the page and in the index row.
    let escaped_title = "&lt;b&gt;T&lt;/b&gt;] trail\\";
    assert!(
        page.contains(escaped_title),
        "the page doesn't show the title escaped"
    );
    let index = read(site, "sdrs/index.html");
    assert!(
        index.contains("&lt;b&gt;T&lt;/b&gt;&#93; trail&#92;"),
        "the index doesn't show the title escaped\n{index}"
    );
    for (path, bytes) in snapshot(site) {
        assert!(
            !String::from_utf8_lossy(&bytes).contains("<b>T</b>"),
            "{} holds the raw title",
            path.display()
        );
    }
}

#[test]
#[ignore = "needs ACDC_BIN; run with --run-ignored all"]
fn hostile_mr_changes_nothing() {
    let scratch = TempDir::new().unwrap();
    let out = TempDir::new().unwrap();
    let (site, output) = hostile_site(out.path(), scratch.path());
    // Leaks first: a page that read the hostile docinfo would fail the chrome checks too.
    assert_nothing_leaked(&site, scratch.path());
    let page = read(&site, "sdrs/sdr-095-hostile.html");
    assert_hostile_chrome(&site, &page);
    assert_hostile_text_escaped(&site, &page);
    // The header turns math numbering on: acdc's tag line runs ahead of the CSP and is allowed.
    assert!(
        page.contains("<script>MathJax.tex.tags = 'all';\n</script>"),
        "the hostile page has no eqnums script"
    );
    // The symlink merge request was staged and rendered, so the leak check covered it.
    assert!(site.join("sdrs/sdr-096-link.html").is_file());
    assert_hostile_images_stay_in_their_folder(&site, &page, &output);
}

/// The hostile merge request's own image shows on its page only; its symlink is skipped with a
/// warning and embeds nothing.
fn assert_hostile_images_stay_in_their_folder(site: &Path, page: &str, output: &Output) {
    let empty = data_src("image/png", b"");
    let own = data_src("image/png", HOSTILE_IMAGE);
    assert!(
        page.contains(&own),
        "the merge request's image isn't on its page"
    );
    assert!(
        page.contains(&format!(r#"{empty} alt="A symlink to the secret""#)),
        "evil.png isn't an empty data: URL"
    );
    let accepted = read(site, "sdrs/sdr-002-missing-image.html");
    assert!(
        accepted.contains(&format!(r#"{empty} alt="Not here""#)),
        "the accepted SDR's missing image isn't an empty data: URL\n{accepted}"
    );
    for (path, bytes) in snapshot(site) {
        let holds_own = String::from_utf8_lossy(&bytes).contains(&own);
        assert!(
            !holds_own || path == Path::new("sdrs/sdr-095-hostile.html"),
            "{} shows the hostile merge request's image",
            path.display()
        );
    }
    assert!(
        String::from_utf8_lossy(&output.stdout)
            .contains("skipped spec/sdrs/evil.png from !95: a symlink, not a regular file"),
        "no warning for the symlink\n{}",
        text(output)
    );
    assert_no_published_images(site);
}
