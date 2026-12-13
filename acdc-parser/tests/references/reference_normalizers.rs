//! Registered reference normalizers rewrite cross-reference targets before resolution.

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

use acdc_parser::{
    CompatibilityMode, ErrorKind, Options, ParseResult, SafeMode, Warning, WarningKind,
    ast::{BlockKind, BlockRef, CrossReferenceRef, InlineKind},
    extensions::{
        Extension, ExtensionKind, InlineConversionContext, InlineInvocation, InlineMatcher,
        InlineSpec, ProcessorError, ReferenceContext, ReferenceNormalizer, RegistrationError,
        Registry,
    },
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// A target as a normalizer received it, with the file, line and column of its reference.
type Call = (String, Option<PathBuf>, u32, u32);

type Calls = Arc<Mutex<Vec<Call>>>;

fn record(calls: &Calls, reference: &ReferenceContext<'_>) -> Result<(), ProcessorError> {
    let source = reference.location();
    calls.lock().map_err(|error| error.to_string())?.push((
        reference.target().to_owned(),
        source.file.clone(),
        source.location.start.line,
        source.location.start.column,
    ));
    Ok(())
}

fn recorded(calls: &Calls) -> Result<Vec<Call>, Box<dyn std::error::Error>> {
    Ok(std::mem::take(
        &mut *calls.lock().map_err(|error| error.to_string())?,
    ))
}

fn missing_targets(warnings: &[Warning]) -> Vec<&str> {
    warnings
        .iter()
        .filter_map(|warning| {
            let WarningKind::UnresolvedReference { target } = &warning.kind else {
                return None;
            };
            Some(target.as_str())
        })
        .collect()
}

fn collect_xrefs<'doc>(
    blocks: impl IntoIterator<Item = BlockRef<'doc>>,
    found: &mut Vec<CrossReferenceRef<'doc>>,
) {
    for block in blocks {
        if let BlockKind::Paragraph(paragraph) = block.kind() {
            found.extend(paragraph.content().inlines().filter_map(|inline| {
                let InlineKind::CrossReference(xref) = inline.kind() else {
                    return None;
                };
                Some(xref)
            }));
        } else if let BlockKind::Section(section) = block.kind() {
            collect_xrefs(section.blocks(), found);
        }
    }
}

/// Each paragraph cross-reference's target, locality and plain-text label.
fn xrefs(parsed: &ParseResult) -> Vec<(String, bool, String)> {
    let mut found = Vec::new();
    collect_xrefs(parsed.document().blocks(), &mut found);
    found
        .into_iter()
        .map(|xref| {
            let label = xref
                .text()
                .inlines()
                .filter_map(|inline| {
                    let InlineKind::Plain(text) = inline.kind() else {
                        return None;
                    };
                    Some(text.text())
                })
                .collect();
            (xref.target().to_owned(), xref.target_is_local(), label)
        })
        .collect()
}

fn owned(expected: &[(&str, bool, &str)]) -> Vec<(String, bool, String)> {
    expected
        .iter()
        .map(|&(target, local, label)| (target.to_owned(), local, label.to_owned()))
        .collect()
}

/// The 1-based column of `needle` in `line`.
fn column(line: &str, needle: &str) -> Result<u32, Box<dyn std::error::Error>> {
    let index = line.find(needle).ok_or("missing reference")?;
    Ok(u32::try_from(index + 1)?)
}

/// Point a file target at the entry directory, as a static site generator would.
fn site_relative(
    root: &Path,
    reference: &ReferenceContext<'_>,
) -> Result<Option<String>, ProcessorError> {
    let Some((path, fragment)) = reference.target().split_once('#') else {
        return Ok(None);
    };
    if path.is_empty() {
        return Ok(None);
    }
    let directory = reference
        .location()
        .file
        .as_deref()
        .and_then(Path::parent)
        .ok_or("the reference has no file")?;
    let relative = directory.strip_prefix(root)?;
    if relative.as_os_str().is_empty() {
        return Ok(None);
    }
    let prefix = relative
        .components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/");
    Ok(Some(format!("{prefix}/{path}#{fragment}")))
}

