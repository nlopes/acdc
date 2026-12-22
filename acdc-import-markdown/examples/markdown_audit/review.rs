use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    fs::{self, File},
    io::{BufRead, BufReader},
    path::Path,
};

use serde::Serialize;
use sha2::{Digest, Sha256};

use super::{Evidence, Result, Row};

type Corpus = BTreeMap<String, Evidence>;

fn load(path: &Path) -> Result<Corpus> {
    let mut cases = Corpus::new();
    for line in BufReader::new(File::open(path)?).lines() {
        let Row { id, evidence } = serde_json::from_str(&line?)?;
        if cases.insert(id.clone(), evidence).is_some() {
            return Err(format!("duplicate ID {id} in {}", path.display()).into());
        }
    }
    if cases.is_empty() {
        return Err(format!("empty evidence file {}", path.display()).into());
    }
    Ok(cases)
}

impl Evidence {
    fn failed(&self) -> bool {
        !self.errors.is_empty()
            || self.asciidoc.is_none()
            || self.acdc_asciidoctor.is_none()
            || self.acdc_draft.is_none()
            || self.asciidoctor.is_none()
    }
}

#[derive(Serialize)]
struct Change<'a> {
    kind: &'static str,
    ids: Vec<&'a str>,
    before: Option<&'a Evidence>,
    after: Option<&'a Evidence>,
    reason: Option<&'a str>,
}

impl Change<'_> {
    fn needs_review(&self) -> bool {
        self.kind == "error" || self.reason.is_none()
    }
}

fn changes<'a>(
    base: &'a Corpus,
    candidate: &'a Corpus,
    approvals: &'a BTreeMap<String, String>,
) -> Result<BTreeMap<String, Change<'a>>> {
    let mut groups = BTreeMap::new();
    for id in base.keys().chain(candidate.keys()).collect::<BTreeSet<_>>() {
        let before = base.get(id);
        let after = candidate.get(id);
        let kind = if before.is_some_and(Evidence::failed) || after.is_some_and(Evidence::failed) {
            "error"
        } else if before == after {
            continue;
        } else if before.is_none() {
            "added"
        } else if after.is_none() {
            "removed"
        } else {
            "changed"
        };
        // Include both sides. A verdict for a different starting point cannot approve a regression.
        let mut digest = String::new();
        for byte in Sha256::digest(serde_json::to_vec(&(before, after))?) {
            write!(digest, "{byte:02x}")?;
        }
        let reason = approvals
            .get(&digest)
            .map(String::as_str)
            .filter(|s| !s.trim().is_empty());
        groups
            .entry(digest)
            .or_insert_with(|| Change {
                kind,
                ids: Vec::new(),
                before,
                after,
                reason,
            })
            .ids
            .push(id.as_str());
    }
    Ok(groups)
}

pub(super) fn run(before: &Path, after: &Path, report: &Path, approvals: &Path) -> Result<()> {
    let base = load(before)?;
    let candidate = load(after)?;
    let reasons = serde_json::from_str(&fs::read_to_string(approvals)?)?;
    let groups = changes(&base, &candidate, &reasons)?;
    serde_json::to_writer_pretty(File::create_new(report)?, &groups)?;
    let mut pending = 0;
    for (digest, change) in &groups {
        let status = if change.needs_review() {
            pending += 1;
            "needs review"
        } else {
            "accepted"
        };
        println!(
            "{} ({status}) {digest} {}",
            change.kind,
            change.ids.join(", ")
        );
    }
    println!(
        "{} base cases, {} candidate cases, {} comparisons, {pending} unresolved",
        base.len(),
        candidate.len(),
        groups.len()
    );
    if pending != 0 {
        return Err(format!("inspect {}", report.display()).into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{BTreeMap, Corpus, Evidence, Result, changes};

    fn corpus(target: &str) -> Corpus {
        ["commonmark-1", "gfm-1"]
            .into_iter()
            .map(|id| {
                let html = format!(r#"<p><a href="{target}">new</a></p>"#);
                (
                    id.to_owned(),
                    Evidence {
                        markdown: "[new](guide.md)".into(),
                        expected: r#"<p><a href="guide.md">new</a></p>"#.into(),
                        asciidoc: Some(format!("link:{target}[new]")),
                        acdc_asciidoctor: Some(html.clone()),
                        acdc_draft: Some(html.clone()),
                        asciidoctor: Some(html),
                        ..Evidence::default()
                    },
                )
            })
            .collect()
    }

    #[test]
    fn changed_destination_groups_both_dialects_and_requires_exact_review() -> Result<()> {
        let base = corpus("guide.md");
        let mut next = corpus("other.md");
        let empty = BTreeMap::new();
        assert!(changes(&base, &base, &empty)?.is_empty());
        let groups = changes(&base, &next, &empty)?;
        assert_eq!(groups.len(), 1);
        let (digest, change) = groups.first_key_value().ok_or("missing change")?;
        assert_eq!(change.ids, ["commonmark-1", "gfm-1"]);
        assert_eq!(change.kind, "changed");
        assert!(change.needs_review());
        assert_eq!(change.before, base.get("gfm-1"));
        assert_eq!(change.after, next.get("gfm-1"));

        let approvals = BTreeMap::from([(digest.clone(), "Reviewed link change".into())]);
        assert!(
            changes(&base, &next, &approvals)?
                .values()
                .all(|c| !c.needs_review())
        );
        for case in next.values_mut() {
            case.diagnostics
                .insert("import".into(), "new warning".into());
        }
        assert!(
            changes(&base, &next, &approvals)?
                .values()
                .any(super::Change::needs_review)
        );
        Ok(())
    }

    #[test]
    fn reports_added_and_removed_ids_even_when_the_content_matches() -> Result<()> {
        let mut base = corpus("guide.md");
        let mut next = corpus("guide.md");
        base.remove("commonmark-1");
        next.remove("gfm-1");
        let approvals = BTreeMap::new();
        let groups = changes(&base, &next, &approvals)?;
        assert_eq!(groups.len(), 2);
        assert!(
            groups
                .values()
                .any(|c| c.kind == "added" && c.ids == ["commonmark-1"])
        );
        assert!(
            groups
                .values()
                .any(|c| c.kind == "removed" && c.ids == ["gfm-1"])
        );
        Ok(())
    }

    #[test]
    fn identical_errors_and_missing_renders_cannot_be_approved() -> Result<()> {
        let mut base = corpus("guide.md");
        base.get_mut("commonmark-1")
            .ok_or("missing case")?
            .errors
            .insert("parse-draft".into(), "missing document".into());
        base.get_mut("gfm-1").ok_or("missing case")?.asciidoctor = None;
        let approvals = changes(&base, &base, &BTreeMap::new())?
            .into_keys()
            .map(|digest| (digest, "Reviewed".into()))
            .collect();
        let groups = changes(&base, &base, &approvals)?;
        assert_eq!(groups.len(), 2);
        assert!(
            groups
                .values()
                .all(|c| c.kind == "error" && c.needs_review())
        );
        Ok(())
    }
}
