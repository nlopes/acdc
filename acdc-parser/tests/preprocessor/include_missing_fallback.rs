use std::{
    error::Error,
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use acdc_parser::{
    Options, ParseResult,
    ast::{BlockKind, BlockRef, InlineKind, InlineRef},
    parse_file,
};

type TestResult = Result<(), Box<dyn Error>>;

#[rstest::rstest]
fn include_targets_preserve_escaped_and_invalid_attribute_references(
    #[values("skip", "drop", "drop-line", "warn")] policy: &str,
    #[values((r"\{name}", "{name}"), ("{not an attribute}", "{not an attribute}"), ("{name.part}", "{name.part}"))]
    (target, filename): (&str, &str),
) -> TestResult {
    let tree = IncludeTree::main_only(&format!(":name: wrong\n\ninclude::{target}.adoc[]"))?;
    fs::write(
        tree.directory.join(format!("{filename}.adoc")),
        "LITERAL TARGET",
    )?;
    let options = Options::builder()
        .with_safe_mode(acdc_parser::SafeMode::Unsafe)
        .with_attribute("attribute-missing", policy)
        .build()?;
    let result = parse_file(&tree.main, &options)?;
    assert_eq!(paragraph_texts(&result)?, ["LITERAL TARGET"]);
    assert_eq!(result.warnings(), []);
    Ok(())
}

#[rstest::rstest]
fn quoted_include_attributes_preserve_closing_brackets(
    #[values(
        "opts=\"optional,ignored]value\"",
        "opts='optional,ignored]value'",
        "unknown=\"a]b\",lines=1"
    )]
    attributes: &str,
) -> TestResult {
    let tree = IncludeTree::main_only(&format!("include::child.adoc[{attributes}]"))?;
    fs::write(tree.directory.join("child.adoc"), "INCLUDED\nSECOND.")?;
    let result = parse_file(
        &tree.main,
        &Options::builder()
            .with_safe_mode(acdc_parser::SafeMode::Unsafe)
            .build()?,
    )?;
    assert!(result.preprocessed_source().contains("INCLUDED"));
    assert_eq!(result.warnings(), []);
    Ok(())
}

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

struct IncludeTree {
    directory: PathBuf,
    main: PathBuf,
    nested: Option<PathBuf>,
}

impl IncludeTree {
    fn main_only(source: &str) -> io::Result<Self> {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let directory = std::env::temp_dir().join(format!(
            "acdc-parser-missing-include-{}-{sequence}",
            std::process::id()
        ));
        fs::create_dir(&directory)?;
        let main = directory.join("main.adoc");
        fs::write(&main, source)?;
        Ok(Self {
            directory,
            main,
            nested: None,
        })
    }

    fn nested(main_source: &str, nested_source: &str) -> io::Result<Self> {
        let mut tree = Self::main_only(main_source)?;
        let chapters = tree.directory.join("chapters");
        fs::create_dir(&chapters)?;
        let nested = chapters.join("outer.adoc");
        fs::write(&nested, nested_source)?;
        tree.nested = Some(nested);
        Ok(tree)
    }
}

impl Drop for IncludeTree {
    fn drop(&mut self) {
        #[cfg(unix)]
        if let Ok(entries) = fs::read_dir(&self.directory) {
            use std::os::unix::fs::PermissionsExt;

            for entry in entries.flatten() {
                if entry.file_type().is_ok_and(|file_type| file_type.is_file()) {
                    let _ = fs::set_permissions(entry.path(), fs::Permissions::from_mode(0o600));
                }
            }
        }
        let _ = fs::remove_dir_all(&self.directory);
    }
}

fn paragraph_texts(result: &ParseResult) -> Result<Vec<&str>, Box<dyn Error>> {
    result
        .document()
        .blocks()
        .map(|block| {
            let BlockKind::Paragraph(paragraph) = block.kind() else {
                return Err(format!("expected paragraph, got {block:?}").into());
            };
            let [InlineKind::Plain(text)] = &*paragraph
                .content()
                .inlines()
                .map(InlineRef::kind)
                .collect::<Vec<_>>()
            else {
                return Err(format!("expected plain paragraph text, got {paragraph:?}").into());
            };
            Ok(text.text())
        })
        .collect()
}

