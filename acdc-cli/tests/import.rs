//! End-to-end tests for `acdc import`.

use std::{error::Error, process::Command};

fn acdc() -> Command {
    Command::new(env!("CARGO_BIN_EXE_acdc"))
}

#[cfg(not(feature = "import-markdown"))]
#[test]
fn unavailable_without_feature() -> Result<(), Box<dyn Error>> {
    let output = acdc().args(["import", "--help"]).output()?;
    assert_eq!(output.status.code(), Some(2));
    Ok(())
}

#[cfg(feature = "import-markdown")]
mod enabled {
    use std::{
        fs,
        io::{self, Write},
        process::{Output, Stdio},
    };

    use super::{Error, acdc};
    use tempfile::tempdir;

    type TestResult = Result<(), Box<dyn Error>>;

    const DIV_WITH_ID: &str = r#"<div id="intro">text</div>"#;

    fn pipe(args: &[&str], markdown: &str) -> io::Result<Output> {
        let mut child = acdc()
            .arg("import")
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        child
            .stdin
            .take()
            .ok_or_else(|| io::Error::other("missing stdin"))?
            .write_all(markdown.as_bytes())?;
        child.wait_with_output()
    }

    #[test]
    fn imports_next_to_source_without_overwriting_work() -> TestResult {
        let dir = tempdir()?;
        let source = dir.path().join("README.md");
        let target = dir.path().join("README.adoc");
        fs::write(&source, "# Guide\n\n- [x] Done")?;
        let command = || {
            acdc()
                .args(["import", "--variant", "gfm"])
                .arg(&source)
                .output()
        };
        let output = command()?;
        assert!(output.status.success(), "{output:?}");
        assert_eq!(output.stdout, b"");
        assert_eq!(fs::read_to_string(&target)?, "= Guide\n\n* [x] Done\n");
        fs::write(&target, "Hand edits")?;
        assert!(!command()?.status.success());
        assert_eq!(fs::read_to_string(&target)?, "Hand edits");
        assert!(
            !acdc()
                .arg("import")
                .arg(&source)
                .arg("-o")
                .arg(&source)
                .output()?
                .status
                .success()
        );
        assert_eq!(fs::read_to_string(&source)?, "# Guide\n\n- [x] Done");
        Ok(())
    }

    #[test]
    fn streams_either_variant_and_keeps_warnings_off_stdout() -> TestResult {
        let output = pipe(&["--stdin"], "~~old~~")?;
        assert!(output.status.success(), "{output:?}");
        assert_eq!(output.stdout, b"[line-through]#old#\n");
        let output = pipe(&["--variant", "commonmark", "-", "-o", "-"], "~~old~~")?;
        assert!(output.status.success(), "{output:?}");
        assert!(!String::from_utf8(output.stdout)?.contains("[line-through]"));

        let output = pipe(&["--fail-on-warnings", "--stdin"], "<div>text</div>")?;
        assert!(output.status.success(), "{output:?}");
        assert_eq!(output.stdout, b"text\n");
        assert_eq!(output.stderr, b"");

        let output = pipe(&["--fail-on-warnings", "--stdin"], DIV_WITH_ID)?;
        assert_eq!(output.status.code(), Some(1));
        assert_eq!(
            output.stdout,
            format!("....\n{DIV_WITH_ID}\n....\n").as_bytes()
        );
        let stderr = String::from_utf8(output.stderr)?;
        assert!(stderr.contains("Raw HTML"));
        assert!(stderr.contains("--fail-on-warnings is set"));
        Ok(())
    }

    #[test]
    fn failure_level_changes_only_the_exit_status() -> TestResult {
        let baseline = pipe(&["--stdin"], DIV_WITH_ID)?;
        assert!(baseline.status.success(), "{baseline:?}");
        assert!(String::from_utf8_lossy(&baseline.stderr).contains("Raw HTML"));
        for (level, code) in [
            ("info", 1),
            ("WARN", 1),
            ("warning", 1),
            ("error", 0),
            ("fatal", 0),
        ] {
            let output = pipe(&["--stdin", "--failure-level", level], DIV_WITH_ID)?;
            assert_eq!(output.status.code(), Some(code), "{level}");
            assert_eq!(output.stdout, baseline.stdout);
            assert_eq!(output.stderr, baseline.stderr);
        }
        let clean = pipe(&["--stdin", "--failure-level", "info"], "# Guide")?;
        assert!(clean.status.success(), "{clean:?}");
        assert_eq!(clean.stdout, b"= Guide\n");
        assert_eq!(clean.stderr, b"");
        Ok(())
    }

