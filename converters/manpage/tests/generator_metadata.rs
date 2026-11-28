use acdc_converters_core::{
    Converter as _, Diagnostics, GeneratorMetadata, Options, WarningSource,
};
use acdc_converters_manpage::Converter;
use acdc_parser::{Options as ParserOptions, parse};

type Error = Box<dyn std::error::Error>;

const SOURCE: &str =
    "= tool(1)\n:doctype: manpage\n\n== NAME\n\ntool - does things\n\n== SYNOPSIS\n\ntool\n";

#[rstest::rstest]
#[case::name_and_version(
    GeneratorMetadata::new("acdc", "9.8.7"),
    Some(r#".\" Generator: acdc 9.8.7"#)
)]
#[case::name_only(
    GeneratorMetadata::new("my-tool", ""),
    Some(r#".\" Generator: my-tool"#)
)]
#[case::unset(GeneratorMetadata::default(), None)]
fn generator_comment_uses_the_caller_metadata(
    #[case] generator: GeneratorMetadata,
    #[case] expected: Option<&str>,
) -> Result<(), Error> {
    let parsed = parse(SOURCE, &ParserOptions::builder().build()?)?;
    let converter = Converter::new(
        Options::builder().generator_metadata(generator).build(),
        ParserOptions::builder(),
    )?;
    let mut output = Vec::new();
    let mut warnings = Vec::new();
    let warning_source = WarningSource::new("manpage");
    converter.write_to(
        parsed.document(),
        &mut output,
        None,
        None,
        &mut Diagnostics::new(&warning_source, &mut warnings),
    )?;
    let output = String::from_utf8(output)?;
    let generator_line = output
        .lines()
        .find(|line| line.starts_with(r#".\" Generator:"#));
    assert_eq!(generator_line, expected, "{output}");
    Ok(())
}
