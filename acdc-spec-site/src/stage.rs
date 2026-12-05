//! Stages the page sources and the manifest that the `acdc convert` calls read.
//!
//! Every page of the site is one `acdc convert` call. The staged `.adoc` files hold the upstream
//! text unchanged. `pages.json` lists each page with the attributes its docinfo files
//! reference. Docinfo inserts those values without escaping them, so every value goes through
//! [`escape_attribute`] here, and nothing else carries merge request text into a page.
//!
//! Accepted SDRs sit in `sdrs/` beside main's images. Each merge request's SDRs sit in
//! `mr/<iid>/sdrs/`, with main's images and the merge request's own, so `data-uri` can embed an
//! image only into the pages of the branch that has it.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

use acdc_converters_core::InlineTextTransform;
use acdc_parser::{
    CompatibilityMode, SafeMode,
    ast::{ContentRef, DocumentRef},
};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::{Collected, DocSource, Error, SdrSource, Status, Window, escape_attribute};

/// The merge request page of `iid`, built from the number alone and never from `web_url`.
pub(crate) const MERGE_REQUEST_URL: &str =
    "https://gitlab.eclipse.org/eclipse/asciidoc-lang/asciidoc-lang/-/merge_requests";
/// An upstream file at a commit is `{BLOB_URL}/<sha>/<path>`.
const BLOB_URL: &str = "https://gitlab.eclipse.org/eclipse/asciidoc-lang/asciidoc-lang/-/blob";
const TEMPLATE_URL: &str = "https://gitlab.eclipse.org/eclipse/asciidoc-lang/asciidoc-lang/-/blob/main/spec/sdrs/sdr-template.adoc";
const TEMPLATE_PATH: &str = "spec/sdrs/sdr-template.adoc";
const LONG_DATE: &str = "%-d %B %Y";
const SHORT_DATE: &str = "%-d %b";
pub(crate) const ISO_DATE: &str = "%Y-%m-%d";
const TOC_LEVELS: &str = "4";

/// What a page is, which decides its docinfo files and its attributes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PageKind {
    InReview,
    Accepted,
    Outline,
    Document,
    Index,
}

impl PageKind {
    /// The attribute names an entry of this kind carries, all of them.
    #[must_use]
    pub fn attribute_names(self) -> &'static [&'static str] {
        match self {
            Self::InReview => &[
                "status",
                "status-key",
                "status-detail",
                "review-opened",
                "review-closes",
                "review-window",
                "proposed-by",
                "merge-request",
                "merge-request-iid",
                "rendered-sha",
                "rendered-on",
            ],
            Self::Accepted => &[
                "status",
                "status-key",
                "status-detail",
                "source",
                "source-url",
                "rendered-sha",
                "rendered-on",
            ],
            Self::Outline => &[
                "source",
                "source-url",
                "doc-authors",
                "rendered-sha",
                "rendered-on",
                "toclevels",
            ],
            Self::Document => &[
                "source",
                "source-url",
                "doc-authors",
                "rendered-sha",
                "rendered-on",
            ],
            Self::Index => &["rendered-sha", "rendered-on"],
        }
    }
}

/// One page to convert: a staged source, where its HTML goes, and its attributes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageEntry {
    /// The staged source, relative to the staging directory.
    pub source: String,
    /// The HTML file to write, relative to the site directory.
    pub out: String,
    pub kind: PageKind,
    /// Escaped, ready for `-a name=value`.
    pub attributes: BTreeMap<String, String>,
}

/// One SDR in the index, with raw, unescaped text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexRow {
    pub number: u32,
    pub stem: String,
    /// Without the `SDR-<number>:` prefix.
    pub title: String,
    pub review: Option<ReviewRow>,
    pub accepted_on: Option<NaiveDate>,
}

/// The review state of an [`IndexRow`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewRow {
    pub author: String,
    pub iid: u64,
    pub window: Option<Window>,
    pub status_key: String,
}