#[test]
fn included_references_are_rewritten_relative_to_their_own_file() -> TestResult {
    let temp = tempfile::tempdir()?;
    let root = temp.path().canonicalize()?;
    std::fs::create_dir(root.join("chapters"))?;
    let main = root.join("index.adoc");
    let chapter = root.join("chapters").join("intro.adoc");
    let main_line = "See xref:install.adoc#setup[Setup].";
    let chapter_line = "Read xref:usage.adoc#basics[] and <<_introduction>>.";
    std::fs::write(
        &main,
        format!("= Guide\n\n{main_line}\n\ninclude::chapters/intro.adoc[]\n"),
    )?;
    std::fs::write(&chapter, format!("== Introduction\n\n{chapter_line}\n"))?;
    let calls = Calls::default();
    let mut ordinary = Registry::builder();
    let recorder = Arc::clone(&calls);
    ordinary.register(Extension::reference_normalizer(
        "site-paths",
        move |reference: &ReferenceContext<'_>| {
            record(&recorder, reference)?;
            site_relative(&root, reference)
        },
    ))?;
    let ordinary = ordinary.build();
    // Registering block macros or styles selects the source-order reader. Its
    // normalizers must see the same targets and locations.
    let mut ordered = Registry::builder();
    ordered.extend(&ordinary)?.always_read_in_source_order();
    let ordered = ordered.build();
    let expected_calls = vec![
        (
            "install.adoc#setup".to_owned(),
            Some(main.clone()),
            3,
            column(main_line, "xref:")?,
        ),
        (
            "usage.adoc#basics".to_owned(),
            Some(chapter.clone()),
            3,
            column(chapter_line, "xref:")?,
        ),
        (
            "_introduction".to_owned(),
            Some(chapter.clone()),
            3,
            column(chapter_line, "<<")?,
        ),
    ];
    let expected_xrefs = owned(&[
        ("install.adoc#setup", false, "Setup"),
        ("chapters/usage.adoc#basics", false, ""),
        ("_introduction", true, ""),
    ]);
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        for registry in [&ordinary, &ordered] {
            let options = Options::builder()
                .with_compatibility_mode(mode)
                .with_safe_mode(SafeMode::Unsafe)
                .with_extension_registry(registry.clone())
                .build()?;
            let parsed = acdc_parser::parse_file(&main, &options)?;
            assert_eq!(recorded(&calls)?, expected_calls, "{mode:?}");
            assert_eq!(xrefs(&parsed), expected_xrefs, "{mode:?}");
            assert!(missing_targets(parsed.warnings()).is_empty(), "{mode:?}");
        }
    }
    Ok(())
}

#[test]
fn normalized_targets_use_normal_resolution_and_preserve_authored_labels() -> TestResult {
    let mut builder = Registry::builder();
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&calls);
    builder.register(Extension::reference_normalizer(
        "aliases",
        move |reference: &ReferenceContext<'_>| {
            counter.fetch_add(1, Ordering::Relaxed);
            Ok(Some(
                match reference.target() {
                    "old#intro" => "step-two",
                    "elsewhere" => "other.adoc#intro",
                    "gone" => "missing",
                    other => return Err(format!("unexpected target {other}").into()),
                }
                .to_owned(),
            ))
        },
    ))?;
    builder.register(Extension::reference_normalizer(
        "anchors",
        |reference: &ReferenceContext<'_>| {
            Ok((reference.target() == "step-two").then(|| "intro".to_owned()))
        },
    ))?;
    let registry = builder.build();
    let source = r"See <<old#++intro++,Explicit>> and xref:old#intro[].
xref:elsewhere[] <<gone>> xref:https://example.org/pass:[a]#b[Remote] <<//host/a#b,Remote>>.
\xref:escaped[] and \<<escaped>>.