    #[test]
    fn invalid_urls_warn_and_leave_the_address_in_the_document() -> TestResult {
        let output = pipe(
            &["--fail-on-warnings", "--stdin"],
            "See https://example.org[1] for details.",
        )?;
        assert_eq!(output.status.code(), Some(1));
        assert_eq!(
            String::from_utf8(output.stdout)?,
            "See https&#58;//example.org&#91;1&#93; for details.\n"
        );
        assert!(String::from_utf8(output.stderr)?.contains("Invalid URL"));
        Ok(())
    }

    #[test]
    fn image_description_warnings_keep_the_literal_text_on_stdout() -> TestResult {
        let output = pipe(
            &["--fail-on-warnings", "--stdin"],
            "![Hello <username>](profile.png)",
        )?;
        assert_eq!(output.status.code(), Some(1));
        assert_eq!(
            output.stdout,
            b"image:profile.png[alt=\"Hello <username>\"]\n"
        );
        assert!(String::from_utf8(output.stderr)?.contains("Raw HTML"));
        Ok(())
    }

    #[test]
    fn commonmark_table_warning_keeps_file_and_stdout_output() -> TestResult {
        let source = "# Café\r\n\r\n| A | B |\r\n|---|---|\r\n| 1 | 2 |\r\n";
        let dir = tempdir()?;
        fs::write(dir.path().join("notes.md"), source)?;
        let output = acdc()
            .current_dir(dir.path())
            .args(["import", "--variant", "commonmark", "notes.md", "-o", "-"])
            .output()?;
        assert!(output.status.success(), "{output:?}");
        let stderr = String::from_utf8(output.stderr)?;
        assert!(stderr.contains("notes.md:3:1"), "{stderr}");
        assert!(
            stderr.contains("table") && stderr.contains("--variant gfm"),
            "{stderr}"
        );
        assert_eq!(
            output.stdout,
            "= Café\n\n| A | B |\n|---|---|\n| 1 | 2 |\n".as_bytes()
        );

        let file = acdc()
            .current_dir(dir.path())
            .args([
                "import",
                "--variant",
                "commonmark",
                "--failure-level",
                "warn",
                "notes.md",
            ])
            .output()?;
        assert_eq!(file.status.code(), Some(1));
        assert_eq!(file.stdout, b"");
        assert_eq!(fs::read(dir.path().join("notes.adoc"))?, output.stdout);
        assert_eq!(String::from_utf8(file.stderr)?, stderr);

        let strict = pipe(
            &["--variant", "commonmark", "--fail-on-warnings", "--stdin"],
            &source.replace("\r\n", "\r"),
        )?;
        assert_eq!(strict.status.code(), Some(1));
        assert_eq!(strict.stdout, output.stdout);
        let stderr = String::from_utf8(strict.stderr)?;
        assert!(stderr.contains("<stdin>:3:1"), "{stderr}");
        assert!(stderr.contains("--variant gfm"), "{stderr}");

        let gfm = pipe(&["--fail-on-warnings", "--stdin"], source)?;
        assert!(gfm.status.success(), "{gfm:?}");
        assert_eq!(gfm.stderr, b"");
        assert!(String::from_utf8(gfm.stdout)?.contains("|==="));
        Ok(())
    }

    #[test]
    fn explicit_output_and_invalid_arguments() -> TestResult {
        let dir = tempdir()?;
        fs::write(dir.path().join("notes.md"), "# Test")?;
        let output = acdc()
            .current_dir(dir.path())
            .args([
                "import",
                "--variant",
                "commonmark",
                "notes.md",
                "-o",
                "out.adoc",
            ])
            .output()?;
        assert!(output.status.success(), "{output:?}");
        assert_eq!(fs::read_to_string(dir.path().join("out.adoc"))?, "= Test\n");
        for args in [
            vec![],
            vec!["--variant", "unknown", "notes.md"],
            vec!["--stdin", "notes.md"],
            vec!["--failure-level", "unknown", "notes.md"],
            vec!["--failure-level", "warn", "--fail-on-warnings", "notes.md"],
        ] {
            let output = acdc()
                .current_dir(dir.path())
                .arg("import")
                .args(args)
                .output()?;
            assert_eq!(output.status.code(), Some(2));
        }
        Ok(())
    }
}