/// The plain-text title and the header's author names of `source`, or `None` when it doesn't
/// parse. The parser runs at `SafeMode::Secure`.
fn header_facts(source: &str) -> Option<(String, Vec<String>)> {
    let options = acdc_parser::Options::builder()
        .with_compatibility_mode(CompatibilityMode::Asciidoctor)
        .with_safe_mode(SafeMode::Secure)
        .build()
        .ok()?;
    let parsed = acdc_parser::parse(source, &options).ok()?;
    let document = parsed.document();
    Some((title(document), authors(document)))
}

fn plain_text(content: ContentRef<'_>) -> String {
    InlineTextTransform::default().content_to_string(content)
}

/// The full title, joining a subtitle the way the HTML converter's `<title>` does.
fn title(document: DocumentRef<'_>) -> String {
    let Some(header) = document.header() else {
        return String::new();
    };
    let title = header.title().map_or_default(plain_text);
    match header.subtitle() {
        Some(subtitle) => format!("{title}: {}", plain_text(subtitle)),
        None => title,
    }
}

fn authors(document: DocumentRef<'_>) -> Vec<String> {
    let Some(header) = document.header() else {
        return Vec::new();
    };
    header
        .authors()
        .map(|author| {
            [
                Some(author.first_name()),
                author.middle_name(),
                Some(author.last_name()),
            ]
            .into_iter()
            .flatten()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
        })
        .collect()
}

/// `title` without a leading `SDR-<digits>:`, which the index shows as the row number.
fn short_title(title: &str) -> &str {
    let Some(rest) = title.strip_prefix("SDR-") else {
        return title;
    };
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    match rest.get(digits..).and_then(|after| after.strip_prefix(':')) {
        Some(after) if digits > 0 => after.trim_start(),
        _ => title,
    }
}

/// The label, the class suffix and the text after the comma for `status`, as plain text.
fn status_copy(status: &Status) -> (&'static str, &'static str, String) {
    match status {
        Status::BeingWritten => ("Being written", "writing", String::new()),
        Status::Submitted => ("Submitted", "review", "waiting for a review window".into()),
        Status::InReview(window) => (
            if window.is_extended() {
                "In review (extended)"
            } else {
                "In review"
            },
            "review",
            "no unresolved objections".into(),
        ),
        Status::Blocked(_) => ("Blocked", "blocked", "unresolved objection".into()),
        Status::WindowClosed(_) => ("Window closed", "closed", "ready to merge".into()),
        Status::Accepted { merged_on } => (
            "Accepted",
            "accepted",
            format!("merged {}", merged_on.format(LONG_DATE)),
        ),
    }
}

fn window_of(status: &Status) -> Option<Window> {
    match status {
        Status::InReview(window) | Status::Blocked(window) | Status::WindowClosed(window) => {
            Some(*window)
        }
        Status::BeingWritten | Status::Submitted | Status::Accepted { .. } => None,
    }
}

/// An entry whose attributes are `provided`, escaped, with `""` for every name of `kind` that
/// `provided` leaves out.
fn entry(source: &str, out: &str, kind: PageKind, provided: Vec<(&str, String)>) -> PageEntry {
    let names = kind.attribute_names();
    debug_assert!(
        provided.iter().all(|(name, _)| names.contains(name)),
        "{source} sets an attribute that {kind:?} doesn't carry"
    );
    let mut attributes: BTreeMap<String, String> = names
        .iter()
        .map(|name| ((*name).to_string(), String::new()))
        .collect();
    for (name, value) in provided {
        attributes.insert(name.to_string(), escape_attribute(&value));
    }
    PageEntry {
        source: source.to_string(),
        out: out.to_string(),
        kind,
        attributes,
    }
}

fn build_attrs<'a>(git_ref: &str, today: NaiveDate) -> Vec<(&'a str, String)> {
    vec![
        ("rendered-sha", git_ref.chars().take(7).collect()),
        ("rendered-on", today.format(LONG_DATE).to_string()),
    ]
}

fn source_attrs<'a>(path: &str, git_ref: &str) -> Vec<(&'a str, String)> {
    vec![
        ("source", path.to_string()),
        ("source-url", format!("{BLOB_URL}/{git_ref}/{path}")),
    ]
}

