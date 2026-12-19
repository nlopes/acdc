use std::{
    error::Error,
    fs,
    path::{Path, PathBuf},
};

use acdc_converters_core::{Converter as _, Diagnostics, Options, WarningSource};
use acdc_converters_dev::fixtures::{FixtureOutput, parse_fixture_with_options};
use acdc_converters_pdf::{Converter, PdfOptions};
use acdc_parser::{
    CompatibilityMode, DocumentAttributes, Options as ParserOptions, OptionsBuilder, SafeMode,
    ast::DocumentRef,
};

pub(crate) fn converter(builder: OptionsBuilder) -> Result<Converter, Box<dyn Error>> {
    Ok(Converter::new(
        Options::builder().safe_mode(SafeMode::Unsafe).build(),
        builder.with_safe_mode(SafeMode::Unsafe),
    )?)
}

fn fixture_theme(doc: DocumentRef<'_>) -> Option<PathBuf> {
    doc.attributes()
        .get("acdc-pdf-test-theme")
        .and_then(|value| value.text())
        .map(|name| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/themes")
                .join(name)
                .with_extension("yaml")
        })
}

pub(crate) fn render(
    path: &Path,
    mode: CompatibilityMode,
) -> Result<(FixtureOutput, String), Box<dyn Error>> {
    let bootstrap = converter(ParserOptions::builder().with_compatibility_mode(mode))?;
    let parsed = parse_fixture_with_options(path, bootstrap.parser_options())?;
    let doc = parsed.document();
    let directory = tempfile::tempdir()?;
    let typst_path = directory.path().join("fixture.typ");
    let converter = converter(
        ParserOptions::builder()
            .with_compatibility_mode(mode)
            .with_attributes(DocumentAttributes::from(doc.attributes()).into_inputs()),
    )?
    .with_pdf_options(PdfOptions {
        emit_typst: Some(typst_path.clone()),
        theme: fixture_theme(doc),
        ..PdfOptions::default()
    });
    let mut output = Vec::new();
    let mut warnings = Vec::new();
    let source = WarningSource::new("pdf");
    converter.write_to(
        doc,
        &mut output,
        Some(path),
        None,
        &mut Diagnostics::new(&source, &mut warnings),
    )?;
    Ok((
        FixtureOutput { output, warnings },
        fs::read_to_string(typst_path)?,
    ))
}