[[intro]]
== Introduction";
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        let initial = calls.load(Ordering::Relaxed);
        let ordinary = acdc_parser::parse(source, &options)?;
        assert!(
            xrefs(&ordinary)
                .iter()
                .any(|(target, local, _)| target == "old#intro" && !local)
        );
        let options = options
            .into_builder()
            .with_extension_registry(registry.clone())
            .build()?;
        let parsed = acdc_parser::parse(source, &options)?;
        assert_eq!(calls.load(Ordering::Relaxed) - initial, 4);
        assert_eq!(
            xrefs(&parsed),
            owned(&[
                ("intro", true, "Explicit"),
                ("intro", true, ""),
                ("other.adoc#intro", false, ""),
                ("missing", true, ""),
                ("https://example.org/a#b", false, "Remote"),
                ("//host/a#b", false, "Remote"),
            ])
        );
        assert_eq!(missing_targets(parsed.warnings()), ["missing"]);
    }
    Ok(())
}

#[derive(Clone)]
struct Aliases;

impl ReferenceNormalizer for Aliases {
    fn normalize(
        &mut self,
        reference: &ReferenceContext<'_>,
    ) -> Result<Option<String>, ProcessorError> {
        Ok((reference.target() == "old").then(|| "step-two".to_owned()))
    }
}

fn aliases() -> Result<Registry, RegistrationError> {
    let mut builder = Registry::builder();
    builder.register(Extension::reference_normalizer("aliases", Aliases))?;
    Ok(builder.build())
}

fn anchors() -> Result<Registry, RegistrationError> {
    let mut builder = Registry::builder();
    builder.register(Extension::reference_normalizer(
        "anchors",
        |reference: &ReferenceContext<'_>| {
            Ok((reference.target() == "step-two").then(|| "intro".to_owned()))
        },
    ))?;
    Ok(builder.build())
}

#[test]
fn composed_registries_run_normalizers_in_registration_order() -> TestResult {
    let source = "See <<old>>.\n\n[[intro]]\n== Introduction";
    let calls = Calls::default();
    for (first, second, target) in [
        (aliases()?, anchors()?, "intro"),
        (anchors()?, aliases()?, "step-two"),
    ] {
        let mut builder = Registry::builder();
        builder.extend(&first)?.extend(&second)?;
        let recorder = Arc::clone(&calls);
        builder.register(Extension::reference_normalizer(
            "last",
            move |reference: &ReferenceContext<'_>| {
                record(&recorder, reference)?;
                Ok(None)
            },
        ))?;
        let options = Options::builder()
            .with_extension_registry(builder.build())
            .build()?;
        let parsed = acdc_parser::parse(source, &options)?;
        let seen = recorded(&calls)?
            .into_iter()
            .map(|(target, ..)| target)
            .collect::<Vec<_>>();
        assert_eq!(seen, [target]);
        assert_eq!(xrefs(&parsed), owned(&[(target, true, "")]));
    }
    Ok(())
}

#[test]
fn uri_and_network_targets_skip_the_remaining_normalizers() -> TestResult {
    let source = "xref:https://example.org/guide#intro[Remote] <<//host/guide#intro,Share>> \
                  xref:guide.adoc#intro[Guide] xref:mirror.adoc#intro[Mirror]\n\n\
                  [[intro]]\n== Introduction";
    let (first_calls, second_calls) = (Calls::default(), Calls::default());
    let mut builder = Registry::builder();
    let recorder = Arc::clone(&first_calls);
    builder.register(Extension::reference_normalizer(
        "mirror",
        move |reference: &ReferenceContext<'_>| {
            record(&recorder, reference)?;
            Ok((reference.target() == "mirror.adoc#intro")
                .then(|| "https://mirror.example.org/guide#intro".to_owned()))
        },
    ))?;
    let recorder = Arc::clone(&second_calls);
    builder.register(Extension::reference_normalizer(
        "chapters",
        move |reference: &ReferenceContext<'_>| {
            record(&recorder, reference)?;
            Ok(Some(format!("chapters/{}", reference.target())))
        },
    ))?;
    let registry = builder.build();
    for (force_local, local) in [
        (false, ("chapters/guide.adoc#intro", false)),
        (true, ("intro", true)),
    ] {
        let options = Options::builder()
            .with_force_local_file_xrefs(force_local)
            .with_extension_registry(registry.clone())
            .build()?;
        let parsed = acdc_parser::parse(source, &options)?;
        let targets = |calls: &Calls| -> Result<Vec<String>, Box<dyn std::error::Error>> {
            Ok(recorded(calls)?
                .into_iter()
                .map(|(target, ..)| target)
                .collect())
        };
        assert_eq!(
            targets(&first_calls)?,
            ["guide.adoc#intro", "mirror.adoc#intro"]
        );
        assert_eq!(targets(&second_calls)?, ["guide.adoc#intro"]);
        assert_eq!(
            xrefs(&parsed),
            owned(&[
                ("https://example.org/guide#intro", false, "Remote"),
                ("//host/guide#intro", false, "Share"),
                (local.0, local.1, "Guide"),
                ("https://mirror.example.org/guide#intro", false, "Mirror"),
            ])
        );
    }
    Ok(())
}

