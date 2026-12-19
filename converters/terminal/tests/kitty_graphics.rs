//! Kitty graphics output, checked against Ghostty's terminal emulation.
#![cfg(feature = "images")]

use std::{
    collections::HashMap,
    io::Cursor,
    path::{Path, PathBuf},
};

use acdc_converters_core::{Converter as _, Diagnostics, Options, Warning, WarningSource};
use acdc_converters_terminal::{Capabilities, Converter};
use acdc_parser::{DocumentAttributes, Options as ParserOptions, SafeMode};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use libghostty_vt::{
    RenderState, Terminal,
    alloc::{Allocator, Bytes},
    kitty::graphics::{self, DecodePng, DecodedImage, PlacementIterator},
    render::{CellIterator, RowIterator},
    style::StyleColor,
};

type Error = Box<dyn std::error::Error>;

const PLACEHOLDER: char = '\u{10EEEE}';
const CELL_WIDTH: u32 = 10;
const CELL_HEIGHT: u32 = 20;
const COLS: u16 = 40;
const ROWS: u16 = 12;

const KITTY: Capabilities = Capabilities {
    unicode: true,
    osc8_links: true,
    kitty_graphics: true,
};

fn png(width: u32, height: u32) -> Result<Vec<u8>, image::ImageError> {
    let mut bytes = Vec::new();
    image::RgbaImage::from_pixel(width, height, image::Rgba([200, 30, 30, 255]))
        .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)?;
    Ok(bytes)
}

/// Write `images` and a document with `body` to a new directory.
fn write_document(
    images: &[(&str, &[u8])],
    body: &str,
) -> Result<(tempfile::TempDir, PathBuf), Error> {
    let dir = tempfile::tempdir()?;
    for (name, bytes) in images {
        std::fs::write(dir.path().join(name), bytes)?;
    }
    let document = dir.path().join("doc.adoc");
    std::fs::write(&document, body)?;
    Ok((dir, document))
}

struct Rendered {
    output: Vec<u8>,
    warnings: Vec<Warning>,
}

impl Rendered {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.output).into_owned()
    }

    fn transmissions(&self) -> usize {
        self.text().matches("\x1b_Ga=T").count()
    }
}

fn render_with(
    input: &str,
    source_file: Option<&Path>,
    safe_mode: SafeMode,
    attributes: &[(&str, &str)],
) -> Result<Rendered, Error> {
    let mut parser_options = ParserOptions::builder().with_safe_mode(safe_mode);
    for (name, value) in attributes {
        parser_options = parser_options.with_attribute(*name, *value);
    }
    let parser_options = parser_options.build()?;
    let options = Options::builder().safe_mode(safe_mode).build();
    let parsed = match source_file {
        Some(path) => acdc_parser::parse_file(path, &parser_options)?,
        None => acdc_parser::parse(input, &parser_options)?,
    };
    let converter = Converter::new(
        options,
        ParserOptions::builder().with_attributes(
            DocumentAttributes::from(parsed.document().attributes()).into_inputs(),
        ),
    )?
    .with_terminal_width(usize::from(COLS))
    .with_terminal_capabilities(KITTY)
    .with_terminal_cell_size(CELL_WIDTH, CELL_HEIGHT);
    let mut output = Vec::new();
    let mut warnings = Vec::new();
    let source = WarningSource::new("terminal");
    converter.write_to(
        parsed.document(),
        &mut output,
        source_file,
        None,
        &mut Diagnostics::new(&source, &mut warnings),
    )?;
    Ok(Rendered { output, warnings })
}

fn render(input: &str, source_file: Option<&Path>) -> Result<Rendered, Error> {
    render_with(input, source_file, SafeMode::Unsafe, &[])
}

/// Decodes PNG transmissions for Ghostty with the `image` crate.
struct PngDecoder;

impl DecodePng for PngDecoder {
    fn decode_png<'alloc>(
        &mut self,
        alloc: &'alloc Allocator<'_>,
        data: &[u8],
    ) -> Option<DecodedImage<'alloc>> {
        let image = image::load_from_memory_with_format(data, image::ImageFormat::Png)
            .ok()?
            .to_rgba8();
        let mut bytes = Bytes::new_with_alloc(alloc, image.as_raw().len()).ok()?;
        bytes.copy_from_slice(image.as_raw());
        Some(DecodedImage {
            width: image.width(),
            height: image.height(),
            data: bytes,
        })
    }
}

