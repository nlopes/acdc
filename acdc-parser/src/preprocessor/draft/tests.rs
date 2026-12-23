use std::{
    error::Error,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use super::Preprocessor;
use crate::{
    CompatibilityMode, IncludeLoader, IncludeSource, IncludeSourceTarget, Options, SafeMode,
    document_attribute::InputKind,
};

type TestResult = Result<(), Box<dyn Error>>;

#[test]
fn definitions_only_see_processor_inputs_and_earlier_active_definitions() -> TestResult {
    let options = Options::builder()
        .with_compatibility_mode(CompatibilityMode::Draft)
        .with_attribute("locked", "caller")
        .with_attribute("absent", false)
        .with_attribute("max-include-depth", false)
        .with_default_attribute("soft", "seed")
        .with_default_attribute("removed", "seed")
        .build()?
        .prepare_for_parse(InputKind::String);
    let source = concat!(
        "= Title\n:flag:\nifdef::flag[document]\nifdef::doctitle[header]\n",
        "def::Flag[]\nifdef::FLAG[shown]\nundef::fLaG[]\nifdef::flag[obsolete]\n",
        "def::captured[  {soft}  ]\t\n",
        "def::soft[changed]\nundef::removed[]\n",
        "undef::locked[]\ndef::locked[changed]\ndef::absent[]\n",
        "ifdef::absent,removed[]\nundef::soft[]\ndef::excluded[]\nendif::other[]\n",
        "def::max-include-depth[2]\nifdef::max-include-depth[revived]\n",
        "ifdef::excluded[excluded]\nifdef::locked+soft[active]\n",
        "ifeval::['{locked}/{captured}/{soft}' == 'caller/seed/changed']\n",
        "values\nendif::[]\nifdef::safe-mode-secure[secure]\n",
    );
    let warnings = Rc::default();
    let result = Preprocessor::process(source, &options, Rc::clone(&warnings))?;
    assert_eq!(
        result.text,
        "= Title\n:flag:\nshown\nactive\nvalues\nsecure"
    );
    assert!(warnings.borrow().is_empty());
    Ok(())
}

#[test]
fn comments_and_blocks_cannot_hide_or_create_directives() -> TestResult {
    let reads = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&reads);
    let directory = tempfile::tempdir()?;
    let options = Options::builder()
        .with_compatibility_mode(CompatibilityMode::Draft)
        .with_safe_mode(SafeMode::Safe)
        .with_base_dir(directory.path())
        .with_attribute("attribute-missing", "drop-line")
        .with_include_loader(IncludeLoader::custom(move |target: &IncludeSourceTarget| {
            assert!(matches!(target, IncludeSourceTarget::File(file) if file.ends_with("notes-{missing}.adoc")));
            count.fetch_add(1, Ordering::Relaxed);
            Ok(IncludeSource::from_string("def::skipped[]\nselected\ndef::child[]\nifdef::child[]"))
        }))
        .build()?
        .prepare_for_parse(InputKind::String);
    let source = concat!(
        "////\ndef::file[notes]\ndef::selection[2..4]\n",
        "include::{file}-{missing}.adoc[lines={selection}]\n",
        "// include::notes.adoc[]\n\\include::notes.adoc[]\n////\n",
        "endif::unrelated[]\nifdef::skipped[hidden]\n",
        "----\nifdef::child[listing]\n----\n",
        "|===\na|include::unused.adoc[]\nifdef::child[table]\n|===\n",
        "ifdef::child[include::unused.adoc[]]\n",
    );
    let warnings = Rc::default();
    let result = Preprocessor::process(source, &options, Rc::clone(&warnings))?;
    assert_eq!(reads.load(Ordering::Relaxed), 1);
    assert_eq!(
        result.text,
        concat!(
            "////\nselected\n// include::notes.adoc[]\ninclude::notes.adoc[]\n////\n",
            "----\nlisting\n----\n|===\na|include::unused.adoc[]\ntable\n|===\n",
            "include::unused.adoc[]",
        )
    );
    let child = result.source_ranges.get(1).ok_or("missing child")?;
    assert_eq!(child.start_line, 2);
    assert_eq!(
        child.file,
        Some(directory.path().join("notes-{missing}.adoc"))
    );
    assert_eq!(
        result
            .source_ranges
            .get(2)
            .ok_or("missing parent")?
            .start_line,
        5
    );
    assert_eq!(
        result
            .conditionals
            .first()
            .ok_or("missing conditional")?
            .end_line,
        Some(8)
    );
    let warnings = warnings.borrow();
    assert_eq!(warnings.len(), 1);
    let location = warnings
        .first()
        .ok_or("missing warning")?
        .source_location()
        .ok_or("missing warning location")?;
    assert_eq!(location.location.start.line, 4);
    assert_eq!(location.file, child.file);
    Ok(())
}

#[test]
fn verse_and_quote_pass_the_same_physical_lines_with_their_origins() -> TestResult {
    let options = Options::builder()
        .with_compatibility_mode(CompatibilityMode::Draft)
        .build()?;
    for style in ["verse", "quote"] {
        let input = format!("[{style}]\n____\ndef::a[]\n// Hello\nifdef::a[World]\n____");
        let output = Preprocessor::process(&input, &options, Rc::default())?;
        assert_eq!(
            output.text,
            format!("[{style}]\n____\n// Hello\nWorld\n____")
        );
        let hello = output.source_ranges.get(1).ok_or("missing comment")?;
        assert_eq!(hello.start_line, 4);
        assert!(output.text[hello.start_offset..].starts_with("// Hello"));
        assert!(input[hello.source_start_offset..].starts_with("// Hello"));
        assert_eq!(
            output
                .source_ranges
                .last()
                .ok_or("missing closing fence")?
                .start_line,
            6
        );
    }
    Ok(())
}

#[test]
fn invalid_lines_are_preserved_and_unmatched_ends_are_omitted() -> TestResult {
    let options = Options::builder()
        .with_compatibility_mode(CompatibilityMode::Draft)
        .build()?;
    let broken =
        "ifdef::[]\nifdef::a,b+c[no]\ndef::-bad[]\nundef::x[value]\ninclude:: bad[]\nendif::x[bad]";
    let input = format!("{broken}\nendif::[]\n\\def::x[]\nifdef::x[bad]\n ifdef::x[ordinary]\nend");
    let warnings = Rc::default();
    let result = Preprocessor::process(&input, &options, Rc::clone(&warnings))?;
    assert_eq!(
        result.text,
        format!("{broken}\ndef::x[]\n ifdef::x[ordinary]\nend")
    );
    let lines = warnings
        .borrow()
        .iter()
        .filter_map(|warning| warning.source_location().map(|loc| loc.location.start.line))
        .collect::<Vec<_>>();
    assert_eq!(lines, [1, 2, 3, 4, 5, 6, 7]);
    Ok(())
}