fn assert_missing_warning(
    result: &ParseResult,
    message: &str,
    source: &Path,
    line: u32,
) -> TestResult {
    let [warning] = result.warnings() else {
        return Err(format!("expected one warning, got {:?}", result.warnings()).into());
    };
    assert_eq!(warning.kind.to_string(), message);
    let Some(location) = warning.source_location() else {
        return Err("expected the warning to have a source location".into());
    };
    assert_eq!(location.file.as_deref(), Some(source));
    assert_eq!(location.location.start.line, line);
    Ok(())
}

#[test]
fn missing_top_level_include_inserts_fallback_and_continues() -> TestResult {
    let tree = IncludeTree::main_only(
        "= Document\n:part: expanded\n\nBEFORE\n\ninclude::missing-{part}.adoc[lines=1..2]\n\nAFTER",
    )?;

    let result = parse_file(
        &tree.main,
        &Options::builder()
            .with_safe_mode(acdc_parser::SafeMode::Unsafe)
            .build()?,
    )?;

    assert_eq!(
        paragraph_texts(&result)?,
        [
            "BEFORE",
            "Unresolved directive in main.adoc - include::missing-expanded.adoc[lines=1..2]",
            "AFTER",
        ]
    );
    let missing = tree.directory.join("missing-expanded.adoc");
    assert_missing_warning(
        &result,
        &format!("include file not found: {}", missing.display()),
        &tree.main,
        6,
    )?;
    let Some(BlockKind::Paragraph(fallback)) =
        result.document().blocks().nth(1).map(BlockRef::kind)
    else {
        return Err("expected the fallback paragraph".into());
    };
    assert_eq!(fallback.location().start().line(), 6);
    assert!(fallback.location().start().include_chain().is_none());
    Ok(())
}

#[test]
fn missing_nested_include_is_attributed_to_its_including_source() -> TestResult {
    let tree = IncludeTree::nested(
        "MAIN BEFORE\n\ninclude::chapters/outer.adoc[]\n\nMAIN AFTER",
        "OUTER BEFORE\n\ninclude::missing.adoc[tag=x]\n\nOUTER AFTER",
    )?;
    let nested = tree
        .nested
        .as_deref()
        .ok_or("expected the nested fixture path")?;

    let result = parse_file(
        &tree.main,
        &Options::builder()
            .with_safe_mode(acdc_parser::SafeMode::Unsafe)
            .build()?,
    )?;

    assert_eq!(
        paragraph_texts(&result)?,
        [
            "MAIN BEFORE",
            "OUTER BEFORE",
            "Unresolved directive in chapters/outer.adoc - include::missing.adoc[tag=x]",
            "OUTER AFTER",
            "MAIN AFTER",
        ]
    );
    let missing = tree.directory.join("chapters").join("missing.adoc");
    assert_missing_warning(
        &result,
        &format!("include file not found: {}", missing.display()),
        nested,
        3,
    )?;
    let Some(BlockKind::Paragraph(fallback)) =
        result.document().blocks().nth(2).map(BlockRef::kind)
    else {
        return Err("expected the fallback paragraph".into());
    };
    assert_eq!(fallback.location().start().line(), 3);
    assert_eq!(
        fallback
            .location()
            .start()
            .include_chain()
            .map(Iterator::collect::<Vec<_>>),
        Some(vec!["chapters/outer.adoc"])
    );
    Ok(())
}