#[test]
fn force_local_file_xrefs_applies_after_the_last_normalizer() -> TestResult {
    let source = "<<old.adoc#intro>> <<old.adoc#outro>> xref:old.adoc#share[]\n\n\
                  [[intro]]\n== Introduction";
    let calls = Calls::default();
    let mut builder = Registry::builder();
    let recorder = Arc::clone(&calls);
    builder.register(Extension::reference_normalizer(
        "moves",
        move |reference: &ReferenceContext<'_>| {
            record(&recorder, reference)?;
            Ok(match reference.target() {
                "old.adoc#intro" => Some("new.adoc#intro".to_owned()),
                "old.adoc#share" => Some("//host/new#share".to_owned()),
                _ => None,
            })
        },
    ))?;
    let options = Options::builder()
        .with_force_local_file_xrefs(true)
        .with_extension_registry(builder.build())
        .build()?;
    let parsed = acdc_parser::parse(source, &options)?;
    let seen = recorded(&calls)?
        .into_iter()
        .map(|(target, ..)| target)
        .collect::<Vec<_>>();
    // The normalizer sees the file-qualified targets before they become local.
    assert_eq!(seen, ["old.adoc#intro", "old.adoc#outro", "old.adoc#share"]);
    assert_eq!(
        xrefs(&parsed),
        owned(&[
            ("intro", true, ""),
            ("outro", true, ""),
            ("//host/new#share", false, ""),
        ])
    );
    assert_eq!(missing_targets(parsed.warnings()), ["outro"]);
    Ok(())
}

#[test]
fn normalizer_failure_points_to_the_original_included_reference() -> TestResult {
    let temp = tempfile::tempdir()?;
    let main = temp.path().join("main.adoc");
    let child = temp.path().join("chapter.adoc");
    std::fs::write(&main, "= Test\n\ninclude::chapter.adoc[]\n")?;
    std::fs::write(&child, "Text.\n\nSee xref:old#pass:[bad][Label].\n")?;
    let mut builder = Registry::builder();
    builder.register(Extension::reference_normalizer(
        "reject",
        |reference: &ReferenceContext<'_>| Err(format!("rejected {}", reference.target()).into()),
    ))?;
    let ordinary = builder.build();
    let mut ordered = Registry::builder();
    ordered.extend(&ordinary)?.always_read_in_source_order();
    for registry in [ordinary, ordered.build()] {
        let options = Options::builder()
            .with_safe_mode(SafeMode::Unsafe)
            .with_extension_registry(registry)
            .build()?;
        let Err(error) = acdc_parser::parse_file(&main, &options) else {
            return Err("expected a located extension error".into());
        };
        assert_eq!(error.kind(), ErrorKind::Extension);
        let source = error.location().ok_or("missing normalizer location")?;
        assert_eq!(error.to_string(), format!("Extension error at {source}"));
        assert_eq!(
            std::error::Error::source(&error).map(ToString::to_string),
            Some("rejected old#bad".into())
        );
        assert_eq!(source.file.as_deref(), Some(child.as_path()));
        assert_eq!(
            (source.location.start.line, source.location.start.column),
            (3, 5)
        );
    }
    Ok(())
}

