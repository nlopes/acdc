//! Capture Markdown imports from a selected CLI and review changes between two revisions.
mod capture;
mod review;

use std::{collections::BTreeMap, env, error::Error, path::Path};

use serde::{Deserialize, Serialize};

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

#[derive(Debug, Deserialize, Serialize)]
struct Row {
    id: String,
    #[serde(flatten)]
    evidence: Evidence,
}

// Keep the evidence fields used by tests/spec/audit.py. IDs identify cases
// separately so identical comparisons across dialects can share one review.
#[derive(Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
struct Evidence {
    markdown: String,
    expected: String,
    asciidoc: Option<String>,
    diagnostics: BTreeMap<String, String>,
    errors: BTreeMap<String, String>,
    acdc_asciidoctor: Option<String>,
    acdc_draft: Option<String>,
    asciidoctor: Option<String>,
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    match args.as_slice() {
        [cmd, cli, spec, output, rest @ ..] if cmd == "capture" && rest.len() <= 1 => {
            capture::run(cli, Path::new(spec), Path::new(output), rest.first().map(String::as_str))
        }
        [cmd, before, after, report, approvals] if cmd == "compare" => {
            review::run(Path::new(before), Path::new(after), Path::new(report), Path::new(approvals))
        }
        _ => Err("usage: markdown_audit capture CLI SPEC_DIR OUTPUT [CASE_ID] | compare BEFORE AFTER REPORT APPROVALS".into()),
    }
}