#[test]
fn optional_missing_include_remains_silent_and_is_removed() -> TestResult {
    for source in [
        "BEFORE\n\ninclude::missing.adoc[opts=optional]\n\nAFTER",
        "BEFORE\n\ninclude::missing.adoc[options=optional]\n\nAFTER",
        ":include-options: optional\n\nBEFORE\n\ninclude::missing.adoc[opts={include-options}]\n\nAFTER",
    ] {
        let tree = IncludeTree::main_only(source)?;

        let result = parse_file(
            &tree.main,
            &Options::builder()
                .with_safe_mode(acdc_parser::SafeMode::Unsafe)
                .build()?,
        )?;

        assert_eq!(paragraph_texts(&result)?, ["BEFORE", "AFTER"]);
        assert_eq!(result.warnings(), []);
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn unreadable_filtered_include_inserts_fallback_and_continues() -> TestResult {
    use std::os::unix::fs::PermissionsExt;

    let tree = IncludeTree::main_only("BEFORE\n\ninclude::unreadable.adoc[lines=1]\n\nAFTER")?;
    let unreadable = tree.directory.join("unreadable.adoc");
    fs::write(&unreadable, "SECRET")?;
    fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o000))?;

    let result = parse_file(
        &tree.main,
        &Options::builder()
            .with_safe_mode(acdc_parser::SafeMode::Unsafe)
            .build()?,
    )?;

    assert_eq!(
        paragraph_texts(&result)?,
        [
            "BEFORE",
            "Unresolved directive in main.adoc - include::unreadable.adoc[lines=1]",
            "AFTER",
        ]
    );
    assert_missing_warning(
        &result,
        &format!("include file not readable: {}", unreadable.display()),
        &tree.main,
        3,
    )?;
    Ok(())
}

#[test]
fn blank_resolved_targets_use_reference_recovery() -> TestResult {
    let required = IncludeTree::main_only("BEFORE\n\ninclude::{blank}[]\n\nAFTER")?;
    let result = parse_file(
        &required.main,
        &Options::builder()
            .with_safe_mode(acdc_parser::SafeMode::Unsafe)
            .build()?,
    )?;
    assert_eq!(
        paragraph_texts(&result)?,
        [
            "BEFORE",
            "Unresolved directive in main.adoc - include::[]",
            "AFTER",
        ]
    );
    assert_missing_warning(
        &result,
        "include dropped because resolved target is blank: include::{blank}[]",
        &required.main,
        3,
    )?;

    let optional = IncludeTree::main_only("BEFORE\n\ninclude::{blank}[options=optional]\n\nAFTER")?;
    let result = parse_file(
        &optional.main,
        &Options::builder()
            .with_safe_mode(acdc_parser::SafeMode::Unsafe)
            .build()?,
    )?;
    assert_eq!(paragraph_texts(&result)?, ["BEFORE", "AFTER"]);
    assert_eq!(result.warnings(), []);
    Ok(())
}

#[test]
fn missing_target_attributes_follow_attribute_missing_policy() -> TestResult {
    for (policy, expected, warning_count) in [
        (
            "drop",
            vec![
                "BEFORE",
                "Unresolved directive in main.adoc - include::[]",
                "AFTER",
            ],
            1,
        ),
        ("drop-line", vec!["BEFORE", "AFTER"], 0),
        (
            "warn",
            vec![
                "BEFORE",
                "Unresolved directive in main.adoc - include::{missing}[]",
                "AFTER",
            ],
            2,
        ),
        (
            "skip",
            vec![
                "BEFORE",
                "Unresolved directive in main.adoc - include::{missing}[]",
                "AFTER",
            ],
            1,
        ),
    ] {
        let tree = IncludeTree::main_only("BEFORE\n\ninclude::{missing}[]\n\nAFTER")?;
        let options = Options::builder()
            .with_attribute("attribute-missing", policy)
            .with_safe_mode(acdc_parser::SafeMode::Unsafe)
            .build()?;

        let result = parse_file(&tree.main, &options)?;

        assert_eq!(paragraph_texts(&result)?, expected, "{policy}");
        assert_eq!(result.warnings().len(), warning_count, "{policy}");
    }
    Ok(())
}