/// What Ghostty stored and drew after reading the output.
struct Screen {
    /// Virtual placements by image id: (columns, rows, image width, image height).
    placements: HashMap<u32, (u32, u32, u32, u32)>,
    /// Placeholder cells by row: (column, image id, grapheme).
    placeholders: Vec<Vec<(usize, u32, String)>>,
    text: Vec<String>,
}

fn emulate(output: &[u8]) -> Result<Screen, Error> {
    graphics::set_png_decoder(Some(Box::new(PngDecoder)))?;
    let mut terminal = Terminal::new(COLS, ROWS)?;
    terminal.resize(COLS, ROWS, CELL_WIDTH, CELL_HEIGHT)?;
    terminal.set_kitty_image_storage_limit(64 * 1024 * 1024)?;
    // A terminal's line discipline turns "\n" into "\r\n".
    let mut tty = Vec::with_capacity(output.len());
    for byte in output {
        if *byte == b'\n' {
            tty.push(b'\r');
        }
        tty.push(*byte);
    }
    terminal.vt_write(&tty);

    let mut placements = HashMap::new();
    {
        let storage = terminal.kitty_graphics()?;
        let mut iterator = PlacementIterator::new()?;
        let mut iteration = iterator.update(&storage)?;
        while let Some(placement) = iteration.next() {
            let id = placement.image_id()?;
            assert!(
                placement.is_virtual()?,
                "image {id} must be a virtual placement"
            );
            let image = storage.image(id).ok_or("placement without an image")?;
            placements.insert(
                id,
                (
                    placement.columns()?,
                    placement.rows()?,
                    image.width()?,
                    image.height()?,
                ),
            );
        }
    }

    let mut placeholders = Vec::new();
    let mut text = Vec::new();
    let mut render_state = RenderState::new()?;
    let snapshot = render_state.update(&terminal)?;
    let mut rows = RowIterator::new()?;
    let mut cells = CellIterator::new()?;
    let mut row_iteration = rows.update(&snapshot)?;
    while let Some(row) = row_iteration.next() {
        let mut row_placeholders = Vec::new();
        let mut row_text = String::new();
        let mut cell_iteration = cells.update(row)?;
        let mut column = 0;
        while let Some(cell) = cell_iteration.next() {
            let grapheme: String = cell.graphemes()?.iter().collect();
            if grapheme.starts_with(PLACEHOLDER) {
                let StyleColor::Rgb(color) = cell.style()?.fg_color else {
                    return Err("a placeholder cell must have an RGB foreground".into());
                };
                let id = u32::from_be_bytes([0, color.r, color.g, color.b]);
                row_placeholders.push((column, id, grapheme));
                row_text.push('#');
            } else {
                row_text.push_str(if grapheme.is_empty() { " " } else { &grapheme });
            }
            column += 1;
        }
        placeholders.push(row_placeholders);
        text.push(row_text.trim_end().to_owned());
    }
    Ok(Screen {
        placements,
        placeholders,
        text,
    })
}

fn diacritic(index: usize) -> char {
    ['\u{0305}', '\u{030D}', '\u{030E}', '\u{0310}']
        .get(index)
        .copied()
        .unwrap_or('?')
}

#[test]
fn data_uri_images_display_in_secure_mode() -> Result<(), Error> {
    let badge = STANDARD.encode(png(30, 20)?);
    let input = format!(
        ":imagesdir: media\n\nBadge image:DaTa:image/png;BASE64,{badge}[Badge] here.\n\n\
         image::data:image/svg+xml,%3Csvg%20xmlns='http://www.w3.org/2000/svg'%20width='40'%20height='40'%3E%3Crect%20width='40'%20height='40'/%3E%3C/svg%3E[Block]\n"
    );
    let rendered = render_with(&input, None, SafeMode::Secure, &[])?;
    assert!(rendered.warnings.is_empty(), "{:?}", rendered.warnings);
    assert_eq!(rendered.transmissions(), 2);
    let screen = emulate(&rendered.output)?;
    assert_eq!(screen.placements.len(), 2);
    assert_eq!(
        screen.text.first().map(String::as_str),
        Some("Badge ### here.")
    );
    Ok(())
}

#[test]
fn invalid_data_uri_images_report_the_problem_without_the_payload() -> Result<(), Error> {
    let input = "image::data:image/png;base64,broken![Dot]\n";
    let rendered = render_with(input, None, SafeMode::Secure, &[])?;
    assert_eq!(rendered.transmissions(), 0);
    assert!(rendered.text().contains("[Image: Dot]"));
    assert!(!rendered.text().contains("broken!"));
    let [warning] = rendered.warnings.as_slice() else {
        return Err("expected one warning".into());
    };
    assert!(warning.message.contains("invalid base64"));
    assert!(!warning.message.contains("broken!"));
    Ok(())
}

