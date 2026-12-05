//! A reusable backend starts each conversion with fresh render state.

use acdc_converters_core::{Converter as _, Diagnostics, Options};
use acdc_converters_html::{Converter, HtmlVariant};
use acdc_parser::{Options as ParserOptions, parse};

#[test]
fn repeated_html_conversions_start_fresh_index_counters() -> Result<(), Box<dyn std::error::Error>>
{
    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        let converter = Converter::new_with_variant(
            Options::builder().embedded(true).build(),
            ParserOptions::builder(),
            variant,
        )?;
        let source = "= Document\n:acdc-index:\n\n((Term)). indexterm:[Alias,see=Term]\n\n[index]\n== Index\n\n[index]\n== Another Index";
        let parsed = parse(source, converter.parser_options())?;
        let mut outputs = Vec::new();
        for document in [
            parsed.document(),
            parsed.document(),
            parse(source, converter.parser_options())?.document(),
        ] {
            let mut output = Vec::new();
            let mut warnings = Vec::new();
            let warning_source = converter.warning_source();
            converter.write_to(
                document,
                &mut output,
                None,
                None,
                &mut Diagnostics::new(&warning_source, &mut warnings),
            )?;
            assert!(warnings.is_empty(), "{warnings:?}");
            outputs.push(String::from_utf8(output)?);
        }
        let first = outputs.first().ok_or("missing output")?;
        assert!(first.contains("id=\"_indexterm_0\""));
        for output in &outputs {
            assert_eq!(first, output);
        }
    }
    Ok(())
}
