//! Decode image bytes and render them as PNG at the size a placement needs. A
//! PNG that already fits is sent as read.

use std::{borrow::Cow, cell::OnceCell, io::Cursor};

use image::{
    DynamicImage, ExtendedColorType, ImageDecoder, ImageEncoder, ImageFormat, ImageReader, Limits,
    codecs::png::PngEncoder, imageops::FilterType, metadata::Orientation,
};
use resvg::{
    tiny_skia::{Pixmap, Transform},
    usvg::{self, FontResolver},
};

/// Decoded raster images may allocate at most this many bytes.
const MAX_DECODED_BYTES: u64 = 256 * 1024 * 1024;

/// The `IEND` chunk that ends every complete PNG: length, type and CRC.
const PNG_END: [u8; 12] = [0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xAE, 0x42, 0x60, 0x82];

/// An image, ready to render at any size.
pub(super) enum Picture {
    /// A complete, upright PNG, decoded only when a placement must reduce it.
    Png {
        bytes: Vec<u8>,
        size: (u32, u32),
        pixels: OnceCell<Result<DynamicImage, String>>,
    },
    Raster(DynamicImage),
    Vector(Box<usvg::Tree>),
}

impl Picture {
    /// Decode PNG, JPEG, GIF, WebP, BMP, TIFF, or SVG bytes.
    ///
    /// `fonts` is asked for a font only when an SVG draws text. An SVG may
    /// embed `data:` images but never loads files or URLs.
    pub(super) fn decode(bytes: &[u8], fonts: &dyn FontResolver) -> Result<Self, String> {
        if bytes.is_empty() {
            return Err("the image is empty".into());
        }
        if looks_like_svg(bytes) {
            let resolvers = usvg::Resolvers {
                image_href: usvg::ImageHrefResolver {
                    resolve_data: usvg::ImageHrefResolver::default_data_resolver(),
                    resolve_string: Box::new(|_, _, _| None),
                },
                font: fonts,
            };
            return usvg::Tree::from_data(bytes, &usvg::Options::default(), &resolvers)
                .map(|tree| Self::Vector(Box::new(tree)))
                .map_err(|error| format!("invalid SVG: {error}"));
        }

        let (format, mut decoder) = raster_decoder(bytes)?;
        let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
        // A truncated PNG keeps a valid header, so only a PNG that ends with
        // `IEND` skips decoding. A truncated one fails to decode and is reported.
        if format == ImageFormat::Png
            && orientation == Orientation::NoTransforms
            && bytes.ends_with(&PNG_END)
        {
            return Ok(Self::Png {
                bytes: bytes.to_vec(),
                size: decoder.dimensions(),
                pixels: OnceCell::new(),
            });
        }
        upright_pixels(decoder, orientation).map(Self::Raster)
    }

    /// The natural size in pixels, at least 1 × 1.
    pub(super) fn size(&self) -> (u32, u32) {
        match self {
            Self::Png {
                size: (width, height),
                ..
            } => ((*width).max(1), (*height).max(1)),
            Self::Raster(image) => (image.width().max(1), image.height().max(1)),
            Self::Vector(tree) => (ceil_px(tree.size().width()), ceil_px(tree.size().height())),
        }
    }

    /// Render as PNG within `max_width` × `max_height` pixels, keeping the
    /// aspect ratio.
    ///
    /// Raster images are only reduced; the terminal enlarges them. A PNG that
    /// fits is returned as read. Vector images are drawn at the full size so
    /// they stay sharp.
    pub(super) fn to_png(&self, max_width: u32, max_height: u32) -> Result<Cow<'_, [u8]>, String> {
        let (max_width, max_height) = (max_width.max(1), max_height.max(1));
        let fits = |width: u32, height: u32| width <= max_width && height <= max_height;
        match self {
            Self::Png {
                bytes,
                size: (width, height),
                pixels,
            } => {
                if fits(*width, *height) {
                    return Ok(Cow::Borrowed(bytes));
                }
                let image = pixels
                    .get_or_init(|| decode_pixels(bytes))
                    .as_ref()
                    .map_err(Clone::clone)?;
                encode_png(&reduce(image, max_width, max_height)).map(Cow::Owned)
            }
            Self::Raster(image) => {
                let png = if fits(image.width(), image.height()) {
                    encode_png(image)
                } else {
                    encode_png(&reduce(image, max_width, max_height))
                };
                png.map(Cow::Owned)
            }
            Self::Vector(tree) => {
                let size = tree.size();
                #[allow(
                    clippy::cast_precision_loss,
                    reason = "placement sizes are a few thousand pixels at most"
                )]
                let scale =
                    (max_width as f32 / size.width()).min(max_height as f32 / size.height());
                let mut pixmap = Pixmap::new(
                    ceil_px(size.width() * scale),
                    ceil_px(size.height() * scale),
                )
                .ok_or("the SVG has no drawable size")?;
                resvg::render(
                    tree,
                    Transform::from_scale(scale, scale),
                    &mut pixmap.as_mut(),
                );
                pixmap
                    .encode_png()
                    .map(Cow::Owned)
                    .map_err(|error| error.to_string())
            }
        }
    }
}