#[test]
fn missing_attributes_in_raw_attribute_list_follow_policy() -> TestResult {
    for (policy, expected, warning_count) in [
        ("drop", vec!["L1", "L2", "L3"], 0),
        ("drop-line", vec!["L1", "L2", "L3"], 0),
        ("warn", vec!["L1", "L2", "L3"], 1),
        ("skip", vec!["L1", "L2", "L3"], 0),
    ] {
        let tree = IncludeTree::main_only("include::target.adoc[unknown={missing}]")?;
        fs::write(tree.directory.join("target.adoc"), "L1\n\nL2\n\nL3")?;
        let options = Options::builder()
            .with_attribute("attribute-missing", policy)
            .with_safe_mode(acdc_parser::SafeMode::Unsafe)
            .build()?;

        let result = parse_file(&tree.main, &options)?;

        assert_eq!(paragraph_texts(&result)?, expected, "{policy}");
        assert_eq!(result.warnings().len(), warning_count, "{policy}");
    }
    Ok(())
}

#[test]
fn missing_body_attribute_warning_tracks_the_included_file() -> TestResult {
    let tree = IncludeTree::nested(
        "= T\n:attribute-missing: warn\n\ninclude::chapters/outer.adoc[]\n",
        "First.\n\nA {missing} ref.\n",
    )?;
    let parsed = parse_file(
        &tree.main,
        &Options::builder()
            .with_safe_mode(acdc_parser::SafeMode::Safe)
            .build()?,
    )?;
    assert_missing_warning(
        &parsed,
        "skipping reference to missing attribute: missing",
        tree.nested.as_deref().ok_or("nested file")?,
        3,
    )?;
    let warning = parsed.warnings().first().ok_or("missing warning")?;
    let span = &warning
        .source_location()
        .ok_or("missing location")?
        .location;
    assert_eq!(
        span.start.file.as_deref().ok_or("missing chain")?,
        &["chapters/outer.adoc"]
    );
    assert_eq!(span.end.file, span.start.file);
    Ok(())
}

#[test]
fn missing_body_attributes_warn_only_when_substituted() -> TestResult {
    let options = Options::builder()
        .with_attribute("attribute-missing", "warn")
        .build()?;
    let parsed = acdc_parser::parse(
        "A {bad} {bad} \\{escaped} pass:[{pass}] ++{literal}++.\n\n----\n{code}\n----\n\nimage::{static}/page.png[]\n\nSee image:{icon}/page.png[].\n",
        &options,
    )?;
    let mut sites = Vec::new();
    for warning in parsed.warnings() {
        let acdc_parser::WarningKind::MissingAttribute { name } = &warning.kind else {
            return Err(format!("unexpected warning {warning}").into());
        };
        let start = &warning
            .source_location()
            .ok_or("missing location")?
            .location
            .start;
        sites.push((name.as_str(), start.line, start.column));
    }
    assert_eq!(
        sites,
        [
            ("bad", 1, 3),
            ("bad", 1, 9),
            ("static", 7, 8),
            ("icon", 9, 11)
        ]
    );
    Ok(())
}

#[test]
fn missing_body_attributes_drop_media_blocks_but_keep_defined_empty_values() -> TestResult {
    let options = Options::builder()
        .with_attribute("attribute-missing", "drop-line")
        .build()?;
    let parsed = acdc_parser::parse(
        "image::{static}/page.png[]\n\naudio::{static}/sound.mp3[]\n\nvideo::{static}/intro.mp4[]\n\nimage::{empty}[]\n\nAfter.\n",
        &options,
    )?;
    let mut blocks = parsed.document().blocks();
    assert!(matches!(
        blocks.next().map(BlockRef::kind),
        Some(BlockKind::Image(_))
    ));
    assert!(matches!(
        blocks.next().map(BlockRef::kind),
        Some(BlockKind::Paragraph(_))
    ));
    assert!(blocks.next().is_none());
    Ok(())
}