fn status_attrs<'a>(status: &Status) -> Vec<(&'a str, String)> {
    let (label, key, detail) = status_copy(status);
    vec![
        ("status", label.to_string()),
        ("status-key", key.to_string()),
        ("status-detail", detail),
    ]
}

/// The page of the SDR with `stem`, relative to the site; `failed.txt` lists these too.
pub(crate) fn sdr_page(stem: &str) -> String {
    format!("sdrs/{stem}.html")
}

/// The staging folder of merge request `iid`, which mirrors `sdrs/`.
fn mr_folder(iid: u64) -> String {
    format!("mr/{iid}/sdrs")
}

/// The staged source of `sdr`: in `sdrs/` when accepted, in its merge request's folder otherwise.
fn sdr_source(sdr: &SdrSource) -> String {
    match &sdr.mr {
        Some(mr) => format!("{}/{}.adoc", mr_folder(mr.iid), sdr.stem),
        None => format!("sdrs/{}.adoc", sdr.stem),
    }
}

fn sdr_entry(sdr: &SdrSource, today: NaiveDate) -> PageEntry {
    let source = sdr_source(sdr);
    let out = sdr_page(&sdr.stem);
    let mut attrs = status_attrs(&sdr.status);
    attrs.extend(build_attrs(&sdr.git_ref, today));
    let Some(mr) = &sdr.mr else {
        attrs.extend(source_attrs(&sdr.path, &sdr.git_ref));
        return entry(&source, &out, PageKind::Accepted, attrs);
    };
    let window = window_of(&sdr.status);
    attrs.extend([
        (
            "review-opened",
            window.map_or_else(String::new, |w| w.opened.format(ISO_DATE).to_string()),
        ),
        (
            "review-closes",
            window.map_or_else(String::new, |w| w.closes.format(ISO_DATE).to_string()),
        ),
        (
            "review-window",
            window.map_or_else(
                || "Not set yet".to_string(),
                |w| {
                    format!(
                        "{} \u{2013} {}",
                        w.opened.format(SHORT_DATE),
                        w.closes.format(SHORT_DATE)
                    )
                },
            ),
        ),
        ("proposed-by", mr.author.name.clone()),
        ("merge-request", format!("{MERGE_REQUEST_URL}/{}", mr.iid)),
        ("merge-request-iid", mr.iid.to_string()),
    ]);
    entry(&source, &out, PageKind::InReview, attrs)
}

fn document_entry(
    doc: &DocSource,
    source: &str,
    out: &str,
    kind: PageKind,
    today: NaiveDate,
) -> PageEntry {
    let authors = header_facts(&doc.text).map(|(_, authors)| authors.join(", "));
    let mut attrs = source_attrs(&doc.path, &doc.git_ref);
    attrs.push(("doc-authors", authors.unwrap_or_default()));
    attrs.extend(build_attrs(&doc.git_ref, today));
    if kind == PageKind::Outline {
        attrs.push(("toclevels", TOC_LEVELS.to_string()));
    }
    entry(source, out, kind, attrs)
}

fn index_row(sdr: &SdrSource) -> IndexRow {
    let title = header_facts(&sdr.text)
        .map(|(title, _)| short_title(&title).trim().to_string())
        .filter(|title| !title.is_empty())
        .unwrap_or_else(|| sdr.stem.clone());
    let review = sdr.mr.as_ref().map(|mr| ReviewRow {
        author: mr.author.name.clone(),
        iid: mr.iid,
        window: window_of(&sdr.status),
        status_key: status_copy(&sdr.status).1.to_string(),
    });
    let accepted_on = if let Status::Accepted { merged_on } = sdr.status {
        Some(merged_on)
    } else {
        None
    };
    IndexRow {
        number: sdr.number,
        stem: sdr.stem.clone(),
        title,
        review,
        accepted_on,
    }
}

fn write(out: &Path, relative: &str, contents: &[u8]) -> Result<(), Error> {
    let path = out.join(relative);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, contents)?;
    Ok(())
}

fn write_json<T: Serialize>(out: &Path, relative: &str, value: &T) -> Result<(), Error> {
    let mut text = serde_json::to_string_pretty(value)?;
    text.push('\n');
    write(out, relative, text.as_bytes())
}

