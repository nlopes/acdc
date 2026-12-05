//! Tests for [`acdc_spec_site::check_links`].
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::{fs, path::Path};

use acdc_spec_site::{BrokenLink, check_links};
use tempfile::TempDir;

fn write(site: &Path, path: &str, content: &str) {
    let path = site.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn broken(page: &str, href: &str) -> BrokenLink {
    BrokenLink {
        page: page.to_string(),
        href: href.to_string(),
    }
}

#[test]
fn relative_links_resolve_against_the_page() {
    let site = TempDir::new().unwrap();
    write(
        site.path(),
        "sdrs/sdr-001.html",
        r#"<a href="sdr-002.html">a</a><a href="../index.html">b</a><img src="./img/x.svg">"#,
    );
    write(site.path(), "sdrs/sdr-002.html", "");
    write(site.path(), "sdrs/img/x.svg", "");
    write(site.path(), "index.html", "");
    assert_eq!(check_links(site.path()).unwrap(), []);
}

#[test]
fn root_relative_spec_links_resolve() {
    let site = TempDir::new().unwrap();
    write(
        site.path(),
        "a/b.html",
        r#"<a href="/spec/index.html">i</a><link href="/spec/assets/spec.css" rel="stylesheet">"#,
    );
    write(site.path(), "index.html", "");
    write(site.path(), "assets/spec.css", "");
    assert_eq!(check_links(site.path()).unwrap(), []);
}

#[test]
fn fragments_and_external_links_are_ignored() {
    let site = TempDir::new().unwrap();
    write(
        site.path(),
        "index.html",
        r##"<a href="#top">t</a> <a href="">e</a> <a href="?q=1">q</a>
<a href="https://x.org/a.html">h</a> <a href="http://x.org/a">h</a>
<a href="mailto:a@x.org">m</a> <img src="data:image/png;base64,AAAA">
<a href="//cdn.test/x.js">p</a> <a href="/">r</a> <a href="/spec/">s</a>
<a href="/other/page.html">o</a> <a href="index.html#section">self</a>"##,
    );
    assert_eq!(check_links(site.path()).unwrap(), []);
}

#[test]
fn missing_target_is_reported() {
    let site = TempDir::new().unwrap();
    write(
        site.path(),
        "z.html",
        r#"<a href="nope.html">a</a><a href="/spec/gone.html#x">b</a>"#,
    );
    write(site.path(), "a/b.html", r#"<img src="missing.png">"#);
    assert_eq!(
        check_links(site.path()).unwrap(),
        [
            broken("a/b.html", "missing.png"),
            broken("z.html", "nope.html"),
            broken("z.html", "/spec/gone.html#x"),
        ]
    );
}

#[test]
fn single_quoted_values_are_checked() {
    let site = TempDir::new().unwrap();
    write(site.path(), "index.html", "<a href='gone.html'>a</a>");
    assert_eq!(
        check_links(site.path()).unwrap(),
        [broken("index.html", "gone.html")]
    );
}

#[test]
fn ampersand_entities_are_decoded_and_queries_dropped() {
    let site = TempDir::new().unwrap();
    write(
        site.path(),
        "index.html",
        r#"<a href="a&amp;b.html?x=1&amp;y=2">a</a>"#,
    );
    write(site.path(), "a&b.html", "");
    assert_eq!(check_links(site.path()).unwrap(), []);
}

#[test]
fn only_whole_attribute_names_are_checked() {
    let site = TempDir::new().unwrap();
    write(
        site.path(),
        "index.html",
        r#"<a data-href="x.html" data-src="y.png" title="href='z.html'">a</a> href="w.html" <!-- <a href="v.html"> -->"#,
    );
    assert_eq!(check_links(site.path()).unwrap(), []);
}

#[test]
fn trailing_slash_means_the_directory_index() {
    let site = TempDir::new().unwrap();
    write(
        site.path(),
        "index.html",
        r#"<a href="sdrs/">a</a><a href="/spec/sdrs/">b</a><a href="empty/">c</a>"#,
    );
    write(site.path(), "sdrs/index.html", "");
    fs::create_dir(site.path().join("empty")).unwrap();
    assert_eq!(
        check_links(site.path()).unwrap(),
        [broken("index.html", "empty/")]
    );
}

#[test]
fn relative_links_resolve_under_spec_like_a_browser() {
    let site = TempDir::new().unwrap();
    write(
        site.path(),
        "sdr-process.html",
        r#"<a href="../spec/sdrs/sdr-template.html">a</a><a href="../spec/sdrs/gone.html">b</a>"#,
    );
    write(site.path(), "sdrs/sdr-template.html", "");
    write(
        site.path(),
        "sdrs/a.html",
        r#"<a href="../../spec/index.html">a</a><a href="../../spec/nope.html">b</a>"#,
    );
    write(site.path(), "index.html", "");
    assert_eq!(
        check_links(site.path()).unwrap(),
        [
            broken("sdr-process.html", "../spec/sdrs/gone.html"),
            broken("sdrs/a.html", "../../spec/nope.html"),
        ]
    );
}

#[test]
fn relative_links_that_leave_spec_are_ignored() {
    let site = TempDir::new().unwrap();
    write(
        site.path(),
        "index.html",
        r#"<a href="../other/x.html">a</a><a href="../../x.html">b</a>"#,
    );
    write(site.path(), "a/b.html", r#"<a href="../../x.html">a</a>"#);
    assert_eq!(check_links(site.path()).unwrap(), []);
}

#[test]
fn root_relative_links_outside_spec_are_not_checked() {
    let site = TempDir::new().unwrap();
    write(
        site.path(),
        "index.html",
        r#"<a href="/blog/post.html">a</a><a href="/spec.html">b</a>"#,
    );
    assert_eq!(check_links(site.path()).unwrap(), []);
}

#[test]
fn a_missing_site_is_an_error() {
    let site = TempDir::new().unwrap();
    assert!(check_links(&site.path().join("nope")).is_err());
}

#[test]
fn the_site_root_is_ignored_without_a_root_index() {
    let site = TempDir::new().unwrap();
    write(
        site.path(),
        "sdrs/a.html",
        r#"<a href="/spec/">a</a><a href="/">b</a>"#,
    );
    assert_eq!(check_links(site.path()).unwrap(), []);
}
