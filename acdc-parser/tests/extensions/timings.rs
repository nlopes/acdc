use acdc_parser::{
    ErrorKind, NestingLimits, Options, ParseTimings,
    extensions::{
        BlockBuilder, DocumentEditor, Extension, ExtensionKind, MacroExecutionContext,
        MacroInvocation, RawBlockContext, RawBlockInput, ReferenceContext, Registry,
    },
    parse, parse_file, parse_from_reader, parse_inline,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn check_stages(timing: &ParseTimings, read: bool, preprocess: bool) {
    assert!(timing.parse.is_some());
    assert_eq!(timing.read.is_some(), read);
    assert_eq!(timing.preprocess.is_some(), preprocess);
    assert!(
        timing.total
            >= timing.read.unwrap_or_default()
                + timing.preprocess.unwrap_or_default()
                + timing.parse.unwrap_or_default()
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

#[test]
fn failure_timings_stop_at_the_last_attempted_stage() -> TestResult {
    use std::error::Error as _;
    let options = Options::builder()
        .with_timings(true)
        .with_nesting_limits(NestingLimits {
            block: 1,
            ..NestingLimits::default()
        })
        .build()?;
    let directory = tempfile::tempdir()?;
    let missing = directory.path().join("missing.adoc");
    let error = parse_file(&missing, &options)
        .err()
        .ok_or("expected parse failure")?;
    assert_eq!(error.kind(), ErrorKind::Io);
    assert!(
        error
            .source()
            .ok_or("missing I/O cause")?
            .is::<std::io::Error>()
    );
    let timings = error.timings().ok_or("missing read timings")?;
    assert!(timings.read.ok_or("read")? <= timings.total);
    assert!(timings.preprocess.is_none() && timings.parse.is_none());

    let input = directory.path().join("entry.adoc");
    std::fs::write(&input, "include::child.adoc[]\n")?;
    std::fs::write(directory.path().join("child.adoc"), "Too long.\n")?;
    let limited = options
        .clone()
        .into_builder()
        .with_safe_mode(acdc_parser::SafeMode::Safe)
        .with_max_total_include_bytes(1)
        .build()?;
    let error = parse_file(&input, &limited)
        .err()
        .ok_or("expected include limit failure")?;
    let timings = error.timings().ok_or("missing preprocessing timings")?;
    assert!(timings.preprocess.ok_or("preprocess")? <= timings.total);
    assert!(timings.read.is_some() && timings.parse.is_none());

    let source = "====\nNested.\n====\n";
    let plain = options.clone().into_builder().with_timings(false).build()?;
    let original = parse(source, &plain)
        .err()
        .ok_or("expected parse failure")?;
    assert!(original.timings().is_none());
    let error = parse(source, &options)
        .err()
        .ok_or("expected parse failure")?;
    assert_eq!(error.kind(), ErrorKind::ResourceLimit);
    assert_eq!(error.advice(), original.advice());
    assert_eq!(error.location(), original.location());
    assert_eq!(error.to_string(), original.to_string());
    assert_eq!(format!("{error:?}"), format!("{original:?}"));
    check_stages(error.timings().ok_or("missing parse timings")?, false, true);
    Ok(())
}

#[test]
fn processor_timings_include_failures() -> TestResult {
    let mut builder = Registry::builder();
    builder.register(Extension::raw_block(
        "example",
        [RawBlockContext::Listing],
        |input: RawBlockInput<'_>| Ok(Some(BlockBuilder::paragraph(input.body.to_string()))),
    ))?;
    builder.register(Extension::reference_normalizer(
        "aliases",
        |reference: &ReferenceContext<'_>| {
            Ok((reference.target() == "alias").then(|| "actual".to_owned()))
        },
    ))?;
    builder.register(Extension::tree_processor(
        "fail",
        |_: &mut DocumentEditor<'_>| Err("processor failure".into()),
    ))?;
    let registry = builder.build();

    let options = Options::builder()
        .with_extension_registry(registry.clone())
        .with_timings(true)
        .build()?;
    let source = "[#actual]\n[example]\n----\ntext\n----\n\nSee <<alias>>.";
    for error in [
        parse(source, &options).err(),
        registry.start_session(source, &options).err(),
    ] {
        let error = error.ok_or("expected processor failure")?;
        assert_eq!(error.kind(), ErrorKind::Extension);
        let timings = error.timings().ok_or("timings")?;
        let entries: Vec<_> = timings
            .processors()
            .iter()
            .map(|p| (p.kind, p.name.as_str(), p.calls))
            .collect();
        assert_eq!(
            entries,
            [
                (ExtensionKind::BlockStyle, "example", 1),
                (ExtensionKind::ReferenceNormalizer, "aliases", 1),
                (ExtensionKind::TreeProcessor, "fail", 1),
            ]
        );
        assert!(
            timings
                .processors()
                .iter()
                .all(|p| p.elapsed <= timings.total)
        );
    }
    let fragment = parse_inline("<<alias>>", &options)?;
    let timings = fragment.timings().ok_or("inline timings")?;
    assert_eq!(timings.processors().len(), 1);
    assert_eq!(
        timings
            .processors()
            .first()
            .ok_or("missing processor")?
            .kind,
        ExtensionKind::ReferenceNormalizer
    );
    Ok(())
}

#[test]
fn processor_timings_aggregate_only_within_one_parse() -> TestResult {
    let mut builder = Registry::builder();
    builder.register(Extension::block_macro(
        "demo",
        |call: &MacroInvocation<'_>, _: &mut MacroExecutionContext| {
            Ok(BlockBuilder::paragraph(call.target.to_string()).into())
        },
    ))?;
    let options = Options::builder()
        .with_extension_registry(builder.build())
        .with_timings(true)
        .build()?;
    for (source, calls) in [("demo::one[]\n\ndemo::two[]", 2), ("demo::three[]", 1)] {
        let parsed = parse(source, &options)?;
        let timings = parsed.timings().ok_or("macro timings")?;
        assert_eq!(timings.processors().len(), 1);
        assert_eq!(
            timings
                .processors()
                .first()
                .ok_or("missing processor")?
                .name,
            "demo"
        );
        assert_eq!(
            timings
                .processors()
                .first()
                .ok_or("missing processor")?
                .calls,
            calls
        );
    }
    let plain = parse("Plain", &options)?;
    assert!(plain.timings().ok_or("timings")?.processors().is_empty());
    Ok(())
}
