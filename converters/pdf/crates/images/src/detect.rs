use std::io::Cursor;

use image::{
    ImageError, ImageFormat, ImageReader, Limits,
    error::{DecodingError, LimitError, LimitErrorKind, ParameterError, ParameterErrorKind},
};

use crate::error::Error;

const MAX_DECODED_IMAGE_BYTES: u64 = 256 * 1024 * 1024;

/// The detected format of some image bytes.
#[derive(Clone, Copy, Debug)]
pub(super) struct Detected {
    pub(super) extension: &'static str,
    pub(super) png_bytes: Option<usize>,
}

/// Detect an image's format from its bytes (magic bytes, not any URL
/// extension). SVG is sniffed separately because Typst renders it natively but
/// the `image` crate cannot decode it.
///
/// Both paths validate before returning so a header-valid but broken image is
/// reported as a per-image failure rather than aborting Typst compilation for
/// the entire document: raster images are fully decoded, and SVGs are parsed
/// with `usvg` — the same parser Typst uses, so anything accepted here renders.
pub(super) fn detect(bytes: &[u8]) -> Result<Detected, Error> {
    detect_with_limit(bytes, MAX_DECODED_IMAGE_BYTES)
}

fn detect_with_limit(bytes: &[u8], max_decoded_bytes: u64) -> Result<Detected, Error> {
    if bytes.is_empty() {
        return Err(Error::Empty);
    }
    if looks_like_svg(bytes) {
        let resolvers = usvg::Resolvers {
            image_href: usvg::ImageHrefResolver {
                resolve_data: usvg::ImageHrefResolver::default_data_resolver(),
                resolve_string: Box::new(|_, _, _| None),
            },
            ..usvg::Resolvers::default()
        };
        usvg::Tree::from_data(bytes, &usvg::Options::default(), &resolvers)
            .map_err(|error| Error::Svg(error.to_string()))?;
        return Ok(Detected {
            extension: "svg",
            png_bytes: None,
        });
    }

    let format = image::guess_format(bytes).map_err(|_| Error::UnknownFormat)?;
    let extension = extension_for(format).ok_or(Error::UnknownFormat)?;
    let png_bytes = if format == ImageFormat::Png {
        validate_png(bytes, max_decoded_bytes)?
    } else {
        validate_raster(bytes, format, max_decoded_bytes)?;
        None
    };
    Ok(Detected {
        extension,
        png_bytes,
    })
}

fn validate_raster(bytes: &[u8], format: ImageFormat, max_decoded_bytes: u64) -> Result<(), Error> {
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_alloc = Some(max_decoded_bytes);
    reader.limits(limits);
    reader
        .decode()
        .map_err(|error| Error::Decode(error.to_string()))?;
    Ok(())
}

/// Discard each row after decoding it. Match the expansion and allocation
/// limits of the PNG decoder in `image`, including the size of the full
/// frame Typst will need later. Reading through `None` checks the end of
/// the image data, including the checksum on the last chunk.
fn validate_png(bytes: &[u8], max_bytes: u64) -> Result<Option<usize>, Error> {
    let limit = usize::try_from(max_bytes).unwrap_or(usize::MAX);
    let mut decoder =
        png::Decoder::new_with_limits(Cursor::new(bytes), png::Limits { bytes: limit });
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut reader = decoder.read_info().map_err(png_error)?;
    if reader.info().animation_control.is_some() {
        drop(reader);
        validate_raster(bytes, ImageFormat::Png, max_bytes)?;
        return Ok(None);
    }
    let size = reader
        .output_buffer_size()
        .filter(|&n| n <= limit)
        .ok_or_else(|| png_error(png::DecodingError::LimitsExceeded))?;
    while reader.next_row().map_err(png_error)?.is_some() {}
    // Typst retains the expanded color profile with the pixels.
    let profile = reader.info().icc_profile.as_deref().map_or(0, <[u8]>::len);
    Ok(size.checked_add(profile))
}

// Keep the same per-image diagnostics as ImageReader without decoding a
// second time just to report a corrupt image.
fn png_error(error: png::DecodingError) -> Error {
    let error = match error {
        png::DecodingError::IoError(error) => ImageError::IoError(error),
        png::DecodingError::Format(_) => {
            ImageError::Decoding(DecodingError::new(ImageFormat::Png.into(), error))
        }
        png::DecodingError::Parameter(_) => ImageError::Parameter(ParameterError::from_kind(
            ParameterErrorKind::Generic(error.to_string()),
        )),
        png::DecodingError::LimitsExceeded => {
            ImageError::Limits(LimitError::from_kind(LimitErrorKind::InsufficientMemory))
        }
    };
    Error::Decode(error.to_string())
}