#[test]
fn duplicate_names_are_rejected_before_the_builder_changes() -> TestResult {
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&calls);
    let mut builder = Registry::builder();
    builder.register(Extension::reference_normalizer(
        "count",
        move |_: &ReferenceContext<'_>| {
            counter.fetch_add(1, Ordering::Relaxed);
            Ok(None)
        },
    ))?;
    assert_eq!(
        builder
            .register(Extension::reference_normalizer(
                "count",
                |_: &ReferenceContext<'_>| Ok(None)
            ))
            .err(),
        Some(RegistrationError::Duplicate {
            kind: ExtensionKind::ReferenceNormalizer,
            name: "count".into()
        })
    );
    assert_eq!(
        builder
            .register(Extension::reference_normalizer(
                "1st",
                |_: &ReferenceContext<'_>| Ok(None)
            ))
            .err(),
        Some(RegistrationError::InvalidName("1st".into()))
    );
    let counting = builder.build();
    assert!(!counting.is_empty());
    let mark = || {
        |_: &InlineInvocation<'_>, _: &mut InlineConversionContext<'_>| {
            Ok(InlineSpec::Text(String::new()))
        }
    };
    let mut other = Registry::builder();
    other
        .register(Extension::inline_macro_with_factory(
            "mark",
            InlineMatcher::Short,
            mark,
        ))?
        .extend(&counting)?;
    let other = other.build();
    let mut selected = Registry::builder();
    selected.extend(&counting)?;
    assert_eq!(
        selected.extend(&other).err(),
        Some(RegistrationError::Duplicate {
            kind: ExtensionKind::ReferenceNormalizer,
            name: "count".into()
        })
    );
    // The rejected registry added nothing: its inline macro is still free, and
    // the normalizer runs once.
    selected.register(Extension::inline_macro_with_factory(
        "mark",
        InlineMatcher::Short,
        mark,
    ))?;
    let options = Options::builder()
        .with_extension_registry(selected.build())
        .build()?;
    let parsed = acdc_parser::parse("<<one>>", &options)?;
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert_eq!(missing_targets(parsed.warnings()), ["one"]);
    Ok(())
}

#[test]
fn each_parse_gets_fresh_normalizers_shared_by_title_copies() -> TestResult {
    let mut builder = Registry::builder();
    let mut ordinal = 0;
    builder.register(Extension::reference_normalizer(
        "ordered",
        move |_: &ReferenceContext<'_>| {
            ordinal += 1;
            Ok(Some(format!("part.adoc#entry-{ordinal}")))
        },
    ))?;
    let options = Options::builder()
        .with_extension_registry(builder.build())
        .with_force_local_file_xrefs(true)
        .build()?;
    // A section's title also appears in the TOC and reference catalog.
    for _ in 0..2 {
        let parsed = acdc_parser::parse("== See <<one>>\n\nxref:two[]", &options)?;
        assert_eq!(missing_targets(parsed.warnings()), ["entry-1", "entry-2"]);
        let Some(BlockKind::Section(section)) =
            parsed.document().blocks().next().map(BlockRef::kind)
        else {
            return Err("expected a section".into());
        };
        assert_eq!(
            section
                .metadata()
                .id()
                .ok_or("missing section ID")?
                .as_str(),
            "_see_entry_1"
        );
        let toc = parsed
            .document()
            .toc_entries()
            .next()
            .ok_or("missing TOC entry")?;
        assert_eq!(toc.title(), section.title());
        assert!(
            section
                .title()
                .ok_or("missing section title")?
                .inlines()
                .any(|n| matches!(n.kind(),InlineKind::CrossReference(x) if x.target()=="entry-1"))
        );
    }
    Ok(())
}
