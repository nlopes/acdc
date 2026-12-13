use acdc_parser::{
    Options, ParseTimings, extensions::Registry, parse, parse_file, parse_from_reader, parse_inline,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn check_stages(timing: &ParseTimings, read: bool, preprocess: bool) {
    assert_eq!(timing.read.is_some(), read);
    assert_eq!(timing.preprocess.is_some(), preprocess);
    assert!(
        timing.total
            >= timing.read.unwrap_or_default()
                + timing.preprocess.unwrap_or_default()
                + timing.parse
    );
}

#[test]
fn timings_are_per_parse_and_optional() -> TestResult {
    let source = "Hello, *world*.";
    let options = Options::default();
    assert!(parse(source, &options)?.timings().is_none());
    let options = options
        .into_builder()
        .with_timings(true)
        .build()?
        .into_builder()
        .with_strict(true)
        .build()?;
    assert!(options.timings());
    let directory = tempfile::tempdir()?;
    let file = directory.path().join("entry.adoc");
    std::fs::write(&file, source)?;
    check_stages(
        parse(source, &options)?.timings().ok_or("string")?,
        false,
        true,
    );
    check_stages(
        parse_file(&file, &options)?.timings().ok_or("file")?,
        true,
        true,
    );
    check_stages(
        parse_from_reader(source.as_bytes(), &options)?
            .timings()
            .ok_or("reader")?,
        true,
        true,
    );
    check_stages(
        parse_inline(source, &options)?.timings().ok_or("inline")?,
        false,
        false,
    );
    let options = options.into_builder().with_timings(false).build()?;
    assert!(parse_inline(source, &options)?.timings().is_none());
    assert!(parse_file(&file, &options)?.timings().is_none());
    Ok(())
}

#[test]
fn ordered_parsing_includes_preprocessing_in_the_parse_stage() -> TestResult {
    let mut builder = Registry::builder();
    builder.always_read_in_source_order();
    let registry = builder.build();
    let options = Options::builder()
        .with_timings(true)
        .with_extension_registry(registry.clone())
        .build()?;
    let source = "ifdef::missing[]\nSkip.\nendif::[]\n\nText.";
    let parsed = parse_from_reader(source.as_bytes(), &options)?;
    check_stages(parsed.timings().ok_or("ordered reader")?, true, false);
    let parsed = registry.start_session(source, &options)?.finish()?;
    check_stages(parsed.timings().ok_or("explicit session")?, false, false);
    Ok(())
}
