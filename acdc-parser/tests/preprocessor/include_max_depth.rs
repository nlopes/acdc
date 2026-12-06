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

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

struct IncludeTree {
    directory: PathBuf,
    main: PathBuf,
    one: PathBuf,
    two: PathBuf,
}

impl IncludeTree {
    fn new(main: &str, one: &str, two: &str) -> io::Result<Self> {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let directory = std::env::temp_dir().join(format!(
            "acdc-parser-max-include-depth-{}-{sequence}",
            std::process::id()
        ));
        fs::create_dir(&directory)?;
        let tree = Self {
            main: directory.join("main.adoc"),
            one: directory.join("one.adoc"),
            two: directory.join("two.adoc"),
            directory,
        };
        fs::write(&tree.main, main)?;
        fs::write(&tree.one, one)?;
        fs::write(&tree.two, two)?;
        Ok(tree)
    }

    /// A tree whose included files the test never reaches.
    fn main_only(main: &str) -> io::Result<Self> {
        Self::new(main, "unused", "unused")
    }

    fn chain(main_prefix: &str) -> io::Result<Self> {
        Self::new(
            &format!(
                "{main_prefix}depth={{max-include-depth}}\n\nMAIN BEFORE\n\ninclude::one.adoc[]\n\nMAIN AFTER"
            ),
            "ONE BEFORE\n\ninclude::two.adoc[]\n\nONE AFTER",
            "TWO BODY",
        )
    }
}

impl Drop for IncludeTree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.directory);
    }
}

fn options(max_depth: &str) -> Result<Options<'_>, acdc_parser::Error> {
    Options::builder()
        .with_safe_mode(acdc_parser::SafeMode::Unsafe)
        .with_attribute("max-include-depth", max_depth)
        .build()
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

/// How far the `IncludeTree::chain` fixture expanded before the limit stopped it.
#[derive(Clone, Copy)]
enum Expansion {
    /// Both levels included.
    Full,
    /// `main.adoc`'s own directive was left literal.
    BlockedAtMain,
    /// `one.adoc` was included, but its directive was left literal.
    BlockedAtOne,
}

/// Assert the paragraph sequence a `chain` fixture produces, where `depth` is the
/// visible `{max-include-depth}` value substituted into its first paragraph.
fn assert_chain(result: &ParseResult, depth: &str, expansion: Expansion) -> TestResult {
    let first = format!("depth={depth}");
    let mut expected = vec![first.as_str(), "MAIN BEFORE"];
    match expansion {
        Expansion::Full => expected.extend(["ONE BEFORE", "TWO BODY", "ONE AFTER"]),
        Expansion::BlockedAtMain => expected.push("include::one.adoc[]"),
        Expansion::BlockedAtOne => {
            expected.extend(["ONE BEFORE", "include::two.adoc[]", "ONE AFTER"]);
        }
    }
    expected.push("MAIN AFTER");

    assert_eq!(paragraph_texts(result)?, expected);
    Ok(())
}

fn assert_max_depth(result: &ParseResult, expected: &str) -> TestResult {
    let mut actual = String::new();
    let value = result
        .document()
        .attributes()
        .get("max-include-depth")
        .ok_or("depth has a default")?;
    value.write_text(&mut actual)?;
    assert_eq!(actual, expected);
    Ok(())
}

fn assert_depth_warning(result: &ParseResult, max: usize, file: &Path, line: u32) -> TestResult {
    let [warning] = result.warnings() else {
        return Err(format!("expected one depth warning, got {:?}", result.warnings()).into());
    };
    assert_eq!(
        warning.kind.to_string(),
        if max == 0 {
            "include not read because maximum include depth is zero".to_owned()
        } else {
            format!("maximum include depth of {max} exceeded")
        }
    );
    let Some(location) = warning.source_location() else {
        return Err("expected depth warning to have a source location".into());
    };
    assert_eq!(location.file.as_deref(), Some(file));
    assert_eq!(location.location.start.line, line);
    Ok(())
}

#[test]
fn default_depth_is_visible_and_allows_a_two_level_chain() -> TestResult {
    let tree = IncludeTree::chain("")?;

    let result = parse_file(
        &tree.main,
        &Options::builder()
            .with_safe_mode(acdc_parser::SafeMode::Unsafe)
            .build()?,
    )?;

    assert_max_depth(&result, "64")?;
    assert_chain(&result, "64", Expansion::Full)?;
    assert_eq!(result.warnings(), []);
    Ok(())
}