/// A decoder for raster `bytes` that allocates at most [`MAX_DECODED_BYTES`].
/// Only the header is read.
fn raster_decoder(bytes: &[u8]) -> Result<(ImageFormat, impl ImageDecoder + '_), String> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| error.to_string())?;
    let format = reader.format().ok_or("unsupported image format")?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_DECODED_BYTES);
    reader.limits(limits);
    let decoder = reader.into_decoder().map_err(|error| error.to_string())?;
    Ok((format, decoder))
}

/// Decode raster `bytes` into upright pixels.
fn decode_pixels(bytes: &[u8]) -> Result<DynamicImage, String> {
    let (_, mut decoder) = raster_decoder(bytes)?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    upright_pixels(decoder, orientation)
}

fn upright_pixels(
    decoder: impl ImageDecoder,
    orientation: Orientation,
) -> Result<DynamicImage, String> {
    let mut image = DynamicImage::from_decoder(decoder).map_err(|error| error.to_string())?;
    image.apply_orientation(orientation);
    Ok(image)
}

fn encode_png(image: &DynamicImage) -> Result<Vec<u8>, String> {
    let rgba = image.to_rgba8();
    let mut png = Vec::new();
    PngEncoder::new(&mut png)
        .write_image(
            rgba.as_raw(),
            rgba.width(),
            rgba.height(),
            ExtendedColorType::Rgba8,
        )
        .map_err(|error| error.to_string())?;
    Ok(png)
}

/// Shrink `image` to fit within `max_width` × `max_height`, keeping its aspect
/// ratio.
///
/// A reduction of 2× or more averages the source pixels under each output
/// pixel in one integer pass, several times faster than a filtered resize.
/// Smaller reductions use the Triangle filter, because averaging aliases close
/// to the original size.
fn reduce(image: &DynamicImage, max_width: u32, max_height: u32) -> DynamicImage {
    if is_large_reduction((image.width(), image.height()), (max_width, max_height)) {
        image.thumbnail(max_width, max_height)
    } else {
        image.resize(max_width, max_height, FilterType::Triangle)
    }
}

/// Whether fitting `from` within `to` shrinks it to half its size or less.
fn is_large_reduction(from: (u32, u32), to: (u32, u32)) -> bool {
    u64::from(to.0) * 2 <= u64::from(from.0) || u64::from(to.1) * 2 <= u64::from(from.1)
}

/// Round a pixel length up to a whole, positive pixel count.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the value is at least 1, and float-to-integer casts saturate at u32::MAX"
)]
fn ceil_px(value: f32) -> u32 {
    if value.is_finite() {
        value.ceil().max(1.0) as u32
    } else {
        1
    }
}

/// Whether the bytes start, after any BOM or whitespace, with an XML
/// declaration followed by `<svg`, or with `<svg` itself.
fn looks_like_svg(bytes: &[u8]) -> bool {
    let head = String::from_utf8_lossy(bytes.get(..1024).unwrap_or(bytes));
    let head = head.trim_start_matches('\u{feff}').trim_start();
    head.starts_with("<svg") || (head.starts_with("<?xml") && head.contains("<svg"))
}

#[cfg(test)]
mod tests {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    use resvg::usvg::{FontdbResolver, fontdb::Database};

    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn no_fonts() -> FontdbResolver {
        FontdbResolver::default()
    }