#[test]
fn ghostty_draws_inline_and_block_images() -> Result<(), Error> {
    let (_dir, document) = write_document(
        &[("badge.png", &png(30, 20)?), ("block.png", &png(40, 40)?)],
        "Badge image:badge.png[Badge] here.\n\nimage::block.png[Block]\n",
    )?;

    let rendered = render("", Some(&document))?;
    assert!(rendered.warnings.is_empty(), "{:?}", rendered.warnings);
    assert_eq!(rendered.transmissions(), 2);
    let screen = emulate(&rendered.output)?;

    // The badge is one row of three cells inside the sentence.
    assert_eq!(
        screen.text.first().map(String::as_str),
        Some("Badge ### here.")
    );
    let badge = screen.placeholders.first().ok_or("missing first row")?;
    let badge_id = badge.first().map(|(_, id, _)| *id).ok_or("missing badge")?;
    assert_eq!(screen.placements.get(&badge_id), Some(&(3, 1, 30, 20)));
    for (offset, (column, id, grapheme)) in badge.iter().enumerate() {
        assert_eq!((*column, *id), (6 + offset, badge_id));
        assert_eq!(
            grapheme,
            &format!("{PLACEHOLDER}{}{}", diacritic(0), diacritic(offset))
        );
    }

    // The block image is two rows of four cells.
    let block_rows: Vec<_> = screen
        .placeholders
        .iter()
        .skip(1)
        .filter(|row| !row.is_empty())
        .collect();
    assert_eq!(block_rows.len(), 2, "{:?}", screen.text);
    let block_id = block_rows
        .first()
        .and_then(|row| row.first())
        .map(|(_, id, _)| *id)
        .ok_or("missing block")?;
    assert_ne!(block_id, badge_id);
    assert_eq!(screen.placements.get(&block_id), Some(&(4, 2, 40, 40)));
    for (row_index, row) in block_rows.iter().enumerate() {
        let cells: Vec<_> = row
            .iter()
            .map(|(column, id, grapheme)| (*column, *id, grapheme.clone()))
            .collect();
        let expected: Vec<_> = (0..4)
            .map(|col| {
                (
                    col,
                    block_id,
                    format!("{PLACEHOLDER}{}{}", diacritic(row_index), diacritic(col)),
                )
            })
            .collect();
        assert_eq!(cells, expected);
    }
    Ok(())
}

#[test]
fn repeated_images_are_transmitted_once() -> Result<(), Error> {
    let (_dir, document) = write_document(
        &[("badge.png", &png(30, 20)?)],
        "image:badge.png[A] and image:badge.png[B]\n\n[index]\n== Index\n",
    )?;
    let rendered = render("", Some(&document))?;
    assert_eq!(rendered.transmissions(), 1);
    assert_eq!(rendered.text().matches(PLACEHOLDER).count(), 6);
    Ok(())
}

#[test]
fn linked_images_are_hyperlinks() -> Result<(), Error> {
    let (_dir, document) = write_document(
        &[("badge.png", &png(30, 20)?)],
        "image:badge.png[CI,link=https://example.org/ci]\n",
    )?;
    let rendered = render("", Some(&document))?;
    let text = rendered.text();
    let link = text
        .split("\x1b]8;;https://example.org/ci\x1b\\")
        .nth(1)
        .and_then(|rest| rest.split("\x1b]8;;\x1b\\").next())
        .ok_or("missing hyperlink")?;
    assert_eq!(link.matches(PLACEHOLDER).count(), 3);
    assert!(!text.contains("[Image:"), "{text:?}");
    Ok(())
}