#[test]
fn default_depth_is_defined_for_conditionals_without_being_explicit() -> TestResult {
    let tree =
        IncludeTree::chain("ifdef::max-include-depth[]\nDEFAULT DEPTH IS DEFINED\nendif::[]\n\n")?;

    let result = parse_file(
        &tree.main,
        &Options::builder()
            .with_safe_mode(acdc_parser::SafeMode::Unsafe)
            .build()?,
    )?;

    assert_max_depth(&result, "64")?;
    assert_eq!(
        paragraph_texts(&result)?,
        [
            "DEFAULT DEPTH IS DEFINED",
            "depth=64",
            "MAIN BEFORE",
            "ONE BEFORE",
            "TWO BODY",
            "ONE AFTER",
            "MAIN AFTER",
        ]
    );
    assert_eq!(result.warnings(), []);
    Ok(())
}

#[test]
fn zero_disables_built_in_includes_with_a_recovery_diagnostic() -> TestResult {
    let tree = IncludeTree::chain("")?;

    let result = parse_file(&tree.main, &options("0")?)?;

    assert_max_depth(&result, "0")?;
    assert_chain(&result, "0", Expansion::BlockedAtMain)?;
    assert_depth_warning(&result, 0, &tree.main, 5)?;
    Ok(())
}

#[test]
fn positive_limit_preserves_the_blocked_directive_and_continues() -> TestResult {
    let tree = IncludeTree::chain("")?;

    let result = parse_file(&tree.main, &options("1")?)?;

    assert_max_depth(&result, "1")?;
    assert_chain(&result, "1", Expansion::BlockedAtOne)?;
    assert_depth_warning(&result, 1, &tree.one, 3)?;
    Ok(())
}

#[test]
fn include_like_block_macros_are_not_include_directives() -> TestResult {
    let tree = IncludeTree::main_only("includes::x[]\n\ninclude-foo::bar[]")?;

    let result = parse_file(
        &tree.main,
        &Options::builder()
            .with_safe_mode(acdc_parser::SafeMode::Unsafe)
            .build()?,
    )?;

    assert_eq!(
        paragraph_texts(&result)?,
        ["includes::x[]", "include-foo::bar[]"]
    );
    assert_eq!(result.warnings(), []);
    Ok(())
}

#[test]
fn include_like_block_macros_do_not_trigger_depth_warnings() -> TestResult {
    let tree = IncludeTree::new(
        "include::one.adoc[]",
        "includes::x[]\n\ninclude-foo::bar[]\n\ninclude::two.adoc[]",
        "unused",
    )?;

    let result = parse_file(&tree.main, &options("1")?)?;

    assert_eq!(
        paragraph_texts(&result)?,
        ["includes::x[]", "include-foo::bar[]", "include::two.adoc[]"]
    );
    assert_depth_warning(&result, 1, &tree.one, 5)?;
    Ok(())
}

#[test]
fn caller_limit_two_allows_a_two_level_chain() -> TestResult {
    let tree = IncludeTree::chain("")?;

    let result = parse_file(&tree.main, &options("2")?)?;

    assert_max_depth(&result, "2")?;
    assert_chain(&result, "2", Expansion::Full)?;
    assert_eq!(result.warnings(), []);
    Ok(())
}

#[test]
fn caller_string_values_allow_surrounding_unicode_whitespace() -> TestResult {
    for value in [" 2 ", "\u{2003}2\u{a0}"] {
        let tree = IncludeTree::chain("")?;

        let result = parse_file(&tree.main, &options(value)?)?;

        assert_max_depth(&result, value)?;
        assert_chain(&result, value, Expansion::Full)?;
        assert_eq!(result.warnings(), []);
    }
    Ok(())
}

#[test]
fn very_large_positive_caller_value_saturates_without_overflow() -> TestResult {
    let value = "9999999999999999999999999999999999999999";
    let tree = IncludeTree::chain("")?;

    let result = parse_file(&tree.main, &options(value)?)?;

    assert_max_depth(&result, value)?;
    assert_chain(&result, value, Expansion::Full)?;
    assert_eq!(result.warnings(), []);
    Ok(())
}

#[test]
fn malformed_caller_values_return_a_structured_configuration_error() -> TestResult {
    for supplied in ["2junk", "1.5", "-1", ""] {
        let Err(error) = options(supplied) else {
            return Err(format!("expected `{supplied}` to be rejected").into());
        };
        let acdc_parser::Error::InvalidDocumentAttribute {
            name,
            value,
            expected,
            location,
        } = error
        else {
            return Err(format!("unexpected error for `{supplied}`: {error}").into());
        };
        assert_eq!(name, "max-include-depth");
        assert_eq!(value, supplied);
        assert_eq!(expected, "a complete non-negative integer");
        assert!(location.is_none());
    }
    Ok(())
}

