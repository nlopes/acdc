use std::{error::Error, path::Path};

use acdc_converters_core::{
    Converter as _, Diagnostics, GeneratorMetadata, Options, WarningSource,
};
use acdc_converters_dev::fixtures::{FixtureOutput, parse_fixture_in_mode};
use acdc_converters_manpage::Converter;
use acdc_parser::{CompatibilityMode, DocumentAttributes, Options as ParserOptions, SafeMode};

pub(crate) fn render(
    path: &Path,
    embedded: bool,
    mode: CompatibilityMode,
) -> Result<FixtureOutput, Box<dyn Error>> {
    let parsed = parse_fixture_in_mode(path, mode)?;
    let doc = parsed.document();
    let converter = Converter::new(
        Options::builder()
            .safe_mode(SafeMode::Unsafe)
            .generator_metadata(GeneratorMetadata::new("acdc", "0.1.0"))
            .embedded(embedded)
            .build(),
        ParserOptions::builder()
            .with_compatibility_mode(mode)
            .with_safe_mode(SafeMode::Unsafe)
            .with_attributes(DocumentAttributes::from(doc.attributes()).into_inputs()),
    )?;
    let mut output = Vec::new();
    let mut warnings = Vec::new();
    let source = WarningSource::new("manpage");
    converter.write_to(
        doc,
        &mut output,
        Some(path),
        None,
        &mut Diagnostics::new(&source, &mut warnings),
    )?;
    Ok(FixtureOutput { output, warnings })
}
