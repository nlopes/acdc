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

#[cfg(feature = "html")]
fn embedded_html(source: &str, mode: &str, setting: Option<&str>) -> io::Result<String> {
    let mut args = vec![
        "convert",
        "--stdin",
        "-e",
        "-o",
        "-",
        "--compatibility-mode",
        mode,
    ];
    if let Some(setting) = setting {
        args.extend(["-a", setting]);
    }
    let output = run_acdc(&args, Some(source))?;
    assert!(output.status.success(), "{}", output_text(&output.stderr));
    Ok(output_text(&output.stdout))
}

#[cfg(feature = "html")]
#[test]
fn revision_references_preserve_escaping() -> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for (line, body, expected) in [
            (
                "2026: Press <Enter> & wait",
                "{revremark}",
                "Press &lt;Enter&gt; &amp; wait",
            ),
            (
                "March 2026: Press <Enter> & wait",
                "{revremark}",
                "Press &lt;Enter&gt; &amp; wait",
            ),
            (
                "1<A>&, Day <B>: {revnumber} {revdate}",
                "{revnumber} / {revdate} / {revremark}",
                "1&lt;A&gt;&amp; / Day &lt;B&gt; / 1&lt;A&gt;&amp; Day &lt;B&gt;",
            ),
            (
                "v1, {day}: {raw} & {caller}",
                "{revdate} / {revremark}",
                "Day &lt;B&gt; / <kbd>X</kbd> &amp; <i>Y</i>",
            ),
            (
                "v1, {day}: {alias} & <Key>",
                "{revremark}",
                "<i>Y</i> <kbd>X</kbd> &amp; &lt;Key&gt;",
            ),
            (
                "{release}",
                "{revremark}",
                "Use <kbd>X</kbd> &amp; &lt;Enter&gt;",
            ),
            (
                "2026: <Key> {raw} {styled} & wait",
                "{revremark}",
                "&lt;Key&gt; <kbd>X</kbd> <em>bold</em> &amp; wait",
            ),
            (
                "2026: {LT}K{gt} & <Enter>",
                "{revremark}",
                "<K> &amp; &lt;Enter&gt;",
            ),
            (
                "{frozen}",
                "{revdate} / {revremark}",
                "{late} / <em>Done</em>",
            ),
            (
                "{prepared}",
                "{prepared} / {revremark}",
                "v2, Day: <i>Y</i> <K> &lt;Key&gt; / <i>Y</i> <K> &lt;Key&gt;",
            ),
        ] {
            let source = format!(
                ":raw: pass:[<kbd>X</kbd>]\n\
                 :styled: pass:q[_bold_]\n\
                 :alias: {{caller}} {{lt}}kbd{{gt}}X{{lt}}/kbd{{gt}}\n\
                 :day: Day <B>\n\
                 :release: v2, Today: Use {{raw}} & <Enter>\n\
                 :key: <Key>\n\
                 :prepared: pass:q,a[v2, Day: {{caller}} {{lt}}K{{gt}} {{key}}]\n\
                 :frozen: pass:q,a[v2, \\{{late}}: _Done_]\n\
                 :late: Changed\n\
                 = T\nJane Doe\n{line}\n\nNote: {body}"
            );
            let html = embedded_html(&source, mode, Some("caller=<i>Y</i>"))?;
            assert!(
                html.contains(&format!("<p>Note: {expected}</p>")),
                "{mode}: {line}\n{html}"
            );
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn aliases_and_revisions_escape_authored_text_between_raw_characters() -> Result<(), Box<dyn Error>>
{
    for mode in ["asciidoctor", "draft"] {
        for (value, expected) in [
            ("{lt} <Enter> {gt}", "< &lt;Enter&gt; >"),
            ("{lt}K>", "<K&gt;"),
            ("{lt}A & B{gt}", "<A &amp; B>"),
            ("{lt}K & {amp} & {gt}", "<K &amp; & &amp; >"),
            ("{lt}kbd title=\"x & y\"{gt}", "<kbd title=\"x &amp; y\">"),
            ("{lt}![CDATA[<Enter>]]{gt}", "<![CDATA[&lt;Enter&gt;]]>"),
            ("{caller} café <É> {gt}", "< café &lt;É&gt; >"),
            ("{lt}K{gt}", "<K>"),
            ("{lt}x {amp} y{gt}", "<x & y>"),
        ] {
            let source = format!(
                ":x: {value}\n:alias: {{x}}\n= Doc\nJane Doe\nv1, D: {value}\n\nHere {{alias}} / {{revremark}} there."
            );
            let html = embedded_html(&source, mode, Some("caller=<"))?;
            assert!(
                html.contains(&format!("<p>Here {expected} / {expected} there.</p>")),
                "{mode}: {value}\n{html}"
            );
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn aliases_keep_caller_and_intrinsic_text_next_to_formatting() -> Result<(), Box<dyn Error>> {
    let source = ":fmt: pass:q[_ok_]\n\
                  :alias: {caller} {lt}kbd{gt}\n\
                  :mixed: {alias} & <Key> {fmt}\n\n\
                  {mixed}";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, Some("caller=<em>Yes</em>"))?;
        assert!(
            html.contains("<p><em>Yes</em> <kbd> &amp; &lt;Key&gt; <em>ok</em></p>"),
            "{mode}: {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_macros_across_scalar_references() -> Result<(), Box<dyn Error>> {
    let source = ":fmt: pass:q[_ok_]\n\
                  :query: ?x=1{amp}y=2\n\
                  :x: {fmt} link:https://example.org/{query}[Go] https://example.org/{query} \
                  image:a.svg[X {amp} Y] xref:sec[A {amp} B] footnote:[One {amp} two]\n\
                  = Doc\nJane Doe\n:revremark: {x}\n\n\
                  [[sec]]\n== Section\n\n{x} / {revremark}";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            r#"<em>ok</em> <a href="https://example.org/?x=1&amp;y=2">Go</a>"#,
            r#"<a href="https://example.org/?x=1&amp;y=2" class="bare">"#,
            r#"<img src="a.svg" alt="X &amp; Y">"#,
            r##"<a href="#sec">A & B</a>"##,
            r#"<sup class="footnote">"#,
            "One & two",
        ] {
            assert_eq!(html.matches(expected).count(), 2, "{mode}: {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_substitutes_surrounding_text_as_one_value() -> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for (subs, value, caller, expected) in [
            (
                "normal",
                "-{amp}gt; {amp}lt;= {caller}-",
                "&lt;",
                "&#8594; &#8656; &#8592;",
            ),
            ("normal", "{caller}", "A (C) & B", "A &#169; & B"),
            (
                "attributes,specialchars,replacements",
                "-{gt} {lt}=",
                "",
                "&#8594; &#8656;",
            ),
            (
                "attributes,quotes",
                "A & *X {amp} Y* <Z>",
                "",
                "A &amp; <strong>X & Y</strong> &lt;Z&gt;",
            ),
        ] {
            let source = format!(
                ":fmt: pass:q[(C)]\n:x: {{fmt}} {value}\n= T\nJane Doe\n:revremark: {{x}}\n\n\
                 [subs=\"{subs}\"]\nText {{x}} / {{revremark}}"
            );
            let html = embedded_html(&source, mode, Some(&format!("caller={caller}")))?;
            assert!(
                html.contains(&format!("<p>Text (C) {expected} / (C) {expected}</p>")),
                "{mode}: {value}\n{html}"
            );
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_restores_split_character_references() -> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for (start, end, expected) in [
            ("pass:[&]", "lt;", "&lt;"),
            ("pass:[&#]", "169;", "&#169;"),
            ("pass:q[X &l]", "t;", "X &lt;"),
            ("pass:q,a[{amp}]", "gt;", "&gt;"),
            ("pass:[&]", "{suffix}", "&lt; <em>rest</em>"),
            ("{amp}", "{suffix}", "&lt; <em>rest</em>"),
            ("pass:[&]", "{part}{last}", "&lt;"),
            ("pass:c[&]", "lt;", "&amp;lt;"),
        ] {
            let source = format!(
                ":a: {start}\n:f: pass:normal[ok]\n:part: pass:[l]\n:last: pass:[t;]\n\
                 :tail: lt;\n:suffix: pass:q,a[{{tail}} _rest_]\n:x: {{a}}{end} {{f}}\n\
                 = T\nJane Doe\n:revremark: {{x}}\n\n\
                 [subs=\"attributes,specialchars,replacements\"]\nText {{x}} / {{revremark}}\n\n\
                 [subs=\"attributes,specialchars,replacements\"]\n----\nCode {{x}} / {{revremark}}\n----"
            );
            let html = embedded_html(&source, mode, None)?;
            for label in ["Text", "Code"] {
                assert!(
                    html.contains(&format!("{label} {expected} ok / {expected} ok")),
                    "{mode}: {start}\n{html}"
                );
            }
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_text_only_replacements() -> Result<(), Box<dyn Error>> {
    let source = ":literal: pass:c[&lt; (C)]\n:begin: pass:c[&]\n:fmt: pass:q[(C)]\n\
                  :alias: {literal} {begin}lt; {fmt}\n= T\nJane Doe\n:revremark: {alias}\n\n\
                  Direct {literal} {fmt}\n\nMixed {alias} / {revremark}\n\n\
                  [subs=\"attributes,replacements\"]\nReplace {revremark}\n\n\
                  [subs=\"attributes\"]\nLiteral {revremark}\n\n\
                  [subs=\"attributes,specialchars,replacements\"]\nEscape {revremark}";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            "Direct &lt; &#169; (C)",
            "Mixed &lt; &#169; &lt; (C) / &lt; &#169; &lt; (C)",
            "Replace &lt; &#169; &lt; (C)",
            "Literal &amp;lt; (C) &amp;lt; (C)",
            "Escape &amp;lt; &#169; &amp;lt; (C)",
        ] {
            assert!(html.contains(expected), "{mode}: {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_text_only_links_and_escaping() -> Result<(), Box<dyn Error>> {
    let source = ":text: (C) &lt;\n:double: pass:a,c[{text}]\n\
                  :single: pass:c[https://example.org image:doc.svg[View] footnote:[Note] ->]\n\
                  :fmt: pass:q[(C)]\n= Title\nJane Doe\n:revremark: {double} {single} {fmt}\n\n\
                  Direct {double} {single} {fmt}\n\nRevision {revremark}\n\n\
                  [subs=\"attributes\"]\nLiteral {revremark}";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            r#"&#169; &amp;lt; <a href="https://example.org" class="bare">"#,
            r#"<img src="doc.svg" alt="View">"#,
            r#"<sup class="footnote">"#,
            "&#8594; (C)",
        ] {
            assert_eq!(html.matches(expected).count(), 2, "{mode}: {html}");
        }
        assert!(
            html.contains("Literal (C) &amp;amp;lt; https://example.org image:doc.svg[View] footnote:[Note] -&gt; (C)"),
            "{mode}: {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_raw_fragments_literal() -> Result<(), Box<dyn Error>> {
    let source = ":v: pass:[link:index.adoc[Read] (C) <kbd>K</kbd>]\n:f: pass:q[(C)]\n\
                  :alias: {v} {f}\n= T\nJane Doe\n:revremark: {alias}\n\n\
                  Alias {alias}\n\nRevision {revremark}\n\nInline pass:[(C)]";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for label in ["Alias", "Revision"] {
            assert!(
                html.contains(&format!(
                    "{label} link:index.adoc[Read] (C) <kbd>K</kbd> (C)"
                )),
                "{mode}: {html}"
            );
        }
        assert!(html.contains("Inline (C)"), "{mode}: {html}");
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_preserves_formatting_after_an_ampersand() -> Result<(), Box<dyn Error>> {
    let source = ":dept: pass:q[_D_]\n:term: pass:q[#D#]\n\
                  :alias: R{amp}{dept}; R&{term}; Finance\n\
                  = Title\nJane Doe\n:revremark: R{amp}{dept}; R&{term}; Finance\n\n\
                  {alias}\n\n{revremark}\n\n[subs=\"attributes,replacements\"]\n{revremark}";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert_eq!(
            html.matches("<p>R&<em>D</em>; R&amp;<mark>D</mark>; Finance</p>")
                .count(),
            3,
            "{mode}: {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_markup_after_bare_urls_and_inside_stem() -> Result<(), Box<dyn Error>> {
    let source = ":stem:\n:part: pass:q[_name_]\n:plain: pass:q[path]\n\
                  :alias: https://example.org/{part} and stem:[{part}]\n\
                  = Title\nJane Doe\n:revremark: {alias} and https://example.org/{plain}\n\n\
                  {alias}\n\n{revremark}";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        let expected = r#"<a href="https://example.org/" class="bare">https://example.org/</a><em>name</em> and stem:[<em>name</em>]"#;
        assert_eq!(html.matches(expected).count(), 2, "{mode}: {html}");
        assert!(
            html.contains(r#"href="https://example.org/path""#),
            "{mode}: {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_expanded_macros_out_of_shorthand_ids() -> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for profile in ["m", "normal"] {
            let source = format!(
                ":target: pass:{profile}[link:guide.html[See]]\n:alias: {{target}}\n\
                 = Doc\nJane\n:revremark: {{target}}\n\n\
                 See <<{{target}},Read>> and <<{{alias}},Read>> and <<{{revremark}},Read>>."
            );
            let html = embedded_html(&source, mode, None)?;
            assert_eq!(
                html.matches(r#"&lt;&lt;<a href="guide.html">See</a>,Read&gt;&gt;"#)
                    .count(),
                3,
                "{mode}: {html}"
            );
        }
        let source = ":note: pass:m[footnote:[Note]]\n:picture: pass:m[image:photo.png[Photo]]\n\
                      = Doc\nJane\n:revremark: {note}\n\n\
                      See <<{revremark},Read>> and <<{picture},Alt>>. See footnote:[Later].";
        let html = embedded_html(source, mode, None)?;
        assert!(html.contains(r#"&lt;&lt;<span class="image"><img src="photo.png" alt="Photo"></span>,Alt&gt;&gt;"#), "{mode}: {html}");
        assert_eq!(
            html.matches("id=\"_footnoteref_").count(),
            2,
            "{mode}: {html}"
        );
        for number in [1, 2] {
            assert!(
                html.contains(&format!("id=\"_footnoteref_{number}\"")),
                "{mode}: {html}"
            );
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_only_excludes_recognized_macros_from_ids() -> Result<(), Box<dyn Error>> {
    let source = ":literal: pass:m[debug[raw]]\n:unknown: pass:m[foo:bar[title]]\n\
                  :open: pass:m[link:bad[unclosed]\n:key: pass:m[kbd:[S]]\n\
                  = Doc\nJane\n:revremark: {key}\n\n\
                  See <<{literal},A>> and <<{unknown},B>> or <<{open},C>>. Use <<{revremark},key>>.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for id in ["debug[raw]", "foo:bar[title]", "link:bad[unclosed"] {
            assert!(html.contains(&format!("href=\"#{id}\"")), "{mode}: {html}");
        }
        let key = "Use &lt;&lt;<kbd>S</kbd>,key&gt;&gt;.";
        if mode == "asciidoctor" {
            assert!(html.contains("href=\"#kbd:[S]\""), "{mode}: {html}");
            let enabled = embedded_html(&format!(":experimental:\n{source}"), mode, None)?;
            assert!(enabled.contains(key), "{mode}: {enabled}");
        } else {
            assert!(html.contains(key), "{mode}: {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_shorthand_macros_out_of_ids() -> Result<(), Box<dyn Error>> {
    let source = ":experimental:\n:target: pass:normal[see <<in,Label>>]\n:alias: {target}\n\
                  :mark: pass:m[a[[id]]]\n:term: pass:normal[a ((term))]\n\
                  :menu: pass:m[see \"File &gt; Save\"]\n= Doc\nJane\n:revremark: {target}\n\n\
                  [[in]]\nHere.\n\n\
                  See <<{target},Read>> and <<{alias},Read>> and <<{revremark},Read>>.\n\n\
                  Use <<{mark},A>>, <<{term},B>> or <<{menu},C>>.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert_eq!(
            html.matches(r##"&lt;&lt;see <a href="#in">Label</a>,Read&gt;&gt;"##)
                .count(),
            3,
            "{mode}: {html}"
        );
        for expected in [
            r#"&lt;&lt;a<a id="id"></a>,A&gt;&gt;"#,
            "&lt;&lt;a term,B&gt;&gt;",
            r#"&lt;&lt;see <span class="menuseq">"#,
            r#"<b class="menuitem">Save</b></span>,C&gt;&gt;"#,
        ] {
            assert!(html.contains(expected), "{mode}: {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_checks_the_fragment_before_linking_an_id() -> Result<(), Box<dyn Error>> {
    let source = ":uri: pass:m[s3://bucket/id]\n:alias: {uri}\n:url: pass:m[https://bucket/id]\n\
                  :angles: pass:m[see <<in>>]\n= Doc\nJane\nv1, D: {uri}\n\n\
                  [id=sec-s3://bucket/id]\nHere.\n\n\
                  See <<sec-{uri},A>>, <<sec-{alias},B>>, or <<sec-{revremark},C>>.\n\n\
                  Use <<sec-{url},URL>> and <<{angles},X>>.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert!(
            html.contains(r#"id="sec-s3://bucket/id""#),
            "{mode}: {html}"
        );
        assert_eq!(
            html.matches(r##"href="#sec-s3://bucket/id""##).count(),
            3,
            "{mode}: {html}"
        );
        assert!(html.contains(r#"&lt;&lt;sec-<a href="https://bucket/id" class="bare">https://bucket/id</a>,URL&gt;&gt;"#), "{mode}: {html}");
        let expected = if mode == "asciidoctor" {
            r##"<a href="#see &lt;&lt;in&gt;&gt;">X</a>"##
        } else {
            r##"&lt;&lt;see <a href="#in">[in]</a>,X&gt;&gt;"##
        };
        assert!(html.contains(expected), "{mode}: {html}");
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_a_footnote_out_of_the_target() -> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for (prefix, field, suffix) in [
            ("link:", "note", ".html[Read]"),
            ("link:dir/", "alias", ".html[Read]"),
            ("link:", "revremark", ".html[Read]"),
            ("image:", "revremark", ".png[Alt]"),
            ("icon:", "revremark", "x[]"),
            ("mailto:", "revremark", "[Contact]"),
            ("xref:dir/", "revremark", ".adoc[Guide]"),
        ] {
            let source = format!(
                ":note: pass:m[footnote:[Note]]\n:alias: {{note}}\n= Doc\nJane\n:revremark: {{note}}\n\n\
                 See {prefix}{{{field}}}{suffix} and footnote:[Later]."
            );
            let html = embedded_html(&source, mode, None)?;
            assert!(
                html.contains(&format!("See {prefix}<sup class=\"footnote\">"))
                    && html.contains(&format!("</sup>{suffix} and <sup")),
                "{mode}: {source}\n{html}"
            );
            for (id, text) in [(1, "Note"), (2, "Later")] {
                assert_eq!(
                    html.matches(&format!(r#"id="_footnoteref_{id}""#)).count(),
                    1,
                    "{mode}: {source}\n{html}"
                );
                assert!(
                    html.contains(&format!(">{id}</a>. {text}")),
                    "{mode}: {source}\n{html}"
                );
            }
            assert_eq!(
                html.matches(r#"id="_footnotedef_"#).count(),
                2,
                "{mode}: {source}\n{html}"
            );
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_distinguishes_literal_and_completed_references() -> Result<(), Box<dyn Error>>
{
    for mode in ["asciidoctor", "draft"] {
        for profile in ["a,q", "a,m", "q,a", "m,a"] {
            let source = format!(
                ":raw: Press <Enter> & wait\n:word: A&copy\n:full: A&copy;\n\
                 :value: pass:{profile}[{{raw}}]\n:short: pass:{profile}[{{word}}]\n\
                 :entity: pass:{profile}[{{full}}]\n:end: ;\n= Doc\nJane\n:revremark: {{value}}\n\n\
                 :raw: Changed\n:word: Later\n\nNote: {{revremark}}.\n\n\
                 {{short}} and {{short}}; / {{entity}} / {{short}}{{end}}\n\n\
                 [subs=attributes]\n{{short}} and {{short}}; / {{entity}} / {{short}}{{end}}"
            );
            let html = embedded_html(&source, mode, None)?;
            for expected in [
                "Note: Press &lt;Enter&gt; &amp; wait.",
                "A&amp;copy and A&copy; / A&copy; / A&copy;",
                "A&amp;copy and A&amp;copy; / A&amp;copy; / A&amp;copy;",
            ] {
                assert!(
                    html.contains(expected),
                    "{mode} {profile}: {expected} in {html}"
                );
            }
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_completes_references_after_emphasis() -> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for profile in ["a,q", "q,a", "a,q,m"] {
            let source = format!(
                ":word: &copy\n:part: pass:{profile}[_x_ {{word}}]\n:empty:\n:end: ;\n\
                 = Doc\nJane\n:revremark: {{part}}\n\n:word: Changed\n\n\
                 {{part}}; and {{revremark}}{{empty}}{{end}}\n\n\
                 {{revremark}}/path\n\n[subs=attributes]\n{{part}}; and {{revremark}};"
            );
            let html = embedded_html(&source, mode, None)?;
            for expected in [
                "<em>x</em> &copy; and <em>x</em> &copy;",
                "<em>x</em> &amp;copy/path",
                "<em>x</em> &amp;copy; and <em>x</em> &amp;copy;",
            ] {
                assert!(
                    html.contains(expected),
                    "{mode} {profile}: {expected} in {html}"
                );
            }
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_path_punctuation_and_mailbox_underscores() -> Result<(), Box<dyn Error>>
{
    let source = ":file: pass:m[_my guide_]\n:name: pass:q[x: jane_doe]\n:plus: pass:q[a+b guide]\n\
                  :at: pass:m[a/b@site.org guide]\n:empty:\n= Doc\nJane\nv1, D: docs/{file}\n\n\
                  See https://example.org/{revremark}[Read].\n\n\
                  See https://example.org/{name}{empty}@site.org.\n\n\
                  See https://example.org/{plus} and https://example.org/{at}.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for path in ["docs/_my", "x", "a+b", "a/b@site.org"] {
            let url = format!("https://example.org/{path}");
            assert!(
                html.contains(&format!(r#"href="{url}" class="bare">{url}</a>"#)),
                "{mode}: {html}"
            );
        }
        assert!(html.contains(" guide_[Read]."), "{mode}: {html}");
        assert!(
            html.contains(r#"</a>: <a href="mailto:jane_doe@site.org""#),
            "{mode}: {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_uses_the_mode_for_split_character_references() -> Result<(), Box<dyn Error>> {
    let source = ":head: &na\n:ampersand: &\n:escaped: \\&co\n\
                  :first: pass:a,q[_x_ {head}-me;]\n:second: pass:a,q[_x_ {head}]\n\
                  :number: pass:a,q[_x_ {ampersand}]\n:literal: pass:a,q[_x_ {escaped}]\n\
                  = Doc\nJane\n:revremark: {second}\n\n\
                  {first} / {second}-me; / {revremark}·me;\n\n\
                  {number}#169; / {literal}py; / {revremark}._x_;\n\n\
                  [subs=attributes]\n{first} / {revremark}-me;";
    for (mode, amp) in [("asciidoctor", "&amp;"), ("draft", "&")] {
        let html = embedded_html(source, mode, None)?;
        let name = format!("<em>x</em> {amp}na");
        assert!(
            html.contains(&format!("{name}-me; / {name}-me; / {name}·me;")),
            "{mode}: {html}"
        );
        assert!(
            html.contains(
                "<em>x</em> &#169; / <em>x</em> &amp;copy; / <em>x</em> &amp;na.<em>x</em>;"
            ),
            "{mode}: {html}"
        );
        assert!(
            html.contains("<em>x</em> &amp;na-me; / <em>x</em> &amp;na-me;"),
            "{mode}: {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_separate_path_and_label_values() -> Result<(), Box<dyn Error>> {
    let source = ":stem-name: pass:q[notes]\n:label: pass:q[_Details_]\n\
                  :ref: {stem-name}.html[See {label},role=more]\n\
                  :path: {label}.html[Read]\n:note: pass:m[footnote:[Note]]\n\
                  = Doc\nJane\n:revremark: {ref}\n\n:label: Changed\n\n\
                  See link:{revremark} and https://docs.org/{ref}.\n\n\
                  See link:{path} and https://docs.org/{note}.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            r#"href="notes.html" class="more">See <em>Details</em></a>"#,
            r#"href="https://docs.org/notes.html" class="more">See <em>Details</em></a>"#,
            "See link:<em>Details</em>.html[Read]",
            r#"<sup class="footnote">"#,
        ] {
            assert!(html.contains(expected), "{mode}: {expected} in {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_the_escaping_order_across_reference_parts() -> Result<(), Box<dyn Error>>
{
    for mode in ["asciidoctor", "draft"] {
        for (profile, split, complete) in [
            ("a,c,q", "&amp;", "&amp;"),
            ("a,c,m", "&amp;", "&amp;"),
            ("a,q", "&", "&"),
            ("c,a,q", "&", "&"),
            ("a,c,r", "&", "&"),
            ("a,r,c,q", "&amp;", "&"),
        ] {
            let line = "{part}py; / {full} / {alias}py; / {revremark}py; / {digits}9;";
            let source = format!(
                ":word: &co\n:number: &#16\n:part: pass:{profile}[{{word}}]\n\
                 :full: pass:{profile}[{{word}}py;]\n:digits: pass:{profile}[{{number}}]\n\
                 :alias: {{part}}\n= Doc\nJane\n:revremark: {{part}}\n\n:word: changed\n\n\
                 {line}\n\n[subs=attributes]\n{line}"
            );
            let html = embedded_html(&source, mode, None)?;
            for extra in ["", "amp;"] {
                let name = format!("{split}{extra}copy;");
                let expected = format!(
                    "<p>{name} / {complete}{extra}copy; / {name} / {name} / {split}{extra}#169;</p>"
                );
                assert!(
                    html.contains(&expected),
                    "{mode} {profile}: {expected} in {html}"
                );
            }
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_escapes_restored_references_in_the_paragraph() -> Result<(), Box<dyn Error>> {
    let source = ":note: pass:normal[{amp}lt; hi]\n= Doc\nJane\n2026: {note}\n\n\
                  [subs=\"attributes,specialchars\"]\nEscaped {note} and {revremark}\n\n\
                  [subs=\"attributes,specialchars,replacements\"]\nRestored {note} and {revremark}";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert!(
            html.contains("Escaped &amp;lt; hi and &amp;lt; hi"),
            "{mode}: {html}"
        );
        assert!(
            html.contains("Restored &lt; hi and &lt; hi"),
            "{mode}: {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_distinguishes_a_label_end_from_a_line_end() -> Result<(), Box<dyn Error>> {
    let source = ":ref: pass:normal[guide.html[See +]]\n:bare: pass:q[notes.html[]]\n\
                  :role: pass:q[docs.html[role=blue]]\n:escaped: pass:q[file.html[Guide\\]]]\n\
                  :brackets: pass:q[link.html[See [part\\]]]\n= Doc\nJane\nv2, 2026: {ref}\n\n\
                  See link:{revremark} and https://docs.org/{ref}.\n\n\
                  See xref:{bare} and xref:{role}.\n\n\
                  See link:{escaped} and link:{brackets}.\n\n\
                  [subs=attributes]\nSee link:{ref}.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            r#"href="guide.html">See +</a>"#,
            r#"href="https://docs.org/guide.html">See +</a>"#,
            r#"href="notes.html">notes.html</a>"#,
            r#"href="docs.html" class="blue">docs.html</a>"#,
            r#"href="file.html">Guide]</a>"#,
            r#"href="link.html">See [part]</a>"#,
            "See link:guide.html[See +].",
        ] {
            assert!(html.contains(expected), "{mode}: {expected} in {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_checks_the_mailbox_prefix_at_the_quote_stage() -> Result<(), Box<dyn Error>> {
    let source = ":d: example.org\n:empty:\n:raw: pass:[>]\n= Doc\nJane\n2026: {d}\n\n\
                  See >_jane_@{d}, <_jane_@{revremark}, &_jane_@{d}, &gt;_jane_@{d}, \
                  {empty}_jane_@{d}, and _jane_@{d}.\n\n\
                  [subs=\"attributes,quotes,macros\"]\nSee >_jane_@{d} and {raw}_jane_@{d}.\n\n\
                  [subs=\"attributes,specialchars,quotes,replacements,macros\"]\n\
                  See {amp}_jane_@{d}, {lt}_jane_@{d}, {gt}_jane_@{d}.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        // Draft expands {empty} before quotes. In Asciidoctor mode the
        // closing brace still separates the space from the underscore.
        let links = if mode == "draft" { 7 } else { 8 };
        assert_eq!(
            html.matches(r#"href="mailto:_jane_@example.org""#).count(),
            links,
            "{mode}: {html}"
        );
        assert_eq!(
            html.matches("<em>jane</em>@example.org").count(),
            11 - links,
            "{mode}: {html}"
        );
        for prefix in ["&gt;", "&lt;", "&amp;"] {
            assert!(
                html.contains(&format!(r#"{prefix}<a href="mailto:_jane_@example.org""#)),
                "{mode}: {html}"
            );
        }
        assert!(
            html.contains("See ><em>jane</em>@example.org and ><em>jane</em>@example.org."),
            "{mode}: {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_distinguishes_raw_and_escaped_mailbox_prefixes() -> Result<(), Box<dyn Error>>
{
    let source = ":d: example.org\n:raw: pass:[&]\n:lt-raw: pass:[<]\n\
                  :escaped: pass:c[&]\n:lt-escaped: pass:c[<]\n= Doc\nJane\n2026: {d}\n\n\
                  [subs=\"attributes,quotes,macros\"]\n\
                  Raw {raw}_jane_@{d} and {lt-raw}_jane_@{revremark}.\n\n\
                  [subs=\"attributes,quotes,macros\"]\n\
                  Escaped {escaped}_jane_@{d} and {lt-escaped}_jane_@{revremark}.\n\n\
                  [subs=\"attributes,specialchars,quotes,replacements,macros\"]\n\
                  Late {raw}_jane_@{d} and {lt-raw}_jane_@{revremark}.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert!(
            html.contains("Raw &<em>jane</em>@example.org and <<em>jane</em>@example.org."),
            "{mode}: {html}"
        );
        for prefix in ["&amp;", "&lt;"] {
            let link = format!(r#"{prefix}<a href="mailto:_jane_@example.org""#);
            assert_eq!(html.matches(&link).count(), 2, "{mode}: {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_retains_literal_braces_in_labeled_paths() -> Result<(), Box<dyn Error>> {
    let source = ":attribute-missing: warn\n:file: guide.html\n:ref: pass:q[{file}[Read]]\n\
                  :literal: pass:q[{gone}[Read]]\n= Doc\nJane\n:revremark: {ref}\n\n\
                  :file: other.html\n\nSee link:{ref}, link:{revremark}, and https://docs.org/{ref}.\n\n\
                  See link:{literal} and image:{literal}.\n\n[subs=attributes]\nSee link:{ref}.";
    for mode in ["asciidoctor", "draft"] {
        let output = run_acdc(
            &[
                "convert",
                "--stdin",
                "-e",
                "-o",
                "-",
                "--compatibility-mode",
                mode,
            ],
            Some(source),
        )?;
        assert!(
            output.status.success() && output.stderr.is_empty(),
            "{mode}: {}",
            output_text(&output.stderr)
        );
        let html = output_text(&output.stdout);
        assert_eq!(
            html.matches(r#"href="{file}">Read</a>"#).count(),
            2,
            "{mode}: {html}"
        );
        for expected in [
            r#"href="https://docs.org/{file}">Read</a>"#,
            r#"href="{gone}">Read</a>"#,
            r#"src="{gone}" alt="Read""#,
            "See link:{file}[Read].",
        ] {
            assert!(html.contains(expected), "{mode}: {expected} in {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_unescapes_brackets_only_in_the_label() -> Result<(), Box<dyn Error>> {
    let source = ":ref: pass:q[guide.html[_Read_\\]]]\n:label: [See \\] here]\n\
                  :alias: pass:q,a[{label}]\n:pair: pass:q[docs.html[See [_one_\\][_two_\\]]]\n\
                  = Doc\nJane\n:revremark: {ref}\n\n\
                  See link:{ref}, xref:{ref}, and https://docs.org/{revremark}.\n\n\
                  See link:guide.html{alias} and link:{pair}.\n\n[subs=attributes]\nSee link:{ref}.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert_eq!(
            html.matches(r#"href="guide.html"><em>Read</em>]</a>"#)
                .count(),
            2,
            "{mode}: {html}"
        );
        for expected in [
            r#"href="https://docs.org/guide.html"><em>Read</em>]</a>"#,
            r#"href="guide.html">See ] here</a>"#,
            r#"href="docs.html">See [<em>one</em>][<em>two</em>]</a>"#,
            r"See link:guide.html[<em>Read</em>\]].",
        ] {
            assert!(html.contains(expected), "{mode}: {expected} in {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn nested_profile_break_consumes_only_an_ordinary_newline() -> Result<(), Box<dyn Error>> {
    let source = ":word: test\n:v: pass:p,a[{word} +]\n:q: pass:q[x +]\n\
                  :b: prefix {v}\n:c: prefix {v}.\n:late: prefix {q}\n\n\
                  See {c} now.\n\nSee {b}\nTail.\n\n\
                  [subs=\"post_replacements,attributes\"]\nSee {b}\nNext.\n\n\
                  [subs=\"post_replacements,attributes\"]\nSee {late}\nEnd.\n\n\
                  [subs=\"post_replacements,attributes\"]\nSee {late}\n\n\
                  [%hardbreaks]\nSee {b}\nHard.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            "See prefix test<br>\n. now.",
            "See prefix test<br>\nTail.",
            "See prefix test<br>\nNext.",
            "See prefix x +\nEnd.",
            "See prefix x +</p>",
            "See prefix test<br>\n<br>\nHard.",
        ] {
            assert!(html.contains(expected), "{mode}: {expected} in {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_a_break_supplied_by_a_label() -> Result<(), Box<dyn Error>> {
    let source = ":simple: pass:p[Go +]\n:marked: pass:p[Go! +]\n:full: pass:normal[guide.html[Go +]]\n\
                  = Doc\nJane\n:revremark: {simple}\n\nSee link:guide.html[{simple}], link:guide.html[{marked}].\n\n\
                  See xref:docs.adoc[{revremark}] and https://docs.org/[{simple}].\n\n\
                  See link:{full} and https://docs.org/{simple} later.\n\n\
                  [subs=attributes]\n{simple} {marked}.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            "href=\"guide.html\">Go<br>\n</a>",
            "href=\"guide.html\">Go!<br>\n</a>",
            "href=\"docs.html\">Go<br>\n</a>",
            "href=\"https://docs.org/\">Go<br>\n</a>",
            r#"href="guide.html">Go +</a>"#,
            "href=\"https://docs.org/Go\" class=\"bare\">https://docs.org/Go</a><br>\n later.",
            "<p>Go<br>\n Go!<br>\n.</p>",
        ] {
            assert!(html.contains(expected), "{mode}: {expected} in {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_completes_character_references_at_each_step() -> Result<(), Box<dyn Error>> {
    let source = ":word: &amp;copy;\n:ref: pass:a,r[{word}]\n:alias: {ref}\n\
                  :head: &amp;co\n:split: pass:a,r[{head}]\n:inner: pass:a,r[x{head}py;]\n\
                  = Doc\nJane\nv2, 2026: {ref}\n\nSee {ref} / {alias} / {revremark}.\n\n\
                  See {split}py; and {inner}.\n\n[subs=attributes]\nRaw {ref} / {alias} / {revremark}.\n\n\
                  [subs=\"attributes,replacements\"]\nAgain {ref} / {alias} / {revremark}.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            "See &copy; / &copy; / &copy;.",
            "See &copy; and x&copy;.",
            "Raw &amp;copy; / &amp;copy; / &amp;copy;.",
            "Again &copy; / &copy; / &copy;.",
        ] {
            assert!(html.contains(expected), "{mode}: {expected} in {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_links_with_an_empty_label_or_recipient() -> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for value in ["pass:q[]", "pass:a,q[{empty}]", "pass:q,a[{empty}]"] {
            let source = format!(
                ":empty:\n:label: {value}\n:copy: {{label}}\n:query: ?subject=test\n\
                 = Doc\nJane\n:revremark: {{label}}\n\n[[overview]]\n== Overview\n\n\
                 See <<overview,{{label}}>>, <<overview,{{copy}}>> and <<overview,{{revremark}}>>.\n\n\
                 Send mailto:{{label}}[Share,Read this,Dear reader] and mailto:{{copy}}{{query}}[Mail].\n\n\
                 Send mailto:{{revremark}}[Message] or mailto:jane@{{label}}site.org[Jane].\n\n\
                 [subs=attributes]\nSee <<overview,{{label}}>> and mailto:{{label}}[Mail]."
            );
            let html = embedded_html(&source, mode, None)?;
            assert_eq!(
                html.matches("href=\"#overview\">Overview</a>").count(),
                3,
                "{mode}: {source}\n{html}"
            );
            for expected in [
                r#"href="mailto:?subject=Read%20this&amp;body=Dear%20reader">Share</a>"#,
                r#"href="mailto:?subject=test">Mail</a>"#,
                r#"href="mailto:">Message</a>"#,
                r#"href="mailto:jane@site.org">Jane</a>"#,
                "See <<overview,>> and mailto:[Mail].",
            ] {
                assert!(
                    html.contains(expected),
                    "{mode}: {expected} in {source}\n{html}"
                );
            }
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_roles_and_ids_after_macros() -> Result<(), Box<dyn Error>> {
    let source = ":experimental:\n:p: pass:q[name]\n:e: pass:q[]\n= Doc\nJane\n:revremark: {p}\n\n\
                  See anchor:{p}[#key]__Email__. Go <<key>>.\n\
                  See \\anchor:{p}[.blue]**Bold**.\n\
                  See footnote:{p}[.red]**Bold** and \\footnote:{p}[.red]**Bold**.\n\
                  See kbd:{e}[.k]__Key__ and btn:{e}[.b]**Button**.\n\
                  See indexterm:{e}[.i]##Mark## and indexterm2:{e}[.ii]__Term__.\n\
                  See menu:{revremark}[.blue]**Menu**.\n\
                  See \\https://ex.org/{revremark}[#url]__Text__. Go <<url>>.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            "anchor:name<em id=\"key\">Email</em>. Go <a href=\"#key\">",
            "\\anchor:name<strong class=\"blue\">Bold</strong>",
            "footnote:name<strong class=\"red\">Bold</strong> and \\footnote:name<strong class=\"red\">Bold</strong>",
            "kbd:<em class=\"k\">Key</em> and btn:<strong class=\"b\">Button</strong>",
            "indexterm:<span class=\"i\">Mark</span> and indexterm2:<em class=\"ii\">Term</em>",
            "menu:name<strong class=\"blue\">Menu</strong>",
            "https://ex.org/name<em id=\"url\">Text</em>. Go <a href=\"#url\">",
        ] {
            assert!(html.contains(expected), "{mode}: {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_uses_the_original_boundary_before_an_inline_role()
-> Result<(), Box<dyn Error>> {
    let source = ":p: pass:q[name]\n= Doc\nJane\n2026: {p}\n\n\
                  See link:{p}/[Read]*x* and link:{revremark}[Read]*x*.\n\
                  See https://ex.org/{p}[.red]**Bold**.\n\n\
                  [subs=\"attributes,quotes,macros\"]\n\
                  See link:{revremark}[Read]*x* and link:{p}/[Read]*x*.\n\n\
                  [subs=\"attributes,macros,quotes\"]\n\
                  See link:{p}/[Read]*x* and \\https://ex.org/{p}[.red]**Bold**.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            "link:name/<strong class=\"Read\">x</strong> and <a href=\"name\">Read</a><strong>x</strong>",
            "https://ex.org/name</a><strong class=\"red\">Bold</strong>",
            "<a href=\"name\">Read</a><strong>x</strong> and link:name/<strong class=\"Read\">x</strong>",
            "<a href=\"name/\">Read</a><strong>x</strong> and https://ex.org/name<strong class=\"red\">Bold</strong>",
        ] {
            assert!(html.contains(expected), "{mode}: {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_cannot_create_a_formula_or_passthrough() -> Result<(), Box<dyn Error>> {
    let source = ":e: pass:q[]\n= Doc\nJane\n:revremark: {e}\n\n\
                  See stem:{e}[x] and st{e}em:[x] and latexmath:{revremark}[x].\n\
                  See asciimath:{e}[x] and p{e}ass:[x] and pass:{e}[x].\n\
                  See stem:[x] and pass:[x].";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            "stem:[x] and stem:[x] and latexmath:[x]",
            "asciimath:[x] and pass:[x] and pass:[x]",
            "\\$x\\$ and x.",
        ] {
            assert!(html.contains(expected), "{mode}: {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_email_boundaries_after_an_empty_value() -> Result<(), Box<dyn Error>> {
    let source = ":experimental:\n:e: pass:q[]\n= Doc\nJane\n:revremark: {e}\n\n\
                  See files/jane{e}@example.org and jane@example{e}.org_name.\n\
                  See kbd:[X]jane@example{e}.org and link:x[x]jane{revremark}@example.org.\n\
                  See jane@example{e}.123 and jane@example{revremark}.co-uk.\n\
                  See José.Silva{e}@example.org and jane{revremark}@example.org.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            "files/jane@example.org and jane@example.org_name",
            "</kbd>jane@example.org and <a href=\"x\">x</a>jane@example.org",
            "jane@example.123 and jane@example.co-uk",
            "José.Silva@example.org and <a href=\"mailto:jane@example.org\"",
        ] {
            assert!(html.contains(expected), "{mode}: {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_escaped_addresses_and_unclosed_urls_plain() -> Result<(), Box<dyn Error>>
{
    let source = ":host: pass:q[example.org]\n:u: pass:q[https://example.org]\n= Doc\nJane\n2026: {host}\n\n\
                  See \\jane@{host} and C:\\Users\\jane@{revremark}.\n\
                  See \\<{u}/guide>. See <{u}/guide\n\n\
                  See <{u}/guide>. See jane@{host}.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            "See jane@example.org and C:\\Usersjane@example.org.",
            "&lt;https://example.org/guide&gt;. See &lt;https://example.org/guide</p>",
            "<a href=\"https://example.org/guide\"",
            "<a href=\"mailto:jane@example.org\"",
        ] {
            assert!(html.contains(expected), "{mode}: {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn adjacent_italics_preserve_the_highlight_id_and_reference() -> Result<(), Box<dyn Error>> {
    let source = "See _A_[#key]#now# and <<key>>.\n\n\
                  See __B__[.red]#now# and __C__[.hot]_now_.\n\n\
                  See _D_[.red]*now* and _E_[.red]_now_.\n\n\
                  See word_[.red]#now# and \\_X_[.red]#now#.\n\n\
                  [subs=\"quotes\"]\nSee _F_[.blue]#now#.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            r##"<em>A</em><span id="key">now</span> and <a href="#key">[key]</a>"##,
            r#"<em>B</em><span class="red">now</span> and <em>C</em><em class="hot">now</em>"#,
            "<em>D</em>[.red]<strong>now</strong> and <em>E</em>[.red]<em>now</em>",
            "word_[.red]<mark>now</mark> and _X_[.red]<mark>now</mark>",
            r#"<em>F</em><span class="blue">now</span>"#,
        ] {
            assert!(html.contains(expected), "{mode}: {expected} in {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn escaped_mailto_keeps_an_anchor_with_a_late_id_visible() -> Result<(), Box<dyn Error>> {
    let source = ":id: key\n\n[subs=\"macros,attributes\"]\n\
                  See \\mailto:u@example.org[[{id}]] and \\mailto:v@example.org[[name,See {id}]].\n\n\
                  [subs=\"attributes,macros\"]\nSee \\mailto:w@example.org[[{id}]].";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert!(
            html.contains(
                r#"See mailto:u@example.org[[key]] and mailto:v@example.org<a id="name"></a>."#
            ),
            "{mode}: {html}"
        );
        assert!(
            html.contains(r#"See mailto:w@example.org<a id="key"></a>."#),
            "{mode}: {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn escaped_url_ends_before_brackets_owned_by_a_formatted_value() -> Result<(), Box<dyn Error>> {
    let source = ":v: pass:q[doc[.red]__word__]\n:p: pass:q[doc__word__]\n:w: pass:q[_word_]\n\n\
                  See \\https://{v}[Hi \\] <https://ex.org>].\n\n\
                  [subs=\"attributes,macros\"]\nSee \\https://{v}[Hi \\] <https://ex.org>].\n\n\
                  See \\https://{p} and \\https://{w}.\n\n\
                  See \\https://{w}[[place]] and <<place>>.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            r#"See https://doc<em class="red">word</em>[Hi \] <a href="https://ex.org" class="bare">https://ex.org</a>]."#,
            r#"See https://doc<em class="red">word</em>[Hi \] <https://ex.org>]."#,
            r"See https://doc<em>word</em> and \https://<em>word</em>.",
            r##"See https://<em>word</em><a id="place"></a> and <a href="#place">[place]</a>."##,
        ] {
            assert!(html.contains(expected), "{mode}: {expected} in {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn nested_icons_leave_incomplete_links_as_text() -> Result<(), Box<dyn Error>> {
    let source = r":name: pass:q[docs]

See link:page[icon:flag[Label\]] now.

See https://docs.org[icon:flag[Label\]] now.

See mailto:u@example.org[icon:flag[Label\]] now.

See anchor:{name}[icon:flag[Label\]] now.

See anchor:{name}[image:pic[Go] now.

See anchor:{name}[link:page[Go] now.

See anchor:{name}[link:page[Go\\]] now.

See anchor:{name}[mailto:u@example.org[Go] now.

See anchor:{name}[https://docs.org[Go] now.

See anchor:{name}[\icon:flag[Go] now.

See link:{name}[a icon:flag[Label\]] more] now.

See link:page[See [part\]] now.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        let icon = r#"<span class="icon">[flag]</span>"#;
        for prefix in [
            "link:page",
            r#"<a href="https://docs.org" class="bare">https://docs.org</a>"#,
            "mailto:u@example.org",
            "anchor:docs",
        ] {
            assert!(
                html.contains(&format!("See {prefix}[{icon} now.")),
                "{mode}: {html}"
            );
        }
        for child in [
            r#"<span class="image"><img src="pic" alt="Go"></span>"#,
            r#"<a href="page">Go</a>"#,
            r#"<a href="page">Go\]</a>"#,
            r#"<a href="mailto:u@example.org">Go</a>"#,
            r#"<a href="https://docs.org">Go</a>"#,
        ] {
            assert!(
                html.contains(&format!("See anchor:docs[{child} now.")),
                "{mode}: {html}"
            );
        }
        assert!(
            html.contains(r#"See <a id="docs"></a> now."#),
            "{mode}: {html}"
        );
        assert!(
            html.contains(&format!(r#"<a href="docs">a {icon} more</a> now."#)),
            "{mode}: {html}"
        );
        assert!(
            html.contains(r#"<a href="page">See [part]</a> now."#),
            "{mode}: {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_labels_preserve_the_outer_macro_escape() -> Result<(), Box<dyn Error>> {
    let input = "[[key]]\nTarget.\n\n\
                 See \\image:logo[*image:icon[Alt]*] and \\icon:bell[__icon:x[]__].\n\n\
                 See \\link:doc[*link:p[Go]*] and \\image:logo[*link:p[Go]*].\n\n\
                 [subs=\"macros\"]\nSee \\image:logo[<<key,Read>>].\n\n\
                 [subs=\"specialchars,macros\"]\nSee \\image:logo[<<key,Read>>].\n\n\
                 [subs=\"macros,specialchars\"]\nSee \\link:doc[<<key,Read>>].";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(input, mode, None)?;
        for expected in [
            "See image:logo[<strong>image:icon[Alt]</strong>] and icon:bell[<em>icon:x[]</em>].",
            r#"See link:doc[<strong>link:p[Go]</strong>] and image:logo[<strong><a href="p">Go</a></strong>]."#,
            "See image:logo[<<key,Read>>].",
            r##"See image:logo[<a href="#key">Read</a>]."##,
            "See link:doc[&lt;&lt;key,Read&gt;&gt;].",
        ] {
            assert!(html.contains(expected), "{mode}: {expected} in {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn rejected_media_urls_leave_complete_paths_and_labels_intact() -> Result<(), Box<dyn Error>> {
    let source = ":site: pass:q[https://docs.org/logo.png]\n:t: pass:q[foo [Bad]]\n\
                  :raw: pass:q[http:////]\n:partial: pass:q[https:]\n\
                  :person: pass:q[https://Jane]\n:host: pass:q[Doe@docs.org/user.png]\n\
                  :gap: pass:q[logo ]\n\n\
                  See \\image:{site} and \\image:{site} and {t}[Label].\n\n\
                  See image:{site} wide.png[Hi].\n\n\
                  See image:{partial}//docs.org/a b.png[Photo].\n\n\
                  See image:{person} {host}[Photo].\n\n\
                  See image:{raw} @host/path[Photo].\n\n\
                  See image: and image:{gap}photo.jpg[One].";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            r"See \image:https://docs.org/logo.png and \image:https://docs.org/logo.png and foo [Bad][Label].",
            r#"src="https://docs.org/logo.png%20wide.png" alt="Hi""#,
            r#"src="https://docs.org/a%20b.png" alt="Photo""#,
            r#"src="https://Jane%20Doe@docs.org/user.png" alt="Photo""#,
            r#"src="http:////%20@host/path" alt="Photo""#,
            r#"See image: and <span class="image"><img src="logo%20photo.jpg" alt="One"></span>."#,
        ] {
            assert!(html.contains(expected), "{mode}: {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn empty_formatted_value_keeps_the_media_escape_after_a_space() -> Result<(), Box<dyn Error>> {
    let source = ":gap: pass:q[]\n:alias: {gap}\n:tail: pass:q[flag ]\n\n\
                  See \\icon:flag {gap}[Hi] and \\image:flag {gap}{alias}[Hi].\n\n\
                  See \\icon:flag{gap}[Hi] and \\image:flag {gap}file[Hi].\n\n\
                  See \\image:{tail}{gap}[Hi].\n\n\
                  [subs=\"macros,attributes\"]\n\
                  See \\icon:flag {gap}[Hi] and \\image:flag {gap}[Hi].";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            r"See \icon:flag [Hi] and \image:flag [Hi].",
            "See icon:flag[Hi] and image:flag file[Hi].",
            r"See \image:flag [Hi].",
            "See icon:flag [Hi] and image:flag [Hi].",
        ] {
            assert!(html.contains(expected), "{mode}: {expected} in {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn escaped_target_at_paragraph_start_keeps_the_following_anchor() -> Result<(), Box<dyn Error>> {
    let source = ":v: pass:q[*bold*]\n\n\
                  \\icon:{v}[[ref,Name]] and <<ref>>.\n\n\
                  \\image:{v}[[second,Picture]] and <<second>>.\n\n\
                  \\mailto:{v}[[third,Mail]] and <<third>>.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for (kind, id, label) in [
            ("icon", "ref", "Name"),
            ("image", "second", "Picture"),
            ("mailto", "third", "Mail"),
        ] {
            let expected = format!(
                r##"<p>{kind}:<strong>bold</strong><a id="{id}"></a> and <a href="#{id}">{label}</a>.</p>"##
            );
            assert!(html.contains(&expected), "{mode}: {expected} in {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_a_final_reference_in_an_escaped_url() -> Result<(), Box<dyn Error>> {
    let source = ":p: pass:q[name]\n= Doc\nJane\n2026: {p}\n\n\
                  See \\https://x.org/{revremark}&copy;\n\n\
                  See \\https://x.org/{p}&copy;. See \\https://x.org/{p}&more.\n\n\
                  See \\https://x.org/{revremark}&#169; and \\https://x.org/{p}&a=1.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            "https://x.org/name&copy;</p>",
            "https://x.org/name&copy;. See https://x.org/name&amp;more.",
            "https://x.org/name&#169; and https://x.org/name&amp;a=1.",
        ] {
            assert!(html.contains(expected), "{mode}: {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_text_after_an_escaped_macro_safe() -> Result<(), Box<dyn Error>> {
    let source = ":name: pass:q[name]\n= Doc\nJane\n2026: {name}\n\n\
                  See \\link:doc[{name}<Enter>] and \\link:doc[{name}&copy].\n\
                  See \\image:x[{revremark}<Read>] and \\xref:doc[{revremark}&more].\n\
                  See \\~x{name}&copy~ and \\((x{revremark}<Next>)).\n\
                  See \\link:doc[é{name}<Next> {revremark} & more].";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            "link:doc[name&lt;Enter&gt;] and link:doc[name&amp;copy]",
            "image:x[name&lt;Read&gt;] and xref:doc[name&amp;more]",
            "~xname&amp;copy~ and ((xname&lt;Next&gt;))",
            "link:doc[éname&lt;Next&gt; name &amp; more]",
        ] {
            assert!(html.contains(expected), "{mode}: {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_needs_a_space_after_a_ui_macro_for_email() -> Result<(), Box<dyn Error>> {
    let source = ":experimental:\n:u: pass:q[jane]\n:d: pass:q[org]\n= Doc\nJane\n2026: {u}\n\n\
                  See kbd:[X]{u}@example.org and kbd:[X] {revremark}@example.org.\n\
                  See btn:[Help]{revremark}@example.org and btn:[Help] {u}@example.org.\n\
                  See menu:File[Exit]jane@example.{d} and menu:File[Exit] jane@example.{d}.\n\
                  See kbd:[X]https://{u}.org and footnote:[Note]{u}@example.org.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for end in ["</kbd>", "</b>", "</span>"] {
            assert!(
                html.contains(&format!("{end}jane@example.org")),
                "{mode}: {html}"
            );
            assert!(
                html.contains(&format!("{end} <a href=\"mailto:jane@example.org\"")),
                "{mode}: {html}"
            );
        }
        assert!(
            html.contains("</kbd><a href=\"https://jane.org\""),
            "{mode}: {html}"
        );
        assert!(
            html.contains("</sup><a href=\"mailto:jane@example.org\""),
            "{mode}: {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_quote_attributes_after_an_empty_recipient() -> Result<(), Box<dyn Error>>
{
    let source = ":recipient:\n:empty: pass:q[]\n= Doc\nJane\n:revremark: {empty}\n\n\
                  See mailto:[#key]__Email__. Go <<key>>.\n\
                  See mailto:{recipient}[.red]**Bold** and mailto:{empty}[.blue]##Mark##.\n\
                  See mailto:{revremark}[Share] and mailto:[Share]*Word*.\n\n\
                  [subs=\"macros,quotes\"]\nSee mailto:[.red]**Bold**.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            "mailto:<em id=\"key\">Email</em>. Go <a href=\"#key\">",
            "mailto:<strong class=\"red\">Bold</strong> and mailto:<span class=\"blue\">Mark</span>",
            "<a href=\"mailto:\">Share</a> and <a href=\"mailto:\">Share</a><strong>Word</strong>",
            "<a href=\"mailto:\">.red</a><strong>Bold</strong>",
        ] {
            assert!(html.contains(expected), "{mode}: {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_leaves_the_following_role_or_anchor_on_the_span() -> Result<(), Box<dyn Error>>
{
    let source = ":p: pass:q[name]\n:empty: pass:q[]\n= Doc\nJane\n2026: {p}\n\n\
                  See link:{revremark}/path[.red]**Bold** and \\link:{p}/path[.red]**Bold**.\n\
                  See mailto:{p}@example.org[#mail]__Email__ and <<mail>>.\n\
                  See icon:{p}/path[.red]**Icon** and \\icon:{p}/path[.red]**Icon**.\n\
                  See icon:{empty}{empty}[Read] and \\icon:{empty}{empty}[Read].\n\
                  See image:{empty}[Read] and \\image:{empty}[Read].\n\n\
                  [subs=\"attributes,macros,quotes\"]\nSee link:{p}/path[.red]**Bold**.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            "link:name/path<strong class=\"red\">Bold</strong> and \\link:name/path<strong class=\"red\">Bold</strong>",
            "mailto:name@example.org<em id=\"mail\">Email</em> and <a href=\"#mail\">",
            "icon:name/path<strong class=\"red\">Icon</strong> and \\icon:name/path<strong class=\"red\">Icon</strong>",
            "icon:[Read] and \\icon:[Read]",
            "image:[Read] and \\image:[Read]",
            "<a href=\"name/path\">.red</a><strong>Bold</strong>",
        ] {
            assert!(html.contains(expected), "{mode}: {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_in_an_escaped_target_keeps_its_emphasis() -> Result<(), Box<dyn Error>> {
    let source = ":p: pass:q[_doc_]\n:space: pass:q[my file]\n= Doc\nJane\n:revremark: {p}\n\n\
                  See \\link:{p}[Read] and \\mailto:{revremark}[Mail].\n\
                  See \\image:my folder/{revremark}.png[Album] and \\icon:{p}[Doc].\n\
                  See \\xref:{p}[Read], \\xref:path/{p}[Read], and \\link:{space}[Read].";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            "link:<em>doc</em>[Read] and mailto:<em>doc</em>[Mail]",
            "image:my folder/<em>doc</em>.png[Album] and icon:<em>doc</em>[Doc]",
            "\\xref:<em>doc</em>[Read], xref:path/<em>doc</em>[Read], and \\link:my file[Read]",
        ] {
            assert!(html.contains(expected), "{mode}: {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_checks_the_text_after_an_empty_value() -> Result<(), Box<dyn Error>> {
    let source = ":pair: A&copy;B&noteworthy\n:note: pass:q,a,r[{pair}]\n:empty:\n\
                  = Doc\nJane\n:revremark: {note}\n\n\
                  {note}{empty}/path and {revremark}{empty}/path\n\n\
                  {revremark}; and {revremark}{empty};";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert_eq!(
            html.matches("A&copy;B&amp;noteworthy/path").count(),
            2,
            "{mode}: {html}"
        );
        assert_eq!(
            html.matches("A&copy;B&noteworthy;").count(),
            2,
            "{mode}: {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_uses_a_nested_plus_at_a_line_boundary() -> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for profile in ["q,a", "m,a", "a,q"] {
            let source = format!(
                ":part: Go\n:label: pass:{profile}[{{part}} +]\n:alias: {{label}}\n\
                 = Doc\nJane\nv1, D: {{label}}\n\n:part: changed\n\n\
                 Here {{revremark}}\nthere.\n\nHere {{alias}}\nthere.\n\nHere {{revremark}} now.\n\n\
                 [subs=attributes]\nHere {{revremark}}\nthere."
            );
            let html = embedded_html(&source, mode, None)?;
            assert_eq!(
                html.matches("<p>Here Go<br>\nthere.</p>").count(),
                2,
                "{mode}: {html}"
            );
            assert!(html.contains("<p>Here Go + now.</p>"), "{mode}: {html}");
            assert!(html.contains("<p>Here Go +\nthere.</p>"), "{mode}: {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_the_id_and_following_role() -> Result<(), Box<dyn Error>> {
    let source = ":key: pass:q[foo+bar]\n:alias: {key}\n:part: pass:q[one#two]\n:space: pass:q[two words]\n\
                  = T\nJane Doe\n:revremark: {alias}\n\n\
                  [#{key}.red]#Read# and [.blue#pre{revremark}.red]#Review#\n\n\
                  [#{space}.red]#Words# and [#pre{part}.red]#Hash#";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert!(
            html.contains(r#"<span id="foo+bar" class="red">Read</span>"#),
            "{mode}: {html}"
        );
        assert!(
            html.contains(r#"<span id="two words" class="red">Words</span>"#),
            "{mode}: {html}"
        );
        assert!(
            html.contains(r#"<span id="preone#two" class="red">Hash</span>"#),
            "{mode}: {html}"
        );
        assert!(
            html.contains(r#"<span id="prefoo+bar" class="blue red">Review</span>"#),
            "{mode}: {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_literal_quotes_inside_an_xref() -> Result<(), Box<dyn Error>> {
    let source = ":part: pass:q['draft']\n= T\nJane\nv1, D: {part}\n\n\
                  See xref:dir/{part}.adoc[Guide] and xref:dir/{revremark}.adoc[Revision].\n\n\
                  See <<item-{part},Open>> and <<item-{revremark},Read>>.\n\n\
                  See xref:{revremark}[Title].";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            r#"href="dir/'draft'.html">Guide</a>"#,
            r#"href="dir/'draft'.html">Revision</a>"#,
            r##"href="#item-'draft'">Open</a>"##,
            r##"href="#item-'draft'">Read</a>"##,
            "See xref:'draft'[Title].",
        ] {
            assert!(html.contains(expected), "{mode}: {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn punctuation_before_a_label_remains_in_an_escaped_url() -> Result<(), Box<dyn Error>> {
    let source = ":code: pass:q[*here*]\n\n\
                  [subs=\"attributes,macros,quotes\"]\n\
                  See \\https://{code}**now**[.r]__new__.\n\n\
                  [subs=\"attributes,quotes,macros\"]\n\
                  See \\https://{code}**now**[.r]__new__.\n\n\
                  [subs=\"attributes,macros\"]\n\
                  See \\https://{code}.[Go] and \\https://{code}.[Open";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        let marked = "https://<strong>here</strong><strong>now</strong><em class=\"r\">new</em>.";
        assert!(html.contains(&format!("See {marked}")), "{mode}: {html}");
        assert!(html.contains(&format!("See \\{marked}")), "{mode}: {html}");
        assert!(
            html.contains(
                "See https://<strong>here</strong>.[Go] and \\https://<strong>here</strong>.[Open"
            ),
            "{mode}: {html}"
        );
        assert!(!html.contains("<a "), "{mode}: {html}");
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn dotted_names_respect_the_first_complete_domain_and_substitution_order()
-> Result<(), Box<dyn Error>> {
    let source = ":user: pass:q[Q]\n:host: pass:q[docs.org]\n:empty:\n\n\
                  See {user}@docs.org_jane.doe@example.org.\n\n\
                  See path/jane@{host}_jane.doe@{host}.\n\n\
                  See {user}@abc..test@{host}.\n\n\
                  See {user}@docs.org_test@domain.org_second@next.org.\n\n\
                  [subs=\"macros,attributes\"]\nSee Q@x.io{empty}_test@example.org.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for text in [
            ">Q@docs.org_jane.doe</a>@example.org.",
            "See path/jane@docs.org_jane.doe@docs.org.",
            ">Q@abc..test</a>@docs.org.",
            r#"See Q@docs.org_test@<a href="mailto:domain.org_second@next.org""#,
            r#">Q@x.io</a><a href="mailto:_test@example.org""#,
        ] {
            assert!(html.contains(text), "{mode}: {text} in {html}");
        }
        assert_eq!(html.matches("mailto:").count(), 5, "{mode}: {html}");
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn email_in_an_unfinished_named_url_preserves_the_first_valid_recipient()
-> Result<(), Box<dyn Error>> {
    let source = ":host: pass:q[docs.org]\n\n\
                  See link:https://{host}/~name@ex.org__now__[.blue]__new__.\n\n\
                  See link:https://{host}/-name@ex.org.\n\n\
                  See link:https://{host}/~user@host.org@ex.org.\n\n\
                  See link:https://{host}/user@host.org@ex.org.\n\n\
                  See link:https://{host}/~name@abc_test@ex.org.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for text in [
            r#">name@ex.org</a><em>now</em><em class="blue">new</em>."#,
            r#"See link:https://docs.org/-<a href="mailto:name@ex.org""#,
            ">user@host.org</a>@ex.org.",
            "See link:https://docs.org/user@host.org@ex.org.",
            r#"See link:https://docs.org/~name@<a href="mailto:abc_test@ex.org""#,
        ] {
            assert!(html.contains(text), "{mode}: {text} in {html}");
        }
        assert_eq!(html.matches("mailto:").count(), 4, "{mode}: {html}");
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn ellipsis_between_addresses_depends_on_substitution_order() -> Result<(), Box<dyn Error>> {
    let source = ":dots: ...\n\n\
                  See sam@example.org...jane@work.\n\n\
                  See sam@example.org{dots}jane@example.org.\n\n\
                  [subs=\"attributes,macros\"]\nSee sam@example.org...jane@example.org.\n\n\
                  [subs=\"replacements,attributes,macros\"]\nSee sam@example.org{dots}jane@example.org.\n\n\
                  See sam@example.org..jane@example.org.";
    let neighbors = ":dots: ...\n:gap: pass:q[]\n\n\
                     See \\sam@example.org{dots}jane@ex.org.\n\n\
                     See sam@local...{gap}jane@ex.org.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert!(
            html.contains("sam@example.org</a>&#8230;&#8203;jane@work."),
            "{mode}: {html}"
        );
        assert!(
            html.contains(r#"sam@example.org</a>&#8230;&#8203;<a href="mailto:jane@example.org""#),
            "{mode}: {html}"
        );
        assert_eq!(
            html.matches(r#"href="mailto:sam@example.org...jane""#)
                .count(),
            2,
            "{mode}: {html}"
        );
        assert!(
            html.contains(r#"href="mailto:sam@example.org..jane""#),
            "{mode}: {html}"
        );
        assert_eq!(html.matches("<a ").count(), 6, "{mode}: {html}");
        let adjacent = embedded_html(neighbors, mode, None)?;
        assert!(
            adjacent.contains("See sam@example.org&#8230;&#8203;<a "),
            "{mode}: {adjacent}"
        );
        assert!(
            adjacent.contains("See sam@local&#8230;&#8203;<a "),
            "{mode}: {adjacent}"
        );
        assert_eq!(
            adjacent.matches(r#"href="mailto:jane@ex.org""#).count(),
            2,
            "{mode}: {adjacent}"
        );
        assert_eq!(adjacent.matches("<a ").count(), 2, "{mode}: {adjacent}");
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn leading_underscores_in_a_url_need_a_closing_marker_for_emphasis() -> Result<(), Box<dyn Error>> {
    let source = ":host: pass:q[docs.org]\n\n\
                  See link:https://{host}/__user@ex.org.\n\n\
                  See link:https://{host}#__user@ex.org.\n\n\
                  See link:https://{host}/name@x.io__now__@ex.org.\n\n\
                  See link:https://{host}/__user__@ex.org.\n\n\
                  See link:https://{host}/__user@ex.org[Email].\n\n\
                  [subs=\"attributes,macros,quotes\"]\nSee link:https://{host}/u__x__@ex.org.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for text in [
            "See link:https://docs.org/__user@ex.org.",
            r#"See link:https://docs.org#<a href="mailto:__user@ex.org""#,
            "See link:https://docs.org/name@x.io<em>now</em>@ex.org.",
            "See link:https://docs.org/u<em>x</em>@ex.org.",
            "See link:https://docs.org/<em>user</em>@ex.org.",
            r#"See <a href="https://docs.org/__user@ex.org">Email</a>."#,
        ] {
            assert!(html.contains(text), "{mode}: {text} in {html}");
        }
        assert_eq!(html.matches("<a ").count(), 2, "{mode}: {html}");
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn empty_xref_label_uses_the_anchor_text_after_a_macro_name() -> Result<(), Box<dyn Error>> {
    let source = ":experimental:\n:empty:\n\
                  [[system:,System]]\n== System\n\n\
                  See xref:system:[].\n\n\
                  See \\xref:stem:[].\n\n\
                  See xref:kbd:[Read].\n\n\
                  See xref:system:[Read].\n\n\
                  [subs=\"macros,attributes\"]\nSee xref:btn:[{empty}].";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for text in [
            r##"See <a href="#system:">System</a>."##,
            "See xref:stem:[].",
            "See xref:<kbd>Read</kbd>.",
            r#"See xref:<b class="button"></b>."#,
            r"See xref:sy\$Read\$.",
        ] {
            assert!(html.contains(text), "{mode}: {text} in {html}");
        }
        assert_eq!(html.matches("<a ").count(), 1, "{mode}: {html}");
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn incomplete_macro_names_before_a_label_allow_later_macros() -> Result<(), Box<dyn Error>> {
    let source = ":experimental:\n:plain: docs.org\n:host: pass:q[docs.org]\n\n\
                  See link:https://{host}/system:linux/image:logo[Hi].\n\n\
                  See link:https://{host}/system:linux/icon:info[Read].\n\n\
                  See link:https://{host}/kbd:path/btn:[Ok].\n\n\
                  See link:https://{host}/kbd:path[Read].\n\n\
                  See link:https://{host}/image:logo/kbd:[Go].\n\n\
                  See link:https://{host}/icon:tip/stem:[Y].\n\n\
                  See link:https://{host}/menu:File/kbd:[].\n\n\
                  See link:https://{plain}/pass:normal/dir[Hi].\n\n\
                  See link:https://{plain}/pass:normal/image:logo[Hi].\n\n\
                  See link:https://{plain}/pass:q[Hello].";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for text in [
            r#"See link:https://docs.org/system:linux/<span class="image"><img src="logo" alt="Hi">"#,
            r#"See link:https://docs.org/system:linux/<span class="icon">"#,
            r#"See link:https://docs.org/kbd:path/<b class="button">Ok</b>."#,
            r#"See <a href="https://docs.org/kbd:path">Read</a>."#,
            "See link:https://docs.org/image:logo/<kbd>Go</kbd>.",
            r"See link:https://docs.org/icon:tip/\$Y\$.",
            r#"See link:https://docs.org/<b class="menuref">File/kbd:</b>."#,
            r#"See <a href="https://docs.org/pass:normal/dir">Hi</a>."#,
            r#"See link:https://docs.org/pass:normal/<span class="image"><img src="logo" alt="Hi">"#,
            "See link:https://docs.org/Hello.",
        ] {
            assert!(html.contains(text), "{mode}: {text} in {html}");
        }
        assert_eq!(html.matches("<a ").count(), 2, "{mode}: {html}");
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn escaped_empty_host_label_can_follow_a_path_or_another_span() -> Result<(), Box<dyn Error>> {
    let source = ":host:\n:gap: pass:q[]\n\n\
                  See \\https://{host}**here**/guide[Go].\n\n\
                  See \\https://{host}__now__**here**[Go].\n\n\
                  See \\https://{gap}^2^/guide[Go].\n\n\
                  See \\https://{host}**here**/guide[Go.\n\n\
                  See \\https://{host}**here** /guide[Go].\n\n\
                  See \\https://{host}**here**/image:logo[Hi].";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for text in [
            "See https://<strong>here</strong>/guide[Go].",
            "See https://<em>now</em><strong>here</strong>[Go].",
            "See https://<sup>2</sup>/guide[Go].",
            r"See \https://<strong>here</strong>/guide[Go.",
            r"See \https://<strong>here</strong> /guide[Go].",
            r#"See \https://<strong>here</strong>/<span class="image"><img src="logo" alt="Hi">"#,
        ] {
            assert!(html.contains(text), "{mode}: {text} in {html}");
        }
        assert!(!html.contains("<a "), "{mode}: {html}");
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn unclosed_angle_url_does_not_take_a_nested_closing_bracket() -> Result<(), Box<dyn Error>> {
    let source = ":host: docs.org\n\n\
                  See <https://{host}[Open and link:doc[Next].\n\n\
                  See <https://{host}[Open.\n\n\
                  See <https://{host}[Hi].\n\n\
                  See <https://{host}>.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for text in [
            r#"See &lt;https://docs.org[Open and <a href="doc">Next</a>."#,
            "See &lt;https://docs.org[Open.",
            r#"See &lt;<a href="https://docs.org">Hi</a>."#,
            ">https://docs.org</a>.",
        ] {
            assert!(html.contains(text), "{mode}: {text} in {html}");
        }
        assert_eq!(html.matches("<a ").count(), 3, "{mode}: {html}");
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn expanded_irc_link_uses_the_bracketed_text() -> Result<(), Box<dyn Error>> {
    let source = ":gap: pass:q[]\n:host: chat.example.org\n\n\
                  See irc://{gap}?a[Read] and link:doc[Next].\n\n\
                  See irc://{host}#room[Join].\n\n\
                  See irc://{gap}?a.\n\n\
                  See irc://{gap}? now.\n\n\
                  See \\irc://{gap}?a[Read].\n\n\
                  See <irc://?a now.\n\n\
                  [subs=\"macros,attributes\"]\n\
                  See <irc://{empty}?a now.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for text in [
            r#"See <a href="irc://?a">Read</a> and <a href="doc">Next</a>."#,
            r#"See <a href="irc://chat.example.org#room">Join</a>."#,
            ">irc://?a</a>.",
            "See irc://? now.",
            "See irc://?a[Read].",
        ] {
            assert!(html.contains(text), "{mode}: {text} in {html}");
        }
        assert_eq!(html.matches("irc://?a now.").count(), 2, "{mode}: {html}");
        assert_eq!(html.matches("<a ").count(), 4, "{mode}: {html}");
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn escaped_url_with_an_empty_host_keeps_the_label_in_the_paragraph() -> Result<(), Box<dyn Error>> {
    let source = ":gap: pass:q[]\n:empty:\n\n\
                  See \\https://{gap}?[Read link:doc[Next]] now.\n\n\
                  See \\\\https://{gap}?[Read link:doc[Next]] now.\n\n\
                  See \\https://{gap}?[Read *bold*] now.\n\n\
                  See \\https://{gap}? now.\n\n\
                  See \\https://{empty}.. now.\n\n\
                  See \\https://{gap}?> now.\n\n\
                  See \\https://{gap}...[Read] now.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for text in [
            r#"See https://?[Read <a href="doc">Next</a>] now."#,
            r#"See \\https://?[Read <a href="doc">Next</a>] now."#,
            "See https://?[Read <strong>bold</strong>] now.",
            r"See \https://? now.",
            r"See \https://.. now.",
            "See https://?&gt; now.",
            "See https://&#8230;&#8203;[Read] now.",
        ] {
            assert!(html.contains(text), "{mode}: {text} in {html}");
        }
        assert_eq!(html.matches("<a ").count(), 2, "{mode}: {html}");
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn escaped_url_punctuation_preserves_macro_order_after_a_parenthesis() -> Result<(), Box<dyn Error>>
{
    let source = ":gap: pass:q[]\n:path: pass:q[user]\n\n\
                  See \\https://{gap})image:logo[Read] now.\n\n\
                  See \\https://{gap})link:doc[Next] now.\n\n\
                  See \\https://{gap})/faq now.\n\n\
                  See \\https://{gap})?{path} now.\n\n\
                  See \\https://{gap})_word_[Read] now.\n\n\
                  [subs=\"macros,attributes\"]\n\
                  See \\https://{gap})image:logo[Read] now.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for text in [
            r#"See \https://)<span class="image">"#,
            r#"See https://)<a href="doc">Next</a> now."#,
            "See https://)/faq now.",
            "See https://)?user now.",
            "See https://)<em>word</em>[Read] now.",
            r#"See https://)<span class="image">"#,
        ] {
            assert!(html.contains(text), "{mode}: {text} in {html}");
        }
        assert_eq!(html.matches("<a ").count(), 1, "{mode}: {html}");
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn punctuation_after_escaped_media_is_outside_the_address() -> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for prefix in [r"\image:a[A \] B]", r"\icon:a[A \] B]"] {
            let source = format!(
                "See {prefix}-a@b.co and {prefix}.a@b.co.\n\n\
                 See {prefix}+a@b.co and {prefix}%a@b.co.\n\n\
                 See {prefix}dev+tag@b.co and {prefix}-@b.co."
            );
            let html = embedded_html(&source, mode, None)?;
            for separator in ["-", ".", "+", "%"] {
                let expected = format!("B]{separator}<a href=\"mailto:a@b.co\"");
                assert!(html.contains(&expected), "{mode}: {html}");
            }
            assert!(
                html.contains("href=\"mailto:dev+tag@b.co\""),
                "{mode}: {html}"
            );
            assert_eq!(html.matches("mailto:").count(), 5, "{mode}: {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_the_whole_mailbox() -> Result<(), Box<dyn Error>> {
    let source = ":dash: pass:q[--help]\n:literal: pass:r[_x_]\n:prefix: pass:q[bugs+]\n\
                  :styled: pass:q[_draft_]\n:alias: bugs+{literal}@example.org\n\
                  = Doc\nJane\n:revremark: {dash}\n\n\
                  mailto:bugs+{revremark}@example.org[Report] and {prefix}{dash}@example.org\n\n\
                  bugs+{revremark}@example.org and bugs+{revremark}-team@example.org\n\n\
                  {alias} and {dash}@example.org.\n\n\
                  mailto:{revremark}@example.org[Option] and {revremark}-team@example.org.\n\n\
                  bugs+{styled}@example.org. See {styled}team@example.org.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert_eq!(html.matches("mailto:").count(), 6, "{mode}: {html}");
        assert_eq!(
            html.matches("mailto:bugs+--help@example.org").count(),
            3,
            "{mode}: {html}"
        );
        for expected in [
            r#"href="mailto:bugs+--help@example.org">Report</a>"#,
            r#"href="mailto:bugs+--help-team@example.org""#,
            r#"href="mailto:bugs+_x_@example.org""#,
            "and --help@example.org.",
            r#"href="mailto:--help@example.org">Option</a> and --help-team@example.org."#,
            "bugs+<em>draft</em>@example.org. See <em>draft</em>team@example.org.",
        ] {
            assert!(html.contains(expected), "{mode}: {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_checks_the_edges_of_link_and_image_paths() -> Result<(), Box<dyn Error>> {
    let source = ":key: pass:q[:artwork]\n:space: pass:q[ art]\n:last: pass:q[art ]\n\
                  :middle: pass:q[my art]\n:inner: pass:q[src:art]\n= T\nJane\nv1, D: {key}\n\n\
                  See link:{revremark}.html[Report] / image:{revremark}.png[Pic] and \
                  link:{revremark}-a:b.html[See].\n\n\
                  See image:{space}.png[A] and image:{last}[B] or image:{middle}.png[C] and \
                  link:{inner}.html[D].";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            "See link::artwork.html[Report] / image::artwork.png[Pic] and link::artwork-a:b.html[See].",
            "See image: art.png[A] and image:art [B] or ",
            r#"src="my%20art.png" alt="C""#,
            r#"<a href="src:art.html">D</a>"#,
        ] {
            assert!(html.contains(expected), "{mode}: {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn split_character_reference_uses_plain_name_fragments() -> Result<(), Box<dyn Error>> {
    let source = ":head: pass:q[&na]\n:last: pass:q[-me;X]\n:id: pass:q[_id;Y]\n\
                  :style: pass:q[._x_;]\n:mark: pass:q[&na._x_]\n:end: pass:q[;X]\n\n\
                  [subs=\"attributes,specialchars,replacements\"]\n\
                  See {head}{last}, {head}{id}, {head}{style}, {mark}{end}.";
    for (mode, amp) in [("asciidoctor", "&amp;"), ("draft", "&")] {
        let html = embedded_html(source, mode, None)?;
        assert!(
            html.contains(&format!(
                "See {amp}na-me;X, {amp}na_id;Y, &amp;na.<em>x</em>;, &amp;na.<em>x</em>;X."
            )),
            "{mode}: {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_completes_character_references() -> Result<(), Box<dyn Error>> {
    let source = ":v: pass:q[copy]\n:num: pass:q[#169]\n:frag: pass:r[py;]\n:prefix: pass:q[co]\n\
                  = Doc\nJane\nv1, D: {v}\n\n\
                  See &{revremark}; / &{num}; / &co{frag} / &{prefix}{frag}.\n\n\
                  [subs=\"attributes,specialchars,replacements\"]\n\
                  Other &{revremark}; / &{num}; / &co{frag} / &{prefix}{frag}.\n\n\
                  [subs=\"attributes,specialchars\"]\nEscaped &{revremark};.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            "See &copy; / &#169; / &copy; / &copy;.",
            "Other &copy; / &#169; / &copy; / &copy;.",
            "Escaped &amp;copy;.",
        ] {
            assert!(html.contains(expected), "{mode}: {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_can_close_an_angle_bracket_url() -> Result<(), Box<dyn Error>> {
    let source = ":tail: pass:normal[docs>]\n:raw: pass:q[docs>]\n= Doc\nJane\n:revremark: {tail}\n\n\
                  See <https://example.org/{revremark}.\n\n\
                  See https://example.org/{revremark}[Read].\n\n\
                  [subs=\"attributes,specialchars,macros\"]\nEnd <https://example.org/{raw}.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            r#"See <a href="https://example.org/docs" class="bare">https://example.org/docs</a>."#,
            r#"href="https://example.org/docs&gt;">Read</a>"#,
            r#"End <a href="https://example.org/docs" class="bare">https://example.org/docs</a>."#,
        ] {
            assert!(html.contains(expected), "{mode}: {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_url_and_xref_punctuation() -> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for (value, target) in [
            ("doc.adoc#intro", "doc.html#intro"),
            ("_id", "#_id"),
            ("C++", "#C++"),
            ("a~b", "#a~b"),
            ("name)", "#name)"),
        ] {
            let source = format!(
                ":v: pass:q[{value}]\n= Doc\nJane Doe\nv1, D: https://example.org/{{v}} \
                 xref:{{v}}[See] <<{{v}},See>>\n\nSee {{revremark}}."
            );
            let html = embedded_html(&source, mode, None)?;
            let path = value.trim_end_matches(')');
            assert!(
                html.contains(&format!("https://example.org/{path}</a>")),
                "{mode}: {html}"
            );
            assert_eq!(
                html.matches(&format!(r#"href="{target}">See</a>"#)).count(),
                2,
                "{mode}: {html}"
            );
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_recognizes_partial_urls_and_mailboxes() -> Result<(), Box<dyn Error>> {
    let source = ":user: pass:q[@jane]\n:domain: pass:q[@example.org]\n\
                  :local: pass:q[jane@]\n:incomplete: pass:q[jane@example]\n\
                  :scheme: pass:q[https://]\n:separator: pass:q[://]\n\
                  :query: pass:q[search?q=doc&]\n= Doc\nJane Doe\n\
                  v1, D: https://example.org/{user} jane{domain} {local}example.org \
                  {incomplete}.org {scheme}example.org/one https{separator}example.org/two \
                  https://example.org/{query}page=1\n\nSee {revremark}.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert_eq!(
            html.matches(r#"href="mailto:jane@example.org""#).count(),
            3,
            "{mode}: {html}"
        );
        for path in ["@jane", "one", "two", "search?q=doc&amp;page=1"] {
            assert!(
                html.contains(&format!(r#"href="https://example.org/{path}""#)),
                "{mode}: {html}"
            );
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_complete_mail_profiles_inside_spans() -> Result<(), Box<dyn Error>> {
    let source = ":mail: pass:q[jane@example.org]\n:linked: pass:m[jane@example.org]\n\
                  :alias: {mail}\n= T\nJane Doe\n:revremark: {alias}\n\n\
                  See _Contact {mail}_ or #Contact {revremark}# or __Contact {alias}__.\n\n\
                  See _Contact {linked}_ or #Contact {linked}#.\n\n\
                  See {revremark}.uk and dev+{revremark} and {mail}?Help.\n\n\
                  See https://example.org/{mail}#note.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert_eq!(
            html.matches("<em>Contact jane@example.org</em>").count(),
            2,
            "{mode}: {html}"
        );
        for expected in [
            "<mark>Contact jane@example.org</mark>",
            r#"<em>Contact <a href="mailto:jane@example.org""#,
            r#"<mark>Contact <a href="mailto:jane@example.org""#,
            r#"href="mailto:jane@example.org.uk""#,
            r#"href="mailto:dev+jane@example.org""#,
            "and jane@example.org?Help.",
            r#"href="https://example.org/jane@example.org#note""#,
        ] {
            assert!(html.contains(expected), "{mode}: {html}");
        }
        assert_eq!(html.matches("mailto:").count(), 4, "{mode}: {html}");
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_distinguishes_address_prefixes_from_url_parameters()
-> Result<(), Box<dyn Error>> {
    let source = ":mail: pass:q[jane@example.org]\n:alias: {mail}\n\
                  :params: contact={mail} / id#{mail} / name@{mail}\n\
                  :site: https://example.org/?q={mail}\n= T\nJane Doe\n:revremark: {alias}\n\n\
                  See contact={mail} / id#{alias} / name@{revremark}.\n\n\
                  See {params}.\n\n\
                  See https://example.org/?q={revremark} and {site}.\n\n\
                  See mailto:{revremark}[Label].";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert_eq!(
            html.matches(
                "See contact=jane@example.org / id#jane@example.org / name@jane@example.org."
            )
            .count(),
            2,
            "{mode}: {html}"
        );
        assert_eq!(
            html.matches(r#"href="https://example.org/?q=jane@example.org""#)
                .count(),
            2,
            "{mode}: {html}"
        );
        assert_eq!(html.matches("mailto:").count(), 1, "{mode}: {html}");
        assert!(
            html.contains(r#"href="mailto:jane@example.org">Label</a>"#),
            "{mode}: {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_preserves_raw_email_boundaries() -> Result<(), Box<dyn Error>> {
    let source = ":name: pass:q[jane]\n:open: pass:[<a href=\"contact.html\">]\n\
                  :close: pass:[</a>]\n:address: {name}@example.org\n:bare: {gt}{address}\n\
                  = Doc\nJane Doe\nv1, D: {open}{address}{close}\n\n\
                  See {open}{name}@example.org{close}.\n\nSee {revremark}.\n\n\
                  See {gt}{name}@example.org.\n\nSee {bare}.\n\n\
                  See >{name}@example.org.\n\n\
                  [subs=\"attributes,specialchars,macros\"]\nSee {gt}{name}@example.org.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            r#"See <a href="contact.html">jane@example.org</a>."#,
            "See >jane@example.org.",
            r#"See &gt;<a href="mailto:jane@example.org""#,
        ] {
            assert_eq!(html.matches(expected).count(), 2, "{mode}: {html}");
        }
        assert_eq!(html.matches("mailto:").count(), 2, "{mode}: {html}");
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_ends_a_url_before_a_complete_address() -> Result<(), Box<dyn Error>> {
    let source = ":host: pass:q[example.org]\n:mail: pass:q[jane@example.org]\n\
                  :angle: <https://example.org/>{mail}\n= T\nJane Doe\n\
                  v1, D: https://{host}[Read]{mail} <https://{host}/>{mail}\n\n\
                  See https://example.org[Read]{mail} {angle}.\n\n\
                  See https://{host}[Read]{mail} <https://example.org/>{mail}.\n\n\
                  See {revremark}.\n\nSee https://{host}/?q={mail}.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            "Read</a>jane@example.org",
            "https://example.org/</a>jane@example.org",
        ] {
            assert_eq!(html.matches(expected).count(), 3, "{mode}: {html}");
        }
        assert!(
            html.contains(r#"href="https://example.org/?q=jane@example.org""#),
            "{mode}: {html}"
        );
        assert!(!html.contains("mailto:"), "{mode}: {html}");
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_separates_adjacent_links_from_an_address() -> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for prefix in [
            "https://example.org[Read]",
            "<https://example.org/>",
            "link:guide.html[Read]",
            "mailto:team@example.org[Read]",
            "image:guide.svg[Read]",
            "icon:book[]",
        ] {
            let source = format!(
                ":name: pass:q[jane]\n:address: {{name}}@example.org\n\
                 = Doc\nJane Doe\nv1, D: {prefix}{{address}}\n\n\
                 See {prefix}{{name}}@example.org.\n\nSee {{revremark}}.\n\n\
                 See {prefix} {{address}}."
            );
            let html = embedded_html(&source, mode, None)?;
            assert_eq!(
                html.matches("jane@example.org.").count(),
                2,
                "{mode}: {html}"
            );
            assert_eq!(
                html.matches(r#" <a href="mailto:jane@example.org""#)
                    .count(),
                1,
                "{mode}: {html}"
            );
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_leaves_the_domain_suffix_in_the_address() -> Result<(), Box<dyn Error>> {
    let source = ":name: pass:q[jane]\n:prefix: pass:[>]\n:country: .uk\n\
                  :address: {gt}{name}@example.co\n= Doc\nJane Doe\n\
                  v1, D: {prefix}{name}@example.co\n\n\
                  [subs=\"attributes,specialchars,macros\"]\n\
                  See {address}.uk and {revremark}{country}.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert_eq!(
            html.matches(r#"&gt;<a href="mailto:jane@example.co.uk""#)
                .count(),
            2,
            "{mode}: {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_joins_a_domain_across_references() -> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for country in ["uk", "pass:q[uk]", "pass:normal[uk]"] {
            let source = format!(
                ":name: pass:q[jane]\n:country: {country}\n:region: pass:q[co]\n\
                 :mail: {{name}}@example.co\n:contact: Contact {{mail}}\n\
                 :suffix: pass:q[.uk, _today_]\n:complete: pass:q[jane@example.co]\n\
                 = Doc\nJane Doe\nv1, D: {{mail}}\n\n\
                 See {{mail}}.{{country}} and {{revremark}}.{{country}}.\n\n\
                 See {{name}}@example.{{region}}.{{country}} and {{name}}@example.co{{suffix}}.\n\n\
                 See https://example.net[Read]{{contact}}.{{country}}.\n\n\
                 See {{complete}}.{{country}} and {{complete}}."
            );
            let html = embedded_html(&source, mode, None)?;
            assert_eq!(html.matches("mailto:").count(), 6, "{mode}: {html}");
            assert_eq!(
                html.matches(r#"href="mailto:jane@example.co.uk""#).count(),
                6,
                "{mode}: {html}"
            );
            assert!(html.contains("</a>, <em>today</em>."), "{mode}: {html}");
            assert!(html.contains("and jane@example.co.</p>"), "{mode}: {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_skips_empty_parts_of_a_domain() -> Result<(), Box<dyn Error>> {
    let source = ":name: pass:q[jane]\n:region:\n:country: pass:q[uk]\n\
                  :dot: pass:q[.]\n:blank: pass:q[]\n:complete: pass:q[jane@example.co]\n\
                  = Doc\nJane Doe\nv1, D: {name}@example.co\n\n\
                  See {revremark}.{region}uk and {revremark}.{empty}{region}{country}.\n\n\
                  See {complete}{blank}.{country} and {complete}{dot}{region}uk.\n\n\
                  See {revremark}.{missing}{country} and {name}@example.co.{missing}{country}.\n\n\
                  See {complete}.{region} Next.";
    for mode in ["asciidoctor", "draft"] {
        for setting in ["attribute-missing=drop", "missing="] {
            let html = embedded_html(source, mode, Some(setting))?;
            assert_eq!(html.matches("mailto:").count(), 6, "{mode}: {html}");
            assert_eq!(
                html.matches(r#"href="mailto:jane@example.co.uk""#).count(),
                6,
                "{mode}: {html}"
            );
            assert!(
                html.contains("See jane@example.co. Next."),
                "{mode}: {html}"
            );
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_does_not_link_a_domain_prefix() -> Result<(), Box<dyn Error>> {
    let source = ":name: pass:q[jane]\n:raw: pass:r[_uk_]\n:word: pass:q[école]\n\
                  :style: pass:q[_today_]\n= Doc\nJane Doe\nv1, D: {name}@example.co\n\n\
                  See {revremark}{word} and {name}@example.coécole.\n\n\
                  See {name}@example.co{raw} and {revremark}.123.\n\n\
                  See {revremark}{style}.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert!(
            html.contains("See jane@example.coécole and jane@example.coécole."),
            "{mode}: {html}"
        );
        assert!(
            html.contains("See jane@example.co_uk_ and jane@example.co.123."),
            "{mode}: {html}"
        );
        assert_eq!(html.matches("mailto:").count(), 1, "{mode}: {html}");
        assert!(
            html.contains("jane@example.co</a><em>today</em>."),
            "{mode}: {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_both_sides_of_an_ampersand_in_the_recipient()
-> Result<(), Box<dyn Error>> {
    let source = ":department: pass:q[D]\n:host: pass:q[example.org]\n:site: pass:normal[https://x/]\n\
                  = T\nJane Doe\nv1, D: {department}\n\n\
                  See R&{department}@example.org and R&{revremark}@{host}.\n\n\
                  See R&D@{host} and &{revremark}@example.org.\n\n\
                  See {site}R&{department}@example.org and {site} R&{department}@example.org.\n\n\
                  See mailto:R&{revremark}@example.org[Office].";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert_eq!(html.matches("mailto:").count(), 6, "{mode}: {html}");
        assert_eq!(
            html.matches(r#"href="mailto:R&amp;D@example.org""#).count(),
            5,
            "{mode}: {html}"
        );
        for expected in [
            r#"&amp;<a href="mailto:D@example.org""#,
            "https://x/</a>R&amp;D@example.org",
            r#"https://x/</a> <a href="mailto:R&amp;D@example.org""#,
            r#"href="mailto:R&amp;D@example.org">Office</a>"#,
        ] {
            assert!(html.contains(expected), "{mode}: {expected} in {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_does_not_link_a_surname_alone() -> Result<(), Box<dyn Error>> {
    let source = ":user: pass:q[José]\n:host: pass:q[example.org]\n= T\nJane Doe\nv1, D: {host}\n\n\
                  See José.Silva@{host} and José-Silva@{revremark}.\n\n\
                  See {user}.Silva@example.org and Jose\u{301}.Silva@{host}.\n\n\
                  See Jose.Silva@{host}.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert_eq!(html.matches("mailto:").count(), 1, "{mode}: {html}");
        for expected in [
            "José.Silva@example.org and José-Silva@example.org.",
            "José.Silva@example.org and Jose\u{301}.Silva@example.org.",
            r#"href="mailto:Jose.Silva@example.org""#,
        ] {
            assert!(html.contains(expected), "{mode}: {expected} in {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_skips_empty_references_inside_a_domain_label() -> Result<(), Box<dyn Error>> {
    let source = ":mail: pass:q[ann@example.co]\n:blank: pass:q[]\n= T\nJane Doe\nv1, D: {mail}\n\n\
                  See {revremark}m and {revremark}{empty}m.\n\n\
                  See {mail}{blank}{empty}m.uk and {mail}{missing}m.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, Some("attribute-missing=drop"))?;
        assert_eq!(html.matches("mailto:").count(), 4, "{mode}: {html}");
        assert_eq!(
            html.matches(r#"href="mailto:ann@example.com""#).count(),
            3,
            "{mode}: {html}"
        );
        assert!(
            html.contains(r#"href="mailto:ann@example.com.uk""#),
            "{mode}: {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_a_filename_after_an_xref_drive_or_scheme() -> Result<(), Box<dyn Error>>
{
    let source = ":file: pass:q[my guide.adoc]\n:drive: pass:q[C]\n= T\nJane Doe\n:revremark: {file}\n\n\
                  See xref:C:/docs/{file}[Drive] and xref:https://example.org/docs/{revremark}[Web].\n\n\
                  See xref:{drive}:/docs/{revremark}[Alias] and xref:https://example.org:8080/a/{file}[Port].";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            r#"href="C:/docs/my guide.html">Drive</a>"#,
            r#"href="https://example.org/docs/my guide.html">Web</a>"#,
            r#"href="C:/docs/my guide.html">Alias</a>"#,
            r#"href="https://example.org:8080/a/my guide.html">Port</a>"#,
        ] {
            assert!(html.contains(expected), "{mode}: {expected} in {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_never_links_the_suffix_after_an_intrinsic() -> Result<(), Box<dyn Error>> {
    let source = ":team: pass:q[D]\n= T\nJane Doe\nv1, D: {team}\n\n\
                  See R{amp}{team}@example.org and R{plus}{revremark}@example.org.\n\n\
                  See {team}{amp}{team}@example.org and {amp}{team}@example.org.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert_eq!(html.matches("mailto:").count(), 1, "{mode}: {html}");
        assert!(
            html.contains("R&D@example.org and R+D@example.org."),
            "{mode}: {html}"
        );
        assert!(
            html.contains(r#"D&D@example.org and &<a href="mailto:D@example.org""#),
            "{mode}: {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_ends_a_url_at_the_first_space_after_a_path() -> Result<(), Box<dyn Error>> {
    let source = ":part: pass:q[route: five]\n:query: pass:q[doc.adoc?x=1 notes]\n\
                  :file: pass:q[my%20file _outside_]\n= T\nJane Doe\nv1, D: {part}\n\n\
                  See https://example.org/{revremark}[Read] and https://example.org/{query}[Link].\n\n\
                  See https://example.org/{file}[Site].";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for (path, tail) in [
            ("route", ": five[Read]"),
            ("doc.adoc?x=1", " notes[Link]"),
            ("my%20file", " <em>outside</em>[Site]"),
        ] {
            let expected = format!(r#"href="https://example.org/{path}""#);
            assert!(html.contains(&expected), "{mode}: {html}");
            assert!(
                html.contains(&format!("{path}</a>{tail}")),
                "{mode}: {html}"
            );
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_extends_the_recipient_only_before_macros() -> Result<(), Box<dyn Error>> {
    let source = ":team: pass:c[blue]\n= T\nJane Doe\nv1, D: {team}\n\n\
                  [subs=\"macros,attributes\"]\nSee {team}-team@example.org and {revremark}-team@example.org.\n\n\
                  See {team}-team@example.org and {revremark}-team@example.org.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert_eq!(
            html.matches(r#"blue-<a href="mailto:team@example.org""#)
                .count(),
            2,
            "{mode}: {html}"
        );
        assert_eq!(
            html.matches(r#"href="mailto:blue-team@example.org""#)
                .count(),
            2,
            "{mode}: {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_finishes_the_url_before_the_next_word() -> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for (profile, value, prefix, word, rest) in [
            ("q", "route: five", "?id=", "route", ": five"),
            ("q", "route: five", "#", "route", ": five"),
            ("q", "route: five", "sub-", "route", ": five"),
            ("q", "ab_1: x y", "_", "ab_1", ": x y"),
            ("q", "jane@site.org notes", "by-", "jane@site.org", " notes"),
            ("normal", "x&y z", "", "x&amp;y", " z"),
            ("normal", "x&y z", "?id=", "x&amp;y", " z"),
        ] {
            let source = format!(
                ":v: pass:{profile}[{value}]\n= Doc\nJane\nv1, D: {{v}}\n\n\
                 See https://x/{prefix}{{revremark}} and https://x/{prefix}{{v}}."
            );
            let html = embedded_html(&source, mode, None)?;
            let expected = format!(
                r#"<a href="https://x/{prefix}{word}" class="bare">https://x/{prefix}{word}</a>{rest}"#
            );
            assert_eq!(
                html.matches(&expected).count(),
                2,
                "{mode}: {source} in {html}"
            );
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_extends_a_quote_only_url() -> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for url in [
            "https://cdn.org",
            "https://bücher.org",
            "https://cdn.org/école",
            "https://cdn.org/a_b_c",
        ] {
            let source = format!(
                ":url: pass:q[{url}]\n:suffix: pass:q[/docs]\n= Doc\nJane\n:revremark: {{url}}\n\n\
                 See {{revremark}}[Read] and {{revremark}}/a and {{revremark}}/jane@example.org[Profile].\n\n\
                 See {{revremark}}{{empty}}{{empty}}[Label] and {{url}}{{suffix}}[Guide].\n\n\
                 See {{revremark}}.\n\n[subs=attributes]\nSee {{revremark}}[Read]."
            );
            let html = embedded_html(&source, mode, None)?;
            for expected in [
                format!(r#"<a href="{url}">Read</a>"#),
                format!(r#"<a href="{url}/a" class="bare">{url}/a</a>"#),
                format!(r#"<a href="{url}/jane@example.org">Profile</a>"#),
                format!(r#"<a href="{url}">Label</a>"#),
                format!(r#"<a href="{url}/docs">Guide</a>"#),
                format!("<p>See {url}.</p>"),
                format!("<p>See {url}[Read].</p>"),
            ] {
                assert!(
                    html.contains(&expected),
                    "{mode}: expected {expected} in {html}"
                );
            }
            assert_eq!(html.matches("<a ").count(), 5, "{mode}: {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_extends_a_url_with_an_adjacent_reference() -> Result<(), Box<dyn Error>> {
    let source = ":url: pass:q[https://cdn.org/start_page?from=]\n:page: welcome\n\
                  :site: pass:q[https://cdn.org]\n:country: pass:q[.uk]\n\
                  = Doc\nJane\nv1, D: {url}\n\n\
                  See {revremark}{page}[Read] and {site}{empty}{country}[Guide].";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert!(
            html.contains(r#"<a href="https://cdn.org/start_page?from=welcome">Read</a>"#),
            "{mode}: {html}"
        );
        assert!(
            html.contains(r#"<a href="https://cdn.org.uk">Guide</a>"#),
            "{mode}: {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_distinguishes_a_fragment_from_closing_markup() -> Result<(), Box<dyn Error>> {
    let source = ":url: pass:q[https://example.org]\n= Doc\nJane\n:revremark: {url}\n\n\
                  See _{revremark}_ and #Contact {url}# and __<{revremark}__.\n\n\
                  [subs=\"attributes,macros,quotes\"]\nSee ##{revremark}##.\n\n\
                  See {url}? Try {revremark}#guide and {url}?id=3.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            "<em>https://example.org</em>",
            "<mark>Contact https://example.org</mark>",
            "<em>&lt;https://example.org</em>",
            "<mark>https://example.org</mark>",
            "See https://example.org? Try",
            r#"href="https://example.org#guide""#,
            r#"href="https://example.org?id=3""#,
        ] {
            assert!(
                html.contains(expected),
                "{mode}: expected {expected} in {html}"
            );
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_a_url_id_separate_from_the_role() -> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for reference in ["{site}", "{revremark}"] {
            let source = format!(
                ":site: pass:q[https://example.org]\n= Doc\nJane\n:revremark: {{site}}\n\n\
                 [#{reference}.red]#Read# and {reference}.uk[Page]."
            );
            let html = embedded_html(&source, mode, None)?;
            assert!(
                html.contains(r#"<span id="https://example.org" class="red">Read</span> and <a href="https://example.org.uk">Page</a>."#),
                "{mode}: {html}"
            );
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_the_profile_outside_a_url() -> Result<(), Box<dyn Error>> {
    let source = ":url: pass:q[https://cdn.org]\n:path: pass:r[https://cdn.org/q--c]\n\
                  = Doc\nJane\n:revremark: {url}\n\n\
                  See {revremark}:8080/a[Read].\n\n\
                  [subs=\"attributes,macros\"]\nSee label:{path}/a and <{revremark}/a>.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert!(
            html.contains(r#"<a href="https://cdn.org:8080/a">Read</a>"#),
            "{mode}: {html}"
        );
        assert!(
            html.contains("See label:https://cdn.org/q&#8212;&#8203;c/a and <https://cdn.org/a>."),
            "{mode}: {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_starts_a_new_recipient_after_an_angle_bracket() -> Result<(), Box<dyn Error>>
{
    let source = ":name: pass:q[janet]\n= Doc\nJane\nv1, D: {name}\n\n\
                  X{amp}<janet@site.org> and X{plus}<{revremark}@site.org>.\n\n\
                  X{amp}{revremark}@site.org and X{plus}janet@site.org.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        let link = r#"&lt;<a href="mailto:janet@site.org">janet@site.org</a>&gt;"#;
        assert_eq!(html.matches(link).count(), 2, "{mode}: {html}");
        assert!(
            html.contains("X&janet@site.org and X+janet@site.org."),
            "{mode}: {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_joins_url_delimiters_and_values_across_references()
-> Result<(), Box<dyn Error>> {
    let source = ":site: pass:q[https://example.org]\n:port: 8080\n:punct: pass:q[:]\n\
                  :query: ?\n:hash: #\n:country: pass:q[uk]\n:blank:\n\
                  :search: pass:q[https://example.org?a=1]\n:path: pass:q[https://example.org/start]\n\
                  = Doc\nJane Doe\n:revremark: {site}\n\n\
                  See {revremark}:{port}/help[Read] and {revremark}{punct}{blank}{port}/help[Guide].\n\n\
                  See {revremark}:{missing}{port}/help[Port] and {revremark}.{country}[Site].\n\n\
                  See {revremark}{query}id=3[Query] and {revremark}{hash}top[Jump].\n\n\
                  See {search}&b=3[Search] and {revremark};ver=1[Version].\n\n\
                  See {path}:guide[Path] and {revremark}?[Read] and {revremark})[End].\n\n\
                  See {revremark}. Try {revremark}: tomorrow.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, Some("attribute-missing=drop"))?;
        for (suffix, label) in [
            (":8080/help", "Read"),
            (":8080/help", "Guide"),
            (":8080/help", "Port"),
            (".uk", "Site"),
            ("?id=3", "Query"),
            ("#top", "Jump"),
            ("?a=1&amp;b=3", "Search"),
            (";ver=1", "Version"),
            ("/start:guide", "Path"),
            ("?", "Read"),
            (")", "End"),
        ] {
            let link = format!(r#"<a href="https://example.org{suffix}">{label}</a>"#);
            assert!(html.contains(&link), "{mode}: expected {link} in {html}");
        }
        assert!(html.contains("See https://example.org. Try https://example.org: tomorrow."));
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_url_wildcards_literal() -> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for path in ["search?q=*", "a*b", "*.png", "files/**/icons"] {
            let url = format!("https://example.org/{path}");
            let source = format!(
                ":url: pass:q[{url}]\n= Doc\nJane Doe\nv1, D: {{url}}\n\n\
                 See {{revremark}}[Read] and {{revremark}}/more[More].\n\n\
                 [subs=attributes]\nSee {{revremark}}[Read]."
            );
            let html = embedded_html(&source, mode, None)?;
            for expected in [
                format!(r#"<a href="{url}">Read</a>"#),
                format!(r#"<a href="{url}/more">More</a>"#),
                format!("<p>See {url}[Read].</p>"),
            ] {
                assert!(
                    html.contains(&expected),
                    "{mode}: expected {expected} in {html}"
                );
            }
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_respects_complete_link_profiles() -> Result<(), Box<dyn Error>> {
    let source = ":plain: pass:q[jane@example.org]\n:linked: pass:m[jane@example.org]\n\
                  :url: pass:q[https://example.org]\n= T\nJane Doe\n\
                  :revremark: {plain} {linked} {url} https://example.org/{plain}\n\nSee {revremark}.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert!(
            html.contains(r#"See jane@example.org <a href="mailto:jane@example.org""#),
            "{mode}: {html}"
        );
        assert!(
            html.contains(
                r#"</a> https://example.org <a href="https://example.org/jane@example.org""#
            ),
            "{mode}: {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_attributes_keep_complete_link_and_image_targets() -> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for target in [
            "guide.svg?view=full",
            "guide+dev.svg",
            "guide%20dev.svg",
            "file.svg#part",
            "docs/v1;test.svg",
            "a&b.svg",
        ] {
            let source = format!(
                ":target: pass:q[{target}]\n:alias: {{target}}\n= Doc\nJane Doe\n:revremark: {{alias}}\n\n\
                 See link:{{target}}[Read]. image:{{target}}[Logo]\n\n\
                 See link:{{alias}}[Read]. image:{{alias}}[Logo]\n\n\
                 See link:{{revremark}}[Read]. image:{{revremark}}[Logo]\n\n\
                 [subs=attributes]\nSee link:{{revremark}}[Read]. image:{{revremark}}[Logo]"
            );
            let html = embedded_html(&source, mode, None)?;
            let escaped = target.replace('&', "&amp;");
            for expected in [
                format!(r#"<a href="{escaped}">Read</a>"#),
                format!(r#"<img src="{escaped}" alt="Logo">"#),
            ] {
                assert_eq!(
                    html.matches(&expected).count(),
                    3,
                    "{mode}: {source} expected {expected} in {html}"
                );
            }
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_attributes_can_supply_a_path_segment() -> Result<(), Box<dyn Error>> {
    let source = ":query: pass:q[?view=full]\n:name: pass:q[lib+test]\n:page: pass:q[guide.svg?lang=en]\n\
                  = Doc\nJane Doe\n:revremark: {page}\n\n\
                  See link:guide.html{query}[Read]. image:guide.svg{query}[Logo].\n\n\
                  See link:{name}.html[Info]. image:{name}.svg[Icon].\n\n\
                  See link:docs/{revremark}[Page]. image:docs/{revremark}[Guide].";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            r#"<a href="guide.html?view=full">Read</a>"#,
            r#"<img src="guide.svg?view=full" alt="Logo">"#,
            r#"<a href="lib+test.html">Info</a>"#,
            r#"<img src="lib+test.svg" alt="Icon">"#,
            r#"<a href="docs/guide.svg?lang=en">Page</a>"#,
            r#"<img src="docs/guide.svg?lang=en" alt="Guide">"#,
        ] {
            assert!(html.contains(expected), "{mode}: {expected} in {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_composed_file_targets() -> Result<(), Box<dyn Error>> {
    let source = ":dir: pass:q[docs/]\n:file: pass:q[lib+test.svg]\n:query: {file}?view=read\n\
                  :pair: {file} {file}\n= Doc\nJane Doe\n:revremark: {query}\n\n\
                  See link:{dir}{revremark}[Read]. image:{dir}{query}[Logo].\n\n\
                  See link:{pair}[Read]. image:{pair}[Pair]. link:file#{pair}[Jump].";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            r#"<a href="docs/lib+test.svg?view=read">Read</a>"#,
            r#"<img src="docs/lib+test.svg?view=read" alt="Logo">"#,
            "link:lib+test.svg lib+test.svg[Read]",
            r#"<img src="lib+test.svg%20lib+test.svg" alt="Pair">"#,
            "link:file#lib+test.svg lib+test.svg[Jump]",
        ] {
            assert!(html.contains(expected), "{mode}: {expected} in {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_observes_the_mailbox_substitution_order() -> Result<(), Box<dyn Error>> {
    let source = ":user: pass:q[jane]\n:host: pass:q[example.org]\n= Doc\nJane Doe\nv1, D: {host}\n\n\
                  [subs=\"macros,quotes,attributes\"]\n\
                  Early jane@{revremark} _{user}@example.org_ dev+{user}@example.org <jane@{host}>.\n\n\
                  [subs=\"quotes,macros,attributes\"]\n\
                  Early jane@{host} dev+{user}@example.org <{user}@example.org>.\n\n\
                  [subs=\"attributes,macros\"]\n\
                  Literal _jane@{host}_ _{user}@example.org_.\n\n\
                  [subs=\"attributes,quotes,macros\"]\n\
                  Late jane@{revremark} dev+{user}@example.org.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert!(html.contains("Early jane@example.org <em>jane@example.org</em> dev+jane@example.org <jane@example.org>."), "{mode}: {html}");
        assert!(
            html.contains("Early jane@example.org dev+jane@example.org <jane@example.org>."),
            "{mode}: {html}"
        );
        assert!(
            html.contains("Literal _jane@example.org_ _jane@example.org_."),
            "{mode}: {html}"
        );
        for recipient in ["jane@example.org", "dev+jane@example.org"] {
            assert_eq!(
                html.matches(&format!(r#"href="mailto:{recipient}""#))
                    .count(),
                1,
                "{mode}: {html}"
            );
        }
        assert_eq!(html.matches("mailto:").count(), 2, "{mode}: {html}");
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_handles_spaces_in_file_targets() -> Result<(), Box<dyn Error>> {
    let source = ":part: pass:q[logo.svg?v=2]\n:page: pass:q[my guide.adoc]\n:alias: {page}\n\
                  = Doc\nJane Doe\n:revremark: {page}\n\n\
                  See image:my {part}[Logo] and image:my photos/{part}[Folder].\n\n\
                  See xref:{page}[Guide] and xref:{alias}[Alias].\n\n\
                  See xref:docs/{revremark}#pg[Title] and link:{revremark}[Read].";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            r#"<img src="my%20logo.svg?v=2" alt="Logo">"#,
            r#"<img src="my%20photos/logo.svg?v=2" alt="Folder">"#,
            r#"<a href="my guide.html">Guide</a>"#,
            r#"<a href="my guide.html">Alias</a>"#,
            r#"<a href="docs/my guide.html#pg">Title</a>"#,
            "link:my guide.adoc[Read]",
        ] {
            assert!(html.contains(expected), "{mode}: {expected} in {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_spaces_in_embedded_file_targets() -> Result<(), Box<dyn Error>> {
    let source = ":part: pass:q[logo.svg?v=2]\n:page: pass:q[my guide.adoc]\n\
                  :alias: xref:{page}[Guide] and image:my {part}[Logo]\n\
                  = Doc\nJane Doe\n:revremark: xref:{page}[Guide] and image:my {part}[Logo]\n\n\
                  See {alias}. See {revremark}.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            r#"<img src="my%20logo.svg?v=2" alt="Logo">"#,
            r#"<a href="my guide.html">Guide</a>"#,
        ] {
            assert_eq!(
                html.matches(expected).count(),
                2,
                "{mode}: {expected} in {html}"
            );
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_preserves_a_trailing_underscore_in_emphasis() -> Result<(), Box<dyn Error>> {
    let source = ":word: pass:q[foo_]\n:alias: {word}\n= Doc\nJane Doe\n:revremark: {word}\n\n\
                  See __{word}__, __{alias}__, __{revremark}__.\n\n\
                  See _{word}_.\n\n[subs=attributes]\nSee __{word}__.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert_eq!(html.matches("<em>foo_</em>").count(), 4, "{mode}: {html}");
        assert!(html.contains("See __foo___."), "{mode}: {html}");
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_never_links_a_mailbox_suffix() -> Result<(), Box<dyn Error>> {
    let source = ":u: pass:q[bücher]\n:name: pass:q[jane]\n:a: {u}@example.org\n\
                  = Doc\nJane Doe\nv1, D: {u}@example.org\n\n\
                  See *{a}* *{revremark}* *{u}@example.org*.\n\n\
                  See to:{name}@example.org or {name}@example.org.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert_eq!(
            html.matches("<strong>bücher@example.org</strong>").count(),
            3,
            "{mode}: {html}"
        );
        assert!(
            html.contains(r#"See to:jane@example.org or <a href="mailto:jane@example.org""#),
            "{mode}: {html}"
        );
        assert_eq!(html.matches("mailto:").count(), 1, "{mode}: {html}");
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_quote_characters_inside_the_value() -> Result<(), Box<dyn Error>> {
    let source = ":lang: pass:q[C#]\n:word: pass:q[user~]\n:plus: pass:q[Na +]\n\
                  = Doc\nJane Doe\n:revremark: {lang}\n\n\
                  See #{lang} sample# and ##{revremark}##.\n\n\
                  See ~{word}x~. See ^{plus}^ and ~{plus}~.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            "<mark>C# sample</mark>",
            "<mark>C#</mark>",
            "<sub>user~x</sub>",
            "<sup>Na +</sup>",
            "<sub>Na +</sub>",
        ] {
            assert!(html.contains(expected), "{mode}: {expected} in {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_distinguishes_a_file_path_from_a_url() -> Result<(), Box<dyn Error>> {
    let source = ":part: pass:q[logo.svg?v=2]\n:mail: pass:q[user@example.org]\n\
                  = Doc\nJane Doe\nv1, D: {mail}\n\n\
                  See image:C:/docs/{part}[Logo] and src/{mail}/file.\n\n\
                  See src/{revremark}/file. https://example.org/{revremark}/.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert!(
            html.contains(r#"<img src="C:/docs/logo.svg?v=2" alt="Logo">"#),
            "{mode}: {html}"
        );
        assert_eq!(
            html.matches("src/user@example.org/file").count(),
            2,
            "{mode}: {html}"
        );
        assert!(
            html.contains(r#"href="https://example.org/user@example.org/""#),
            "{mode}: {html}"
        );
        assert!(!html.contains("mailto:"), "{mode}: {html}");
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_preserves_whole_addresses_after_path_separators() -> Result<(), Box<dyn Error>>
{
    let source = ":name: pass:q[jane.doe]\n:alias: {name}@example.org\n\
                  = Doc\nJane Doe\nv1, D: {alias}\n\n\
                  See src/{name}@example.org/file, src/{alias}/file, src/{revremark}/file.\n\n\
                  See to:{revremark} or {name}@example.org.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert_eq!(
            html.matches("src/jane.doe@example.org/file").count(),
            3,
            "{mode}: {html}"
        );
        assert!(
            html.contains(
                r#"See to:jane.doe@example.org or <a href="mailto:jane.doe@example.org""#
            ),
            "{mode}: {html}"
        );
        assert_eq!(html.matches("mailto:").count(), 1, "{mode}: {html}");
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_separates_a_url_path_from_the_next_word() -> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for profile in ["q", "r", "m"] {
            let source = format!(
                ":value: pass:{profile}[docs/my guide.adoc]\n:ion: pass:{profile}[Na +]\n\
                 = Doc\nJane Doe\nv1, D: {{value}}\n\n\
                 See https://example.org/{{value}}[Read]. https://example.org/{{revremark}}[Read].\n\n\
                 See https://example.org/{{ion}}/ and ^{{ion}}^."
            );
            let html = embedded_html(&source, mode, None)?;
            assert_eq!(
                html.matches("https://example.org/docs/my</a> guide.adoc[Read]")
                    .count(),
                2,
                "{mode}: {source} in {html}"
            );
            assert!(
                html.contains("https://example.org/Na</a> +/ and <sup>Na +</sup>."),
                "{mode}: {source} in {html}"
            );
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_an_inserted_plus_inside_a_span() -> Result<(), Box<dyn Error>> {
    let source = ":v: pass:q[Na +]\n:a: Use {v}\n= Doc\nJane\n:revremark: Use {v}\n\n\
                  See ^{a}^, ~{revremark}x~.\n\n\
                  See _{a}_ or **{revremark}**.\n\n\
                  See ^{v}x^, ~pre{v}~.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            "<sup>Use Na +</sup>, <sub>Use Na +x</sub>",
            "<em>Use Na +</em> or <strong>Use Na +</strong>",
            "<sup>Na +x</sup>, <sub>preNa +</sub>",
        ] {
            assert!(html.contains(expected), "{mode}: {expected} in {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_distinguishes_filenames_from_spans() -> Result<(), Box<dyn Error>> {
    let source = ":name: pass:q[my file (new).adoc]\n:term: pass:q[_my guide_]\n\
                  :path: pass:m[_my guide_]\n:part: pass:q[x_ and y]\n\
                  = Doc\nJane\n:revremark: {term}\n\n\
                  See xref:{name}[Guide].\n\n\
                  See xref:{revremark}[Title] and https://example.org/{term}[Guide].\n\n\
                  See https://example.org/{path}[Read] and https://example.org/{part}/.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            r#"<a href="my file (new).html">Guide</a>"#,
            "xref:<em>my guide</em>[Title]",
            "https://example.org/</a><em>my guide</em>[Guide]",
            "https://example.org/_my</a> guide_[Read]",
            "https://example.org/x_</a> and y/",
        ] {
            assert!(html.contains(expected), "{mode}: {expected} in {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_punctuation_in_the_email_recipient() -> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for name in ["_jane.doe", "jane--", "_+"] {
            let source = format!(
                ":user: pass:q[{name}]\n= Doc\nJane\nv1, D: {{user}}\n\n\
                 See {{user}}@example.org and {{revremark}}@example.org.\n\n\
                 See src/{{revremark}}@example.org/file."
            );
            let html = embedded_html(&source, mode, None)?;
            assert_eq!(html.matches("mailto:").count(), 2, "{mode}: {html}");
            assert_eq!(
                html.matches(&format!("mailto:{name}@example.org")).count(),
                2,
                "{mode}: {html}"
            );
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_leaves_literal_underscores_in_an_invalid_link() -> Result<(), Box<dyn Error>>
{
    for mode in ["asciidoctor", "draft"] {
        for profile in ["m", "r"] {
            let source = format!(
                ":word: pass:{profile}[_my guide_]\n:doc: docs/{{word}}\n\
                 = Doc\nJane\n:revremark: {{doc}}\n\n\
                 See link:{{doc}}[A] or link:my {{revremark}}[B]."
            );
            let html = embedded_html(&source, mode, None)?;
            assert!(
                html.contains("See link:docs/_my guide_[A] or link:my docs/_my guide_[B]."),
                "{mode}: {html}"
            );
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_distinguishes_arrows_from_mailbox_prefixes() -> Result<(), Box<dyn Error>> {
    let source = ":user: jane\n:part: pass:q[jane.doe]\n:address: {part}@example.org\n\
                  = Doc\nJane\nv1, D: {address}\n\n\
                  a@example.org->{user}@example.org\n\n\
                  See Support>{part}@example.org, Support>{revremark}.\n\n\
                  See *here*{part}@example.org, src/{part}@example.org.\n\n\
                  [subs=\"attributes,macros\"]\nSee Support>{part}@example.org.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert!(
            html.contains(r#"a@example.org</a>&#8594;<a href="mailto:jane@example.org""#),
            "{mode}: {html}"
        );
        assert_eq!(
            html.matches(r#"Support&gt;<a href="mailto:jane.doe@example.org""#)
                .count(),
            2,
            "{mode}: {html}"
        );
        let (expected, count) = if mode == "draft" {
            (
                r#"See *here*<a href="mailto:jane.doe@example.org" class="bare">jane.doe@example.org</a>, src/jane.doe@example.org."#,
                5,
            )
        } else {
            (
                "See <strong>here</strong>jane.doe@example.org, src/jane.doe@example.org.",
                4,
            )
        };
        assert!(html.contains(expected), "{mode}: {html}");
        assert_eq!(html.matches("mailto:").count(), count, "{mode}: {html}");
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_preserves_a_measurement_inside_a_span() -> Result<(), Box<dyn Error>> {
    let source = ":rate: pass:q[2 m]\n:unit: {rate}\n= Doc\nJane\n:revremark: {rate}\n\n\
                  ^x={rate}^ and ~x={rate}~.\n\n\
                  v^2/{unit}^, ~a{revremark}b~, ^n:{revremark}^.\n\n\
                  ^x=2 m^ and ~x=2 m~.\n\n\
                  [subs=attributes]\n^x={rate}^ and ~x={revremark}~.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert!(
            html.contains("<sup>x=2 m</sup> and <sub>x=2 m</sub>."),
            "{mode}: {html}"
        );
        assert!(
            html.contains("v<sup>2/2 m</sup>, <sub>a2 mb</sub>, <sup>n:2 m</sup>."),
            "{mode}: {html}"
        );
        assert_eq!(
            html.matches("^x=2 m^ and ~x=2 m~.").count(),
            2,
            "{mode}: {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_the_whole_department_address() -> Result<(), Box<dyn Error>> {
    let source = ":dept: pass:normal[R&D]\n:alias: {dept}\n= Doc\nJane\n:revremark: {dept}\n\n\
                  *{dept}@example.org* and *{revremark}@example.org*.\n\n\
                  Contact {alias}@example.org or {revremark}@example.org.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert_eq!(
            html.matches("<strong>R&amp;D@example.org</strong>").count(),
            2,
            "{mode}: {html}"
        );
        assert_eq!(
            html.matches(r#"href="mailto:R&amp;D@example.org""#).count(),
            2,
            "{mode}: {html}"
        );
        assert_eq!(html.matches("mailto:").count(), 2, "{mode}: {html}");
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_distinguishes_prereleases_from_email_domains() -> Result<(), Box<dyn Error>> {
    for version in ["1.2", "1.2.3-beta", "1.0-rc", "1.2.3rc1", "1.2.3+build"] {
        let source = format!(
            ":v: pass:q[{version}]\n:alias: {{v}}\n:user: pass:q[jane]\n\
            = Doc\nJane\nv1, D: {{v}}\n\n\
            See pkg@{{v}}, <pkg@{{alias}}> and pkg@{{revremark}}.\n\n\
            See <{{user}}@example.org> and {{user}}@example.museum.\n\n\
            See {{user}}@example.xn--p1ai."
        );
        for mode in ["asciidoctor", "draft"] {
            let html = embedded_html(&source, mode, None)?;
            assert!(
                html.contains(&format!(
                    "pkg@{version}, &lt;pkg@{version}&gt; and pkg@{version}."
                )),
                "{mode}: {html}"
            );
            assert!(html.contains("mailto:jane@example.org"), "{mode}: {html}");
            assert!(
                !html.contains(r#"mailto:jane@example.xn""#),
                "{mode}: {html}"
            );
            assert!(
                html.contains("mailto:jane@example.museum"),
                "{mode}: {html}"
            );
            assert_eq!(html.matches("mailto:").count(), 2, "{mode}: {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_unpaired_underscores_in_a_recipient() -> Result<(), Box<dyn Error>> {
    let source = ":user: pass:q[foo_bar]\n= Doc\nJane\nv1, D: {user}\n\n\
                  Use __{revremark}@example.org.\n\nUse a_x_{user}@example.org.\n\n\
                  Use __{revremark}@example.org or a_x_{user}@example.org.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for name in ["__foo_bar", "a_x_foo_bar"] {
            assert!(
                html.contains(&format!("mailto:{name}@example.org")),
                "{mode}: {html}"
            );
        }
        let (expected, count) = if mode == "draft" {
            (
                r#"Use <a href="mailto:__foo_bar@example.org" class="bare">__foo_bar@example.org</a> or <a href="mailto:a_x_foo_bar@example.org" class="bare">a_x_foo_bar@example.org</a>."#,
                4,
            )
        } else {
            (
                "Use <em>_foo_bar@example.org or a_x</em>foo_bar@example.org.",
                2,
            )
        };
        assert!(html.contains(expected), "{mode}: {html}");
        assert_eq!(html.matches("mailto:").count(), count, "{mode}: {html}");
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_checks_italics_inside_a_recipient() -> Result<(), Box<dyn Error>> {
    let source = ":user: pass:q[jane]\n:alias: {user}\n= Doc\nJane\n:revremark: {user}\n\n\
                  See dept__ops__{user}@example.org or a__b__c{alias}@example.org.\n\n\
                  See dept._ops_{revremark}@example.org.\n\n\
                  [subs=\"attributes,macros\"]\nSee dept__ops__{user}@example.org.\n\n\
                  [subs=\"-quotes\"]\nSee dept__ops__{revremark}@example.org and <Enter> & wait.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert!(
            html.contains("dept<em>ops</em>jane@example.org"),
            "{mode}: {html}"
        );
        assert!(
            html.contains("a<em>b</em>cjane@example.org"),
            "{mode}: {html}"
        );
        let (expected, count) = if mode == "draft" {
            (
                r#"See <a href="mailto:dept._ops_jane@example.org" class="bare">dept._ops_jane@example.org</a>."#,
                3,
            )
        } else {
            ("dept.<em>ops</em>jane@example.org", 2)
        };
        assert!(html.contains(expected), "{mode}: {html}");
        assert_eq!(
            html.matches("mailto:dept__ops__jane@example.org").count(),
            2,
            "{mode}: {html}"
        );
        assert!(
            html.contains("and &lt;Enter&gt; &amp; wait."),
            "{mode}: {html}"
        );
        assert_eq!(html.matches("mailto:").count(), count, "{mode}: {html}");
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_the_mailto_recipient_beside_empty_references()
-> Result<(), Box<dyn Error>> {
    let source = ":recipient: pass:q[jane@intranet]\n:alias: {recipient}\n:e:\n:blank: pass:q[]\n\
                  :query: ?subject=test\n:suffix: pass:q[.org]\n= Doc\nJane Doe\n:revremark: {recipient}\n\n\
                  See mailto:{recipient}{e}[Office] or mailto:{empty}{alias}[Help].\n\n\
                  [subs=\"attributes,macros\"]\n\
                  Use mailto:{e}{revremark}{blank}[Support] and mailto:{missing}{recipient}{query}[Query].\n\n\
                  Try mailto:{revremark}{empty}?subject=test[Ask] and mailto:{recipient}{blank}{suffix}[Team].\n\n\
                  Contact {recipient} or {revremark}.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, Some("attribute-missing=drop"))?;
        for (label, suffix) in [
            ("Office", ""),
            ("Help", ""),
            ("Support", ""),
            ("Query", "?subject=test"),
            ("Ask", "?subject=test"),
            ("Team", ".org"),
        ] {
            assert!(
                html.contains(&format!(
                    r#"<a href="mailto:jane@intranet{suffix}">{label}</a>"#
                )),
                "{mode}: {html}"
            );
        }
        assert_eq!(html.matches("mailto:").count(), 6, "{mode}: {html}");
        assert!(
            html.contains("Contact jane@intranet or jane@intranet."),
            "{mode}: {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_distinguishes_mailto_from_a_version() -> Result<(), Box<dyn Error>> {
    let source = ":recipient: pass:q[helpdesk@intranet]\n:version: pass:q[1.2]\n:user: jane\n\
                  :link: mailto:{recipient}[Office]\n= Doc\nJane\n:revremark: {recipient}\n\n\
                  mailto:{recipient}[Support] and mailto:{revremark}[Help].\n\n\
                  See {link} or package@{version}.\n\n\
                  Contact {recipient} or {revremark}.\n\n\
                  Email {user}@example.museum.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for label in ["Support", "Help", "Office"] {
            assert!(
                html.contains(&format!(
                    r#"<a href="mailto:helpdesk@intranet">{label}</a>"#
                )),
                "{mode}: {html}"
            );
        }
        assert!(html.contains("or package@1.2."), "{mode}: {html}");
        assert!(
            html.contains("mailto:jane@example.museum"),
            "{mode}: {html}"
        );
        assert!(
            html.contains("Contact helpdesk@intranet or helpdesk@intranet."),
            "{mode}: {html}"
        );
        assert_eq!(html.matches("mailto:").count(), 4, "{mode}: {html}");
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_mailbox_underscores_when_quotes_are_disabled()
-> Result<(), Box<dyn Error>> {
    let source = ":name: pass:q[foo_bar]\n:user: pass:q[jane.doe]\n\
                  = Doc\nJane\nv1, D: {name}\n\n\
                  See _here_{user}@example.org.\n\n\
                  See __{revremark}__@example.org.\n\n\
                  [subs=\"attributes,macros\"]\n\
                  See __{revremark}__@example.org and _{name}_@example.org.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        let (expected, count) = if mode == "draft" {
            (
                r#"See <a href="mailto:_here_jane.doe@example.org" class="bare">_here_jane.doe@example.org</a>."#,
                3,
            )
        } else {
            ("See <em>here</em>jane.doe@example.org.", 2)
        };
        assert!(html.contains(expected), "{mode}: {html}");
        assert!(
            html.contains("See <em>foo_bar</em>@example.org."),
            "{mode}: {html}"
        );
        for recipient in ["__foo_bar__", "_foo_bar_"] {
            assert!(
                html.contains(&format!("mailto:{recipient}@example.org")),
                "{mode}: {html}"
            );
        }
        assert_eq!(html.matches("mailto:").count(), count, "{mode}: {html}");
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_distinguishes_an_underscore_from_emphasis() -> Result<(), Box<dyn Error>> {
    let source = ":name: pass:q[__id]\n:term: pass:q[_Note_ jane]\n:user: pass:q[jane.doe]\n\
                  = Doc\nJane\nv1, D: {name}\n\n\
                  See {name}@example.org or {revremark}@example.org.\n\n\
                  See _{user}@example.org.\n\nSee gg_{user}@example.org.\n\n\
                  See https://example.org/{term}.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert_eq!(
            html.matches("mailto:__id@example.org").count(),
            2,
            "{mode}: {html}"
        );
        assert!(
            html.contains("mailto:_jane.doe@example.org"),
            "{mode}: {html}"
        );
        assert!(
            html.contains("mailto:gg_jane.doe@example.org"),
            "{mode}: {html}"
        );
        assert!(
            html.contains("https://example.org/</a><em>Note</em> jane."),
            "{mode}: {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_uses_the_mailbox_prefix_at_the_macro_stage() -> Result<(), Box<dyn Error>> {
    let source = ":user: pass:q[jane]\n:alias: {user}@example.org\n:edge: >\n:arrow: pass:q[->]\n\
                  = Doc\nJane\nv1, D: {alias}\n\n\
                  See {arrow}{alias} and {arrow}{revremark}.\n\n\
                  [subs=\"attributes,macros\"]\nSee {edge}{alias} and {edge}{revremark}.\n\n\
                  [subs=\"attributes,specialchars,macros\"]\nSee {arrow}{revremark}.\n\n\
                  [subs=\"attributes,macros,specialchars\"]\nSee {arrow}{revremark}.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert!(
            html.contains("See ->jane@example.org and ->jane@example.org."),
            "{mode}: {html}"
        );
        assert!(
            html.contains("See -&gt;jane@example.org."),
            "{mode}: {html}"
        );
        assert_eq!(
            html.matches(r#"&gt;<a href="mailto:jane@example.org""#)
                .count(),
            3,
            "{mode}: {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_can_supply_the_macro_name() -> Result<(), Box<dyn Error>> {
    let source = ":scheme: pass:q[https]\n:doc: pass:q[doc.]\n:word: pass:q[link]\n\
                  :term: pass:r[guide today]\n= Doc\nJane Doe\nv1, D: {word}\n\n\
                  See {scheme}://example.org[Go] {word}:guide.html[Link] https://example.org/{doc}\n\n\
                  Use {revremark}:guide.html[Read] and https://example.org/{term}.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            r#"<a href="https://example.org">Go</a>"#,
            r#"<a href="guide.html">Link</a>"#,
            r#"<a href="guide.html">Read</a>"#,
            "https://example.org/doc</a>.",
            "https://example.org/guide</a> today.",
        ] {
            assert!(html.contains(expected), "{mode}: {expected} in {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_retains_unicode_in_each_path() -> Result<(), Box<dyn Error>> {
    let source = ":v: pass:q[étude]\n= Doc\nJane Doe\n\
                  :revremark: https://example.org/{v} and https://example.org/{v}/go\n\nSee {revremark}.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for path in ["étude", "étude/go"] {
            assert!(
                html.contains(&format!(r#"href="https://example.org/{path}""#)),
                "{mode}: {html}"
            );
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_resumes_text_after_an_incomplete_link() -> Result<(), Box<dyn Error>> {
    let source = ":address: pass:q[dev@work]\n= Doc\nJane Doe\nv1, D: {address} {address}\n\n\
                  See link:{revremark}.org[Read].";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert!(
            html.contains(r#"See link:dev@work <a href="mailto:dev@work.org""#),
            "{mode}: {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_the_link_after_a_rejected_target() -> Result<(), Box<dyn Error>> {
    let source = ":host: pass:q[bücher]\n= Doc\nJane Doe\nv1, D: https://{host}.org here\n\n\
                  See link:{revremark}[Read]. image:{revremark}[Logo]. link:company.html[Good].";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert!(
            html.contains(r#"See link:https://bücher.org here[Read]. image:https://bücher.org here[Logo]. <a href="company.html">Good</a>."#),
            "{mode}: {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_the_explicit_link_destination() -> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for (remark, label) in [
            ("{user}@example.org", "jane@example.org"),
            (
                "https://{host}.example.org here",
                "https://docs.example.org here",
            ),
        ] {
            let source = format!(
                ":user: pass:q[jane]\n:host: pass:q[docs]\n:alias: {remark}\n\
                 = Doc\nJane Doe\nv1, D: {remark}\n\n\
                 See link:company.html[{{revremark}}]. https://company.org/contact[{{revremark}}].\n\n\
                 See link:company.html[{{alias}}]. https://company.org/contact[{{alias}}].\n\n\
                 See link:company.html[*{{revremark}}*]. https://company.org/contact[_{{revremark}}_]."
            );
            let html = embedded_html(&source, mode, None)?;
            for url in ["company.html", "https://company.org/contact"] {
                assert_eq!(
                    html.matches(&format!(r#"<a href="{url}">{label}</a>"#))
                        .count(),
                    2,
                    "{mode}: {source} in {html}"
                );
            }
            for (url, tag) in [
                ("company.html", "strong"),
                ("https://company.org/contact", "em"),
            ] {
                assert!(
                    html.contains(&format!(r#"<a href="{url}"><{tag}>{label}</{tag}></a>"#)),
                    "{mode}: {html}"
                );
            }
            assert_eq!(html.matches("<a ").count(), 6, "{mode}: {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_distinguishes_quotes_from_address_parts() -> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for address in [
            "{user}@example.org",
            "jane@{host}",
            "{user}@{host}",
            "{user}{domain}",
            "jane{domain}",
            "{mail}",
            "{short}.org",
        ] {
            let source = format!(
                ":user: pass:q[jane]\n:host: pass:q[example.org]\n:domain: pass:q[@example.org]\n\
                 :mail: pass:q[jane@example.org]\n:short: pass:q[jane@example]\n:alias: {address}\n\
                 = Doc\nJane Doe\nv1, D: {address}\n\n\
                 See _{address}_ _{{alias}}_ _{{revremark}}_.\n\n\
                 See #{address}# #{{alias}}# #{{revremark}}#.\n\n\
                 See dev+{{revremark}} mr.{{alias}} {{revremark}}.uk."
            );
            let html = embedded_html(&source, mode, None)?;
            for tag in ["em", "mark"] {
                assert_eq!(
                    html.matches(&format!("<{tag}>jane@example.org</{tag}>"))
                        .count(),
                    3,
                    "{mode}: {source} in {html}"
                );
            }
            for recipient in [
                "dev+jane@example.org",
                "mr.jane@example.org",
                "jane@example.org.uk",
            ] {
                assert!(
                    html.contains(&format!(r#"href="mailto:{recipient}""#)),
                    "{mode}: {recipient} in {html}"
                );
            }
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_recognizes_an_address_from_adjacent_references() -> Result<(), Box<dyn Error>>
{
    let source = ":user: pass:q[jane]\n:domain: pass:q[@example.org]\n:alias: {user}{domain}\n\
                  = Doc\nJane Doe\nv1, D: {user}{domain}\n\n\
                  See {user}{domain}, {alias}, {revremark}.\n\n\
                  See <{revremark}>. _Contact {revremark}_.\n\n\
                  See __{revremark}__ **{alias}** _{user}{domain} here_.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert_eq!(
            html.matches(r#"href="mailto:jane@example.org""#).count(),
            5,
            "{mode}: {html}"
        );
        assert!(
            html.contains("See <em>jane@example.org</em> <strong>jane@example.org</strong> <em>jane@example.org here</em>."),
            "{mode}: {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_distinguishes_quoted_domains_from_mailboxes() -> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for profile in ["q", "r", "m"] {
            let source = format!(
                ":domain: pass:{profile}[@example.org]\n= Doc\nJane Doe\nv1, D: {{domain}}\n\n\
                 See _{{domain}}_ _{{revremark}}_ and jane{{revremark}}."
            );
            let html = embedded_html(&source, mode, None)?;
            assert!(
                html.contains(r#"See <em>@example.org</em> <em>@example.org</em> and <a href="mailto:jane@example.org""#),
                "{mode}: {source} in {html}"
            );
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_quote_markers_out_of_a_mailbox() -> Result<(), Box<dyn Error>> {
    let source = ":mail: pass:q[jane@example.org]\n:name: pass:q[jane]\n:address: {name}@example.org\n\
                  = Doc\nJane Doe\nv1, D: {mail}\n\n\
                  See _{mail}_ #{mail}# *{mail}*.\n\n\
                  See _{address}_ #{address}# *{address}*.\n\n\
                  See _{revremark}_ #{revremark}# *{revremark}*.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for tag in ["em", "mark", "strong"] {
            assert_eq!(
                html.matches(&format!("<{tag}>jane@example.org</{tag}>"))
                    .count(),
                3,
                "{mode}: {html}"
            );
        }
        assert!(!html.contains("mailto:"), "{mode}: {html}");
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_plus_inside_a_field_stays_on_the_same_line() -> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for (value, rendered) in [("x +", "x"), ("_x_ +", "<em>x</em>")] {
            let source = format!(
                ":v: pass:q[{value}]\n:alias: Add {{v}} item\n:period: Add {{v}} y.\n\
                 = Doc\nJane Doe\n:revremark: Add {{v}} item\n\nSee {{period}}\n\n\
                 See {{revremark}}s.\n\nSee {{alias}}s.\n\nSee {{revremark}}.\n\n\
                 See {{revremark}}@example.org."
            );
            let html = embedded_html(&source, mode, None)?;
            assert!(
                html.contains(&format!("See Add {rendered} + y.")),
                "{mode}: {html}"
            );
            assert_eq!(
                html.matches(&format!("See Add {rendered} + items."))
                    .count(),
                2,
                "{mode}: {source} in {html}"
            );
            assert!(
                html.contains(&format!("See Add {rendered} + item.")),
                "{mode}: {html}"
            );
            assert!(
                html.contains(r#"href="mailto:item@example.org""#),
                "{mode}: {html}"
            );
            assert!(!html.contains("<br>"), "{mode}: {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_uses_word_context_at_either_edge() -> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for (value, remark, body, expected) in [
            (
                "Jane'",
                "By {v}",
                "{revremark}s book",
                "By Jane&#8217;s book",
            ),
            ("'s", "{v} book", "Jane{revremark}", "Jane&#8217;s book"),
            (
                "task--",
                "New {v}",
                "{revremark}done",
                "New task&#8212;&#8203;done",
            ),
            (
                "--done",
                "{v} today",
                "task{revremark}",
                "task&#8212;&#8203;done today",
            ),
        ] {
            let source = format!(
                ":v: pass:r[{value}]\n:alias: {remark}\n= T\nJane Doe\n:revremark: {remark}\n\n\
                 See {body}.\n\nSee {}.\n\nSee {}.\n\n[subs=attributes]\nSee {body}.",
                body.replace("{revremark}", "{alias}"),
                body.replace("{revremark}", remark)
            );
            let html = embedded_html(&source, mode, None)?;
            assert_eq!(
                html.matches(&format!("<p>See {expected}.</p>")).count(),
                4,
                "{mode}: {source} in {html}"
            );
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_respects_the_left_edge_of_a_url() -> Result<(), Box<dyn Error>> {
    let source = ":v: pass:q[docs index]\n:alias: https://example.org/{v}\n\
                  = Doc\nJane Doe\nv1, D: https://example.org/{v}\n\n\
                  With {revremark}.\n\nWith ({alias}).\n\n\
                  Without prefix.{revremark}.\n\nWithout prefix{alias}.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert_eq!(
            html.matches(r#"href="https://example.org/docs""#).count(),
            2,
            "{mode}: {html}"
        );
        assert!(
            html.contains("Without prefix.https://example.org/docs index."),
            "{mode}: {html}"
        );
        assert!(
            html.contains("Without prefixhttps://example.org/docs index."),
            "{mode}: {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_checks_the_line_after_an_inserted_plus() -> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for (remark, text) in [
            ("{term} +", "x"),
            ("{em} +", "<em>x</em>"),
            ("Read {plus}", "Read"),
            ("{em} {plus}", "<em>x</em>"),
            ("{space}+", "x"),
            ("{both}", "x"),
        ] {
            let source = format!(
                ":term: pass:q[x]\n:em: pass:q[_x_]\n:plus: pass:q[+]\n:label: Read {{plus}}\n\
                 :space: pass:q[x ]\n:both: pass:q[x +]\n\
                 = T\nJane Doe\n:revremark: {remark}\n\nSee {{revremark}} y.\n\nSee {{label}} y.\n\n\
                 See {{revremark}}\ny.\n\nSee {{revremark}}\n\n\
                 [subs=attributes]\nSee {{revremark}}\ny.\n\n\
                 [subs=\"attributes,post_replacements\"]\nSee {{revremark}}\ny."
            );
            let html = embedded_html(&source, mode, None)?;
            for expected in [
                format!("<p>See {text} + y.</p>"),
                "<p>See Read + y.</p>".to_owned(),
                format!("<p>See {text}<br>\n</p>"),
                format!("<p>See {text} +\ny.</p>"),
            ] {
                assert!(
                    html.contains(&expected),
                    "{mode}: {source} expected {expected} in {html}"
                );
            }
            assert_eq!(
                html.matches(&format!("<p>See {text}<br>\ny.</p>")).count(),
                2,
                "{mode}: {source} in {html}"
            );
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_uses_the_surrounding_text_for_replacements() -> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for (value, rendered, possessive) in [
            ("Note", "Note", "Note&#8217;s"),
            ("_Note_", "<em>Note</em>", "<em>Note</em>'s"),
        ] {
            for (ending, body, expected) in [
                (" --", "See {revremark}.", format!("See {rendered} --.")),
                (
                    " --",
                    "See {revremark} now.",
                    format!("See {rendered}&thinsp;&mdash;&thinsp;now."),
                ),
                (
                    " -",
                    "{revremark}> docs.",
                    format!("{rendered} &#8594; docs."),
                ),
                ("'", "{revremark}s book.", format!("{possessive} book.")),
                (
                    " (C",
                    "{revremark}) 2026.",
                    format!("{rendered} &#169; 2026."),
                ),
                (
                    " (R",
                    "{revremark}) 2026.",
                    format!("{rendered} &#174; 2026."),
                ),
                (
                    " (T",
                    "{revremark}M) 2026.",
                    format!("{rendered} &#8482; 2026."),
                ),
                (
                    " (TM",
                    "{revremark}) 2026.",
                    format!("{rendered} &#8482; 2026."),
                ),
            ] {
                let source = format!(
                    ":v: pass:q[{value}]\n= T\nJane Doe\n:revremark: {{v}}{ending}\n\n{body}"
                );
                let html = embedded_html(&source, mode, None)?;
                assert!(
                    html.contains(&format!("<p>{expected}</p>")),
                    "{mode}: {source} in {html}"
                );
            }
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_substitutions_before_a_word_suffix() -> Result<(), Box<dyn Error>> {
    let source = ":name: pass:q[a__b__]\n:sub: pass:q[x~i~]\n:contact: pass:m[jane@example.org]\n\
                  :ampersand: pass:q[a&b]\n= T\nJane Doe\n:revremark: A{name} A{sub} {ampersand} {contact}\n\n\
                  See {revremark}s.\n\n[subs=attributes]\nSee {revremark}s.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert_eq!(
            html.matches("See Aa<em>b</em> Ax<sub>i</sub> a&b ").count(),
            2,
            "{mode}: {html}"
        );
        assert_eq!(
            html.matches(r#"href="mailto:jane@example.org""#).count(),
            2,
            "{mode}: {html}"
        );
        assert_eq!(
            html.matches("jane@example.org</a>s.").count(),
            2,
            "{mode}: {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_each_ampersand_in_its_own_context() -> Result<(), Box<dyn Error>> {
    let source = ":v: pass:q[a&b]\n= Doc\nJane Doe\nv1, D: {v} https://example.org/{v}\n\n\
                  {revremark}[Read].\n\n[subs=attributes]\n{revremark}[Read].";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert!(
            html.contains(r#"<p>a&b <a href="https://example.org/a&amp;b">Read</a>.</p>"#),
            "{mode}: {html}"
        );
        assert!(
            html.contains("<p>a&b https://example.org/a&b[Read].</p>"),
            "{mode}: {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_separates_a_link_from_adjacent_emphasis() -> Result<(), Box<dyn Error>> {
    let source = ":v: pass:q[guide _or_ jane]\n:alias: https://example.org/{v}@example.org\n\
                  = Doc\nJane Doe\n:revremark: https://example.org/{v}@example.org\n\n\
                  See {revremark}.\n\nSee {alias}.\n\nSee https://example.org/{v}@example.org.\n\n\
                  [subs=attributes]\nSee {revremark}.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for href in ["https://example.org/guide", "mailto:jane@example.org"] {
            assert_eq!(
                html.matches(&format!(r#"href="{href}""#)).count(),
                3,
                "{mode}: {html}"
            );
        }
        assert_eq!(
            html.matches("</a> <em>or</em> <a ").count(),
            3,
            "{mode}: {html}"
        );
        assert!(
            html.contains("<p>See https://example.org/guide <em>or</em> jane@example.org.</p>"),
            "{mode}: {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_can_end_with_the_start_of_an_address() -> Result<(), Box<dyn Error>> {
    let source = ":name: pass:q[Contact Jane]\n= T\nJane Doe\nv1, D: Support. {name}\n\n\
                  {revremark}@example.org.\n\n[subs=attributes]\n{revremark}@example.org.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert!(
            html.contains(r#"Support. Contact <a href="mailto:Jane@example.org""#),
            "{mode}: {html}"
        );
        assert!(
            html.contains("<p>Support. Contact Jane@example.org.</p>"),
            "{mode}: {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_uses_the_label_and_path_after_the_reference() -> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for (target, suffix, href, label) in [
            (
                "https://example.org/{v}",
                "[Read]",
                "https://example.org/guide",
                "Read",
            ),
            (
                "https://example.org/{v}",
                "/more",
                "https://example.org/guide/more",
                "https://example.org/guide/more",
            ),
            ("link:{v}", "[Read]", "guide", "Read"),
            ("xref:{v}", "[Read]", "#guide", "Read"),
        ] {
            let source = format!(
                ":v: pass:q[guide]\n:alias: {target}\n= T\nJane Doe\nv1, D: {target}\n\n\
                 See {{revremark}}{suffix}.\n\nSee {{alias}}{suffix}.\n\n[subs=attributes]\nSee {{revremark}}{suffix}."
            );
            let html = embedded_html(&source, mode, None)?;
            assert_eq!(
                html.matches(&format!(r#"href="{href}""#)).count(),
                2,
                "{mode}: {html}"
            );
            assert_eq!(
                html.matches(&format!(">{label}</a>.")).count(),
                2,
                "{mode}: {html}"
            );
            let plain = target.replace("{v}", "guide");
            assert!(
                html.contains(&format!("<p>See {plain}{suffix}.</p>")),
                "{mode}: {html}"
            );
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_links_can_continue_on_either_side() -> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for (value, remark, body, target) in [
            (
                "jane.doe",
                "{v}",
                "See {revremark}@example.org.",
                "mailto:jane.doe@example.org",
            ),
            (
                "jane.doe",
                "{v}@example.org",
                "See user.{revremark}.",
                "mailto:user.jane.doe@example.org",
            ),
            (
                "start/here",
                "https://example.org/{v}",
                "See {revremark}[Read].",
                "https://example.org/start/here",
            ),
            (
                "p;v=1",
                "https://example.org/{v}",
                "See {revremark}[Read].",
                "https://example.org/p;v=1",
            ),
            (
                "xn--bcher-kva",
                "https://{v}.org",
                "See {revremark}[Read].",
                "https://xn--bcher-kva.org",
            ),
            (
                "start/here",
                "{v} next",
                "See https://example.org/{revremark}.",
                "https://example.org/start/here",
            ),
            (
                "jane.doe",
                "{v} ->",
                "See https://example.org/{revremark}.",
                "https://example.org/jane.doe",
            ),
            (
                "bücher",
                "https://{v}.org",
                "See {revremark}[Read].",
                "https://bücher.org",
            ),
            (
                "bücher",
                "https://{v}.org",
                "See {revremark}/more.",
                "https://bücher.org/more",
            ),
            (
                "bücher",
                "https://{v}.org",
                r"See {revremark}/a\--b[Read].",
                "https://bücher.org/a--b",
            ),
            (
                r"a\--b",
                "https://example.org/{v}",
                "See {revremark}/more[Read].",
                "https://example.org/a--b/more",
            ),
            (
                "école",
                "https://example.org/{v}",
                "See {revremark}[Read].",
                "https://example.org/école",
            ),
            (
                "docs",
                "https://{v}.example.org/?q=",
                "See {revremark}.",
                "https://docs.example.org/?q=",
            ),
            (
                "docs",
                "https://{v}.example.org/?q=",
                "See {revremark}{page}[Read].",
                "https://docs.example.org/?q=hello",
            ),
            (
                "docs",
                "https://{v}.example.org",
                "See {revremark}:8080/path.",
                "https://docs.example.org:8080/path",
            ),
        ] {
            check_revision_link(mode, value, remark, body, target)?;
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
fn check_revision_link(
    mode: &str,
    value: &str,
    remark: &str,
    body: &str,
    target: &str,
) -> Result<(), Box<dyn Error>> {
    let source = format!(
        ":v: pass:q[{value}]\n:alias: {remark}\n:page: hello\n= T\nJane Doe\n:revremark: {remark}\n\n{body}\n\n{}\n\n[subs=attributes]\n{body}",
        body.replace("{revremark}", "{alias}")
    );
    let html = embedded_html(&source, mode, None)?;
    assert_eq!(
        html.matches(&format!(r#"href="{target}""#)).count(),
        2,
        "{mode}: {source} in {html}"
    );
    assert_eq!(html.matches("<a ").count(), 2, "{mode}: {source} in {html}");
    if body.contains("[Read]") {
        assert_eq!(
            html.matches(">Read</a>").count(),
            2,
            "{mode}: {source} in {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_text_after_an_invalid_expanded_url() -> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for (host, rendered) in [
            ("domain.org:9200", "domain.org:9200"),
            ("jane%doe", "jane%doe"),
            ("*Note* after", "<strong>Note</strong> after"),
        ] {
            let source = format!(
                ":host: pass:q[{host}]\n= Doc\nJane Doe\n:revremark: {{host}}.org\n\n\
                 See https://{{revremark}}[Read]. link:doc.html[Go]\n\n\
                 See https://{{revremark}}/more. link:doc.html[Go]"
            );
            let html = embedded_html(&source, mode, None)?;
            for suffix in ["[Read]", "/more"] {
                assert!(
                    html.contains(&format!(
                        r#"See https://{rendered}.org{suffix}. <a href="doc.html">Go</a>"#
                    )),
                    "{mode}: {source} in {html}"
                );
            }
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_preserves_a_complete_address_and_a_path() -> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for (value, body, expected) in [
            (
                "jane@example.org",
                "{revremark}{page}[View]",
                "jane@example.orghello[View]",
            ),
            (
                "start/here",
                "{revremark}@example.org",
                "start/here@example.org",
            ),
        ] {
            let source = format!(
                ":v: pass:q[{value}]\n:page: hello\n= T\nJane Doe\n:revremark: {{v}}\n\nSee {body}."
            );
            let html = embedded_html(&source, mode, None)?;
            assert!(
                html.contains(&format!("<p>See {expected}.</p>")),
                "{mode}: {source} in {html}"
            );
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_preserves_the_escape_depth_of_an_address() -> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for dept in ["R&D", "pass:c[R&D]", "pass:normal[R&D]"] {
            let source = format!(
                ":dept: {dept}\n:raw: pass:q[R&D]\n= Doc\nJane\n:revremark: {{dept}}\n\n\
                 [subs=\"attributes,specialchars,macros\"]\n\
                 See {{dept}}@example.org and <{{revremark}}@example.org> and {{dept}}.\n\n\
                 [subs=\"attributes,specialchars,replacements,macros\"]\n\
                 See {{revremark}}@example.org.\n\n\
                 [subs=\"attributes,specialchars,macros\"]\n\
                 See {{raw}}@example.org."
            );
            let html = embedded_html(&source, mode, None)?;
            let suffix = r#"<a href="mailto:D@example.org" class="bare">D@example.org</a>"#;
            assert!(
                html.contains(&format!(
                    "See R&amp;amp;{suffix} and &lt;R&amp;amp;{suffix}&gt; and R&amp;amp;D."
                )),
                "{mode}: {html}"
            );
            assert_eq!(
                html.matches("mailto:R&amp;D@example.org").count(),
                2,
                "{mode}: {html}"
            );
            assert_eq!(html.matches(suffix).count(), 2, "{mode}: {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_mailbox_punctuation() -> Result<(), Box<dyn Error>> {
    let source = ":user: pass:q[jane.doe]\n:plus: pass:q[jane+doe]\n\
                  :underscore: pass:q[jane_doe]\n:percent: pass:q[jane%doe]\n\
                  = Doc\nJane Doe\nv1, D: {user}@example.org {plus}@example.org \
                  {underscore}@example.org {percent}@example.org\n\nSee {revremark}.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for user in ["jane.doe", "jane+doe", "jane_doe", "jane%doe"] {
            assert!(
                html.contains(&format!(r#"href="mailto:{user}@example.org""#)),
                "{mode}: {html}"
            );
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_unicode_menu_and_host_names() -> Result<(), Box<dyn Error>> {
    let source = ":experimental:\n:menu: pass:q[Édition]\n:host: pass:q[bücher]\n\
                  :ascii: pass:q[xn--bcher-kva]\n= Doc\nJane Doe\n\
                  :revremark: \"{menu} > Save\" https://{host}.org/page[Read] \
                  https://{ascii}.org/page[More] link:doc.html[Go]\n\nSee {revremark}.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            r#"<b class="menu">Édition</b>"#,
            r#"<a href="https://bücher.org/page">Read</a>"#,
            r#"<a href="https://xn--bcher-kva.org/page">More</a>"#,
            r#"<a href="doc.html">Go</a>"#,
        ] {
            assert!(html.contains(expected), "{mode}: {expected} in {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_repeated_ids_out_of_emphasis() -> Result<(), Box<dyn Error>> {
    let source = ":v: pass:q[__id]\n= Doc\nJane Doe\nv1, D: https://example.org/{v} \
                  https://example.org/{v}[URL] xref:{v}[See] <<{v},See>> \
                  anchor:key-{v}[] [[k-{v}]] {v}@example.org\n\nSee {revremark}.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert!(!html.contains("<em>"), "{mode}: {html}");
        assert_eq!(
            html.matches(r##"href="#__id">See</a>"##).count(),
            2,
            "{mode}: {html}"
        );
        for expected in [
            r#"<a href="https://example.org/__id">URL</a>"#,
            r#"<a id="key-__id"></a> <a id="k-__id"></a>"#,
            r#"href="mailto:__id@example.org""#,
        ] {
            assert!(html.contains(expected), "{mode}: {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_distinguishes_literal_and_formatted_anchor_ids() -> Result<(), Box<dyn Error>>
{
    let source = ":v: pass:q[_name_]\n:pair: pass:q[__]\n\
                  :alias: anchor:key-{v}[] [[k-{pair}]]\n= Doc\nJane Doe\n\
                  :revremark: anchor:key-{v}[] [[k-{pair}]]\n\nSee {revremark}.\n\nAlso {alias}.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert_eq!(
            html.matches(r#"anchor:key-<em>name</em>[] <a id="k-__"></a>"#)
                .count(),
            2,
            "{mode}: {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_the_link_after_an_invalid_host() -> Result<(), Box<dyn Error>> {
    let source = ":host: pass:q[docs:sec]\n= Doc\nJane Doe\n\
                  :revremark: https://{host}/page[Read] and https://{host}/page link:doc.html[Go]\n\n\
                  See {revremark}.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert!(
            html.contains(
                r#"https://docs:sec/page[Read] and https://docs:sec/page <a href="doc.html">Go</a>"#
            ),
            "{mode}: {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_distinguishes_markup_from_an_id() -> Result<(), Box<dyn Error>> {
    let source = ":part: pass:q[_name_]\n:name: pass:q[été]\n= Doc\nJane Doe\n\
                  :revremark: [[key-{part}]] <<{part},Read>> xref:{part}[Read] \
                  https://example.org/{name} link:file.html#{name}[Go]\n\nSee {revremark} here.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert!(
            html.contains(
                "[[key-<em>name</em>]] &lt;&lt;<em>name</em>,Read&gt;&gt; xref:<em>name</em>[Read]"
            ),
            "{mode}: {html}"
        );
        assert!(
            html.contains(r#"https://example.org/été</a> <a href="file.html#été">Go</a>"#),
            "{mode}: {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_recognizes_names_and_url_boundaries() -> Result<(), Box<dyn Error>> {
    let source = ":name: pass:q[guide]\n:host: pass:q[docs]\n:scheme: pass:q[https]\n\
                  :word: pass:q[link]\n:path: pass:q[guide.]\n:term: pass:q[guide today]\n\
                  :part: pass:q[path/to/data]\n= Doc\nJane Doe\n\
                  v1, D: https://{host}.example.org/ {scheme}://example.org[Go] \
                  {host}@example.org {word}:guide.html[Link] footnote:{name}[Text] footnote:guide[] \
                  https://example.org/{path} https://example.org/{term} \
                  https://example.org/{part} and {part}@example.org\n\nSee {revremark} here.";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            r#"<a href="https://docs.example.org/" class="bare">"#,
            r#"<a href="https://example.org">Go</a>"#,
            r#"<a href="mailto:docs@example.org" class="bare">"#,
            r#"<a href="guide.html">Link</a>"#,
            r#"id="_footnote_guide""#,
            r#"<sup class="footnoteref">"#,
            "https://example.org/guide</a>.",
            "https://example.org/guide</a> today",
            "https://example.org/path/to/data</a> and path/to/data@example.org here.",
        ] {
            assert!(html.contains(expected), "{mode}: {expected} in {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_menu_separators_use_their_own_escaping() -> Result<(), Box<dyn Error>> {
    let source = ":experimental:\n:fmt: pass:q[_File_]\n:item: pass:q[Open > Save]\n\
                  = Doc\nJane Doe\n:revremark: {fmt} menu:A[Open > Save] menu:B[Open &gt; Save] \
                  menu:C[Open {gt} Save] menu:D[{item}]\n\n";
    for mode in ["asciidoctor", "draft"] {
        for (subs, split) in [
            ("normal", [true, true, false, false]),
            ("attributes,macros", [true, false, false, false]),
            ("attributes,specialchars,macros", [false, false, true, true]),
            ("attributes,replacements,macros", [true, true, false, false]),
            (
                "attributes,specialchars,replacements,macros",
                [true, false, true, true],
            ),
        ] {
            let input = format!("{source}[subs=\"{subs}\"]\n{{revremark}}");
            let html = embedded_html(&input, mode, None)?;
            assert!(html.contains("<em>File</em>"), "{mode} {subs}: {html}");
            let menus = html.split(r#"<span class="menuseq">"#).skip(1);
            let actual: Vec<_> = menus
                .map(|item| item.contains(r#"<b class="submenu">Open</b>"#))
                .collect();
            assert_eq!(actual, split, "{mode} {subs}: {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_split_references_beside_links() -> Result<(), Box<dyn Error>> {
    let source = ":fmt: pass:q[_ok_]\n:raw: pass:[&]\n:end: pass:q[lt; *B*]\n\
                  = T\nJane Doe\n:revremark: link:guide.html[{fmt}] {raw}lt; {raw}{end} {amp}{end}\n\n\
                  {revremark}\n\n[subs=\"attributes,specialchars,replacements,macros\"]\n{revremark}";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        let expected = r#"<a href="guide.html"><em>ok</em></a> &lt; &lt; <strong>B</strong> &lt; <strong>B</strong>"#;
        assert_eq!(html.matches(expected).count(), 2, "{mode}: {html}");
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_preserves_literal_placeholder_text() -> Result<(), Box<dyn Error>> {
    let source = ":fmt: pass:q[_ok_]\n= T\nJane Doe\n\
                  :revremark: link:guide.html[{fmt}] ���0��� then ���1��� and {fmt}\n\n{revremark}";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert!(html.contains(
            r#"<p><a href="guide.html"><em>ok</em></a> ���0��� then ���1��� and <em>ok</em></p>"#
        ), "{mode}: {html}");
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_rejects_spaces_in_link_targets() -> Result<(), Box<dyn Error>> {
    let source = ":fmt: pass:q[*A* *B*]\n= T\nJane Doe\n\
                  :revremark: link:guide.html#{fmt}[Go] link:{fmt}.html[Go] https://example.org/{fmt}[Go]\n\n\
                  {revremark}";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        let value = "<strong>A</strong> <strong>B</strong>";
        assert!(
            html.contains(&format!(
                "link:guide.html#{value}[Go] link:{value}.html[Go]"
            )),
            "{mode}: {html}"
        );
        assert!(
            html.contains(&format!(
                r#"<a href="https://example.org/" class="bare">https://example.org/</a>{value}[Go]"#
            )),
            "{mode}: {html}"
        );
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_macros_around_a_formatted_fragment() -> Result<(), Box<dyn Error>> {
    let source = ":fmt: pass:q[_ok_]\n:name: pass:q[guide]\n\
                  = T\nJane Doe\n:revremark: link:guide.html[{fmt}] \
                  image:doc.svg[{fmt}] xref:sec[{fmt}] footnote:[{fmt}] \
                  https://example.org/{name}[Go] image:{name}.svg[View] \
                  mailto:{name}@example.net[Email]\n\n[[sec]]\n== First\n\n{revremark}";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            r#"<a href="guide.html"><em>ok</em></a>"#,
            r#"<img src="doc.svg" alt="ok">"#,
            r##"<a href="#sec"><em>ok</em></a>"##,
            r#"<sup class="footnote">"#,
            r##"href="#_footnoteref_1">1</a>. <em>ok</em>"##,
            r#"<a href="https://example.org/guide">Go</a>"#,
            r#"<img src="guide.svg" alt="View">"#,
            r#"<a href="mailto:guide@example.net">Email</a>"#,
        ] {
            assert!(html.contains(expected), "{mode}: {expected}\n{html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_preserves_neighboring_text() -> Result<(), Box<dyn Error>> {
    let source = ":fmt: pass:q[ok]\n= T\nJane Doe\n\
                  v1, D: {fmt}'s {fmt}--{fmt} {fmt}https://example.org[Go] *bold {fmt} y*\n\n\
                  {revremark}\n\n[subs=\"attributes,quotes\"]\n{revremark}\n\n\
                  [subs=\"attributes\"]\n{revremark}";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            "ok&#8217;s ok&#8212;&#8203;ok okhttps://example.org[Go]",
            "ok's ok--ok okhttps://example.org[Go] <strong>bold ok y</strong>",
            "ok's ok--ok okhttps://example.org[Go] *bold ok y*",
        ] {
            assert!(html.contains(expected), "{mode}: {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_preserves_shorthand_xref_delimiters() -> Result<(), Box<dyn Error>> {
    let source = ":fmt: pass:q[ok]\n:ref: pass:c[<<sec,Declared>>]\n\
                  = T\nJane Doe\n:revremark: {fmt} <<sec,Read>> {ref} {lt}{lt}sec,Literal{gt}{gt}\n\n\
                  [[sec]]\n== Heading\n\n{revremark}";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        assert!(
            html.contains(r##"ok <a href="#sec">Read</a> <a href="#sec">Declared</a>"##),
            "{mode}: {html}"
        );
        if mode == "asciidoctor" {
            assert!(html.contains("<<sec,Literal>>"), "{mode}: {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_inserted_pass_syntax_literal() -> Result<(), Box<dyn Error>> {
    let source = ":fmt: pass:q[_ok_]\n:text: pass:[<T>] end\n:alias: {fmt} {text}\n\
                  = T\nJane Doe\n:revremark: {fmt} pass:[<T>] end\n\n\
                  Direct {fmt} {text}\n\nAlias {alias}\n\nRevision {revremark}\n\n\
                  [subs=\"attributes,specialchars,replacements,macros\"]\nAgain {revremark}\n\n\
                  Actual pass:[<kbd>K</kbd>]";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for label in ["Direct", "Alias", "Revision"] {
            assert!(
                html.contains(&format!("{label} <em>ok</em> pass:[&lt;T&gt;] end")),
                "{mode}: {html}"
            );
        }
        assert!(
            html.contains("Again <em>ok</em> pass:[&lt;T&gt;] end"),
            "{mode}: {html}"
        );
        assert!(html.contains("Actual <kbd>K</kbd>"), "{mode}: {html}");
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_link_fragments_use_declared_values() -> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for profile in ["m,a", "q,m,a", "a,m"] {
            let source = format!(
                ":file: guide.html\n:key: intro\n:entry: pass:{profile}[\
                 link:guide.html#{{key}}[First] link:{{file}}#part-{{key}}-2[Part] \
                 link:guide.html#pass:[intro][Nested] link:pass:[guide]-more.html#intro[Path] \
                 link:guide.html#pass:a[{{key}}][Last]]\n\
                 :key: later\n:file: other.html\n= T\nJane Doe\n:revremark: {{entry}}\n\n\
                 [subs=\"attributes\"]\n{{entry}} / {{revremark}}"
            );
            let html = embedded_html(&source, mode, None)?;
            for expected in [
                r#"<a href="guide.html#intro">First</a>"#,
                r#"<a href="guide.html#part-intro-2">Part</a>"#,
                r#"<a href="guide.html#intro">Nested</a>"#,
                r#"<a href="guide-more.html#intro">Path</a>"#,
                r#"<a href="guide.html#intro">Last</a>"#,
            ] {
                assert_eq!(
                    html.matches(expected).count(),
                    2,
                    "{mode}: {profile}\n{html}"
                );
            }
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_accepts_url_prefixes_in_media_and_links() -> Result<(), Box<dyn Error>> {
    let source = ":site: https://example.org\n:key: intro\n\
                  :entry: pass:m,a[link:{site}/search?q={key}[Go] \
                  image:{site}/logo.svg?v=3[Logo] image:{site}/icons.svg#{key}[Intro] \
                  image:{site}/my logo.svg?v=3[Space] \
                  image:pass:[https://example.org]/logo.svg?v=4[Nested]]\n\
                  :site: https://later.org\n:key: later\n= T\nJane Doe\n:revremark: {entry}\n\n\
                  [subs=\"attributes\"]\n{entry} / {revremark}";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            r#"<a href="https://example.org/search?q=intro">Go</a>"#,
            r#"<img src="https://example.org/logo.svg?v=3" alt="Logo">"#,
            r#"<img src="https://example.org/icons.svg#intro" alt="Intro">"#,
            r#"<img src="https://example.org/my%20logo.svg?v=3" alt="Space">"#,
            r#"<img src="https://example.org/logo.svg?v=4" alt="Nested">"#,
        ] {
            assert_eq!(html.matches(expected).count(), 2, "{mode}: {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_accepts_partial_mailbox_values() -> Result<(), Box<dyn Error>> {
    let source = ":host: example.org\n:owner: joe\n\
                  :entry: pass:m,a[mailto:\"joe\"@{host}[Quoted] \
                  mailto:pass:[joe]@{host}[Local] mailto:{owner}@pass:[example.org][Domain] \
                  mailto:{host}[Invalid]]\n\
                  :host: later.org\n:owner: later\n= T\nJane Doe\n:revremark: {entry}\n\n\
                  [subs=\"attributes\"]\n{entry} / {revremark}";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            r#"<a href="mailto:&quot;joe&quot;@example.org">Quoted</a>"#,
            r#"<a href="mailto:joe@example.org">Local</a>"#,
            r#"<a href="mailto:joe@example.org">Domain</a>"#,
            "mailto:example.org[Invalid]",
        ] {
            assert_eq!(html.matches(expected).count(), 2, "{mode}: {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_expands_mailbox_and_uri_query() -> Result<(), Box<dyn Error>> {
    let source = ":owner: docs\n:domain: example.org\n:address: jane@example.org\n\
                  :entry: pass:m,a[mailto:{owner}@example.org[Email] mailto:info@{domain}[Info] \
                  mailto:{address}[Jane] mailto:info@example.org?subject={owner}[Subject]]\n\
                  :owner: other\n:domain: later.org\n:address: john@example.org\n\
                  = Title\nJane Doe\n:revremark: {entry}\n\n\
                  [subs=\"attributes\"]\n{entry} / {revremark}";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            r#"<a href="mailto:docs@example.org">Email</a>"#,
            r#"<a href="mailto:info@example.org">Info</a>"#,
            r#"<a href="mailto:jane@example.org">Jane</a>"#,
            r#"<a href="mailto:info@example.org?subject=docs">Subject</a>"#,
        ] {
            assert_eq!(html.matches(expected).count(), 2, "{mode}: {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_keeps_scalar_attributes_in_their_slots() -> Result<(), Box<dyn Error>> {
    let source = ":url: guide.html,role=other\n:who: docs\n:width: 200\n:height: 150\n\
                  :entry: pass:m,a[image:doc.svg[Guide,{width},{height},link={url},role={who}] \
                  link:help.html[Go,role={who}] xref:sec[Here,role={who}]]\n\
                  :url: changed\n:who: later\n:width: 500\n\
                  = Title\nJane Doe\n:revremark: {entry}\n\n[[sec]]\n== Section\n\n\
                  [subs=\"attributes\"]\n{entry} / {revremark}";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            r#"<span class="image docs">"#,
            r#"href="guide.html,role=other""#,
            r#"width="200" height="150""#,
            r#"<a href="help.html" class="docs">Go</a>"#,
            r##"<a href="#sec" class="docs">Here</a>"##,
        ] {
            assert_eq!(html.matches(expected).count(), 2, "{mode}: {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_retains_span_roles_and_ids() -> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for profile in ["q,a", "q,m,a", "normal"] {
            let source = format!(
                ":role: docs\n:key: intro\n:entry: pass:{profile}[[.{{role}}]#Doc# [#{{key}}]#Intro#]\n\
                 :role: later\n:key: later\n= T\nJane Doe\n:revremark: {{entry}}\n\n{{revremark}}"
            );
            let html = embedded_html(&source, mode, None)?;
            assert!(
                html.contains(r#"<span class="docs">Doc</span> <span id="intro">Intro</span>"#),
                "{mode}: {profile}\n{html}"
            );
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_targets_accept_either_escaped_brace() -> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for literal in [r"\{key}", r"{key\}", r"\{key\}"] {
            let source = format!(
                ":key: original\n:entry: pass:m,a[link:https://x/{literal}[Go] \
                 image:{literal}.svg[View] xref:{literal}[Here] https://x/{literal}[Read]]\n\
                 :key: later\n= T\nJane Doe\n:revremark: {{entry}}\n\n{{revremark}}"
            );
            let html = embedded_html(&source, mode, None)?;
            for expected in [
                r#"<a href="https://x/{key}">Go</a>"#,
                r#"<img src="{key}.svg" alt="View">"#,
                r##"<a href="#{key}">Here</a>"##,
                r#"<a href="https://x/{key}">Read</a>"#,
            ] {
                assert!(html.contains(expected), "{mode}: {literal}\n{html}");
            }
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_uses_declared_target_text_without_pass_markers() -> Result<(), Box<dyn Error>>
{
    let source = ":path: early\n:part: pass:q[dir]\n\
                  :entry: pass:m,a[link:https://example.org/{part}?a=1{amp}b=2[Go] \
                  image:{path}.svg[View] https://example.org/{path}[Read] \
                  https://example.org/{path} xref:{path}[Here] pass:[end]]\n\
                  :path: later\n:part: changed\n\
                  = Title\nJane Doe\nv1, D: {entry}\n\n\
                  [[early]]\n== Section\n\n{revremark}\n\n{entry}";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for expected in [
            r#"<a href="https://example.org/dir?a=1&amp;b=2">Go</a>"#,
            r#"<img src="early.svg" alt="View">"#,
            r#"<a href="https://example.org/early">Read</a>"#,
            r#"<a href="https://example.org/early" class="bare">"#,
            r##"<a href="#early">Here</a> end"##,
        ] {
            assert_eq!(html.matches(expected).count(), 2, "{mode}: {html}");
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_attribute_references_keep_heading_links() -> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for (value, label) in [
            ("{f} {amp}lt;", "<em>ok</em> &lt;"),
            ("{amp}#169; {f}", "&#169; <em>ok</em>"),
            ("{f} {amp}copy;", "<em>ok</em> &copy;"),
            ("{f} {caller}", "<em>ok</em> &lt;"),
        ] {
            for name in ["x", "revremark"] {
                let source = format!(
                    ":f: pass:q[_ok_]\n:x: {value}\n= T\nJane Doe\n:revremark: {{x}}\n\n\
                     == {{{name}}}\n\nSee <<_ok>>."
                );
                let html = embedded_html(&source, mode, Some("caller=&lt;"))?;
                assert!(
                    html.contains(&format!(r#"<h2 id="_ok">{label}</h2>"#)),
                    "{mode}: {html}"
                );
                assert!(
                    html.contains(&format!(r##"<a href="#_ok">{label}</a>"##)),
                    "{mode}: {html}"
                );
            }
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_attributes_honor_the_order_of_escaping_and_replacements() -> Result<(), Box<dyn Error>>
{
    for mode in ["asciidoctor", "draft"] {
        for (value, escaped, twice) in [
            ("pass:normal[<Key>]", "&lt;Key&gt;", "&amp;lt;Key&amp;gt;"),
            ("pass:q[&amp;]", "&amp;", "&amp;amp;"),
            ("pass:q[(C) &amp;]", "(C) &amp;", "(C) &amp;amp;"),
            (
                "pass:q[_A &amp; (C)_]",
                "<em>A &amp; (C)</em>",
                "<em>A &amp;amp; (C)</em>",
            ),
            ("pass:normal[A & B]", "A &amp; B", "A &amp;amp; B"),
        ] {
            for (subs, expected) in [
                ("attributes,specialchars,replacements", escaped),
                ("attributes,replacements,specialchars", twice),
                ("attributes,specialchars", twice),
            ] {
                let source = format!(
                    ":x: {value}\n= T\nJane Doe\n:revremark: {{x}}\n\n\
                     [subs=\"{subs}\"]\nText {{x}} / {{revremark}}\n\n\
                     [subs=\"{subs}\"]\n----\nCode {{x}} / {{revremark}}\n----"
                );
                let html = embedded_html(&source, mode, None)?;
                for label in ["Text", "Code"] {
                    assert!(
                        html.contains(&format!("{label} {expected} / {expected}")),
                        "{mode}: {source}\n{html}"
                    );
                }
            }
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn formatted_revision_text_keeps_later_escaping() -> Result<(), Box<dyn Error>> {
    let source = ":raw: pass:[<kbd>T</kbd>]\n\
                  :fmt: pass:q[_ok_]\n\
                  = Title\nJane Doe\n:revremark: {raw} {fmt} & <X>\n\n\
                  [subs=\"attributes,specialchars\"]\nText {revremark}\n\n\
                  [subs=\"attributes,specialchars\"]\n----\nCode {revremark}\n----";
    for mode in ["asciidoctor", "draft"] {
        let html = embedded_html(source, mode, None)?;
        for label in ["Text", "Code"] {
            assert!(
                html.contains(&format!(
                    "{label} &lt;kbd&gt;T&lt;/kbd&gt; <em>ok</em> &amp;amp; &amp;lt;X&amp;gt;"
                )),
                "{mode}: {html}"
            );
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn revision_slices_keep_the_declared_substitution_order() -> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for (setup, line, limit, expected) in [
            (
                ":mark: pass:[<kbd>OK</kbd>]\n:tag: pass:normal[v1, Day: {mark}]",
                "{tag}",
                "128",
                "<kbd>OK</kbd>",
            ),
            (
                ":mark: pass:[v1, Day: <kbd>OK</kbd>]\n:tag: pass:normal[{mark}]",
                "{tag}",
                "128",
                "<kbd>OK</kbd>",
            ),
            (
                ":tag: pass:normal[pass:[v1, Day: <kbd>É</kbd>]]",
                "{tag}",
                "128",
                "<kbd>É</kbd>",
            ),
            (
                ":mark: _em_\n:tag: pass:a,q[v1, Day: {mark}]\n:mark: Later",
                "{tag}",
                "128",
                "<em>em</em>",
            ),
            (
                ":mark: _em_\n:tag: pass:q,a[v1, Day: {mark}]\n:mark: Later",
                "{tag}",
                "128",
                "_em_",
            ),
            (
                ":mark: _em_\n:tag: pass:q,a[{mark} abc]",
                "v1, Day: X {tag}",
                "8",
                "X _em_ a",
            ),
        ] {
            let source = format!("{setup}\n= T\nJane Doe\n{line}\n\nNote: {{revremark}}");
            let html = embedded_html(
                &source,
                mode,
                Some(&format!("max-attribute-value-size={limit}")),
            )?;
            assert!(
                html.contains(&format!("<p>Note: {expected}</p>")),
                "{mode}: {source}\n{html}"
            );
        }
    }
    Ok(())
}

#[cfg(feature = "html")]
#[test]
fn revision_fields_respect_caller_settings() -> Result<(), Box<dyn Error>> {
    for mode in ["asciidoctor", "draft"] {
        for (setting, expected) in [
            ("revdate!", "{revdate} / {revdate}"),
            ("!revdate=@", "2026 / 2026"),
            ("revdate=locked", "locked / locked"),
            ("revdate=default@", "default / default"),
            ("max-attribute-value-size=3", "202 / 202"),
        ] {
            let html = embedded_html(
                "= T\nJane Doe\n2026: {revdate}\n\n{revdate} / {revremark}",
                mode,
                Some(setting),
            )?;
            assert!(html.contains(expected), "{setting} {mode}: {html}");
        }
    }
    Ok(())
}