#[test]
fn boolean_true_disables_includes_without_crashing() -> TestResult {
    let tree = IncludeTree::chain("")?;
    let options = Options::builder()
        .with_safe_mode(acdc_parser::SafeMode::Unsafe)
        .with_attribute("max-include-depth", true)
        .build()?;

    let result = parse_file(&tree.main, &options)?;

    assert_eq!(
        result
            .document()
            .attributes()
            .get("max-include-depth")
            .and_then(acdc_parser::DocumentAttributeValue::as_integer),
        Some(0)
    );
    // A boolean has no string form, so the reference substitutes to nothing.
    assert_chain(&result, "", Expansion::BlockedAtMain)?;
    assert_depth_warning(&result, 0, &tree.main, 5)?;
    Ok(())
}

#[test]
fn boolean_false_and_no_value_restore_the_default() -> TestResult {
    let options = [
        Options::builder()
            .with_safe_mode(acdc_parser::SafeMode::Unsafe)
            .with_attribute("max-include-depth", false)
            .build()?,
        Options::builder()
            .with_safe_mode(acdc_parser::SafeMode::Unsafe)
            .with_attribute("max-include-depth", ())
            .build()?,
    ];

    for options in options {
        let tree = IncludeTree::chain("")?;

        let result = parse_file(&tree.main, &options)?;

        assert_max_depth(&result, "64")?;
        assert_chain(&result, "64", Expansion::Full)?;
        assert_eq!(result.warnings(), []);
    }
    Ok(())
}

#[test]
fn document_header_cannot_change_or_unset_the_trusted_limit() -> TestResult {
    let tree = IncludeTree::chain(":max-include-depth: 2\n:max-include-depth!:\n\n")?;

    let result = parse_file(&tree.main, &options("1")?)?;

    assert_max_depth(&result, "1")?;
    assert_chain(&result, "1", Expansion::BlockedAtOne)?;
    assert_depth_warning(&result, 1, &tree.one, 3)?;
    Ok(())
}

#[test]
fn ignored_body_depth_declarations_are_absent_from_the_ast() -> TestResult {
    let tree = IncludeTree::main_only(
        "BEFORE\n\n:max-include-depth: 5\n\n== Section\n\n:max-include-depth: 6\n:max-include-depth!:\n\nAFTER {max-include-depth}",
    )?;

    let result = parse_file(&tree.main, &options("1")?)?;

    assert_max_depth(&result, "1")?;
    let [BlockKind::Paragraph(before), BlockKind::Section(section)] = &*result
        .document()
        .blocks()
        .map(BlockRef::kind)
        .collect::<Vec<_>>()
    else {
        return Err(format!(
            "unexpected document blocks: {:?}",
            result.document().blocks().collect::<Vec<_>>()
        )
        .into());
    };
    let [InlineKind::Plain(before)] = &*before
        .content()
        .inlines()
        .map(InlineRef::kind)
        .collect::<Vec<_>>()
    else {
        return Err(format!("unexpected paragraph content: {before:?}").into());
    };
    assert_eq!(before.text(), "BEFORE");

    let [BlockKind::Paragraph(after)] = &*section.blocks().map(BlockRef::kind).collect::<Vec<_>>()
    else {
        return Err(format!(
            "unexpected section content: {:?}",
            section.blocks().collect::<Vec<_>>()
        )
        .into());
    };
    let [InlineKind::Plain(after)] = &*after
        .content()
        .inlines()
        .map(InlineRef::kind)
        .collect::<Vec<_>>()
    else {
        return Err(format!("unexpected paragraph content: {after:?}").into());
    };
    assert_eq!(after.text(), "AFTER 1");
    assert_eq!(result.warnings(), []);
    Ok(())
}

#[test]
fn block_metadata_cannot_change_the_trusted_limit() -> TestResult {
    for metadata in [
        ".Block title\n",
        "[[depth-anchor]]\n",
        "[role=\"depth-role\"]\n",
    ] {
        let tree = IncludeTree::chain(&format!("{metadata}:max-include-depth: 2\n"))?;

        let result = parse_file(&tree.main, &options("1")?)?;

        assert_max_depth(&result, "1")?;
        assert_chain(&result, "1", Expansion::BlockedAtOne)?;
        assert_depth_warning(&result, 1, &tree.one, 3)?;
    }
    Ok(())
}