#[test]
fn deferred_graphics_stay_out_of_the_text() -> Result<(), Error> {
    let (_dir, document) = write_document(&[("badge.png", &png(30, 20)?)], "image:badge.png[A]\n")?;
    let parsed = acdc_parser::parse_file(&document, &ParserOptions::default())?;
    let options = Options::builder().safe_mode(SafeMode::Unsafe).build();
    let converter = Converter::new(options, ParserOptions::builder())?
        .with_terminal_capabilities(KITTY)
        .with_terminal_cell_size(CELL_WIDTH, CELL_HEIGHT)
        .with_deferred_graphics(true);
    let mut output = Vec::new();
    let mut warnings = Vec::new();
    let source = WarningSource::new("terminal");
    converter.write_to(
        parsed.document(),
        &mut output,
        Some(&document),
        None,
        &mut Diagnostics::new(&source, &mut warnings),
    )?;
    assert!(warnings.is_empty(), "{warnings:?}");

    let text = String::from_utf8(output)?;
    assert!(!text.contains("\x1b_G"), "{text:?}");
    assert_eq!(text.matches(PLACEHOLDER).count(), 3);
    let graphics = String::from_utf8(converter.take_graphics())?;
    assert!(graphics.starts_with("\x1b_Ga=T,U=1,f=100"), "{graphics:?}");
    assert_eq!(converter.take_graphics(), Vec::<u8>::new());
    Ok(())
}

#[test]
fn file_output_shows_alternative_text() -> Result<(), Error> {
    let (dir, document) =
        write_document(&[("badge.png", &png(30, 20)?)], "image:badge.png[Badge]\n")?;
    let parsed = acdc_parser::parse_file(&document, &ParserOptions::default())?;
    let options = Options::builder().safe_mode(SafeMode::Unsafe).build();
    let converter = Converter::new(options, ParserOptions::builder())?
        .with_terminal_capabilities(KITTY)
        .with_terminal_cell_size(CELL_WIDTH, CELL_HEIGHT);
    let mut output = Vec::new();
    let mut warnings = Vec::new();
    let source = WarningSource::new("terminal");
    converter.write_to(
        parsed.document(),
        &mut output,
        Some(&document),
        Some(&dir.path().join("doc.txt")),
        &mut Diagnostics::new(&source, &mut warnings),
    )?;

    let text = String::from_utf8(output)?;
    assert!(
        !text.contains("\x1b_G") && !text.contains(PLACEHOLDER),
        "{text:?}"
    );
    assert!(text.contains("[Image: Badge]"), "{text:?}");
    assert_eq!(converter.take_graphics(), Vec::<u8>::new());
    Ok(())
}

#[test]
fn unreadable_images_show_alternative_text() -> Result<(), Error> {
    let dir = tempfile::tempdir()?;
    let docs = dir.path().join("docs");
    std::fs::create_dir(&docs)?;
    std::fs::write(dir.path().join("outside.png"), png(30, 20)?)?;
    std::fs::write(docs.join("broken.png"), b"not an image")?;
    let document = docs.join("doc.adoc");
    std::fs::write(
        &document,
        "image::../outside.png[Outside]\n\nimage::broken.png[Broken]\n\nimage::broken.png[Again]\n",
    )?;

    let rendered = render_with("", Some(&document), SafeMode::Safe, &[])?;
    let text = rendered.text();
    assert_eq!(rendered.transmissions(), 0);
    assert!(text.contains("[Image: Outside]"), "{text:?}");
    assert!(text.contains("[Image: Broken]"), "{text:?}");
    // One warning per source, with the reason.
    let messages: Vec<_> = rendered.warnings.iter().map(ToString::to_string).collect();
    assert_eq!(messages.len(), 2, "{messages:?}");
    assert!(
        messages
            .iter()
            .any(|message| message.contains("outside the source document directory"))
    );
    Ok(())
}

#[test]
fn remote_images_need_allow_uri_read() -> Result<(), Error> {
    let mut server = mockito::Server::new();
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="60" height="20"><rect width="60" height="20" fill="green"/></svg>"#;
    let badge = server
        .mock("GET", "/badge.svg")
        .with_header("content-type", "image/svg+xml")
        .with_body(svg)
        .expect(usize::from(cfg!(feature = "network")))
        .create();
    let input = format!("image:{}/badge.svg[CI status]\n", server.url());

    let without = render(&input, None)?;
    assert!(without.text().contains("[Image: CI status]"));
    assert_eq!(without.transmissions(), 0);
    assert!(without.warnings.is_empty(), "{:?}", without.warnings);

    let with = render_with(&input, None, SafeMode::Unsafe, &[("allow-uri-read", "")])?;
    if cfg!(feature = "network") {
        assert!(with.warnings.is_empty(), "{:?}", with.warnings);
        assert_eq!(with.transmissions(), 1);
        // A 60 × 20 badge in 10 × 20 cells.
        assert_eq!(with.text().matches(PLACEHOLDER).count(), 6);
    } else {
        assert!(with.text().contains("[Image: CI status]"));
        assert_eq!(with.warnings.len(), 1, "{:?}", with.warnings);
    }
    badge.assert();
    Ok(())
}