    fn png(width: u32, height: u32) -> Result<Vec<u8>, image::ImageError> {
        let mut bytes = Vec::new();
        DynamicImage::new_rgba8(width, height)
            .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)?;
        Ok(bytes)
    }

    fn png_size(bytes: &[u8]) -> Result<(u32, u32), image::ImageError> {
        let image = image::load_from_memory(bytes)?;
        Ok((image.width(), image.height()))
    }

    #[test]
    fn raster_is_reduced_but_not_enlarged() -> TestResult {
        let picture = Picture::decode(&png(40, 20)?, &no_fonts())?;
        assert_eq!(picture.size(), (40, 20));
        assert_eq!(png_size(&picture.to_png(10, 10)?)?, (10, 5));
        assert_eq!(png_size(&picture.to_png(400, 400)?)?, (40, 20));
        Ok(())
    }

    #[test]
    fn fitting_png_is_sent_as_read() -> TestResult {
        let bytes = png(40, 20)?;
        let picture = Picture::decode(&bytes, &no_fonts())?;
        assert_eq!(picture.to_png(40, 20)?.as_ref(), bytes.as_slice());
        assert_eq!(png_size(&picture.to_png(20, 20)?)?, (20, 10));
        Ok(())
    }

    #[test]
    fn truncated_png_is_decoded_and_rejected() -> TestResult {
        let bytes = png(40, 20)?;
        let truncated = bytes
            .get(..bytes.len().saturating_sub(PNG_END.len() + 4))
            .ok_or("the PNG is too short")?;
        assert!(Picture::decode(truncated, &no_fonts()).is_err());
        Ok(())
    }

    #[test]
    fn other_formats_are_sent_as_png() -> TestResult {
        let mut bmp = Vec::new();
        DynamicImage::new_rgba8(4, 2).write_to(&mut Cursor::new(&mut bmp), ImageFormat::Bmp)?;
        let picture = Picture::decode(&bmp, &no_fonts())?;
        let sent = picture.to_png(40, 20)?;
        assert!(sent.starts_with(b"\x89PNG"));
        assert_eq!(png_size(&sent)?, (4, 2));
        Ok(())
    }

    #[test]
    fn large_reductions_average_the_source_pixels() -> TestResult {
        // Alternating black and white columns average to gray.
        let stripes = image::RgbaImage::from_fn(8, 4, |x, _| {
            let level = if x % 2 == 0 { 0 } else { 255 };
            image::Rgba([level, level, level, 255])
        });
        let mut bytes = Vec::new();
        DynamicImage::ImageRgba8(stripes)
            .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)?;
        let picture = Picture::decode(&bytes, &no_fonts())?;
        let reduced = image::load_from_memory(&picture.to_png(2, 2)?)?.to_rgba8();
        assert_eq!(reduced.dimensions(), (2, 1));
        assert!(
            reduced
                .pixels()
                .all(|pixel| (120..=135).contains(&pixel.0[0]) && pixel.0[3] == 255)
        );
        Ok(())
    }

    #[test]
    fn only_reductions_of_2x_or_more_are_large() {
        assert!(is_large_reduction((786, 338), (200, 200)));
        assert!(is_large_reduction((40, 20), (20, 20)));
        assert!(is_large_reduction((40, 20), (40, 10)));
        assert!(!is_large_reduction((40, 20), (21, 20)));
        assert!(!is_large_reduction((40, 20), (40, 20)));
    }

    #[test]
    fn svg_is_drawn_at_the_requested_size() -> TestResult {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><rect width="20" height="10" fill="red"/></svg>"#;
        let picture = Picture::decode(svg, &no_fonts())?;
        assert_eq!(picture.size(), (20, 10));
        let rendered = image::load_from_memory(&picture.to_png(80, 80)?)?.to_rgba8();
        assert_eq!(rendered.dimensions(), (80, 40));
        assert_eq!(rendered.get_pixel(40, 20).0, [255, 0, 0, 255]);
        Ok(())
    }

    #[test]
    fn svg_does_not_load_external_images() -> TestResult {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="4" height="4"><image width="4" height="4" xlink:href="secret.png"/></svg>"#;
        let picture = Picture::decode(svg, &no_fonts())?;
        let rendered = image::load_from_memory(&picture.to_png(4, 4)?)?.to_rgba8();
        assert!(rendered.pixels().all(|pixel| pixel.0[3] == 0));
        Ok(())
    }

    #[test]
    fn svg_fonts_load_only_for_text() -> TestResult {
        let loads = Arc::new(AtomicUsize::new(0));
        let fonts = FontdbResolver::new({
            let loads = Arc::clone(&loads);
            move || {
                loads.fetch_add(1, Ordering::Relaxed);
                Database::new()
            }
        });
        let shapes = br#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><rect width="20" height="10" fill="red"/></svg>"#;
        Picture::decode(shapes, &fonts)?;
        assert_eq!(loads.load(Ordering::Relaxed), 0);

        let text = br#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="10"><text y="8">build</text></svg>"#;
        Picture::decode(text, &fonts)?;
        assert!(loads.load(Ordering::Relaxed) > 0);
        Ok(())
    }

    #[test]
    fn unknown_bytes_are_rejected() {
        assert!(Picture::decode(b"not an image", &no_fonts()).is_err());
        assert!(Picture::decode(b"", &no_fonts()).is_err());
    }
}
