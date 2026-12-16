//! Refresh the font metadata embedded in the PDF renderer.

use std::{error::Error, fs, path::Path};

use typst::{foundations::Bytes, text::Font};

fn main() -> Result<(), Box<dyn Error>> {
    let mut rows = Vec::new();
    for (file, bytes) in acdc_pdf_theme::embedded_fonts().iter().enumerate() {
        for font in Font::iter(Bytes::new(*bytes)) {
            let row = (file, font.index(), font.info());
            rows.push(serde_json::to_string(&row)?);
        }
    }
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/bundled-fonts.json");
    fs::write(path, format!("[\n  {}\n]\n", rows.join(",\n  ")))?;
    Ok(())
}