/// Writes main's images into `sdrs/`, and into the folder of each merge request with an SDR in
/// review, followed by that merge request's own.
fn write_images(collected: &Collected, out: &Path) -> Result<(), Error> {
    for image in &collected.images {
        write(out, &format!("sdrs/{}", image.path), &image.bytes)?;
    }
    let iids: BTreeSet<u64> = collected
        .sdrs
        .iter()
        .filter_map(|sdr| sdr.mr.as_ref().map(|mr| mr.iid))
        .collect();
    for iid in iids {
        let own = collected.mr_images.get(&iid).map_or(&[][..], Vec::as_slice);
        for image in collected.images.iter().chain(own) {
            write(
                out,
                &format!("{}/{}", mr_folder(iid), image.path),
                &image.bytes,
            )?;
        }
    }
    Ok(())
}

/// Writes the page sources, the images beside the SDRs, `pages.json` and `index.json` into `out`.
///
/// Every source is written except `sdrs/index.adoc`, which the `index` command writes from
/// `index.json`; `pages.json` still lists its entry.
///
/// # Errors
/// Fails when `out` is empty or a file can't be written.
pub fn stage(collected: &Collected, out: &Path, today: NaiveDate) -> Result<(), Error> {
    if out.as_os_str().is_empty() {
        return Err(Error::EmptyOutDir);
    }
    let main = &collected.main_sha;
    let mut pages = vec![
        document_entry(
            &collected.outline,
            "index.adoc",
            "index.html",
            PageKind::Outline,
            today,
        ),
        entry(
            "sdrs/index.adoc",
            "sdrs/index.html",
            PageKind::Index,
            build_attrs(main, today),
        ),
    ];
    write(out, "index.adoc", collected.outline.text.as_bytes())?;

    for sdr in &collected.sdrs {
        write(out, &sdr_source(sdr), sdr.text.as_bytes())?;
        pages.push(sdr_entry(sdr, today));
    }
    write_images(collected, out)?;

    let template = DocSource {
        path: TEMPLATE_PATH.to_string(),
        text: format!(
            "= SDR template\n\nThe template lives upstream: {TEMPLATE_URL}[sdr-template.adoc].\n"
        ),
        git_ref: main.clone(),
    };
    write(out, "sdrs/sdr-template.adoc", template.text.as_bytes())?;
    pages.push(document_entry(
        &template,
        "sdrs/sdr-template.adoc",
        "sdrs/sdr-template.html",
        PageKind::Document,
        today,
    ));

    for (doc, name) in [
        (&collected.process, "sdr-process"),
        (&collected.governance, "governance"),
    ] {
        write(out, &format!("{name}.adoc"), doc.text.as_bytes())?;
        pages.push(document_entry(
            doc,
            &format!("{name}.adoc"),
            &format!("{name}.html"),
            PageKind::Document,
            today,
        ));
    }

    let rows: Vec<IndexRow> = collected.sdrs.iter().map(index_row).collect();
    write_json(out, "pages.json", &pages)?;
    write_json(out, "index.json", &rows)
}

#[cfg(test)]
mod tests {
    use super::{header_facts, short_title};

    #[test]
    fn header_facts_join_the_subtitle_and_every_author_name() {
        let source = "= Doc: The Subtitle\nAda Augusta Lovelace; Grace Hopper\n\nText.\n";
        assert_eq!(
            header_facts(source),
            Some((
                "Doc: The Subtitle".to_string(),
                vec![
                    "Ada Augusta Lovelace".to_string(),
                    "Grace Hopper".to_string()
                ]
            ))
        );
    }

    #[test]
    fn short_title_drops_only_the_sdr_prefix() {
        assert_eq!(short_title("SDR-10: Define a Thing"), "Define a Thing");
        assert_eq!(short_title("SDR-: Odd"), "SDR-: Odd");
        assert_eq!(short_title("SDR-10 Define"), "SDR-10 Define");
        assert_eq!(short_title("Outline"), "Outline");
    }
}
