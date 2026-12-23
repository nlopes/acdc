use std::{
    error::Error,
    fs,
    io::{self, Write},
    process::{Command, Output, Stdio},
};

use tempfile::tempdir;

fn spawn_acdc(
    working_dir: Option<&std::path::Path>,
    args: &[&str],
    input: Option<&str>,
) -> io::Result<Output> {
    let mut command = Command::new(env!("CARGO_BIN_EXE_acdc"));
    command
        .args(args)
        .env_remove("ACDC_LOG")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(working_dir) = working_dir {
        command.current_dir(working_dir);
    }
    if input.is_some() {
        command.stdin(Stdio::piped());
    }

    let mut child = command.spawn()?;
    if let Some(input) = input {
        let Some(mut stdin) = child.stdin.take() else {
            return Err(io::Error::other("acdc stdin was not piped"));
        };
        stdin.write_all(input.as_bytes())?;
    }
    child.wait_with_output()
}

fn run_acdc(args: &[&str], input: Option<&str>) -> io::Result<Output> {
    spawn_acdc(None, args, input)
}

#[cfg(any(feature = "html", feature = "lint"))]
fn run_acdc_in(
    working_dir: &std::path::Path,
    args: &[&str],
    input: Option<&str>,
) -> io::Result<Output> {
    spawn_acdc(Some(working_dir), args, input)
}

fn output_text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// Undoes miette's line wrapping: it wraps reports at 80 columns and continues
/// them behind a `│` gutter, so long OS messages (such as Windows ones) span
/// several lines.
fn unwrapped(text: &str) -> String {
    text.split_whitespace()
        .filter(|word| *word != "│")
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn unwrapped_joins_miette_continuation_lines() {
    // Captured from a Windows runner, where the OS message pushes the line
    // past miette's 80 columns.
    let stderr = "  × Parsing error: I/O error: The system cannot find the file specified. (os\r\n  │ error 2)\r\n";
    assert!(unwrapped(stderr).contains("The system cannot find the file specified. (os error 2)"));
}

fn document_commands() -> &'static [&'static [&'static str]] {
    &[
        &["parse"],
        #[cfg(feature = "html")]
        &["convert", "--backend", "html", "--out-file", "-"],
        #[cfg(feature = "lint")]
        &["lint", "--output-style", "compact"],
        #[cfg(feature = "inspect")]
        &["inspect"],
        #[cfg(feature = "execute")]
        &["execute", "--list"],
    ]
}

#[test]
fn failure_level_applies_to_document_commands() -> Result<(), Box<dyn Error>> {
    let directory = tempdir()?;
    fs::write(directory.path().join("warning.adoc"), WARNING_SOURCE)?;
    for command in document_commands() {
        for (level, code) in [
            ("info", 1),
            ("WARN", 1),
            ("warning", 1),
            ("error", 0),
            ("fatal", 0),
        ] {
            let mut args = command.to_vec();
            args.extend(["--failure-level", level, "warning.adoc"]);
            let output = spawn_acdc(Some(directory.path()), &args, None)?;
            let stderr = output_text(&output.stderr);
            assert_eq!(output.status.code(), Some(code), "{args:?}: {stderr}");
            assert_eq!(
                stderr.matches(SECTION_WARNING).count(),
                1,
                "{args:?}: {stderr}"
            );
            if matches!(*command, ["inspect" | "parse" | "convert", ..]) {
                assert!(!output.stdout.is_empty(), "{args:?}");
            }
        }
    }
    Ok(())
}

#[test]
fn block_nesting_limit_applies_to_document_commands() -> Result<(), Box<dyn Error>> {
    let directory = tempfile::tempdir()?;
    let file = directory.path().join("nested.adoc");
    std::fs::write(&file, "====\nA paragraph.\n====\n")?;
    let file = file.to_str().ok_or("non-UTF-8 temporary path")?;
    for command in document_commands() {
        for limit in ["1", "2"] {
            let mut args = command.to_vec();
            args.extend(["--max-block-depth", limit, file]);
            let output = run_acdc(&args, None)?;
            let stderr = output_text(&output.stderr);
            if limit == "1" {
                assert_eq!(output.status.code(), Some(1), "{args:?}: {stderr}");
                assert!(
                    stderr.contains("block nesting exceeds the limit of 1"),
                    "{args:?}: {stderr}"
                );
            } else {
                assert!(output.status.success(), "{args:?}: {stderr}");
            }
        }
    }
    Ok(())
}

#[test]
fn inline_nesting_limit_controls_parse_warnings() -> Result<(), Box<dyn Error>> {
    for limit in ["1", "2"] {
        let output = run_acdc(
            &["parse", "--type", "inline", "--max-inline-depth", limit],
            Some("Text *bold _italic_*."),
        )?;
        let stderr = output_text(&output.stderr);
        assert!(output.status.success(), "{stderr}");
        assert_eq!(
            stderr.contains("inline nesting exceeds the limit of 1"),
            limit == "1",
            "{stderr}"
        );
    }
    Ok(())
}

#[cfg(any(
    feature = "html",
    feature = "lint",
    feature = "inspect",
    feature = "execute"
))]
#[test]
fn include_budget_override_applies_to_each_document_command() -> Result<(), Box<dyn Error>> {
    let directory = tempfile::tempdir()?;
    let entry = directory.path().join("entry.adoc");
    fs::write(directory.path().join("part.adoc"), "abc")?;
    fs::write(&entry, "include::part.adoc[]\ninclude::part.adoc[]\n")?;
    let entry = entry.to_str().ok_or("non-UTF-8 temporary path")?;
    for command in document_commands() {
        for bytes in ["7", "8"] {
            let mut args = command.to_vec();
            args.extend(["--max-total-include-bytes", bytes, entry]);
            let output = run_acdc(&args, None)?;
            let stderr = output_text(&output.stderr);
            if bytes == "8" {
                assert!(output.status.success(), "{args:?}: {stderr}");
            } else {
                assert_eq!(output.status.code(), Some(1), "{args:?}: {stderr}");
                assert!(stderr.contains("limit of 7 bytes"), "{args:?}: {stderr}");
            }
        }
    }
    Ok(())
}

#[cfg(any(
    feature = "html",
    feature = "lint",
    feature = "inspect",
    feature = "execute"
))]
#[test]
fn include_budget_rejects_invalid_cli_values() -> Result<(), Box<dyn Error>> {
    for command in document_commands() {
        for value in ["invalid", "-1", "18446744073709551616"] {
            let mut args = command.to_vec();
            args.extend(["--max-total-include-bytes", value, "unused.adoc"]);
            let output = run_acdc(&args, None)?;
            assert_eq!(
                output.status.code(),
                Some(2),
                "{args:?}: {}",
                output_text(&output.stderr)
            );
        }
    }
    Ok(())
}

