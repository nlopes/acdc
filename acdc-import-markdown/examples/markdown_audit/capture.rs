use std::{
    collections::HashSet,
    fs::{self, File},
    io::{BufWriter, Write},
    path::Path,
    process::{Command, Stdio},
};

use rayon::prelude::*;
use serde_json::Value;

use super::{Evidence, Result, Row};

struct Case {
    id: String,
    dialect: String,
    markdown: String,
    expected: String,
}

fn cases(spec: &Path) -> Result<Vec<Case>> {
    let mut cases = Vec::new();
    for dialect in ["commonmark", "gfm"] {
        let corpus = fs::read_to_string(spec.join(format!("{dialect}.jsonl")))?;
        for line in corpus.lines() {
            let (number, markdown, expected): (usize, String, String) = serde_json::from_str(line)?;
            cases.push(Case {
                id: format!("{dialect}-{number}"),
                dialect: dialect.to_owned(),
                markdown,
                expected,
            });
        }
    }
    for (file, prefix) in [("probes.jsonl", "probe-"), ("combinations.jsonl", "")] {
        let path = spec.join(file);
        // A base revision can predate the combination fixtures.
        if file == "combinations.jsonl" && !path.try_exists()? {
            continue;
        }
        for line in fs::read_to_string(path)?.lines() {
            let (name, dialects, markdown, expected): (String, Vec<String>, String, String) =
                serde_json::from_str(line)?;
            if name.is_empty() || dialects.is_empty() {
                return Err(format!("missing case name or dialect in {file}").into());
            }
            for dialect in dialects {
                if !matches!(dialect.as_str(), "commonmark" | "gfm") {
                    return Err(format!("unknown dialect {dialect} for {name}").into());
                }
                let id = if prefix.is_empty() {
                    format!("{dialect}-{name}")
                } else {
                    format!("{prefix}{name}-{dialect}")
                };
                cases.push(Case {
                    id,
                    dialect,
                    markdown: markdown.clone(),
                    expected: expected.clone(),
                });
            }
        }
    }
    let mut seen = HashSet::new();
    for case in &cases {
        if !seen.insert(&case.id) {
            return Err(format!("duplicate ID {}", case.id).into());
        }
    }
    Ok(cases)
}

fn command(program: &str, args: &[&str], source: &str) -> Result<(String, String, bool)> {
    let mut child = Command::new(program)
        .args(args)
        .env("NO_COLOR", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let written = child
        .stdin
        .take()
        .ok_or("missing stdin")?
        .write_all(source.as_bytes());
    let output = child.wait_with_output()?;
    if output.status.success() {
        written?;
    }
    Ok((
        String::from_utf8(output.stdout)?,
        String::from_utf8(output.stderr)?.trim_end().to_owned(),
        output.status.success(),
    ))
}

impl Evidence {
    fn stage(&mut self, stage: &str, program: &str, args: &[&str], source: &str) -> Option<String> {
        match command(program, args, source) {
            Ok((output, diagnostics, success)) => {
                if !diagnostics.is_empty() {
                    self.diagnostics.insert(stage.to_owned(), diagnostics);
                }
                if success {
                    return Some(output);
                }
                self.errors
                    .insert(stage.to_owned(), format!("{program} failed"));
            }
            Err(error) => {
                self.errors.insert(stage.to_owned(), error.to_string());
            }
        }
        None
    }

    fn render(&mut self, cli: &str, mode: &str, doc: &str) -> Option<String> {
        let parse = format!("parse-{mode}");
        let flags = [
            "-S",
            "secure",
            "--compatibility-mode",
            mode,
            "--failure-level",
            "error",
        ];
        let args = [&["parse"][..], &flags].concat();
        if let Some(ast) = self.stage(&parse, cli, &args, doc)
            && !serde_json::from_str::<Value>(&ast)
                .is_ok_and(|v| v.get("name").and_then(Value::as_str) == Some("document"))
        {
            self.errors
                .insert(parse, "missing document in parser output".to_owned());
        }
        let stage = format!("acdc-{mode}");
        let args = [
            &["convert"][..],
            &flags,
            &[
                "--stdin",
                "-b",
                "html",
                "-a",
                "stylesheet!",
                "-a",
                "nofooter",
                "-o",
                "-",
            ],
        ]
        .concat();
        let html = self.stage(&stage, cli, &args, doc)?;
        // Embedded output omits the document title. Exclude the standalone header.
        let body = html
            .split_once("<body")
            .and_then(|(_, tail)| tail.split_once('>'))
            .and_then(|(_, tail)| tail.rsplit_once("</body>"));
        let Some((body, _)) = body else {
            self.errors.insert(stage, "missing HTML body".to_owned());
            return None;
        };
        Some(body.strip_prefix('\n').unwrap_or(body).to_owned())
    }
}

fn capture(cli: &str, case: &Case) -> Row {
    let mut evidence = Evidence {
        markdown: case.markdown.clone(),
        expected: case.expected.clone(),
        ..Evidence::default()
    };
    if let Some(doc) = evidence.stage(
        "import",
        cli,
        &["import", "--variant", &case.dialect, "--stdin"],
        &case.markdown,
    ) {
        evidence.acdc_asciidoctor = evidence.render(cli, "asciidoctor", &doc);
        evidence.acdc_draft = evidence.render(cli, "draft", &doc);
        evidence.asciidoctor = evidence.stage(
            "asciidoctor",
            "asciidoctor",
            &[
                "_2.0.26_",
                "-S",
                "secure",
                "-s",
                "-a",
                "showtitle",
                "--failure-level",
                "ERROR",
                "-o",
                "-",
                "-",
            ],
            &doc,
        );
        evidence.asciidoc = Some(doc);
    }
    Row {
        id: case.id.clone(),
        evidence,
    }
}

pub(super) fn run(cli: &str, spec: &Path, output: &Path, id: Option<&str>) -> Result<()> {
    let mut inputs = cases(spec)?;
    inputs.retain(|case| id.is_none_or(|key| case.id == key));
    if inputs.is_empty() {
        return Err(format!("no matching cases in {}", spec.display()).into());
    }
    let mut out = BufWriter::new(File::create_new(output)?);
    let rows: Vec<_> = inputs.par_iter().map(|case| capture(cli, case)).collect();
    let mut failures = 0;
    for row in &rows {
        serde_json::to_writer(&mut out, row)?;
        writeln!(out)?;
        if !row.evidence.errors.is_empty() {
            failures += 1;
            eprintln!("{}: {:?}", row.id, row.evidence.errors);
        }
    }
    out.flush()?;
    println!("{} cases, {failures} errors", rows.len());
    if failures != 0 {
        return Err("audit commands failed".into());
    }
    Ok(())
}
