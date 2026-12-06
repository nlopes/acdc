#![cfg(feature = "images")]

use acdc_converters_core::{Converter as _, Diagnostics, Options, WarningSource};
use acdc_converters_terminal::{Capabilities, Converter};
use acdc_parser::{Options as ParserOptions, SafeMode, parse};
use std::path::Path;

type Error = Box<dyn std::error::Error>;

/// Renders `input` with `imagesdir` set to the book starter's images. A relative target keeps a
/// Windows drive letter out of the block macro.
fn render(input: &str) -> Result<String, Error> {
    let images_dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("acdc-parser")
        .join("fixtures")
        .join("samples")
        .join("book-starter")
        .join("images");
    let parsed = parse(
        input,
        &ParserOptions::builder()
            .with_attribute(
                "imagesdir",
                images_dir.to_str().ok_or("UTF-8 fixture directory")?,
            )
            .build()?,
    )?;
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
    let input = "= Image\n\nimage::cover.jpeg[Cover,20,20]\n";
    let control = render(input)?;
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