#[cfg(any(feature = "html", feature = "lint"))]
#[test]
fn include_budget_override_applies_to_stdin() -> Result<(), Box<dyn Error>> {
    let directory = tempfile::tempdir()?;
    fs::write(directory.path().join("part.adoc"), "abc")?;
    let input = "include::part.adoc[]\ninclude::part.adoc[]\n";
    let commands: &[&[&str]] = &[
        #[cfg(feature = "html")]
        &["convert", "--out-file", "-"],
        #[cfg(feature = "lint")]
        &["lint"],
    ];
    for command in commands {
        for bytes in ["7", "8"] {
            let mut args = command.to_vec();
            args.extend(["--stdin", "--max-total-include-bytes", bytes]);
            let output = run_acdc_in(directory.path(), &args, Some(input))?;
            let stderr = output_text(&output.stderr);
            if bytes == "8" {
                assert!(output.status.success(), "{args:?}: {stderr}");
            } else {
                assert_eq!(output.status.code(), Some(1), "{args:?}: {stderr}");
                assert!(stderr.contains("limit of 7 bytes"), "{args:?}: {stderr}");
            }
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn include_budget_resets_for_each_file_in_a_conversion_batch() -> Result<(), Box<dyn Error>> {
    let directory = tempfile::tempdir()?;
    fs::write(directory.path().join("part.adoc"), "abc")?;
    for name in ["a", "b"] {
        fs::write(
            directory.path().join(format!("{name}.adoc")),
            "include::part.adoc[]\n",
        )?;
    }
    let output = run_acdc_in(
        directory.path(),
        &[
            "convert",
            "--max-total-include-bytes",
            "4",
            "a.adoc",
            "b.adoc",
        ],
        None,
    )?;
    assert!(output.status.success(), "{}", output_text(&output.stderr));
    for name in ["a", "b"] {
        assert!(
            fs::read_to_string(directory.path().join(format!("{name}.html")))?
                .contains("<p>abc</p>")
        );
    }
    Ok(())
}

#[cfg(not(any(
    feature = "html",
    feature = "manpage",
    feature = "markdown",
    feature = "pdf",
    feature = "terminal",
    feature = "execute",
    feature = "inspect",
    feature = "lint",
    feature = "tck",
)))]
#[test]
fn minimal_build_still_exposes_native_json_parsing() -> Result<(), Box<dyn Error>> {
    let output = run_acdc(&[], None)?;
    let stderr = output_text(&output.stderr);

    assert_eq!(output.status.code(), Some(2));
    assert!(stderr.contains("parse"));
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn force_local_file_xrefs_help_explains_the_limits() -> Result<(), Box<dyn Error>> {
    let output = run_acdc(&["convert", "--help"], None)?;
    assert!(output.status.success(), "{}", output_text(&output.stderr));
    let help = output_text(&output.stdout)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(help.contains("--force-local-file-xrefs"), "{help}");
    assert!(help.contains("genuine external file references"), "{help}");
    assert!(help.contains("Antora resource IDs"), "{help}");
    assert!(!help.contains("--ifix"), "{help}");
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn force_local_file_xrefs_resolves_the_anchor() -> Result<(), Box<dyn Error>> {
    let document = "= Doc\n\nSee <<other.adoc#rule.1>> and xref:other.adoc#rule.1[custom].\n\n[[rule.1]]\n== Target\n";

    let output = run_acdc(
        &[
            "convert",
            "--stdin",
            "-e",
            "-o",
            "-",
            "--force-local-file-xrefs",
        ],
        Some(document),
    )?;
    let html = output_text(&output.stdout);
    assert!(output.status.success(), "{}", output_text(&output.stderr));
    assert!(
        html.contains("See <a href=\"#rule.1\">Target</a> and <a href=\"#rule.1\">custom</a>."),
        "{html}"
    );

    let output = run_acdc(&["convert", "--stdin", "-e", "-o", "-"], Some(document))?;
    let html = output_text(&output.stdout);
    assert!(output.status.success(), "{}", output_text(&output.stderr));
    assert!(
        html.contains("See <a href=\"other.html#rule.1\">other.html</a> and <a href=\"other.html#rule.1\">custom</a>."),
        "{html}"
    );
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn force_local_file_xrefs_preserves_urls() -> Result<(), Box<dyn Error>> {
    let document = "= Doc\n\n<<https://example.org/other.adoc#target,Remote>>\n\nxref:https://example.org/other.adoc#target[Remote]\n\n[[target]]\n== Local target\n";
    let output = run_acdc(
        &[
            "convert",
            "--stdin",
            "-e",
            "-o",
            "-",
            "--force-local-file-xrefs",
        ],
        Some(document),
    )?;
    let html = output_text(&output.stdout);
    assert!(output.status.success(), "{}", output_text(&output.stderr));
    assert_eq!(
        html.matches("<a href=\"https://example.org/other.html#target\">Remote</a>")
            .count(),
        2,
        "{html}"
    );
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn convert_requires_an_input() -> Result<(), Box<dyn Error>> {
    let output = run_acdc(&["convert"], None)?;
    let stderr = output_text(&output.stderr);

    assert_eq!(output.status.code(), Some(2));
    assert!(stderr.contains("required arguments were not provided"));
    assert!(
        stderr.contains(&format!(
            "Usage: acdc{} convert",
            std::env::consts::EXE_SUFFIX
        )),
        "{stderr}"
    );
    Ok(())
}

#[cfg(feature = "lint")]
#[test]
fn lint_requires_an_input() -> Result<(), Box<dyn Error>> {
    let output = run_acdc(&["lint"], None)?;
    let stderr = output_text(&output.stderr);

    assert_eq!(output.status.code(), Some(2));
    assert!(stderr.contains("required arguments were not provided"));
    assert!(
        stderr.contains(&format!("Usage: acdc{} lint", std::env::consts::EXE_SUFFIX)),
        "{stderr}"
    );
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn missing_input_file_returns_a_failure() -> Result<(), Box<dyn Error>> {
    let dir = tempdir()?;
    let missing_path = dir.path().join("missing.adoc");
    let missing = missing_path.to_str().ok_or("non-UTF-8 temporary path")?;
    let read_error = fs::read_to_string(missing)
        .err()
        .ok_or("missing input unexpectedly exists")?;
    let output = run_acdc(&["convert", missing], None)?;
    let stderr = output_text(&output.stderr);

    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains(missing), "{stderr}");
    assert!(
        unwrapped(&stderr).contains(&unwrapped(&read_error.to_string())),
        "expected {read_error:?} in:\n{stderr}"
    );
    Ok(())
}

#[cfg(feature = "lint")]
#[test]
fn denied_lint_returns_a_failure() -> Result<(), Box<dyn Error>> {
    let output = run_acdc(
        &[
            "lint",
            "--stdin",
            "--output-style",
            "compact",
            "--deny",
            "hard-tab",
        ],
        Some("a\thard tab\n"),
    )?;
    let stderr = output_text(&output.stderr);

    assert_eq!(output.status.code(), Some(1));
    assert!(stderr.contains("deny[hard-tab]"));
    Ok(())
}

#[cfg(feature = "lint")]
#[test]
fn lint_failure_level_respects_effective_lint_levels() -> Result<(), Box<dyn Error>> {
    let rule = "one-sentence-per-line";
    for (flag, level, code, label) in [
        ("-A", "info", 0, None),
        ("-W", "warn", 1, Some("warn")),
        ("-W", "error", 0, Some("warn")),
        ("-D", "fatal", 1, Some("deny")),
        ("-F", "fatal", 1, Some("forbid")),
    ] {
        let output = run_acdc(
            &[
                "lint",
                "--stdin",
                "--output-style",
                "compact",
                "-A",
                "all",
                "--failure-level",
                level,
                flag,
                rule,
            ],
            Some("One sentence. Another sentence.\n"),
        )?;
        let stderr = output_text(&output.stderr);
        assert_eq!(output.status.code(), Some(code), "{flag} {level}: {stderr}");
        if let Some(label) = label {
            assert!(stderr.starts_with(&format!("{label}[{rule}]")), "{stderr}");
        } else {
            assert!(stderr.is_empty(), "{stderr}");
        }
    }
    Ok(())
}

#[cfg(feature = "lint")]
#[test]
fn one_sentence_per_line_accepts_formatted_sentences() -> Result<(), Box<dyn Error>> {
    let output = run_acdc(
        &[
            "lint",
            "--stdin",
            "--output-style",
            "compact",
            "-A",
            "all",
            "-D",
            "one-sentence-per-line",
        ],
        Some(
            "= Title\n\n*One sentence.*\n_Another sentence._\n\n\
             * *One sentence.*\n  A second sentence.\n\n\
             *The supported values are:*\nUse `foo` for one mode.\n",
        ),
    )?;
    let stderr = output_text(&output.stderr);

    assert_eq!(output.status.code(), Some(0), "{stderr}");
    assert!(stderr.is_empty(), "{stderr}");
    Ok(())
}

#[cfg(feature = "lint")]
#[test]
fn one_sentence_per_line_denies_formatted_violations() -> Result<(), Box<dyn Error>> {
    for (body, message) in [
        (
            "*One sentence.* *Another sentence.*\n",
            "multiple sentences on one source line",
        ),
        (
            "One sentence. *Another sentence*.\n",
            "multiple sentences on one source line",
        ),
        (
            "*One sentence wraps\nonto this line.*\n",
            "sentence spans multiple source lines",
        ),
    ] {
        let output = run_acdc(
            &[
                "lint",
                "--stdin",
                "--output-style",
                "compact",
                "-A",
                "all",
                "-D",
                "one-sentence-per-line",
            ],
            Some(&format!("= Title\n\n{body}")),
        )?;
        let stderr = output_text(&output.stderr);

        assert_eq!(output.status.code(), Some(1), "{body}: {stderr}");
        assert_eq!(stderr.matches("deny[one-sentence-per-line]").count(), 1);
        assert!(stderr.contains(&format!("at 3:1: {message}")), "{stderr}");
    }
    Ok(())
}

#[cfg(feature = "lint")]
#[test]
fn one_sentence_per_line_checks_description_list_values() -> Result<(), Box<dyn Error>> {
    for (body, expected_message) in [
        (
            "Subject:: One sentence. Another sentence.\n",
            Some("multiple sentences on one source line"),
        ),
        (
            "Subject:: *One sentence.* _Another sentence._\n",
            Some("multiple sentences on one source line"),
        ),
        (
            "Subject:: One sentence wraps\nonto another line.\n",
            Some("sentence spans multiple source lines"),
        ),
        ("Subject:: One sentence.\n", None),
        ("One term. Another:: One sentence.\n", None),
    ] {
        let output = run_acdc(
            &[
                "lint",
                "--stdin",
                "--output-style",
                "compact",
                "-A",
                "all",
                "-D",
                "one-sentence-per-line",
            ],
            Some(&format!("= Title\n\n{body}")),
        )?;
        let stderr = output_text(&output.stderr);

        if let Some(message) = expected_message {
            assert_eq!(output.status.code(), Some(1), "{body}: {stderr}");
            assert_eq!(stderr.matches("deny[one-sentence-per-line]").count(), 1);
            assert!(stderr.contains(&format!("at 3:1: {message}")), "{stderr}");
        } else {
            assert_eq!(output.status.code(), Some(0), "{body}: {stderr}");
            assert!(stderr.is_empty(), "{stderr}");
        }
    }
    Ok(())
}

#[cfg(feature = "tck")]
#[test]
fn invalid_tck_type_returns_a_failure() -> Result<(), Box<dyn Error>> {
    let output = run_acdc(
        &["tck"],
        Some(r#"{"contents":"text","path":"test.adoc","type":"document"}"#),
    )?;
    let stderr = output_text(&output.stderr);

    assert_eq!(output.status.code(), Some(1));
    assert!(stderr.contains("unsupported TCK type `document`"));
    Ok(())
}

#[cfg(feature = "tck")]
#[test]
fn tck_rejects_unsupported_content_without_partial_json() -> Result<(), Box<dyn Error>> {
    for (kind, contents) in [
        ("block", "Before.\n\nInline image:photo.png[Alt]."),
        ("inline", "Before image:photo.png[Alt]."),
    ] {
        let input = serde_json::json!({"contents": contents, "path": "test.adoc", "type": kind})
            .to_string();
        let output = run_acdc(&["tck"], Some(&input))?;
        assert!(!output.status.success());
        assert_eq!(output.stdout, [] as [u8; 0]);
        let diagnostic: serde_json::Value = serde_json::from_slice(&output.stderr)?;
        assert_eq!(
            diagnostic.get("kind"),
            Some(&serde_json::json!("unsupported-asg"))
        );
    }
    Ok(())
}

#[cfg(feature = "tck")]
#[test]
fn tck_uses_draft_attributes_and_checked_media_targets() -> Result<(), Box<dyn Error>> {
    let input = serde_json::json!({
        "contents": "[#photo]\n[role=one,role=two]\naudio::photo.ogg[title=\"*Literal*\"]",
        "path": "test.adoc", "type": "block",
    })
    .to_string();
    let output = run_acdc(&["tck"], Some(&input))?;
    assert!(output.status.success(), "{}", output_text(&output.stderr));
    let json: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    let image = &json
        .pointer("/blocks/0")
        .cloned()
        .ok_or("missing JSON value")?;
    assert_eq!(
        image
            .pointer("/target")
            .cloned()
            .ok_or("missing JSON value")?,
        "photo.ogg"
    );
    assert_eq!(
        image.pointer("/id").cloned().ok_or("missing JSON value")?,
        "photo"
    );
    assert_eq!(
        image
            .pointer("/metadata/roles")
            .cloned()
            .ok_or("missing JSON value")?,
        serde_json::json!(["one", "two"])
    );
    assert_eq!(
        image
            .pointer("/title/0/value")
            .cloned()
            .ok_or("missing JSON value")?,
        "*Literal*"
    );
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn converts_stdin_to_stdout() -> Result<(), Box<dyn Error>> {
    let output = run_acdc(
        &["convert", "--stdin", "--out-file", "-"],
        Some("= CLI integration test\n\nConverted body.\n"),
    )?;
    let stdout = output_text(&output.stdout);

    assert!(output.status.success());
    assert!(stdout.contains("<!DOCTYPE html>"));
    assert!(stdout.contains("Converted body."));
    Ok(())
}

const WARNING_SOURCE: &str = "= Warnings\n\n== First\n\n==== Skipped\n\nRetained warning body.\n";
const SECTION_WARNING: &str = "section title out of sequence";

#[cfg(feature = "html")]
#[test]
fn convert_failure_level_finishes_all_files_and_distinguishes_converter_warnings()
-> Result<(), Box<dyn Error>> {
    let dir = tempdir()?;
    fs::write(
        dir.path().join("error.adoc"),
        "ifeval::[1 = 1]\nBody.\nendif::[]\n",
    )?;
    fs::write(
        dir.path().join("style.adoc"),
        "= Styles\n:stylesheet: missing.css\n\nLast file.\n",
    )?;
    for (level, code) in [("warn", 1), ("error", 0)] {
        let output = run_acdc_in(
            dir.path(),
            &["convert", "--failure-level", level, "-o", "-", "style.adoc"],
            None,
        )?;
        assert_eq!(output.status.code(), Some(code));
        assert!(output_text(&output.stderr).contains("could not read custom stylesheet"));
    }
    let output = run_acdc_in(
        dir.path(),
        &[
            "convert",
            "--failure-level",
            "ERROR",
            "error.adoc",
            "style.adoc",
        ],
        None,
    )?;
    assert_eq!(output.status.code(), Some(1));
    let stderr = output_text(&output.stderr);
    assert_eq!(stderr.matches("invalid expression").count(), 1, "{stderr}");
    assert_eq!(
        stderr.matches("could not read custom stylesheet").count(),
        1,
        "{stderr}"
    );
    assert!(fs::read_to_string(dir.path().join("error.html"))?.contains("Body."));
    assert!(fs::read_to_string(dir.path().join("style.html"))?.contains("Last file."));
    let conflict = run_acdc_in(
        dir.path(),
        &[
            "convert",
            "--failure-level",
            "error",
            "--fail-on-warnings",
            "style.adoc",
        ],
        None,
    )?;
    assert_eq!(conflict.status.code(), Some(2));
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn missing_body_attribute_can_fail_conversion() -> Result<(), Box<dyn Error>> {
    let output = run_acdc(
        &[
            "convert",
            "--stdin",
            "--embedded",
            "-o",
            "-",
            "--fail-on-warnings",
            "-a",
            "attribute-missing=warn",
        ],
        Some("A {typo} body reference.\n"),
    )?;
    let stderr = output_text(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(output_text(&output.stdout).contains("A {typo} body reference."));
    assert_eq!(
        stderr
            .matches("skipping reference to missing attribute: typo")
            .count(),
        1,
        "{stderr}"
    );
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn fail_on_warnings_handles_stdin_and_remains_independent_of_strict() -> Result<(), Box<dyn Error>>
{
    for flags in [
        vec![],
        vec!["--strict"],
        vec!["--fail-on-warnings"],
        vec!["--strict", "--fail-on-warnings"],
    ] {
        let mut args = vec!["convert", "--stdin", "--embedded", "--out-file", "-"];
        args.extend(&flags);
        let output = run_acdc(&args, Some(WARNING_SOURCE))?;
        let stderr = output_text(&output.stderr);
        let failed = flags.contains(&"--fail-on-warnings");

        assert_eq!(output.status.code(), Some(i32::from(failed)), "{stderr}");
        assert!(output_text(&output.stdout).contains("Retained warning body."));
        assert_eq!(stderr.matches(SECTION_WARNING).count(), 1, "{stderr}");
        assert_eq!(
            stderr.contains("conversion emitted 1 warning; --fail-on-warnings is set"),
            failed,
            "{stderr}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn fail_on_warnings_allows_clean_conversion() -> Result<(), Box<dyn Error>> {
    for flags in [
        vec!["--fail-on-warnings"],
        vec!["--strict", "--fail-on-warnings"],
    ] {
        let mut args = vec!["convert", "--stdin", "--embedded", "--out-file", "-"];
        args.extend(flags);
        let output = run_acdc(&args, Some("Clean conversion body.\n"))?;

        assert!(output.status.success(), "{}", output_text(&output.stderr));
        assert!(output_text(&output.stdout).contains("Clean conversion body."));
        assert!(output.stderr.is_empty(), "{}", output_text(&output.stderr));
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn warn_unknown_block_macros_reports_macro_lines_with_unknown_names() -> Result<(), Box<dyn Error>>
{
    for flags in [
        vec![],
        vec!["--warn-unknown-block-macros"],
        vec!["--warn-unknown-block-macros", "--fail-on-warnings"],
    ] {
        let mut args = vec!["convert", "--stdin", "--embedded", "--out-file", "-"];
        args.extend(&flags);
        let output = run_acdc(&args, Some("image::cover.png[]\n\npagelsit::posts[]\n"))?;
        let stderr = output_text(&output.stderr);
        let warned = flags.contains(&"--warn-unknown-block-macros");
        let failed = flags.contains(&"--fail-on-warnings");

        assert_eq!(output.status.code(), Some(i32::from(failed)), "{stderr}");
        assert!(output_text(&output.stdout).contains("pagelsit::posts[]"));
        assert_eq!(
            stderr.matches("unknown name for block macro").count(),
            usize::from(warned),
            "{stderr}"
        );
        assert_eq!(
            stderr.contains("unknown name for block macro: pagelsit"),
            warned,
            "{stderr}"
        );
    }
    Ok(())
}

#[cfg(feature = "manpage")]
#[test]
fn fail_on_warnings_accepts_literal_name_with_custom_manname_title() -> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for embedded in [false, true] {
            for (setting, heading, fails) in [
                ("manname-title=NOMS", "NAME", false),
                ("manname-title=", "NAME", false),
                ("manname-title!", "NAME", false),
                ("manname-title=NOMS", "NOMS", false),
                ("manname-title=NOMS", "OTHER", true),
            ] {
                let source = format!(
                    "= names(1)\n:doctype: manpage\n:revdate: 2026-11-06\n\n== {heading}\n\nnames - purpose\n\n== SYNOPSIS\n\nnames\n"
                );
                let mut args = vec![
                    "convert",
                    "--stdin",
                    "-b",
                    "manpage",
                    "--out-file",
                    "-",
                    "--fail-on-warnings",
                    "--compatibility-mode",
                    mode,
                    "-a",
                    setting,
                    "-a",
                    "manname=names",
                    "-a",
                    "manpurpose=purpose",
                ];
                if embedded {
                    args.push("--embedded");
                }
                let output = run_acdc(&args, Some(&source))?;
                let stderr = output_text(&output.stderr);
                assert_eq!(
                    output.status.code(),
                    Some(i32::from(fails)),
                    "{setting}, {heading}: {stderr}"
                );
                assert_eq!(
                    stderr.contains("name section should be first"),
                    fails,
                    "{stderr}"
                );
                assert!(output_text(&output.stdout).contains(".SH \"SYNOPSIS\""));
            }
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn fail_on_warnings_retains_file_and_stdout_output_for_file_input() -> Result<(), Box<dyn Error>> {
    let directory = tempdir()?;
    let input = directory.path().join("warning.adoc");
    let explicit = directory.path().join("explicit.html");
    fs::write(&input, WARNING_SOURCE)?;
    let input_arg = input.to_string_lossy();
    let explicit_arg = explicit.to_string_lossy();

    for destination in [None, Some("-"), Some(explicit_arg.as_ref())] {
        let mut args = vec!["convert", "--fail-on-warnings", input_arg.as_ref()];
        if let Some(destination) = destination {
            args.extend(["--out-file", destination]);
        }
        let output = run_acdc(&args, None)?;
        let stderr = output_text(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{stderr}");
        assert_eq!(stderr.matches(SECTION_WARNING).count(), 1, "{stderr}");
        let rendered = match destination {
            Some("-") => output_text(&output.stdout),
            Some(_) => fs::read_to_string(&explicit)?,
            None => fs::read_to_string(input.with_extension("html"))?,
        };
        assert!(rendered.contains("Retained warning body."));
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn fail_on_warnings_counts_preprocessor_warnings_once() -> Result<(), Box<dyn Error>> {
    let directory = tempdir()?;
    let input = "include::missing-sc-272.adoc[]\n\nPreprocessor body retained.\n";
    for fail_on_warnings in [false, true] {
        let mut args = vec!["convert", "--stdin", "--embedded", "--out-file", "-"];
        if fail_on_warnings {
            args.push("--fail-on-warnings");
        }
        let output = run_acdc_in(directory.path(), &args, Some(input))?;
        let stderr = output_text(&output.stderr);
        assert_eq!(
            output.status.code(),
            Some(i32::from(fail_on_warnings)),
            "{stderr}"
        );
        assert_eq!(
            stderr.matches("include file not found").count(),
            1,
            "{stderr}"
        );
        assert!(output_text(&output.stdout).contains("Preprocessor body retained."));
        assert_eq!(
            stderr.contains("conversion emitted 1 warning"),
            fail_on_warnings,
            "{stderr}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn fail_on_warnings_counts_parser_and_converter_warnings_once() -> Result<(), Box<dyn Error>> {
    let directory = tempdir()?;
    let input = directory.path().join("styles.adoc");
    let source = "= Styles\n:stylesheet: missing-sc-272.css\n\n== First\n\n==== Skipped\n\nStylesheet body retained.\n";
    fs::write(&input, source)?;
    let input_arg = input.to_string_lossy();
    for from_stdin in [false, true] {
        for fail_on_warnings in [false, true] {
            let mut args = vec!["convert", "--out-file", "-"];
            args.push(if from_stdin {
                "--stdin"
            } else {
                input_arg.as_ref()
            });
            if fail_on_warnings {
                args.push("--fail-on-warnings");
            }
            let output = run_acdc_in(directory.path(), &args, from_stdin.then_some(source))?;
            let stderr = output_text(&output.stderr);
            assert_eq!(
                output.status.code(),
                Some(i32::from(fail_on_warnings)),
                "{stderr}"
            );
            assert_eq!(stderr.matches(SECTION_WARNING).count(), 1, "{stderr}");
            assert_eq!(
                stderr.matches("could not read custom stylesheet").count(),
                1,
                "{stderr}"
            );
            assert!(output_text(&output.stdout).contains("Stylesheet body retained."));
            assert_eq!(
                stderr.contains("conversion emitted 2 warnings"),
                fail_on_warnings,
                "{stderr}"
            );
        }
    }
    Ok(())
}

#[cfg(all(unix, feature = "html"))]
#[test]
fn linked_stylesheet_applies_umask_only_to_new_files() -> Result<(), Box<dyn Error>> {
    use std::os::unix::fs::PermissionsExt as _;

    let directory = tempdir()?;
    fs::write(
        directory.path().join("page.adoc"),
        "= Styles\n:linkcss:\n\nBody.\n",
    )?;
    let source = directory.path().join("theme.css");
    fs::write(&source, "p {}")?;
    fs::set_permissions(&source, fs::Permissions::from_mode(0o644))?;
    for (filename, custom, installed_mode) in [
        ("asciidoctor-light-mode.css", false, None),
        ("asciidoctor-light-mode.css", false, Some(0o644)),
        ("copied.css", true, None),
        ("copied.css", true, Some(0o640)),
    ] {
        let stylesheet = directory.path().join(filename);
        if let Some(mode) = installed_mode {
            fs::write(&stylesheet, "/* installed */")?;
            fs::set_permissions(&stylesheet, fs::Permissions::from_mode(mode))?;
        }
        let mut command = Command::new("/bin/sh");
        command
            .current_dir(directory.path())
            .env_remove("ACDC_LOG")
            .args([
                "-c",
                r#"umask 077 && exec "$@""#,
                "sh",
                env!("CARGO_BIN_EXE_acdc"),
                "convert",
                "--backend",
                "html",
                "--safe-mode",
                "safe",
                "--fail-on-warnings",
            ]);
        if custom {
            command.args(["-a", "copycss=theme.css", "-a", "stylesheet=copied.css"]);
        }
        let output = command.arg("page.adoc").output()?;
        assert!(output.status.success(), "{}", output_text(&output.stderr));
        assert_eq!(
            fs::metadata(&stylesheet)?.permissions().mode() & 0o777,
            installed_mode.unwrap_or(0o600)
        );
        let css = fs::read_to_string(&stylesheet)?;
        if custom {
            assert_eq!(css, "p {}");
        } else {
            assert!(css.contains("Asciidoctor default stylesheet"));
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn fail_on_warnings_processes_all_selected_files_and_preserves_error_reporting()
-> Result<(), Box<dyn Error>> {
    for include_error in [false, true] {
        let directory = tempdir()?;
        let warning = directory.path().join("warning.adoc");
        let clean = directory.path().join("clean.adoc");
        let missing = directory.path().join("missing.adoc");
        fs::write(&warning, WARNING_SOURCE)?;
        fs::write(&clean, "Clean file body.\n")?;
        let warning_arg = warning.to_string_lossy();
        let clean_arg = clean.to_string_lossy();
        let missing_arg = missing.to_string_lossy();
        let mut args = vec!["convert", "--fail-on-warnings", "--timings"];
        if include_error {
            args.push(missing_arg.as_ref());
        }
        args.extend([warning_arg.as_ref(), clean_arg.as_ref()]);

        let output = run_acdc(&args, None)?;
        let stderr = output_text(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{stderr}");
        assert_eq!(stderr.matches(SECTION_WARNING).count(), 1, "{stderr}");
        assert!(
            fs::read_to_string(warning.with_extension("html"))?.contains("Retained warning body.")
        );
        assert!(fs::read_to_string(clean.with_extension("html"))?.contains("Clean file body."));
        assert_eq!(
            stderr.contains("failed to process 1 file(s)"),
            include_error,
            "{stderr}"
        );
        assert_eq!(
            stderr.contains("conversion emitted 1 warning"),
            !include_error,
            "{stderr}"
        );
        assert!(stderr.contains("Wall clock"), "{stderr}");
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn fail_on_warnings_keeps_explicit_output_first_file_policy() -> Result<(), Box<dyn Error>> {
    let directory = tempdir()?;
    let warning = directory.path().join("warning.adoc");
    let clean = directory.path().join("clean.adoc");
    let destination = directory.path().join("result.html");
    fs::write(&warning, WARNING_SOURCE)?;
    fs::write(&clean, "Clean file body.\n")?;
    let warning_arg = warning.to_string_lossy();
    let clean_arg = clean.to_string_lossy();
    let destination_arg = destination.to_string_lossy();
    for warning_first in [false, true] {
        let files = if warning_first {
            [warning_arg.as_ref(), clean_arg.as_ref()]
        } else {
            [clean_arg.as_ref(), warning_arg.as_ref()]
        };
        let mut args = vec![
            "convert",
            "--fail-on-warnings",
            "--out-file",
            destination_arg.as_ref(),
        ];
        args.extend(files);
        let output = run_acdc(&args, None)?;
        let stderr = output_text(&output.stderr);
        assert_eq!(
            output.status.code(),
            Some(i32::from(warning_first)),
            "{stderr}"
        );
        assert_eq!(
            stderr.matches(SECTION_WARNING).count(),
            usize::from(warning_first),
            "{stderr}"
        );
        assert!(stderr.contains("only processing first file"), "{stderr}");
        let rendered = fs::read_to_string(&destination)?;
        assert_eq!(rendered.contains("Retained warning body."), warning_first);
        assert_eq!(rendered.contains("Clean file body."), !warning_first);
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn fail_on_warnings_ignores_tracing_and_cli_notices() -> Result<(), Box<dyn Error>> {
    let directory = tempdir()?;
    let input = directory.path().join("clean.adoc");
    fs::write(&input, "Clean file body.\n")?;
    let output = Command::new(env!("CARGO_BIN_EXE_acdc"))
        .args(["convert", "--fail-on-warnings", "--open", "--out-file", "-"])
        .arg(&input)
        .env("ACDC_LOG", "warn")
        .output()?;
    let stderr = output_text(&output.stderr);

    assert!(output.status.success(), "{stderr}");
    assert_eq!(
        stderr
            .matches("--open ignored when output is stdout")
            .count(),
        2,
        "{stderr}"
    );
    assert!(output_text(&output.stdout).contains("Clean file body."));
    Ok(())
}

#[cfg(feature = "terminal")]
#[test]
fn fail_on_warnings_covers_terminal_stdin_files_and_outputs() -> Result<(), Box<dyn Error>> {
    let directory = tempdir()?;
    let input = directory.path().join("warning.adoc");
    let destination = directory.path().join("result.txt");
    let source =
        format!("{WARNING_SOURCE}\n[source,php,options=mixed]\n----\n<?php echo 1; ?>\n----\n");
    fs::write(&input, &source)?;
    let input_arg = input.to_string_lossy();
    let destination_arg = destination.to_string_lossy();
    for from_stdin in [false, true] {
        for to_file in [false, true] {
            let mut args = vec![
                "convert",
                "--backend",
                "terminal",
                "--no-pager",
                "--fail-on-warnings",
            ];
            args.push(if from_stdin {
                "--stdin"
            } else {
                input_arg.as_ref()
            });
            if to_file {
                args.extend(["--out-file", destination_arg.as_ref()]);
            }
            let output = run_acdc(&args, from_stdin.then_some(source.as_str()))?;
            let stderr = output_text(&output.stderr);
            assert_eq!(output.status.code(), Some(1), "{stderr}");
            assert_eq!(stderr.matches(SECTION_WARNING).count(), 1, "{stderr}");
            assert_eq!(
                stderr
                    .matches("PHP source block mixed-mode highlighting")
                    .count(),
                1,
                "{stderr}"
            );
            assert!(stderr.contains("conversion emitted 2 warnings"), "{stderr}");
            let rendered = if to_file {
                fs::read_to_string(&destination)?
            } else {
                output_text(&output.stdout)
            };
            assert!(rendered.contains("Retained warning body."));
        }
    }

    let clean = directory.path().join("clean.adoc");
    fs::write(&clean, "Clean terminal body.\n")?;
    let clean_arg = clean.to_string_lossy();
    let output = run_acdc(
        &[
            "convert",
            "--backend",
            "terminal",
            "--no-pager",
            "--fail-on-warnings",
            input_arg.as_ref(),
            clean_arg.as_ref(),
        ],
        None,
    )?;
    let stderr = output_text(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("conversion emitted 2 warnings"), "{stderr}");
    assert!(output_text(&output.stdout).contains("Clean terminal body."));
    Ok(())
}

#[cfg(feature = "pdf")]
#[test]
fn fail_on_warnings_keeps_strict_asset_errors_fatal() -> Result<(), Box<dyn Error>> {
    let directory = tempfile::tempdir()?;
    let input = directory.path().join("assets.adoc");
    std::fs::write(&input, "= Assets\n\nimage::missing-sc-272.svg[]\n")?;
    let input_arg = input.to_string_lossy();
    for strict in [false, true] {
        for fail_on_warnings in [false, true] {
            let mut args = vec![
                "convert",
                "--backend",
                "pdf",
                "--out-file",
                "-",
                input_arg.as_ref(),
            ];
            if strict {
                args.push("--strict");
            }
            if fail_on_warnings {
                args.push("--fail-on-warnings");
            }
            let output = run_acdc(&args, None)?;
            let stderr = output_text(&output.stderr);

            assert_eq!(
                output.status.code(),
                Some(i32::from(strict || fail_on_warnings)),
                "{stderr}"
            );
            if strict {
                assert_eq!(output.stdout, [] as [u8; 0]);
                assert!(stderr.contains("failed to resolve 1 image(s)"), "{stderr}");
                assert!(!stderr.contains("conversion emitted"), "{stderr}");
            } else {
                assert!(output.stdout.starts_with(b"%PDF-"));
                assert_eq!(
                    stderr.contains("conversion emitted 1 warning"),
                    fail_on_warnings,
                    "{stderr}"
                );
            }
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn command_line_attributes_cannot_be_changed_by_document_entries() -> Result<(), Box<dyn Error>> {
    let locked_set = run_acdc(
        &[
            "convert",
            "--embedded",
            "--stdin",
            "--out-file",
            "-",
            "-a",
            "experimental",
        ],
        Some("Before.\n\n:experimental!:\n\nkbd:[Ctrl+C]\n"),
    )?;
    let locked_unset = run_acdc(
        &[
            "convert",
            "--embedded",
            "--stdin",
            "--out-file",
            "-",
            "-a",
            "experimental!",
        ],
        Some("Before.\n\n:experimental:\n\nkbd:[Ctrl+C]\n"),
    )?;
    let set_output = output_text(&locked_set.stdout);
    let unset_output = output_text(&locked_unset.stdout);

    assert!(
        locked_set.status.success(),
        "{}",
        output_text(&locked_set.stderr)
    );
    assert!(
        locked_unset.status.success(),
        "{}",
        output_text(&locked_unset.stderr)
    );
    assert!(set_output.contains("<kbd>Ctrl</kbd>+<kbd>C</kbd>"));
    assert!(unset_output.contains("kbd:[Ctrl+C]"));
    assert!(!unset_output.contains("<kbd>"));
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn soft_command_line_attributes_can_be_changed_by_document_entries() -> Result<(), Box<dyn Error>> {
    let output = run_acdc(
        &[
            "convert",
            "--embedded",
            "--stdin",
            "--out-file",
            "-",
            "-a",
            "project@=api",
            "-a",
            "team=api@",
            "-a",
            "!feature=@",
            "-a",
            "!mode@",
            "-a",
            "suffix!@",
            "-a",
            "removed@=api",
        ],
        Some(
            ":project: document\n\
             :team: document\n\
             :feature: document\n\
             :mode: document\n\
             :suffix: document\n\
             :removed!:\n\n\
             {project}|{team}|{feature}|{mode}|{suffix}|{removed}\n",
        ),
    )?;
    let converted = output_text(&output.stdout);

    assert!(output.status.success(), "{}", output_text(&output.stderr));
    assert!(converted.contains("document|document|document|document|document|{removed}"));
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn converter_defaults_remain_document_overridable() -> Result<(), Box<dyn Error>> {
    let output = run_acdc(
        &["convert", "--stdin", "--out-file", "-"],
        Some("= T\n:lang: fr\n\nBody.\n"),
    )?;
    let converted = output_text(&output.stdout);

    assert!(output.status.success(), "{}", output_text(&output.stderr));
    assert!(converted.contains("<html lang=\"fr\">"));
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn implied_and_conversion_only_attributes_are_not_available_in_the_parser()
-> Result<(), Box<dyn Error>> {
    let output = run_acdc(
        &[
            "convert",
            "--stdin",
            "--out-file",
            "-",
            "-a",
            "outdir=caller-dir",
            "-a",
            "outfile=caller-file",
        ],
        Some("= T\n\n{lang}|{outdir}|{outfile}\n"),
    )?;
    let converted = output_text(&output.stdout);

    assert!(output.status.success(), "{}", output_text(&output.stderr));
    assert!(converted.contains("<html lang=\"en\">"));
    assert!(converted.contains("{lang}|{outdir}|{outfile}"));
    Ok(())
}

#[cfg(any(
    feature = "html",
    feature = "markdown",
    feature = "manpage",
    feature = "terminal",
    feature = "pdf"
))]
#[test]
fn backend_selection_help_describes_only_compiled_variants() -> Result<(), Box<dyn Error>> {
    let output = run_acdc(&["convert", "--help"], None)?;
    assert!(output.status.success(), "{}", output_text(&output.stderr));
    let help = output_text(&output.stdout)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let html = cfg!(feature = "html");
    let markdown = cfg!(feature = "markdown");
    assert_eq!(help.contains("--variant <VARIANT>"), html || markdown);
    assert_eq!(help.contains("standard: HTML (default)"), html);
    assert_eq!(help.contains("gfm: Markdown (default)"), markdown);
    Ok(())
}

#[cfg(all(feature = "html", feature = "markdown"))]
#[test]
fn backend_selection_uses_converter_defaults_and_accepts_aliases() -> Result<(), Box<dyn Error>> {
    for (backend, variant, source, expected) in [
        ("html", None, "{backend}", "html5</p>"),
        ("html5s", None, "{backend}", "html5s</p>"),
        ("html", Some("semantic"), "{backend}", "html5s</p>"),
        ("md", None, "NOTE: Hello", "> [!NOTE]"),
        ("md", Some("cm"), "NOTE: Hello", "> **Note"),
        ("markdown", Some("github"), "NOTE: Hello", "> [!NOTE]"),
        ("md", Some("github-flavored"), "NOTE: Hello", "> [!NOTE]"),
    ] {
        let mut args = vec!["convert", "-b", backend, "--embedded", "--stdin", "-o", "-"];
        if let Some(variant) = variant {
            args.extend(["--variant", variant]);
        }
        let output = run_acdc(&args, Some(source))?;
        assert!(
            output.status.success(),
            "{args:?}: {}",
            output_text(&output.stderr)
        );
        let rendered = output_text(&output.stdout);
        assert!(rendered.contains(expected), "{args:?}: {rendered}");
    }
    Ok(())
}

#[cfg(all(feature = "html", feature = "markdown"))]
#[test]
fn backend_selection_rejects_mismatches_before_opening_input() -> Result<(), Box<dyn Error>> {
    for (backend, variant, expected) in [
        (
            "html5s",
            "semantic",
            "--backend html5s does not accept a variant",
        ),
        (
            "html",
            "github",
            "variant 'gfm' is not supported by backend 'html'",
        ),
        (
            "md",
            "standard",
            "variant 'standard' is not supported by backend 'markdown'",
        ),
        #[cfg(feature = "pdf")]
        ("pdf", "cm", "backend 'pdf' does not accept a variant"),
    ] {
        let args = [
            "convert",
            "-b",
            backend,
            "--variant",
            variant,
            "missing.adoc",
        ];
        let output = run_acdc(&args, None)?;
        assert_eq!(output.status.code(), Some(1));
        let stderr = output_text(&output.stderr);
        assert!(stderr.contains(expected), "{args:?}: {stderr}");
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn selected_backend_attributes_are_available_during_parsing() -> Result<(), Box<dyn Error>> {
    let temp = tempdir()?;
    let document = temp.path().join("backend-attributes.adoc");
    fs::write(
        &document,
        "ifdef::backend-html5-doctype-book[]\n\
         backend={backend}; basebackend={basebackend}; filetype={filetype}; \
         outfilesuffix={outfilesuffix}; htmlsyntax={htmlsyntax}\n\
         endif::[]\n\
         ifdef::backend-pdf[]\n\
         wrong backend\n\
         endif::[]\n",
    )?;
    let document_arg = document.to_string_lossy();

    let output = run_acdc(
        &["convert", "--doctype", "book", document_arg.as_ref()],
        None,
    )?;
    let converted = fs::read_to_string(document.with_extension("html"))?;

    assert!(output.status.success(), "{}", output_text(&output.stderr));
    assert!(converted.contains(
        "backend=html5; basebackend=html; filetype=html; outfilesuffix=.html; htmlsyntax=html"
    ));
    assert!(!converted.contains("wrong backend"));
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn toc2_document_and_cli_settings_warn_once_and_keep_sidebar_output() -> Result<(), Box<dyn Error>>
{
    const INPUT: &str = "= T\n:toc2:\n:toc2:\n\n== Section\n\nBody.\n\n:toc2:\n\nMore.\n";
    for attribute in [None, Some("toc2"), Some("toc2@")] {
        let mut args = vec!["convert", "--stdin", "--out-file", "-"];
        if let Some(attribute) = attribute {
            args.extend(["-a", attribute]);
        }
        let output = run_acdc(&args, Some(INPUT))?;
        let stderr = output_text(&output.stderr);
        assert!(output.status.success(), "{stderr}");
        assert_eq!(
            stderr.matches("`toc2` is deprecated").count(),
            1,
            "{stderr}"
        );
        assert!(stderr.contains("-a toc=left"), "{stderr}");
        assert!(output_text(&output.stdout).contains("class=\"article toc2 toc-left\""));
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn toc2_warning_obeys_fail_on_warnings_and_retains_output() -> Result<(), Box<dyn Error>> {
    let output = run_acdc(
        &[
            "convert",
            "--stdin",
            "--out-file",
            "-",
            "--fail-on-warnings",
            "-a",
            "toc2",
        ],
        Some("= T\n\n== Section\n\nBody.\n"),
    )?;
    let stderr = output_text(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert_eq!(
        stderr.matches("`toc2` is deprecated").count(),
        1,
        "{stderr}"
    );
    assert!(output_text(&output.stdout).contains("class=\"article toc2 toc-left\""));
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn toc2_caller_unset_and_modern_toc_settings_do_not_warn() -> Result<(), Box<dyn Error>> {
    for (attribute, input) in [
        ("toc2!", "= T\n:toc2:\n\nBody.\n"),
        ("toc=left", "= T\n\nBody.\n"),
        ("toc-class=toc2", "= T\n:toc: left\n\nBody.\n"),
    ] {
        let output = run_acdc(
            &["convert", "--stdin", "--out-file", "-", "-a", attribute],
            Some(input),
        )?;
        let stderr = output_text(&output.stderr);
        assert!(output.status.success(), "{stderr}");
        assert!(!stderr.contains("`toc2` is deprecated"), "{stderr}");
    }
    Ok(())
}

fn timing_value<'a>(report: &'a str, label: &str) -> Result<&'a str, Box<dyn Error>> {
    let mut rows = report
        .lines()
        .filter_map(|line| line.trim_start().strip_prefix(label)?.strip_prefix(' '));
    let row = rows
        .next()
        .ok_or_else(|| format!("missing {label} in {report}"))?;
    assert!(rows.next().is_none(), "duplicate {label} in {report}");
    let elapsed = row
        .split_once("  (")
        .map_or(row, |(duration, _)| duration)
        .trim();
    assert_eq!(elapsed.split_whitespace().count(), 1, "{row}");
    Ok(elapsed)
}

fn check_timing_row(report: &str, label: &str) -> Result<(), Box<dyn Error>> {
    timing_value(report, label)?
        .strip_suffix("ns")
        .ok_or("expected nanoseconds")?
        .parse::<u128>()?;
    Ok(())
}

#[test]
fn human_readable_requires_timings() -> Result<(), Box<dyn Error>> {
    for args in [
        &["parse", "--human-readable"][..],
        #[cfg(feature = "html")]
        &["convert", "--stdin", "--human-readable"],
    ] {
        let output = run_acdc(args, Some("Hello."))?;
        let stderr = output_text(&output.stderr);
        assert_eq!(output.status.code(), Some(2), "{stderr}");
        assert!(stderr.contains("--timings"), "{stderr}");
    }
    Ok(())
}

#[test]
fn human_readable_timings_use_one_scaled_duration() -> Result<(), Box<dyn Error>> {
    let source = "A paragraph.\n\n".repeat(100);
    for args in [
        &["parse", "--timings", "--human-readable"][..],
        #[cfg(feature = "html")]
        &[
            "convert",
            "--stdin",
            "--human-readable",
            "--timings=detailed",
        ],
    ] {
        let output = run_acdc(args, Some(&source))?;
        let stderr = output_text(&output.stderr);
        assert!(output.status.success(), "{stderr}");
        let total = timing_value(&stderr, "total")?;
        assert!(total.ends_with('s') && !total.ends_with("ns"), "{stderr}");
        assert!(!stderr.contains("Nanoseconds"), "{stderr}");
    }
    Ok(())
}

#[test]
fn parser_timings_keep_json_on_stdout() -> Result<(), Box<dyn Error>> {
    for kind in ["block", "inline"] {
        let input = "Hello, *world*.";
        let plain = run_acdc(&["parse", "--type", kind], Some(input))?;
        let timed = run_acdc(&["parse", "--type", kind, "--timings"], Some(input))?;
        let stderr = output_text(&timed.stderr);
        assert!(timed.status.success(), "{stderr}");
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&plain.stdout)?,
            serde_json::from_slice::<serde_json::Value>(&timed.stdout)?
        );
        assert!(!output_text(&plain.stderr).contains("Parser -"));
        for stage in ["read", "preprocess"] {
            if kind == "block" {
                check_timing_row(&stderr, stage)?;
            } else {
                assert!(
                    !stderr
                        .lines()
                        .any(|line| line.trim_start().starts_with(stage))
                );
            }
        }
        check_timing_row(&stderr, "parse")?;
        check_timing_row(&stderr, "total")?;
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn failed_parse_timings_report_the_attempted_stages_once() -> Result<(), Box<dyn Error>> {
    let source = "====\nNested.\n====\n";
    let temp = tempdir()?;
    let path = temp.path().join("nested.adoc");
    fs::write(&path, source)?;
    for args in [
        vec!["parse", "--timings", "--max-block-depth", "1"],
        vec![
            "convert",
            "--timings=detailed",
            "--max-block-depth",
            "1",
            "--stdin",
        ],
        vec![
            "convert",
            "--timings=detailed",
            "--max-block-depth",
            "1",
            path.to_str().ok_or("path")?,
        ],
    ] {
        let output = run_acdc(
            &args,
            (args.contains(&"parse") || args.contains(&"--stdin")).then_some(source),
        )?;
        let stderr = output_text(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{stderr}");
        assert!(stderr.contains("block nesting exceeds"), "{stderr}");
        for stage in ["read", "preprocess", "parse", "total"] {
            check_timing_row(&stderr, stage)?;
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn detailed_timings_report_each_input_once() -> Result<(), Box<dyn Error>> {
    let temp = tempdir()?;
    let first = temp.path().join("first.adoc");
    let second = temp.path().join("second.adoc");
    fs::write(&first, "First.")?;
    fs::write(&second, "Second.")?;
    let first = first.to_string_lossy();
    let second = second.to_string_lossy();
    for files in [
        &[first.as_ref()][..],
        &[first.as_ref(), second.as_ref()][..],
    ] {
        let mut args = vec!["convert", "--timings=detailed"];
        args.extend_from_slice(files);
        let output = run_acdc(&args, None)?;
        let stderr = output_text(&output.stderr);
        assert!(output.status.success(), "{stderr}");
        assert_eq!(
            stderr.matches("  preprocess ").count(),
            files.len(),
            "{stderr}"
        );
        for file in files {
            assert_eq!(stderr.matches(&format!("Parser {file}\n")).count(), 1);
        }
    }
    Ok(())
}

#[cfg(all(feature = "html-terminal", feature = "lists"))]
#[test]
fn extension_timings_cover_parser_and_renderer_callbacks() -> Result<(), Box<dyn Error>> {
    let source = "list-of::quote[]\n\n[terminal,cols=20,rows=3]\n----\nhello\n----";
    let mut args = vec![
        "convert",
        "--stdin",
        "--embedded",
        "--extension",
        "lists",
        "--extension",
        "terminal",
    ];
    let plain = run_acdc(&args, Some(source))?;
    assert!(plain.status.success(), "{}", output_text(&plain.stderr));
    assert!(!output_text(&plain.stderr).contains("Extension callbacks"));
    args.push("--timings=detailed");
    let timed = run_acdc(&args, Some(source))?;
    let stderr = output_text(&timed.stderr);
    assert!(timed.status.success(), "{stderr}");
    assert_eq!(plain.stdout, timed.stdout);
    let (_, table) = stderr
        .split_once("Extension callbacks")
        .ok_or("missing extension times")?;
    for name in [
        "lists",
        "terminal",
        "block macro list-of",
        "deferred processor list-of",
        "renderer selection",
        "render",
    ] {
        check_timing_row(table, name)?;
    }
    check_timing_row(&stderr, "preprocess+parse")?;
    args.push("--human-readable");
    let readable = run_acdc(&args, Some(source))?;
    let stderr = output_text(&readable.stderr);
    assert!(readable.status.success(), "{stderr}");
    assert_eq!(plain.stdout, readable.stdout);
    for name in ["terminal", "render"] {
        let duration = timing_value(&stderr, name)?;
        assert!(
            duration.ends_with('s') && !duration.ends_with("ns"),
            "{stderr}"
        );
    }
    Ok(())
}

#[cfg(all(feature = "html", feature = "lists"))]
#[test]
fn extension_timings_include_a_failing_macro_and_skip_unreached_processors()
-> Result<(), Box<dyn Error>> {
    let output = run_acdc(
        &[
            "convert",
            "--stdin",
            "--extension",
            "lists",
            "--timings=detailed",
        ],
        Some("list-of::quote[enhanced_rendering=true]"),
    )?;
    let stderr = output_text(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("block macro list-of"), "{stderr}");
    assert!(stderr.contains("(1 call)"), "{stderr}");
    assert!(!stderr.contains("deferred processor"), "{stderr}");
    check_timing_row(&stderr, "total")?;
    Ok(())
}

#[cfg(all(feature = "html", feature = "lists"))]
#[test]
fn extension_timings_combine_files_and_deduplicate_packages() -> Result<(), Box<dyn Error>> {
    let temp = tempdir()?;
    let first = temp.path().join("first.adoc");
    let second = temp.path().join("second.adoc");
    for path in [&first, &second] {
        fs::write(path, "list-of::quote[]")?;
    }
    let output = run_acdc(
        &[
            "convert",
            "--extension",
            "lists",
            "--extension",
            "lists",
            "--timings",
            first.to_str().ok_or("first path")?,
            second.to_str().ok_or("second path")?,
        ],
        None,
    )?;
    let stderr = output_text(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    let (_, table) = stderr
        .split_once("Extension callbacks")
        .ok_or("missing extension times")?;
    assert_eq!(table.matches("  lists ").count(), 1);
    assert!(table.contains("(4 calls)"), "{table}");
    check_timing_row(table, "lists")?;
    assert!(!table.contains("list-of"));
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn converts_multiple_files_with_a_timing_summary() -> Result<(), Box<dyn Error>> {
    let temp = tempdir()?;
    let first = temp.path().join("first.adoc");
    let second = temp.path().join("second.adoc");
    fs::write(&first, "= First\n\nFirst body.\n")?;
    fs::write(&second, "= Second\n\nSecond body.\n")?;
    let first_arg = first.to_string_lossy();
    let second_arg = second.to_string_lossy();

    let output = run_acdc(
        &[
            "convert",
            "--timings",
            first_arg.as_ref(),
            second_arg.as_ref(),
        ],
        None,
    )?;
    let stderr = output_text(&output.stderr);

    assert!(output.status.success());
    assert!(first.with_extension("html").is_file());
    assert!(second.with_extension("html").is_file());
    assert!(stderr.contains("Total (2 files)"));
    assert!(!stderr.contains("Extension callbacks"));
    check_timing_row(&stderr, "Wall clock")?;
    assert!(!stderr.contains("  preprocess "));
    Ok(())
}

#[cfg(feature = "terminal")]
#[test]
fn terminal_converts_multiple_files_without_a_pager() -> Result<(), Box<dyn Error>> {
    let temp = tempdir()?;
    let first = temp.path().join("first.adoc");
    let second = temp.path().join("second.adoc");
    fs::write(&first, "First terminal document.\n")?;
    fs::write(&second, "Second terminal document.\n")?;
    let first_arg = first.to_string_lossy();
    let second_arg = second.to_string_lossy();

    let output = run_acdc(
        &[
            "convert",
            "--backend",
            "terminal",
            "--no-pager",
            first_arg.as_ref(),
            second_arg.as_ref(),
        ],
        None,
    )?;
    let stdout = output_text(&output.stdout);

    assert!(output.status.success());
    assert!(stdout.contains("First terminal document."));
    assert!(stdout.contains("Second terminal document."));
    Ok(())
}

#[cfg(all(
    feature = "html",
    feature = "manpage",
    feature = "markdown",
    feature = "pdf",
    feature = "terminal",
))]
#[test]
fn all_backends_render_recovered_bibliography_children() -> Result<(), Box<dyn Error>> {
    const SOURCE: &str = "= recovery(1)\n\n\
        == NAME\n\n\
        recovery - test bibliography recovery\n\n\
        == SYNOPSIS\n\n\
        recovery\n\n\
        [bibliography]\n\
        == REFERENCES\n\n\
        === Recovered Child\n\n\
        Recovered child body.\n\n\
        == FOLLOWING\n\n\
        Following body.\n";
    const WARNING: &str = "bibliography sections do not support nested sections";

    let temp = tempdir()?;
    let document = temp.path().join("recovery.adoc");
    fs::write(&document, SOURCE)?;
    let document_arg = document.to_string_lossy();

    let assert_rendered = |rendered: &str| {
        assert!(rendered.contains("Recovered Child"), "{rendered}");
        assert!(rendered.contains("Recovered child body."), "{rendered}");
    };
    let assert_warning = |output: &Output| {
        let stderr = output_text(&output.stderr);
        assert!(stderr.contains(WARNING), "{stderr}");
    };

    for backend in ["html", "markdown", "manpage", "terminal"] {
        let output = run_acdc(
            &[
                "convert",
                "--backend",
                backend,
                "--out-file",
                "-",
                document_arg.as_ref(),
            ],
            None,
        )?;

        assert!(output.status.success(), "{}", output_text(&output.stderr));
        assert_warning(&output);
        assert_rendered(&output_text(&output.stdout));
    }

    let pdf_path = temp.path().join("recovery.pdf");
    let pdf_arg = pdf_path.to_string_lossy();
    let typst_path = temp.path().join("recovery.typ");
    let typst_arg = typst_path.to_string_lossy();
    let pdf = run_acdc(
        &[
            "convert",
            "--backend",
            "pdf",
            "--emit-typst",
            typst_arg.as_ref(),
            "--out-file",
            pdf_arg.as_ref(),
            document_arg.as_ref(),
        ],
        None,
    )?;
    assert!(pdf.status.success(), "{}", output_text(&pdf.stderr));
    assert_warning(&pdf);
    assert_rendered(&fs::read_to_string(typst_path)?);
    assert!(fs::read(pdf_path)?.starts_with(b"%PDF-"));

    Ok(())
}

#[cfg(feature = "inspect")]
#[test]
fn inspect_resolves_includes_and_omits_ansi_when_piped() -> Result<(), Box<dyn Error>> {
    let temp = tempdir()?;
    let included = temp.path().join("included.adoc");
    let document = temp.path().join("document.adoc");
    fs::write(&included, "Included paragraph.\n")?;
    fs::write(&document, "= Document\n\ninclude::included.adoc[]\n")?;
    let document_arg = document.to_string_lossy();

    let output = run_acdc(&["inspect", document_arg.as_ref()], None)?;
    let stdout = output_text(&output.stdout);

    assert!(output.status.success());
    assert!(stdout.contains("Included paragraph."));
    assert!(!stdout.contains("max-include-depth"));
    assert!(!stdout.contains('\u{1b}'));
    Ok(())
}

#[cfg(feature = "execute")]
fn conditional_commands(expression: &str) -> String {
    format!(
        "[.command,id=first]\n----\ntouch marker\n----\n\n\
         ifeval::[{expression}]\n\
         [.command,id=second]\n----\ntouch marker\n----\n\
         endif::[]\n"
    )
}

#[cfg(feature = "execute")]
#[test]
fn execute_distinguishes_invalid_ifeval_from_a_false_condition() -> Result<(), Box<dyn Error>> {
    let directory = tempfile::tempdir()?;
    let document = directory.path().join("commands.adoc");
    for mode in ["asciidoctor", "draft"] {
        let run = |flags: &[&str]| {
            let mut args = vec!["execute", "commands.adoc", "--compatibility-mode", mode];
            args.extend_from_slice(flags);
            spawn_acdc(Some(directory.path()), &args, None)
        };

        fs::write(&document, conditional_commands("1 = 1"))?;
        for action in ["--list", "--dry-run"] {
            let output = run(&[action, "--id", "first"])?;
            let stderr = output_text(&output.stderr);
            assert_eq!(output.status.code(), Some(1), "{mode} {action}: {stderr}");
            assert_eq!(output.stdout, [] as [u8; 0]);
            assert!(
                stderr.contains("cannot execute recovered source"),
                "{stderr}"
            );
            assert!(stderr.contains("ifeval"), "{stderr}");
        }

        fs::write(&document, conditional_commands(r#""high" == "low""#))?;
        let output = run(&["--list"])?;
        assert!(output.status.success(), "{}", output_text(&output.stderr));
        assert_eq!(
            output_text(&output.stdout),
            "- id=first, interpreter=\"sh\"\n"
        );

        fs::write(&document, conditional_commands("1 == 1"))?;
        let output = run(&["--list", "--id", "second"])?;
        assert!(output.status.success(), "{}", output_text(&output.stderr));
        assert_eq!(
            output_text(&output.stdout),
            "- id=second, interpreter=\"sh\"\n"
        );
    }
    Ok(())
}

#[cfg(feature = "execute")]
#[test]
fn execute_dry_run_prints_the_plan_in_dependency_order() -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let document = temp.path().join("commands.adoc");
    fs::write(
        &document,
        "[.command, id=test, deps=\"build\"]\n----\necho testing\n----\n\n\
         [.command, id=build]\n[source, bash]\n----\necho building\n----\n",
    )?;
    let document_arg = document.to_string_lossy();

    let output = run_acdc(&["execute", "--dry-run", document_arg.as_ref()], None)?;
    let stdout = output_text(&output.stdout);

    assert!(output.status.success());
    let build = stdout.find("build (bash)").ok_or("build plan missing")?;
    let test = stdout.find("test (sh)").ok_or("test plan missing")?;
    assert!(build < test, "dependency must print first: {stdout}");
    assert!(stdout.contains("  echo testing"));
    Ok(())
}

#[cfg(all(feature = "execute", unix))]
#[test]
fn execute_failure_level_stops_before_running_commands() -> Result<(), Box<dyn Error>> {
    let dir = tempdir()?;
    let document = dir.path().join("commands.adoc");
    let marker = dir.path().join("ran");
    let command = "[.command,id=build]\n----\necho ran > ran\n----\n";
    let execute = |level| {
        spawn_acdc(
            Some(dir.path()),
            &["execute", "--failure-level", level, "commands.adoc"],
            None,
        )
    };

    fs::write(&document, format!("ifeval::[1 = 1]\n{command}endif::[]\n"))?;
    let recovered = execute("fatal")?;
    assert_eq!(recovered.status.code(), Some(1));
    assert!(output_text(&recovered.stderr).contains("cannot execute recovered source"));
    assert!(!marker.exists());

    fs::write(&document, format!("{WARNING_SOURCE}\n{command}"))?;
    let warning = execute("warn")?;
    assert_eq!(warning.status.code(), Some(1));
    assert!(output_text(&warning.stderr).contains(SECTION_WARNING));
    assert!(!marker.exists());

    let permitted = execute("error")?;
    assert!(
        permitted.status.success(),
        "{}",
        output_text(&permitted.stderr)
    );
    assert!(marker.exists());
    Ok(())
}

#[cfg(all(feature = "execute", unix))]
#[test]
fn execute_runs_selected_commands() -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let marker = temp.path().join("ran");
    let document = temp.path().join("commands.adoc");
    fs::write(
        &document,
        format!(
            "[.command, id=touch-marker]\n----\necho run >> {}\n----\n",
            marker.display()
        ),
    )?;
    let document_arg = document.to_string_lossy();

    let output = run_acdc(
        &["execute", "--id", "touch-marker", document_arg.as_ref()],
        None,
    )?;

    assert!(output.status.success());
    assert!(marker.exists());
    Ok(())
}

#[cfg(all(feature = "execute", unix))]
#[test]
fn execute_failure_returns_a_failing_exit() -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let document = temp.path().join("commands.adoc");
    fs::write(&document, "[.command, id=fail]\n----\nexit 7\n----\n")?;
    let document_arg = document.to_string_lossy();

    let output = run_acdc(&["execute", document_arg.as_ref()], None)?;
    let stderr = output_text(&output.stderr);

    assert_eq!(output.status.code(), Some(1));
    assert!(stderr.contains("`fail` exited with"));
    Ok(())
}

#[cfg(all(feature = "execute", unix))]
mod execution {
    use std::path::Path;

    use super::*;

    fn run_document(
        directory: &Path,
        source: &str,
        flags: &[&str],
    ) -> Result<Output, Box<dyn Error>> {
        let document = directory.join("commands.adoc");
        fs::write(&document, source)?;
        Ok(Command::new(env!("CARGO_BIN_EXE_acdc"))
            .arg("execute")
            .arg(&document)
            .args(flags)
            .current_dir(directory)
            .env("ACDC_EXECUTE_INHERITED", "inherited")
            .output()?)
    }

    #[test]
    fn execute_blocks_transitive_dependents_but_runs_independent_commands()
    -> Result<(), Box<dyn Error>> {
        let directory = tempfile::tempdir()?;
        let output = run_document(
            directory.path(),
            concat!(
                "[.command,id=build]\n----\nexit 7\n----\n\n",
                "[.command,id=test,deps=build]\n----\ntouch test\n----\n\n",
                "[.command,id=deploy,deps=test]\n----\ntouch deploy\n----\n\n",
                "[.command,id=independent]\n----\ntouch independent\n----\n",
            ),
            &[],
        )?;
        assert_eq!(output.status.code(), Some(1));
        let stderr = output_text(&output.stderr);
        assert!(stderr.contains("command `build` exited with"), "{stderr}");
        assert!(
            stderr.contains("prerequisite `build` did not succeed"),
            "{stderr}"
        );
        assert!(
            stderr.contains("prerequisite `test` did not succeed"),
            "{stderr}"
        );
        assert!(!directory.path().join("test").exists());
        assert!(!directory.path().join("deploy").exists());
        assert!(directory.path().join("independent").exists());
        Ok(())
    }

    #[test]
    fn execute_exit_on_failure_stops_independent_commands() -> Result<(), Box<dyn Error>> {
        let directory = tempfile::tempdir()?;
        let output = run_document(
            directory.path(),
            concat!(
                "[.command,id=bad]\n----\nexit 7\n----\n\n",
                "[.command,id=after]\n----\ntouch after\n----\n",
            ),
            &["--exit-on-failure"],
        )?;
        assert_eq!(output.status.code(), Some(1));
        assert!(!directory.path().join("after").exists());
        assert!(output_text(&output.stderr).contains("skipped after failure of `bad`"));
        Ok(())
    }

    #[test]
    fn execute_cwd_and_env_override_only_child_settings() -> Result<(), Box<dyn Error>> {
        let directory = tempfile::tempdir()?;
        fs::create_dir(directory.path().join("child"))?;
        let output = run_document(
            directory.path(),
            concat!(
                "[.command,id=child]\n----\n",
                "printf '%s|%s' \"$ACDC_EXECUTE_INHERITED\" \"$ACDC_EXECUTE_VALUE\" > value\n----\n",
            ),
            &[
                "--cwd",
                "child",
                "--env",
                "ACDC_EXECUTE_VALUE=first",
                "--env",
                "ACDC_EXECUTE_VALUE=last=kept",
            ],
        )?;
        assert!(output.status.success(), "{}", output_text(&output.stderr));
        assert_eq!(
            fs::read_to_string(directory.path().join("child/value"))?,
            "inherited|last=kept"
        );
        assert!(!directory.path().join("value").exists());
        Ok(())
    }

    #[test]
    fn execute_defaults_inherit_caller_directory_and_environment() -> Result<(), Box<dyn Error>> {
        let directory = tempfile::tempdir()?;
        let output = run_document(
            directory.path(),
            "[.command,id=defaults]\n----\nprintf '%s' \"$ACDC_EXECUTE_INHERITED\" > inherited\n----\n",
            &[],
        )?;
        assert!(output.status.success(), "{}", output_text(&output.stderr));
        assert_eq!(
            fs::read_to_string(directory.path().join("inherited"))?,
            "inherited"
        );
        Ok(())
    }

    #[test]
    fn execute_list_includes_prerequisites_and_descriptions_without_running()
    -> Result<(), Box<dyn Error>> {
        let directory = tempfile::tempdir()?;
        let output = run_document(
            directory.path(),
            concat!(
                "= Commands\n\n",
                "[.command,id=build,description=Compile]\n----\ntouch build\n----\n\n",
                "== Tests\n\n",
                "[source,bash,role=command,id=test,deps=build,interpreter=sh]\n",
                "----\ntouch test\n----\n",
            ),
            &["--list", "--id", "test"],
        )?;
        assert!(output.status.success(), "{}", output_text(&output.stderr));
        assert_eq!(
            output_text(&output.stdout),
            concat!(
                "- id=build, interpreter=\"sh\", description=\"Compile\"\n",
                "- id=test, interpreter=\"sh\", section=\"Tests\", deps=\"build\"\n",
            )
        );
        assert!(!directory.path().join("build").exists());
        assert!(!directory.path().join("test").exists());
        Ok(())
    }

    #[test]
    fn execute_rejects_recovered_source_before_any_child_starts() -> Result<(), Box<dyn Error>> {
        for source in [
            "[.command,id=incomplete]\n----\ntouch marker\n",
            "[.command,id=missing]\n----\ninclude::missing.sh[]\ntouch marker\n----\n",
            &conditional_commands("1 = 1"),
        ] {
            let directory = tempfile::tempdir()?;
            let output = run_document(directory.path(), source, &[])?;
            assert_eq!(
                output.status.code(),
                Some(1),
                "{}",
                output_text(&output.stderr)
            );
            assert!(!directory.path().join("marker").exists());
        }
        Ok(())
    }

    #[test]
    fn execute_preserves_callout_text_in_heredocs() -> Result<(), Box<dyn Error>> {
        let directory = tempfile::tempdir()?;
        let output = run_document(
            directory.path(),
            "[.command,id=literal]\n----\ncat <<'EOF'\n<1>\nEOF\n----\n",
            &[],
        )?;
        assert!(output.status.success(), "{}", output_text(&output.stderr));
        assert_eq!(output.stdout, b"<1>\n");
        Ok(())
    }

    #[test]
    fn execute_keeps_attribute_references_literal_by_default() -> Result<(), Box<dyn Error>> {
        let directory = tempfile::tempdir()?;
        let source = concat!(
            "= Commands\n:value: expanded\n\n",
            "[.command,id=literal]\n----\n",
            "printf '%s' '{value}|\\{value}|<1>'\n----\n",
        );
        let dry_run = run_document(directory.path(), source, &["--dry-run"])?;
        assert!(dry_run.status.success(), "{}", output_text(&dry_run.stderr));
        assert_eq!(
            output_text(&dry_run.stdout),
            "literal (sh)\n  printf '%s' '{value}|\\{value}|<1>'\n"
        );
        let executed = run_document(directory.path(), source, &[])?;
        assert!(
            executed.status.success(),
            "{}",
            output_text(&executed.stderr)
        );
        assert_eq!(executed.stdout, b"{value}|\\{value}|<1>");
        Ok(())
    }

    #[test]
    fn execute_dry_run_and_interpreter_use_the_same_attribute_substitutions()
    -> Result<(), Box<dyn Error>> {
        for substitutions in ["attributes", "+attributes", "attributes+", "normal"] {
            let directory = tempfile::tempdir()?;
            let source = format!(
                "= Commands\n:value: hello <1>\n:empty:\n\n\
                 [.command,id=expanded,subs=\"{substitutions}\"]\n----\n\
                 printf '%s|%s|%s|%s' '{{value}}' '\\{{missing}}' '{{empty}}' '<2>'\n----\n"
            );
            let dry_run = run_document(directory.path(), &source, &["--dry-run"])?;
            assert!(
                dry_run.status.success(),
                "{substitutions}: {}",
                output_text(&dry_run.stderr)
            );
            assert_eq!(
                output_text(&dry_run.stdout),
                "expanded (sh)\n  printf '%s|%s|%s|%s' 'hello <1>' '{missing}' '' '<2>'\n",
                "{substitutions}"
            );
            let executed = run_document(directory.path(), &source, &[])?;
            assert!(
                executed.status.success(),
                "{substitutions}: {}",
                output_text(&executed.stderr)
            );
            assert_eq!(
                executed.stdout, b"hello <1>|{missing}||<2>",
                "{substitutions}"
            );
        }
        Ok(())
    }

    #[test]
    fn execute_keeps_disabled_attribute_substitutions_literal() -> Result<(), Box<dyn Error>> {
        for substitutions in ["none", "-attributes"] {
            let directory = tempfile::tempdir()?;
            let source = format!(
                "= Commands\n:value: expanded\n\n\
                 [.command,id=literal,subs=\"{substitutions}\"]\n----\n\
                 printf '%s' '{{value}}|\\{{value}}|<1>'\n----\n"
            );
            let output = run_document(directory.path(), &source, &[])?;
            assert!(
                output.status.success(),
                "{substitutions}: {}",
                output_text(&output.stderr)
            );
            assert_eq!(output.stdout, b"{value}|\\{value}|<1>", "{substitutions}");
        }
        Ok(())
    }

    #[test]
    fn execute_rejects_missing_attributes_in_unselected_commands_before_starting()
    -> Result<(), Box<dyn Error>> {
        for flags in [vec!["--id", "first"], vec!["--id", "first", "--dry-run"]] {
            let directory = tempfile::tempdir()?;
            let output = run_document(
                directory.path(),
                concat!(
                    "[.command,id=first]\n----\nprintf ran > marker\n----\n\n",
                    "[.command,id=broken,subs=attributes]\n----\nprintf '%s' '{missing}'\n----\n",
                ),
                &flags,
            )?;
            assert_eq!(output.status.code(), Some(1));
            let stderr = output_text(&output.stderr);
            assert!(
                stderr.contains("command `broken` references missing document attribute `missing`"),
                "{stderr}"
            );
            assert!(stderr.contains("commands.adoc"), "{stderr}");
            assert!(!directory.path().join("marker").exists());
        }
        Ok(())
    }

    #[test]
    fn execute_attribute_substitutions_follow_source_order() -> Result<(), Box<dyn Error>> {
        let directory = tempfile::tempdir()?;
        let source = concat!(
            "= Commands\n:value: first\n\n",
            "[.command,id=first,subs=attributes]\n----\nprintf '%s\\n' '{value}'\n----\n\n",
            ":value: second\n\n",
            "[.command,id=second,subs=attributes]\n----\nprintf '%s\\n' '{value}'\n----\n",
        );
        let dry_run = run_document(directory.path(), source, &["--dry-run"])?;
        assert!(dry_run.status.success(), "{}", output_text(&dry_run.stderr));
        assert_eq!(
            output_text(&dry_run.stdout),
            concat!(
                "first (sh)\n  printf '%s\\n' 'first'\n",
                "second (sh)\n  printf '%s\\n' 'second'\n",
            )
        );
        let output = run_document(directory.path(), source, &[])?;
        assert!(output.status.success(), "{}", output_text(&output.stderr));
        assert_eq!(output.stdout, b"first\nsecond\n");
        Ok(())
    }

    #[test]
    fn execute_reports_the_resolved_included_file_for_invalid_commands()
    -> Result<(), Box<dyn Error>> {
        let directory = tempfile::tempdir()?;
        fs::create_dir(directory.path().join("nested"))?;
        let included = directory.path().join("nested/broken.adoc");
        fs::write(&included, "[.command]\n----\ntrue\n----\n")?;
        let output = run_document(directory.path(), "include::nested/broken.adoc[]\n", &[])?;
        assert_eq!(output.status.code(), Some(1));
        let stderr = output_text(&output.stderr);
        assert!(stderr.contains("missing an id"), "{stderr}");
        assert!(
            stderr.contains(included.to_string_lossy().as_ref()),
            "{stderr}"
        );
        assert!(stderr.contains("[.command]"), "{stderr}");
        Ok(())
    }

    #[test]
    fn execute_keeps_both_duplicate_declarations_in_diagnostics() -> Result<(), Box<dyn Error>> {
        let directory = tempfile::tempdir()?;
        fs::write(
            directory.path().join("first.adoc"),
            "[.command,id=duplicate]\n----\ntrue\n----\n",
        )?;
        fs::write(
            directory.path().join("second.adoc"),
            "[.command,id=duplicate]\n----\ntrue\n----\n",
        )?;
        let output = run_document(
            directory.path(),
            "include::first.adoc[]\n\ninclude::second.adoc[]\n",
            &[],
        )?;
        assert_eq!(output.status.code(), Some(1));
        let stderr = output_text(&output.stderr);
        assert!(stderr.contains("duplicate command id"), "{stderr}");
        assert!(stderr.contains("first.adoc"), "{stderr}");
        assert!(stderr.contains("second.adoc"), "{stderr}");
        Ok(())
    }
}

#[cfg(feature = "execute")]
#[test]
fn execute_reports_unknown_and_duplicate_selectors_as_diagnostics()
-> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let document = temp.path().join("commands.adoc");
    fs::write(&document, "[.command, id=build]\n----\ntrue\n----\n")?;
    let document_arg = document.to_string_lossy();

    let unknown = run_acdc(&["execute", "--id", "missing", document_arg.as_ref()], None)?;
    assert_eq!(unknown.status.code(), Some(1));
    assert!(output_text(&unknown.stderr).contains("unknown command id: missing"));

    let no_match = run_acdc(
        &["execute", "--id-regex", "^zzz", document_arg.as_ref()],
        None,
    )?;
    assert_eq!(no_match.status.code(), Some(1));
    assert!(output_text(&no_match.stderr).contains("matched no commands"));
    Ok(())
}

/// An image in an included file must reach the parsed document for linting.
#[cfg(feature = "lint")]
#[test]
fn lint_stdin_resolves_includes_against_the_working_directory() -> Result<(), Box<dyn Error>> {
    let temp = tempfile::tempdir()?;
    fs::write(temp.path().join("part.adoc"), "image::photo.png[]\n")?;

    let output = run_acdc_in(
        temp.path(),
        &[
            "lint",
            "--stdin",
            "--output-style",
            "compact",
            "--deny",
            "image-alt-text",
        ],
        Some("= Lint stdin\n\ninclude::part.adoc[]\n"),
    )?;
    let stderr = output_text(&output.stderr);

    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr.contains("deny[image-alt-text]"),
        "expected the included file's image to be linted, got: {stderr}"
    );
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn stdin_resolves_includes_against_the_working_directory() -> Result<(), Box<dyn Error>> {
    let temp = tempfile::tempdir()?;
    fs::write(temp.path().join("part.adoc"), "Included body text.\n")?;

    let output = run_acdc_in(
        temp.path(),
        &["convert", "--stdin", "--out-file", "-"],
        Some("= Stdin include\n\ninclude::part.adoc[]\n"),
    )?;
    let stdout = output_text(&output.stdout);

    assert!(output.status.success());
    assert!(stdout.contains("Included body text."));
    assert!(!stdout.contains("include::part.adoc[]"));
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn secure_stdin_does_not_expand_includes() -> Result<(), Box<dyn Error>> {
    let temp = tempfile::tempdir()?;
    fs::write(temp.path().join("part.adoc"), "PRIVATE CONTENT")?;
    let output = run_acdc_in(
        temp.path(),
        &[
            "convert",
            "--stdin",
            "--safe-mode",
            "secure",
            "--out-file",
            "-",
        ],
        Some("include::part.adoc[]"),
    )?;
    assert!(output.status.success());
    let stdout = output_text(&output.stdout);
    assert!(!stdout.contains("PRIVATE CONTENT"));
    assert!(stdout.contains("href=\"part.adoc\""));
    Ok(())
}

#[cfg(feature = "lint")]
#[test]
fn secure_lint_stdin_does_not_expand_includes() -> Result<(), Box<dyn Error>> {
    let temp = tempfile::tempdir()?;
    fs::write(temp.path().join("part.adoc"), "image::photo.png[]\n")?;
    let output = run_acdc_in(
        temp.path(),
        &[
            "lint",
            "--stdin",
            "--safe-mode",
            "secure",
            "--deny",
            "image-alt-text",
        ],
        Some("include::part.adoc[]"),
    )?;
    assert!(output.status.success(), "{}", output_text(&output.stderr));
    assert!(!output_text(&output.stderr).contains("deny[image-alt-text]"));
    Ok(())
}

#[cfg(feature = "inspect")]
#[test]
fn inspect_include_access_is_controlled_by_safe_mode() -> Result<(), Box<dyn Error>> {
    let temp = tempfile::tempdir()?;
    fs::write(temp.path().join("part.adoc"), "PRIVATE CONTENT")?;
    let entry = temp.path().join("main.adoc");
    fs::write(&entry, "include::part.adoc[]")?;
    let entry = entry.to_str().ok_or("invalid entry path")?;
    let default = run_acdc(&["inspect", entry], None)?;
    let secure = run_acdc(&["inspect", "--safe-mode", "secure", entry], None)?;
    assert!(default.status.success());
    assert!(secure.status.success());
    assert!(output_text(&default.stdout).contains("PRIVATE CONTENT"));
    assert!(!output_text(&secure.stdout).contains("PRIVATE CONTENT"));
    Ok(())
}

#[cfg(feature = "pdf")]
#[test]
fn pdf_worker_settings_preserve_single_file_output() -> Result<(), Box<dyn Error>> {
    let directory = tempdir()?;
    let path = directory.path().join("guide.adoc");
    fs::write(
        &path,
        "= Guide\n:toc:\n\n== Part one\n\nSee <<last>>.\n\n[#last]\n== Last\n\nDone.\n",
    )?;
    let render = |workers: Option<&str>| -> Result<Vec<u8>, Box<dyn Error>> {
        let mut command = Command::new(env!("CARGO_BIN_EXE_acdc"));
        command
            .env_remove("ACDC_LOG")
            .env_remove("RAYON_NUM_THREADS")
            .env_remove("RAYON_RS_NUM_CPUS")
            .args(["convert", "-b", "pdf", "-o", "-"])
            .arg(&path);
        if let Some(count) = workers {
            command.env("RAYON_NUM_THREADS", count);
        }
        let output = command.output()?;
        assert!(output.status.success(), "{}", output_text(&output.stderr));
        assert!(output.stdout.starts_with(b"%PDF-"));
        Ok(output.stdout)
    };
    let automatic = render(None)?;
    for count in ["1", "16"] {
        assert!(
            automatic == render(Some(count))?,
            "PDF changed for {count} workers"
        );
    }
    Ok(())
}

#[cfg(feature = "pdf")]
#[test]
fn asciidoctor_theme_valid_code_minimum_succeeds_with_fail_on_warnings()
-> Result<(), Box<dyn Error>> {
    let directory = tempdir()?;
    let theme = directory.path().join("theme.yml");
    fs::write(
        &theme,
        "base_font_size: 12\ncode_font_size: 5\ncode_font_size_min: 4\n",
    )?;
    let output = run_acdc(
        &[
            "convert",
            "--backend",
            "pdf",
            "--theme",
            theme.to_str().ok_or("non-UTF-8 path")?,
            "--theme-format",
            "asciidoctor",
            "--fail-on-warnings",
            "--stdin",
        ],
        Some("----\nCodeSizeMarker\n----\n"),
    )?;
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        output_text(&output.stderr)
    );
    assert_eq!(output.stderr, [] as [u8; 0]);
    assert!(output.stdout.starts_with(b"%PDF-"));
    Ok(())
}

#[cfg(feature = "pdf")]
#[test]
fn asciidoctor_theme_requires_an_explicit_format_and_reports_warnings() -> Result<(), Box<dyn Error>>
{
    let directory = tempfile::tempdir()?;
    let document = directory.path().join("source.adoc");
    let theme = directory.path().join("theme.yml");
    let pdf = directory.path().join("output.pdf");
    std::fs::write(&document, "ThemeCompatibilityMarker.\n")?;
    std::fs::write(
        &theme,
        "base_font_size: 12\nrole:\n  lead:\n    font_size: 16\n",
    )?;
    let document = document.to_str().ok_or("non-UTF-8 path")?;
    let theme = theme.to_str().ok_or("non-UTF-8 path")?;
    let pdf_path = pdf.to_str().ok_or("non-UTF-8 path")?;
    let args = [
        "convert",
        "--backend",
        "pdf",
        "--theme",
        theme,
        "--out-file",
        pdf_path,
        document,
    ];
    let native = run_acdc(&args, None)?;
    assert_eq!(native.status.code(), Some(1));
    assert_eq!(std::fs::read(&pdf)?, [] as [u8; 0]);
    assert!(output_text(&native.stderr).contains("unknown field"));
    for fail in [false, true] {
        let mut args = args.to_vec();
        args.extend(["--theme-format", "asciidoctor"]);
        if fail {
            args.push("--fail-on-warnings");
        }
        let output = run_acdc(&args, None)?;
        assert_eq!(
            output.status.code(),
            Some(i32::from(fail)),
            "{}",
            output_text(&output.stderr)
        );
        assert!(std::fs::read(&pdf)?.starts_with(b"%PDF-"));
        let stderr = output_text(&output.stderr);
        assert_eq!(stderr.matches("role.lead.font_size").count(), 1, "{stderr}");
    }
    Ok(())
}

#[cfg(feature = "pdf")]
#[test]
fn theme_config_export_converts_the_document_and_keeps_page_settings() -> Result<(), Box<dyn Error>>
{
    let directory = tempdir()?;
    let source = directory.path().join("asciidoctor.yml");
    let native = directory.path().join("acdc.yml");
    let document = directory.path().join("document.adoc");
    fs::write(&document, "ThemeExportDocumentMarker.\n")?;
    let input = "extends: default\nlink_font_color: '008800'\npage_size: [6in, 9in]\npage_layout: landscape\npage_margin: [12, 18, 24, 30]\nrole:\n  lead:\n    font_size: 16\n";
    fs::write(&source, input)?;
    let source_arg = source.to_str().ok_or("non-UTF-8 path")?;
    let native_arg = native.to_str().ok_or("non-UTF-8 path")?;
    let args = [
        "convert",
        "--backend",
        "pdf",
        "--theme",
        source_arg,
        "--theme-format",
        "asciidoctor",
        "--emit-theme-config",
        native_arg,
        document.to_str().ok_or("non-UTF-8 path")?,
    ];
    let exported = run_acdc(&args, None)?;
    assert!(
        exported.status.success(),
        "{}",
        output_text(&exported.stderr)
    );
    assert!(fs::read(document.with_extension("pdf"))?.starts_with(b"%PDF-"));
    assert_eq!(fs::read_to_string(&source)?, input);
    assert_eq!(
        output_text(&exported.stderr)
            .matches("role.lead.font_size")
            .count(),
        1
    );
    let yaml = fs::read_to_string(&native)?;
    assert!(yaml.contains("size_pt:"));
    assert!(yaml.contains("layout: landscape"));
    assert!(yaml.contains("margin_pt:"));
    assert!(yaml.contains("#008800"));
    assert!(!yaml.contains("extends:"));

    let mut strict = args.to_vec();
    strict.push("--fail-on-warnings");
    let strict = run_acdc(&strict, None)?;
    assert_eq!(strict.status.code(), Some(1));
    assert!(fs::read(document.with_extension("pdf"))?.starts_with(b"%PDF-"));
    assert_eq!(fs::read_to_string(&native)?, yaml);

    Ok(())
}

#[cfg(feature = "pdf")]
#[test]
fn theme_config_export_matches_native_rendering() -> Result<(), Box<dyn Error>> {
    let directory = tempdir()?;
    let source = directory.path().join("asciidoctor.yml");
    let native = directory.path().join("acdc.yml");
    fs::write(
        &source,
        "extends: default\nlink_font_color: '008800'\npage_size: [6in, 9in]\npage_layout: landscape\npage_margin: [12, 18, 24, 30]\n",
    )?;
    let source_arg = source.to_str().ok_or("non-UTF-8 path")?;
    let native_arg = native.to_str().ok_or("non-UTF-8 path")?;
    let mut sources = Vec::new();
    for (name, theme, format) in [
        ("compatible", source_arg, Some("asciidoctor")),
        ("native", native_arg, None),
    ] {
        let pdf = directory.path().join(format!("{name}.pdf"));
        let typst = directory.path().join(format!("{name}.typ"));
        let mut args = vec![
            "convert",
            "--backend",
            "pdf",
            "--theme",
            theme,
            "--stdin",
            "--out-file",
            pdf.to_str().ok_or("non-UTF-8 path")?,
            "--emit-typst",
            typst.to_str().ok_or("non-UTF-8 path")?,
        ];
        if let Some(format) = format {
            args.extend(["--theme-format", format, "--emit-theme-config", native_arg]);
        }
        let output = run_acdc(&args, Some("= Theme export\n\nExportThemeMarker.\n"))?;
        assert!(output.status.success(), "{}", output_text(&output.stderr));
        if format.is_none() {
            assert!(output.stderr.is_empty(), "{}", output_text(&output.stderr));
        }
        assert!(fs::read(&pdf)?.starts_with(b"%PDF-"));
        sources.push(fs::read_to_string(typst)?);
    }
    assert_eq!(sources.first(), sources.get(1));
    Ok(())
}

#[cfg(feature = "pdf")]
#[test]
fn theme_config_export_can_start_from_asciidoctor_defaults() -> Result<(), Box<dyn Error>> {
    let directory = tempdir()?;
    let native = directory.path().join("acdc.yml");
    let exported = run_acdc(
        &[
            "convert",
            "--backend",
            "pdf",
            "--theme-format",
            "asciidoctor",
            "--emit-theme-config",
            native.to_str().ok_or("non-UTF-8 path")?,
            "--stdin",
        ],
        Some("ThemeExportDocumentMarker.\n"),
    )?;
    assert!(
        exported.status.success(),
        "{}",
        output_text(&exported.stderr)
    );
    let yaml = fs::read_to_string(&native)?;
    assert!(exported.stdout.starts_with(b"%PDF-"));
    assert!(yaml.contains("body_size_pt: 10.5"));
    assert!(yaml.contains("size_pt:"));
    assert!(!yaml.contains("extends:"));
    Ok(())
}

#[cfg(feature = "pdf")]
#[test]
fn theme_config_export_does_not_freeze_document_page_overrides() -> Result<(), Box<dyn Error>> {
    let directory = tempdir()?;
    let theme = directory.path().join("theme.yml");
    fs::write(
        &theme,
        "page_size: [432, 648]\npage_layout: landscape\npage_margin: 12\n",
    )?;
    let output = directory.path().join("acdc.yml");
    let pdf = directory.path().join("out.pdf");
    let exported = run_acdc(
        &[
            "convert",
            "--backend",
            "pdf",
            "--theme",
            theme.to_str().ok_or("non-UTF-8 path")?,
            "--theme-format",
            "asciidoctor",
            "--emit-theme-config",
            output.to_str().ok_or("non-UTF-8 path")?,
            "--page",
            "letter",
            "--page-layout",
            "portrait",
            "--out-file",
            pdf.to_str().ok_or("non-UTF-8 path")?,
            "--stdin",
        ],
        Some(":pdf-page-size: A4\n:pdf-page-layout: portrait\n:pdf-page-margin: 36\n\nText.\n"),
    )?;
    assert!(
        exported.status.success(),
        "{}",
        output_text(&exported.stderr)
    );
    let yaml = fs::read_to_string(output)?;
    assert!(yaml.contains("layout: landscape"));
    for value in ["432.0", "648.0", "12.0"] {
        assert!(yaml.contains(value), "{yaml}");
    }
    Ok(())
}

#[cfg(feature = "pdf")]
#[test]
fn theme_config_export_rejects_an_expanded_file_that_cannot_be_reloaded()
-> Result<(), Box<dyn Error>> {
    let directory = tempdir()?;
    let source = directory.path().join("source.yml");
    let output = directory.path().join("output.yml");
    let yaml = include_str!("../../converters/pdf/crates/theme/assets/theme/default.yaml")
        .replacen(
            "fallback: [\"IBM Plex Serif\"]",
            &format!("fallback: [&brand \"{}\"]", "A".repeat(400_000)),
            1,
        )
        .replace("fallback: [\"IBM Plex Serif\"]", "fallback: [*brand]")
        .replace("fallback: [\"IBM Plex Mono\"]", "fallback: [*brand]");
    fs::write(&source, yaml)?;
    fs::write(&output, "keep existing output\n")?;
    let exported = run_acdc(
        &[
            "convert",
            "--backend",
            "pdf",
            "--theme",
            source.to_str().ok_or("non-UTF-8 path")?,
            "--emit-theme-config",
            output.to_str().ok_or("non-UTF-8 path")?,
            "--stdin",
        ],
        Some("Text.\n"),
    )?;
    assert_eq!(exported.status.code(), Some(1));
    assert!(
        output_text(&exported.stderr).contains("1 MiB"),
        "{}",
        output_text(&exported.stderr)
    );
    assert_eq!(fs::read_to_string(output)?, "keep existing output\n");
    Ok(())
}

#[cfg(feature = "pdf")]
#[test]
fn theme_config_export_handles_defaults_errors_and_output_collisions() -> Result<(), Box<dyn Error>>
{
    let directory = tempdir()?;
    let native = directory.path().join("acdc.yml");
    let native_arg = native.to_str().ok_or("non-UTF-8 path")?;
    let base = [
        "convert",
        "--backend",
        "pdf",
        "--emit-theme-config",
        native_arg,
        "--stdin",
    ];
    let defaults = run_acdc(&base, Some("Text.\n"))?;
    assert!(
        defaults.status.success(),
        "{}",
        output_text(&defaults.stderr)
    );
    let initial = fs::read_to_string(&native)?;
    assert!(initial.contains("page_numbering_start_at: body"));
    assert!(initial.contains("brand: null"));

    let source = directory.path().join("invalid.yml");
    let source_arg = source.to_str().ok_or("non-UTF-8 path")?;
    fs::write(&source, "base_font_size: -1\n")?;
    let mut invalid = base.to_vec();
    invalid.extend(["--theme", source_arg, "--theme-format", "asciidoctor"]);
    let invalid = run_acdc(&invalid, Some("Text.\n"))?;
    assert_eq!(invalid.status.code(), Some(1));
    assert!(output_text(&invalid.stderr).contains("base_font_size"));
    assert_eq!(fs::read_to_string(&native)?, initial);

    let collision = run_acdc(
        &[
            "convert",
            "--backend",
            "pdf",
            "--theme",
            native_arg,
            "--emit-theme-config",
            native_arg,
            "--stdin",
        ],
        Some("Text.\n"),
    )?;
    assert_eq!(collision.status.code(), Some(1));
    assert!(output_text(&collision.stderr).contains("different path"));
    assert_eq!(fs::read_to_string(&native)?, initial);

    let collision = run_acdc(
        &[
            "convert",
            "--backend",
            "pdf",
            "--stdin",
            "--out-file",
            native_arg,
            "--emit-theme-config",
            native_arg,
        ],
        Some("Text.\n"),
    )?;
    assert_eq!(collision.status.code(), Some(1));
    assert_eq!(fs::read_to_string(&native)?, initial);

    let missing = directory.path().join("missing/theme.yml");
    let failed = run_acdc(
        &[
            "convert",
            "--backend",
            "pdf",
            "--emit-theme-config",
            missing.to_str().ok_or("non-UTF-8 path")?,
            "--stdin",
        ],
        Some("Text.\n"),
    )?;
    assert_eq!(failed.status.code(), Some(1));
    assert!(output_text(&failed.stderr).contains("could not write PDF theme config"));
    #[cfg(feature = "html")]
    {
        let wrong_backend = run_acdc(
            &[
                "convert",
                "--backend",
                "html",
                "--emit-theme-config",
                native_arg,
                "--stdin",
            ],
            Some("Text.\n"),
        )?;
        assert_eq!(wrong_backend.status.code(), Some(1));
        assert!(output_text(&wrong_backend.stderr).contains("PDF-only"));
    }
    Ok(())
}

#[cfg(feature = "pdf")]
#[test]
fn theme_config_export_requires_document_input() -> Result<(), Box<dyn Error>> {
    let directory = tempdir()?;
    let config = directory.path().join("acdc.yml");
    for format in [None, Some("asciidoctor")] {
        let mut args = vec![
            "convert",
            "--backend",
            "pdf",
            "--emit-theme-config",
            config.to_str().ok_or("non-UTF-8 path")?,
        ];
        if let Some(format) = format {
            args.extend(["--theme-format", format]);
        }
        let output = run_acdc(&args, None)?;
        assert_eq!(output.status.code(), Some(2));
        assert!(
            output_text(&output.stderr).contains("<FILES>"),
            "{}",
            output_text(&output.stderr)
        );
        assert!(!config.exists());
    }
    Ok(())
}

#[cfg(feature = "pdf")]
#[test]
fn asciidoctor_theme_cli_rejects_missing_theme_and_invalid_format() -> Result<(), Box<dyn Error>> {
    for args in [
        vec![
            "convert",
            "--backend",
            "pdf",
            "--theme-format",
            "asciidoctor",
            "--stdin",
        ],
        vec![
            "convert",
            "--backend",
            "pdf",
            "--theme",
            "theme.yml",
            "--theme-format",
            "unknown",
            "--stdin",
        ],
    ] {
        let output = run_acdc(&args, Some("Text.\n"))?;
        assert_eq!(output.status.code(), Some(2));
        assert!(output_text(&output.stderr).contains("--theme"));
    }
    #[cfg(feature = "html")]
    {
        let output = run_acdc(
            &[
                "convert",
                "--backend",
                "html",
                "--theme",
                "theme.yml",
                "--theme-format",
                "asciidoctor",
                "--stdin",
            ],
            Some("Text.\n"),
        )?;
        assert_eq!(output.status.code(), Some(1));
        assert!(output_text(&output.stderr).contains("PDF-only"));
    }
    Ok(())
}

#[test]
#[cfg(feature = "html")]
fn legacy_underlined_headings_need_no_conversion_flag() -> Result<(), Box<dyn Error>> {
    let output = run_acdc(
        &["convert", "--stdin", "--embedded", "--out-file", "-"],
        Some("Guide\n=====\n\nInstallation\n------------\n\nBody.\n"),
    )?;
    assert!(output.status.success(), "{}", output_text(&output.stderr));
    assert!(output_text(&output.stdout).contains("<h2 id=\"_installation\">Installation</h2>"));
    let help = run_acdc(&["convert", "--help"], None)?;
    assert!(help.status.success());
    assert!(!output_text(&help.stdout).contains("--setext"));
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn compatibility_mode_reaches_conversion_files_stdin_includes_and_cells()
-> Result<(), Box<dyn Error>> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("main.adoc");
    let source = ":word: *Bold*\n:compatibility-mode: asciidoctor\n\ninclude::part.adoc[]\n\n[cols=a]\n|===\n|Cell {word}.\n|===\n";
    fs::write(&path, source)?;
    fs::write(directory.path().join("part.adoc"), "Included {word}.\n")?;
    for mode in [None, Some("asciidoctor"), Some("draft")] {
        for stdin in [false, true] {
            let mut args = vec![
                "convert",
                "--backend",
                "html",
                "--embedded",
                "--out-file",
                "-",
            ];
            if let Some(mode) = mode {
                args.extend(["--compatibility-mode", mode]);
            }
            let path_text = path.to_string_lossy();
            if stdin {
                args.push("--stdin");
            } else {
                args.push(&path_text);
            }
            let output = run_acdc_in(directory.path(), &args, stdin.then_some(source))?;
            assert!(output.status.success(), "{}", output_text(&output.stderr));
            assert!(output.stderr.is_empty(), "{}", output_text(&output.stderr));
            let text = output_text(&output.stdout);
            for prefix in ["Included", "Cell"] {
                let word = if mode == Some("draft") {
                    "<strong>Bold</strong>"
                } else {
                    "*Bold*"
                };
                assert!(text.contains(&format!("{prefix} {word}.")), "{text}");
            }
        }
    }
    Ok(())
}

#[cfg(feature = "inspect")]
#[test]
fn compatibility_mode_reaches_inspect() -> Result<(), Box<dyn Error>> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("main.adoc");
    fs::write(&path, "= Tool\n:word: *Task*\n\n== {word}\n\nBody.\n")?;
    for mode in ["asciidoctor", "draft"] {
        let output = run_acdc(
            &[
                "inspect",
                "--compatibility-mode",
                mode,
                &path.to_string_lossy(),
            ],
            None,
        )?;
        assert!(output.status.success(), "{}", output_text(&output.stderr));
        let text = output_text(&output.stdout);
        assert!(text.contains("Task"), "{text}");
        assert_eq!(text.contains("*Task*"), mode == "asciidoctor", "{text}");
    }
    Ok(())
}

#[cfg(feature = "execute")]
#[test]
fn compatibility_mode_reaches_execute_without_running_commands() -> Result<(), Box<dyn Error>> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("main.adoc");
    fs::write(
        &path,
        "= Tool\n:word: *Task*\n\n== {word}\n\n[.command,id=selected]\n----\ntouch marker\n----\n",
    )?;
    for mode in ["asciidoctor", "draft"] {
        let output = spawn_acdc(
            Some(directory.path()),
            &[
                "execute",
                "--list",
                "--compatibility-mode",
                mode,
                &path.to_string_lossy(),
            ],
            None,
        )?;
        assert!(output.status.success(), "{}", output_text(&output.stderr));
        let text = output_text(&output.stdout);
        let title = if mode == "draft" { "Task" } else { "*Task*" };
        assert!(text.contains(&format!("section=\"{title}\"")), "{text}");
        assert!(!directory.path().join("marker").exists());
    }
    Ok(())
}

#[cfg(feature = "lint")]
#[test]
fn compatibility_mode_reaches_lint_files_and_stdin() -> Result<(), Box<dyn Error>> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("main.adoc");
    let source = "Legacy\n------\n\nBody.\n";
    fs::write(&path, source)?;
    for mode in ["asciidoctor", "draft"] {
        for stdin in [false, true] {
            let mut args = vec![
                "lint",
                "--output-style",
                "compact",
                "--deny",
                "unterminated-delimited-block",
                "--compatibility-mode",
                mode,
            ];
            let path_text = path.to_string_lossy();
            if stdin {
                args.push("--stdin");
            } else {
                args.push(&path_text);
            }
            let output = run_acdc(&args, stdin.then_some(source))?;
            assert_eq!(
                output.status.success(),
                mode == "asciidoctor",
                "{}",
                output_text(&output.stderr)
            );
            assert_eq!(
                output_text(&output.stderr).contains("unterminated-delimited-block"),
                mode == "draft"
            );
        }
    }
    Ok(())
}

#[cfg(any(
    feature = "html",
    feature = "lint",
    feature = "inspect",
    feature = "execute"
))]
#[test]
fn compatibility_mode_rejects_unknown_names_before_reading_input() -> Result<(), Box<dyn Error>> {
    for command in document_commands() {
        let mut args = command.to_vec();
        args.extend(["--compatibility-mode", "spec-only", "does-not-exist.adoc"]);
        let output = run_acdc(&args, None)?;
        assert_eq!(output.status.code(), Some(2));
        let error = output_text(&output.stderr);
        assert!(error.contains("expected asciidoctor or draft"), "{error}");
        assert_eq!(output.stdout.as_slice(), b"");
    }
    Ok(())
}

#[cfg(feature = "manpage")]
#[test]
fn manpage_dates_use_docdate_and_reproducible_source_metadata() -> Result<(), Box<dyn Error>> {
    let directory = tempdir()?;
    for (name, header, attributes, expected, comment) in [
        (
            "epoch",
            ":revdate: 2004-05-06\n",
            vec![],
            "2000-01-01",
            true,
        ),
        (
            "header",
            ":docdate: 2001-02-03\n:revdate: 2004-05-06\n",
            vec![],
            "2001-02-03",
            true,
        ),
        (
            "caller",
            ":docdate: 2001-02-03\n",
            vec!["docdate=2010-11-12"],
            "2010-11-12",
            true,
        ),
        (
            "soft",
            ":docdate: 2001-02-03\n",
            vec!["docdate=2010-11-12@"],
            "2001-02-03",
            true,
        ),
        (
            "caller_empty",
            ":docdate: 2001-02-03\n",
            vec!["docdate="],
            "",
            true,
        ),
        (
            "caller_unset",
            ":docdate: 2001-02-03\n",
            vec!["docdate!"],
            "",
            false,
        ),
        ("header_unset", ":docdate!:\n", vec![], "", false),
        (
            "reproducible",
            ":docdate: 2001-02-03\n:reproducible:\n",
            vec![],
            "",
            false,
        ),
    ] {
        let path = directory.path().join(format!("{name}.adoc"));
        fs::write(
            &path,
            format!(
                "= dates(1)\n:doctype: manpage\n{header}\n== NAME\n\ndates - date controls\n\n== SYNOPSIS\n\ndates\n"
            ),
        )?;
        for mode in ["asciidoctor", "draft"] {
            let mut command = Command::new(env!("CARGO_BIN_EXE_acdc"));
            command
                .args([
                    "convert",
                    "-b",
                    "manpage",
                    "--out-file",
                    "-",
                    "--fail-on-warnings",
                    "--compatibility-mode",
                    mode,
                ])
                .env("SOURCE_DATE_EPOCH", "946684800")
                .env_remove("ACDC_LOG");
            for attribute in &attributes {
                command.args(["-a", attribute]);
            }
            let output = command.arg(&path).output()?;
            assert!(output.status.success(), "{}", output_text(&output.stderr));
            let output = output_text(&output.stdout);
            assert!(
                output.contains(&format!(".TH \"DATES\" \"1\" \"{expected}\"")),
                "{name}: {output}"
            );
            assert_eq!(output.contains("Date:"), comment, "{name}: {output}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn recovered_parser_errors_obey_warning_policy_and_finish_remaining_inputs()
-> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for fail in [false, true] {
            let directory = tempdir()?;
            let part = directory.path().join("part.adoc");
            let recovered = directory.path().join("recovered.adoc");
            let clean = directory.path().join("clean.adoc");
            fs::write(part, "Included body.")?;
            fs::write(
                &recovered,
                "Before.\n\ninclude::part.adoc[indent=nope]\n\nAfter.",
            )?;
            fs::write(&clean, "Clean body.")?;
            let recovered_arg = recovered.to_string_lossy();
            let clean_arg = clean.to_string_lossy();
            let mut args = vec!["convert", "--compatibility-mode", mode, "--strict"];
            if fail {
                args.push("--fail-on-warnings");
            }
            args.extend([recovered_arg.as_ref(), clean_arg.as_ref()]);
            let output = run_acdc(&args, None)?;
            let stderr = output_text(&output.stderr);
            assert_eq!(output.status.code(), Some(i32::from(fail)), "{stderr}");
            let html = fs::read_to_string(recovered.with_extension("html"))?;
            for content in ["Before.", "Included body.", "After."] {
                assert!(html.contains(content), "{html}");
            }
            assert!(fs::read_to_string(clean.with_extension("html"))?.contains("Clean body."));
            assert_eq!(
                stderr.matches("invalid include indent").count(),
                1,
                "{stderr}"
            );
            assert!(!stderr.contains("failed to process"), "{stderr}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn nonconforming_manpage_title_warns_by_default_and_remains_fatal_with_strict()
-> Result<(), Box<dyn Error>> {
    let source = "= Invalid title\n:doctype: manpage\n\n== NAME\n\ncommand - purpose\n";
    for mode in ["asciidoctor", "draft"] {
        for strict in [false, true] {
            for fail in [false, true] {
                let mut args = vec![
                    "convert",
                    "--stdin",
                    "--embedded",
                    "-o",
                    "-",
                    "--compatibility-mode",
                    mode,
                ];
                if strict {
                    args.push("--strict");
                }
                if fail {
                    args.push("--fail-on-warnings");
                }
                let output = run_acdc(&args, Some(source))?;
                let stderr = output_text(&output.stderr);
                assert_eq!(
                    output.status.code(),
                    Some(i32::from(strict || fail)),
                    "{stderr}"
                );
                assert!(
                    stderr.contains("non-conforming manpage title")
                        || stderr.contains("title 'Invalid title'"),
                    "{stderr}"
                );
                assert_eq!(output_text(&output.stdout).contains("purpose"), !strict);
            }
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn attribute_value_limits_preserve_presence_unsets_and_digit_separators()
-> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for safe_mode in ["unsafe", "secure"] {
            for (assignment, expected) in [
                ("max-attribute-value-size", "Value: ."),
                ("max-attribute-value-size!", "Value: abcdef."),
                ("max-attribute-value-size=4_096", "Value: abcdef."),
                ("max-attribute-value-size=4_096@", "Value: abcdef."),
            ] {
                let output = run_acdc(
                    &[
                        "convert",
                        "--stdin",
                        "--embedded",
                        "-o",
                        "-",
                        "--compatibility-mode",
                        mode,
                        "--safe-mode",
                        safe_mode,
                        "-a",
                        assignment,
                    ],
                    Some(":value: abcdef\n\nValue: {value}."),
                )?;
                assert!(output.status.success(), "{}", output_text(&output.stderr));
                assert!(
                    output_text(&output.stdout).contains(&format!("<p>{expected}</p>")),
                    "{}",
                    output_text(&output.stdout)
                );
            }
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn capped_relative_leveloffset_controls_rendered_heading_levels() -> Result<(), Box<dyn Error>> {
    let output = run_acdc(
        &[
            "convert",
            "--stdin",
            "--embedded",
            "-o",
            "-",
            "-a",
            "max-attribute-value-size=1",
        ],
        Some(":leveloffset: +10\n\n== Real section"),
    )?;
    assert!(output.status.success(), "{}", output_text(&output.stderr));
    assert!(output_text(&output.stdout).contains("<h3 id=\"_real_section\">Real section</h3>"));
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn referenced_leveloffset_renders_in_the_selected_mode() -> Result<(), Box<dyn Error>> {
    for (mode, heading) in [("asciidoctor", "h3"), ("draft", "h4")] {
        for value in ["{signed}", "+{number}"] {
            for caller in ["leveloffset=1@", "leveloffset=1"] {
                let source =
                    format!(":number: 1\n:signed: +1\n\n:leveloffset: {value}\n\n== Real section");
                let output = run_acdc(
                    &[
                        "convert",
                        "--stdin",
                        "--embedded",
                        "-o",
                        "-",
                        "--compatibility-mode",
                        mode,
                        "-a",
                        caller,
                    ],
                    Some(&source),
                )?;
                assert!(output.status.success(), "{}", output_text(&output.stderr));
                let heading = if caller.ends_with('@') { heading } else { "h3" };
                assert!(
                    output_text(&output.stdout).contains(&format!(
                        "<{heading} id=\"_real_section\">Real section</{heading}>"
                    )),
                    "{}",
                    output_text(&output.stdout)
                );
            }
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn include_leveloffset_limits_apply_in_both_modes() -> Result<(), Box<dyn Error>> {
    let directory = tempdir()?;
    let main = directory.path().join("main.adoc");
    fs::write(
        directory.path().join("child.adoc"),
        "== Child\n\nOffset: {leveloffset}.",
    )?;
    for mode in ["asciidoctor", "draft"] {
        for (offset, limit, expected) in [("01", "1", "0"), ("1", "0", "")] {
            fs::write(&main, format!("include::child.adoc[leveloffset={offset}]"))?;
            let output = run_acdc(
                &[
                    "convert",
                    "--embedded",
                    "--safe-mode",
                    "unsafe",
                    "--compatibility-mode",
                    mode,
                    "-a",
                    &format!("max-attribute-value-size={limit}"),
                    "-o",
                    "-",
                    &main.to_string_lossy(),
                ],
                None,
            )?;
            assert!(output.status.success(), "{}", output_text(&output.stderr));
            let html = output_text(&output.stdout);
            let (heading, expected) = if mode == "draft" {
                (r#"<h3 id="_child">Child</h3>"#, "{leveloffset}")
            } else {
                (r#"<h2 id="_child">Child</h2>"#, expected)
            };
            assert!(html.contains(heading), "{html}");
            assert!(
                html.contains(&format!("<p>Offset: {expected}.</p>")),
                "{html}"
            );
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn include_leveloffset_entries_render_public_text_in_literal_contexts() -> Result<(), Box<dyn Error>>
{
    let directory = tempdir()?;
    let main = directory.path().join("main.adoc");
    fs::write(directory.path().join("child.adoc"), "Child {leveloffset}.")?;
    for mode in ["asciidoctor", "draft"] {
        for (before, after, child) in [
            ("----\n", "\n----", "Child {leveloffset}."),
            ("....\n", "\n....", "Child {leveloffset}."),
            ("++++\n", "\n++++", "Child {leveloffset}."),
            ("Start\n", "\nEnd", "Child 1."),
        ] {
            fs::write(
                &main,
                format!(
                    ":leveloffset: 1\n\n{before}include::child.adoc[leveloffset=+1]{after}\n\n== After {{leveloffset}}"
                ),
            )?;
            let output = run_acdc(
                &[
                    "convert",
                    "--embedded",
                    "--safe-mode",
                    "unsafe",
                    "--compatibility-mode",
                    mode,
                    "-o",
                    "-",
                    &main.to_string_lossy(),
                ],
                None,
            )?;
            assert!(output.status.success(), "{}", output_text(&output.stderr));
            let html = output_text(&output.stdout);
            assert_eq!(
                html.contains(":leveloffset: +1"),
                mode == "asciidoctor",
                "{html}"
            );
            assert!(html.contains(child), "{html}");
            assert!(!html.contains("__acdc_parser_internal"), "{html}");
            assert!(html.contains("<h3 id=\"_after_1\">After 1</h3>"), "{html}");
        }
    }
    Ok(())
}

/// Each backend gets a document whose rendered output fits in the write buffer.
#[cfg(target_os = "linux")]
fn output_write_backends() -> &'static [(&'static [&'static str], &'static str)] {
    &[
        #[cfg(feature = "html")]
        (&["--backend", "html", "--embedded"], "x\n"),
        #[cfg(feature = "markdown")]
        (&["--backend", "markdown"], "x\n"),
        #[cfg(feature = "manpage")]
        (
            &["--backend", "manpage"],
            "= cmd(1)\n\n== NAME\n\ncmd - does things\n\n== SYNOPSIS\n\n*cmd*\n",
        ),
        #[cfg(feature = "terminal")]
        (&["--backend", "terminal"], "x\n"),
        #[cfg(feature = "pdf")]
        (&["--backend", "pdf"], "x\n"),
    ]
}

#[cfg(target_os = "linux")]
#[test]
fn convert_reports_output_that_cannot_be_written() -> Result<(), Box<dyn Error>> {
    let capacity = io::BufWriter::new(io::sink()).capacity();
    for &(backend_args, document) in output_write_backends() {
        let args = |output: &'static str| {
            [&["convert", "--stdin"], backend_args, &["-o", output]].concat()
        };
        let backend = backend_args.join(" ");
        // A larger output can fail during write_to even if the final flush is missing.
        let rendered = run_acdc(&args("-"), Some(document))?;
        assert!(
            rendered.status.success(),
            "{backend}: {}",
            output_text(&rendered.stderr)
        );
        let size = rendered.stdout.len();
        assert!(
            (1..capacity).contains(&size),
            "{backend}: {size} bytes, buffer capacity {capacity}"
        );
        // `/dev/full` accepts the open and fails every write with ENOSPC.
        let output = run_acdc(&args("/dev/full"), Some(document))?;
        let stderr = unwrapped(&output_text(&output.stderr));
        assert!(!output.status.success(), "{backend}: {stderr}");
        assert!(
            stderr.contains("No space left on device"),
            "{backend}: {stderr}"
        );
        assert!(
            !output_text(&output.stdout).contains("Generated"),
            "{backend}: {}",
            output_text(&output.stdout)
        );

        let mut child = Command::new(env!("CARGO_BIN_EXE_acdc"))
            .args(args("-"))
            .env_remove("ACDC_LOG")
            .stdin(Stdio::piped())
            .stdout(std::fs::OpenOptions::new().write(true).open("/dev/full")?)
            .stderr(Stdio::piped())
            .spawn()?;
        child
            .stdin
            .take()
            .ok_or("acdc stdin was not piped")?
            .write_all(document.as_bytes())?;
        let output = child.wait_with_output()?;
        let stderr = unwrapped(&output_text(&output.stderr));
        assert!(!output.status.success(), "{backend} stdout: {stderr}");
        assert!(
            stderr.contains("No space left on device"),
            "{backend} stdout: {stderr}"
        );
    }
    Ok(())
}

#[cfg(feature = "html-terminal")]
#[test]
fn native_terminal_selection_covers_stdin_files_batches_and_safe_mode() -> Result<(), Box<dyn Error>>
{
    let source = "[terminal,cols=20,rows=3]\n----\nhello\n----";
    let ordinary = run_acdc(&["convert", "--stdin", "--embedded"], Some(source))?;
    assert!(ordinary.status.success());
    assert!(!output_text(&ordinary.stdout).contains("terminal-view"));
    for variant in ["standard", "semantic"] {
        let output = run_acdc(
            &[
                "convert",
                "--stdin",
                "--embedded",
                "--extension",
                "terminal",
                "--variant",
                variant,
            ],
            Some(source),
        )?;
        assert!(output.status.success(), "{}", output_text(&output.stderr));
        assert!(output_text(&output.stdout).contains("terminal-view"));
    }
    let directory = tempdir()?;
    let first = directory.path().join("first.adoc");
    let second = directory.path().join("second.adoc");
    fs::write(&first, source)?;
    fs::write(&second, source)?;
    let first_path = first.to_str().ok_or("first path")?;
    let second_path = second.to_str().ok_or("second path")?;
    let file = run_acdc(
        &[
            "convert",
            "--extension",
            "terminal",
            "--out-file",
            "-",
            first_path,
        ],
        None,
    )?;
    assert!(file.status.success(), "{}", output_text(&file.stderr));
    assert!(output_text(&file.stdout).contains("terminal-view"));
    let batch = run_acdc(
        &[
            "convert",
            "--extension",
            "terminal",
            first_path,
            second_path,
        ],
        None,
    )?;
    assert!(batch.status.success(), "{}", output_text(&batch.stderr));
    for path in [first, second] {
        assert!(fs::read_to_string(path.with_extension("html"))?.contains("terminal-view"));
    }
    let restricted = run_acdc(
        &[
            "convert",
            "--stdin",
            "--embedded",
            "--extension",
            "terminal",
            "--safe-mode",
            "server",
            "--fail-on-warnings",
        ],
        Some(source),
    )?;
    assert_eq!(restricted.status.code(), Some(1));
    assert!(!output_text(&restricted.stdout).contains("terminal-view"));
    assert!(output_text(&restricted.stderr).contains("terminal rendering is disabled"));
    Ok(())
}

#[cfg(all(feature = "html", not(feature = "html-terminal")))]
#[test]
fn native_terminal_selection_is_unavailable_without_build_capability() -> Result<(), Box<dyn Error>>
{
    let output = run_acdc(
        &["convert", "--extension", "terminal", "missing-input.adoc"],
        None,
    )?;
    assert!(!output.status.success());
    assert!(output_text(&output.stderr).contains("extension `terminal` is not available"));
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn caller_user_home_selects_the_value_and_document_write_access() -> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for (flags, expected) in [
            (&[][..], "."),
            (&["-a", "user-home!"], "."),
            (&["-a", "user-home=HOME"], "HOME"),
            (&["-a", "user-home=HOME@"], "document"),
            (&["-a", "USER-HOME@=HOME"], "document"),
            (&["-a", "!user-home=@"], "."),
            (&["-a", "user-home!=@"], "."),
            (&["-a", "user-home=HOME", "-a", "!user-home=@"], "."),
            (&["-a", "user-home!", "-a", "user-home=last@"], "document"),
        ] {
            let mut args = vec![
                "convert",
                "--embedded",
                "--stdin",
                "-o",
                "-",
                "-S",
                "server",
                "--compatibility-mode",
                mode,
            ];
            args.extend_from_slice(flags);
            let output = run_acdc(
                &args,
                Some("= Title\n:user-home: document\n\nHome {user-home}\n"),
            )?;
            assert!(output.status.success(), "{}", output_text(&output.stderr));
            assert!(
                output_text(&output.stdout).contains(&format!("Home {expected}</p>")),
                "{mode} {flags:?}"
            );
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn repeated_cli_keys_keep_their_first_position() -> Result<(), Box<dyn Error>> {
    let source = "= Title\n:project: header\n\nBefore {PROJECT} {οσ}.\n\n:project: body\n\nAfter {project} {ΟΣ}.";
    for mode in ["asciidoctor", "draft"] {
        let output = run_acdc(
            &[
                "convert",
                "--embedded",
                "--stdin",
                "-o",
                "-",
                "--compatibility-mode",
                mode,
                "-a",
                "project=first",
                "-a",
                "project@=soft",
                "-a",
                "project=last",
                "-a",
                "ΟΣ=caller",
            ],
            Some(source),
        )?;
        assert!(output.status.success(), "{}", output_text(&output.stderr));
        let html = output_text(&output.stdout);
        assert!(html.contains("Before header caller."), "{html}");
        assert!(html.contains("After body caller."), "{html}");
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn attribute_spelling_and_order_control_substitutions_and_section_ids() -> Result<(), Box<dyn Error>>
{
    let source = concat!(
        "= Example\n:project: header\n:team: header\n\n== Section\n\n",
        "Before {project} {team} {name} {figure-caption}.\n\n",
        ":project!:\n:team: body\n\nAfter {project} {team}.",
    );
    let output = run_acdc(
        &[
            "convert",
            "--embedded",
            "--stdin",
            "-o",
            "-",
            "--compatibility-mode",
            "asciidoctor",
            "-a",
            "project=first",
            "-a",
            "project@=soft",
            "-a",
            "project=last",
            "-a",
            "team=locked",
            "-a",
            "TEAM=soft@",
            "-a",
            "name@=value@",
            "-a",
            "sectids!=@",
            "-a",
            "!figure-caption=@",
        ],
        Some(source),
    )?;
    assert!(output.status.success(), "{}", output_text(&output.stderr));
    let html = output_text(&output.stdout);
    assert!(html.contains("<h2>Section</h2>"), "{html}");
    assert!(
        html.contains("Before header header value@ {figure-caption}."),
        "{html}"
    );
    assert!(html.contains("After {project} body."), "{html}");
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn draft_ifeval_info_does_not_fail_on_warnings() -> Result<(), Box<dyn Error>> {
    let dir = tempdir()?;
    fs::write(
        dir.path().join("test.adoc"),
        "ifeval::future[1 == 1]\nSelected.\nendif::[]",
    )?;
    let output = spawn_acdc(
        Some(dir.path()),
        &[
            "convert",
            "--compatibility-mode",
            "draft",
            "--fail-on-warnings",
            "-b",
            "html",
            "-e",
            "-o",
            "-",
            "test.adoc",
        ],
        None,
    )?;
    let stderr = String::from_utf8(output.stderr)?;
    assert!(output.status.success(), "{stderr}");
    assert!(stderr.contains("reserved for future use"), "{stderr}");
    assert!(String::from_utf8(output.stdout)?.contains("Selected."));
    Ok(())
}