/// The canonical file extension for a detected format (e.g. `png`, `jpg`).
fn extension_for(format: ImageFormat) -> Option<&'static str> {
    format.extensions_str().first().copied()
}

/// Heuristic SVG sniff: after any BOM/whitespace, the content starts with an
/// XML declaration or an `<svg` tag.
fn looks_like_svg(bytes: &[u8]) -> bool {
    let head = bytes.get(..1024).unwrap_or(bytes);
    let text = String::from_utf8_lossy(head);
    let trimmed = text.trim_start_matches('\u{feff}').trim_start();
    trimmed.starts_with("<svg") || (trimmed.starts_with("<?xml") && trimmed.contains("<svg"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use png::{BitDepth, ColorType, Encoder};

    fn encoded_png(
        color: ColorType,
        depth: BitDepth,
        animated: bool,
    ) -> Result<Vec<u8>, png::EncodingError> {
        let mut data = Vec::new();
        let mut encoder = Encoder::new(&mut data, 128, 256);
        encoder.set_color(color);
        encoder.set_depth(depth);
        if color == ColorType::Indexed {
            encoder.set_palette(&[255, 0, 0, 0, 0, 255]);
            encoder.set_trns(&[128, 255]);
        }
        if animated {
            encoder.set_animated(1, 0)?;
        }
        let bytes = 128 * 256 * color.samples() * depth as usize / 8;
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&vec![0x55; bytes])?;
        writer.finish()?;
        Ok(data)
    }

    #[test]
    fn png_limit_counts_the_expanded_frame() -> Result<(), Box<dyn std::error::Error>> {
        for (color, depth, bytes_per_pixel) in [
            (ColorType::Indexed, BitDepth::One, 4),
            (ColorType::Grayscale, BitDepth::Four, 1),
            (ColorType::Rgb, BitDepth::Eight, 3),
            (ColorType::Rgba, BitDepth::Sixteen, 8),
        ] {
            let png = encoded_png(color, depth, false)?;
            let size = 128 * 256 * bytes_per_pixel;
            detect_with_limit(&png, size)?;
            assert!(matches!(
                detect_with_limit(&png, size - 1),
                Err(Error::Decode(_))
            ));
        }
        Ok(())
    }

    #[test]
    fn png_truncation_and_corruption_report_the_same_failures_as_image_reader()
    -> Result<(), Box<dyn std::error::Error>> {
        // A 2 by 2 RGB image with Adam7 interlacing.
        let interlaced = base64::Engine::decode(
            &base64::engine::general_purpose::STANDARD,
            "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAIAAAGK06rlAAAAD0lEQVR4nGP4zwAEEAIIACDuBfv1K+nKAAAAAElFTkSuQmCC",
        )?;
        for (kind, png) in [
            (
                "palette",
                encoded_png(ColorType::Indexed, BitDepth::One, false)?,
            ),
            (
                "animated",
                encoded_png(ColorType::Indexed, BitDepth::One, true)?,
            ),
            ("interlaced", interlaced),
        ] {
            let compare = |bytes: &[u8]| {
                let expected = validate_raster(bytes, ImageFormat::Png, MAX_DECODED_IMAGE_BYTES);
                let actual = detect(bytes);
                assert_eq!(
                    actual.err().map(|e| e.to_string()),
                    expected.err().map(|e| e.to_string()),
                    "{kind}, length {}",
                    bytes.len()
                );
            };
            detect(&png)?;
            let mut prefix = png.as_slice();
            while prefix.len() >= 8 {
                compare(prefix);
                prefix = prefix.split_last().ok_or("missing PNG signature")?.1;
            }
            let offset = png
                .windows(4)
                .position(|w| w == b"IDAT")
                .ok_or("no PNG data")?;
            // Corrupt the compressed stream and its checksum separately.
            // In these images the final IDAT precedes the 12-byte IEND.
            for index in [offset + 6, png.len() - 13] {
                let mut damaged = png.clone();
                *damaged.get_mut(index).ok_or("missing PNG data")? ^= 0x40;
                assert!(matches!(detect(&damaged), Err(Error::Decode(_))));
                compare(&damaged);
            }
        }
        Ok(())
    }

    #[test]
    fn decoded_raster_limit_is_applied() -> Result<(), base64::DecodeError> {
        let png = base64::Engine::decode(
            &base64::engine::general_purpose::STANDARD,
            "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABAQMAAAAl21bKAAAAA1BMVEXyVTNpJlJjAAAACklEQVQI12NgAAAAAgAB4iG8MwAAAABJRU5ErkJggg==",
        )?;

        assert!(matches!(detect_with_limit(&png, 0), Err(Error::Decode(_))));
        Ok(())
    }
}
