#![cfg(feature = "images")]

use acdc_converters_core::{Converter as _, Diagnostics, Options, WarningSource};
use acdc_converters_terminal::{Capabilities, Converter};
use acdc_parser::{Options as ParserOptions, SafeMode, parse};

type Error = Box<dyn std::error::Error>;

fn render(input: &str) -> Result<String, Error> {
    let parsed = parse(input, &ParserOptions::default())?;
    let options = Options::builder().safe_mode(SafeMode::Unsafe).build();
    let converter = Converter::new(options, ParserOptions::builder())?
        .with_terminal_width(80)
        .with_terminal_capabilities(Capabilities {
            unicode: true,
            osc8_links: false,
            kitty_graphics: true,
        })
        .with_terminal_cell_size(10, 20);
    let source = WarningSource::new("terminal");
    let mut warnings = Vec::new();
    let mut output = Vec::new();
    converter.write_to(
        parsed.document(),
        &mut output,
        None,
        None,
        &mut Diagnostics::new(&source, &mut warnings),
    )?;
    assert!(warnings.is_empty(), "{warnings:?}");
    Ok(String::from_utf8(output)?)
}

#[test]
fn index_section_does_not_display_images_twice() -> Result<(), Error> {
    let image = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../acdc-parser/fixtures/samples/book-starter/images/cover.jpeg"
    );
    let input = format!("= Image\n\nimage::{image}[Cover,20,20]\n");
    let control = render(&input)?;
    let indexed = render(&format!("{input}\n[index]\n== Index\n"))?;

    assert_eq!(
        control.matches("\x1b_Ga=T").count(),
        1,
        "the control must display an image"
    );
    assert_eq!(indexed.matches("\x1b_Ga=T").count(), 1);
    assert_eq!(
        indexed.matches('\u{10EEEE}').count(),
        control.matches('\u{10EEEE}').count()
    );
    Ok(())
}