#[test]
fn document_header_cannot_override_or_unset_the_default() -> TestResult {
    let tree = IncludeTree::chain(":max-include-depth: 0\n:max-include-depth!:\n\n")?;

    let result = parse_file(
        &tree.main,
        &Options::builder()
            .with_safe_mode(acdc_parser::SafeMode::Unsafe)
            .build()?,
    )?;

    assert_max_depth(&result, "64")?;
    assert_chain(&result, "64", Expansion::Full)?;
    assert_eq!(result.warnings(), []);
    Ok(())
}

#[test]
fn depth_limit_bounds_a_self_include_cycle() -> TestResult {
    let tree = IncludeTree::main_only("SELF BODY\n\ninclude::main.adoc[]")?;

    let result = parse_file(&tree.main, &options("2")?)?;

    assert_eq!(
        paragraph_texts(&result)?,
        [
            "SELF BODY",
            "SELF BODY",
            "SELF BODY",
            "include::main.adoc[]",
        ]
    );
    assert_depth_warning(&result, 2, &tree.main, 3)?;
    Ok(())
}

#[test]
fn default_limit_bounds_a_self_include_cycle() -> TestResult {
    // In a debug build, 64 nested includes take about 2 MiB of stack on Linux and more on
    // Windows, past what libtest gives a test thread. This test checks where the limit stops
    // the cycle, not what one level costs, so it runs with room to spare.
    std::thread::Builder::new()
        .stack_size(16 * 1024 * 1024)
        .spawn(|| {
            self_include_cycle_stops_at_the_default_limit().map_err(|error| error.to_string())
        })?
        .join()
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))?;
    Ok(())
}

fn self_include_cycle_stops_at_the_default_limit() -> TestResult {
    let tree = IncludeTree::main_only("SELF BODY\n\ninclude::main.adoc[]")?;

    let result = parse_file(
        &tree.main,
        &Options::builder()
            .with_safe_mode(acdc_parser::SafeMode::Unsafe)
            .build()?,
    )?;

    let paragraphs = paragraph_texts(&result)?;
    let Some((last, bodies)) = paragraphs.split_last() else {
        return Err("expected self-include output".into());
    };
    assert_eq!(*last, "include::main.adoc[]");
    assert_eq!(bodies.len(), 65);
    assert!(bodies.iter().all(|body| *body == "SELF BODY"));
    assert_depth_warning(&result, 64, &tree.main, 3)?;
    Ok(())
}

#[test]
fn per_include_zero_blocks_only_nested_directives() -> TestResult {
    let tree = IncludeTree::new(
        "MAIN BEFORE\n\ninclude::one.adoc[depth=0]\n\ninclude::two.adoc[]\n\nMAIN AFTER",
        "ONE BEFORE\n\ninclude::two.adoc[]\n\nONE AFTER",
        "TWO BODY",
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
            "MAIN BEFORE",
            "ONE BEFORE",
            "include::two.adoc[]",
            "ONE AFTER",
            "TWO BODY",
            "MAIN AFTER",
        ]
    );
    assert_depth_warning(&result, 0, &tree.one, 3)?;
    Ok(())
}

#[test]
fn per_include_depth_uses_ruby_integer_coercion() -> TestResult {
    for depth in ["1", "+1tail", "0_1", "1_0"] {
        let tree = IncludeTree::new(
            &format!("include::one.adoc[depth={depth}]"),
            "ONE BEFORE\n\ninclude::two.adoc[]\n\nONE AFTER",
            "TWO BODY",
        )?;

        let result = parse_file(
            &tree.main,
            &Options::builder()
                .with_safe_mode(acdc_parser::SafeMode::Unsafe)
                .build()?,
        )?;

        assert_eq!(
            paragraph_texts(&result)?,
            ["ONE BEFORE", "TWO BODY", "ONE AFTER"]
        );
        assert_eq!(result.warnings(), []);
    }
    Ok(())
}

#[test]
fn per_include_depth_is_capped_by_the_global_limit() -> TestResult {
    let tree = IncludeTree::new(
        "include::one.adoc[depth=99]",
        "ONE BEFORE\n\ninclude::two.adoc[]\n\nONE AFTER",
        "TWO BODY",
    )?;

    let result = parse_file(&tree.main, &options("1")?)?;

    assert_eq!(
        paragraph_texts(&result)?,
        ["ONE BEFORE", "include::two.adoc[]", "ONE AFTER"]
    );
    assert_depth_warning(&result, 1, &tree.one, 3)?;
    Ok(())
}
