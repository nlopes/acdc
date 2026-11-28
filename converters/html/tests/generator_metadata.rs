use acdc_converters_core::{
    Converter as _, Diagnostics, GeneratorMetadata, Options, WarningSource,
};
use acdc_converters_html::{Converter, HtmlVariant};
use acdc_parser::{Options as ParserOptions, parse};

type Error = Box<dyn std::error::Error>;

#[rstest::rstest]
#[case::name_and_version(
    GeneratorMetadata::new("acdc", "9.8.7"),
    Some(r#"<meta name="generator" content="acdc v9.8.7">"#)
)]
#[case::name_only(
    GeneratorMetadata::new("my-tool", ""),
    Some(r#"<meta name="generator" content="my-tool">"#)
)]
#[case::unset(GeneratorMetadata::default(), None)]
fn generator_meta_tag_uses_the_caller_metadata(
    #[case] generator: GeneratorMetadata,
    #[case] expected: Option<&str>,
    #[values(HtmlVariant::Standard, HtmlVariant::Semantic)] variant: HtmlVariant,
) -> Result<(), Error> {
    let parsed = parse("= Title\n\nBody\n", &ParserOptions::builder().build()?)?;
    let converter = Converter::new_with_variant(
        Options::builder().generator_metadata(generator).build(),
        ParserOptions::builder(),
        variant,
    )?;
    let mut output = Vec::new();
    let mut warnings = Vec::new();
    let warning_source = WarningSource::new("html");
    converter.write_to(
        parsed.document(),
        &mut output,
        None,
        None,
        &mut Diagnostics::new(&warning_source, &mut warnings),
    )?;
    let output = String::from_utf8(output)?;
    let generator_tag = output
        .lines()
        .find(|line| line.contains(r#"<meta name="generator""#));
    assert_eq!(generator_tag, expected, "{output}");
    Ok(())
}
