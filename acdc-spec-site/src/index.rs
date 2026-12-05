//! The SDR index as `AsciiDoc`, for `acdc convert`.
//!
//! The rows come from `index.json`, so every title and author name is merge request text.
//! Each one goes into the source only through [`passthrough`], which applies no substitutions
//! and can't be closed from inside.

use std::{collections::BTreeSet, fmt::Write as _, fs, io, path::Path};

use crate::{
    Error, IndexRow, ReviewRow, passthrough,
    stage::{ISO_DATE, MERGE_REQUEST_URL, sdr_page},
};

const INDEX_TITLE: &str = "Specification decision records";
const INDEX_INTRO: &str = "Each SDR records one decision about the AsciiDoc Language Specification. Accepted SDRs are merged upstream. The ones in review are open merge requests, and anyone can object until their review window closes.";

const ACCEPTED_DATE: &str = "%B %Y";

/// The `AsciiDoc` source of `sdrs/index.adoc`: the rows in review, then the accepted ones, each in
/// the order given.
///
/// `skip` holds the pages that failed to render, such as `sdrs/<stem>.html`; their rows are left
/// out, so the index never links to a page that doesn't exist.
#[must_use]
pub fn index_source(rows: &[IndexRow], skip: &BTreeSet<String>) -> String {
    let kept: Vec<&IndexRow> = rows
        .iter()
        .filter(|row| !skip.contains(&sdr_page(&row.stem)))
        .collect();
    let mut out = format!("= {INDEX_TITLE}\n\n{INDEX_INTRO}\n");
    for (heading, in_review) in [("In review", true), ("Accepted", false)] {
        let section: Vec<&&IndexRow> = kept
            .iter()
            .filter(|row| row.review.is_some() == in_review)
            .collect();
        if section.is_empty() {
            continue;
        }
        let _ = write!(out, "\n== {heading}\n\n[.records]\n");
        for row in section {
            out.push_str(&row_source(row));
        }
    }
    out
}

fn row_source(row: &IndexRow) -> String {
    let mut line = format!(
        "* [.sdrnum]#{}# xref:{}.adoc[{}]",
        row.number,
        row.stem,
        passthrough(&row.title)
    );
    if let Some(review) = &row.review {
        line.push(' ');
        line.push_str(&review_source(review));
    } else if let Some(accepted) = row.accepted_on {
        let _ = write!(
            line,
            " [.accepted-on]#Accepted {}#",
            accepted.format(ACCEPTED_DATE)
        );
    }
    line.push('\n');
    line
}

fn review_source(review: &ReviewRow) -> String {
    let when = match review.window {
        Some(window) => format!(
            "[.review-window.st-{}]#{} \u{2013} {}#",
            review.status_key,
            window.opened.format(ISO_DATE),
            window.closes.format(ISO_DATE)
        ),
        None => "[.review-window.unset]#Not set yet#".to_string(),
    };
    format!(
        "{}, link:{MERGE_REQUEST_URL}/{iid}[!{iid}] {when}",
        passthrough(&review.author),
        iid = review.iid
    )
}

/// Reads `<stage>/index.json` and the `skip` file, and writes `<stage>/sdrs/index.adoc`.
///
/// `skip` lists the pages that failed to render, one per line, as `pages.json` names them in
/// `out`; blank lines are ignored and a missing file means none.
///
/// # Errors
///
/// Fails when `index.json` can't be read or parsed, when `skip` exists but can't be read, or
/// when the index can't be written.
pub fn write_index(stage: &Path, skip: &Path) -> Result<(), Error> {
    let rows: Vec<IndexRow> = serde_json::from_str(&fs::read_to_string(stage.join("index.json"))?)?;
    let skipped = match fs::read_to_string(skip) {
        Ok(text) => text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(String::from)
            .collect(),
        Err(err) if err.kind() == io::ErrorKind::NotFound => BTreeSet::new(),
        Err(err) => return Err(err.into()),
    };
    let target = stage.join("sdrs").join("index.adoc");
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(target, index_source(&rows, &skipped))?;
    Ok(())
}
