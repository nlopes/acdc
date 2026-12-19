//! Generate expected pdf fixture output with the test adapter.
//! Optional arguments select fixture stems; omit them to generate all fixtures.

use acdc_converters_dev::generate_fixtures::FixtureGenerator;
use acdc_parser::CompatibilityMode;

#[path = "../tests/support/mod.rs"]
mod fixture_support;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arguments = std::env::args().skip(1).collect::<Vec<_>>();
    let names = arguments.iter().map(String::as_str).collect::<Vec<_>>();
    let generator = FixtureGenerator::new("pdf", "typ");
    let generator = if names.is_empty() {
        generator
    } else {
        generator.with_fixtures(&names)
    };
    generator.generate(|subdir, path, output| {
        let mode = if subdir == Some("draft") {
            CompatibilityMode::Draft
        } else {
            CompatibilityMode::Asciidoctor
        };
        let (_, typst) = fixture_support::render(path, mode)?;
        output.extend_from_slice(typst.as_bytes());
        Ok(())
    })
}
