//! Bounded image preparation for a renderer that can reuse decoded pixels.
//! Keep fetching and writing snapshots in input order. Only the pixel work
//! on an already fetched set of local images can run in parallel.

use std::{
    collections::{BTreeSet, HashSet, VecDeque},
    io::Cursor,
    mem,
    sync::{Arc, Weak},
};

use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};
use rayon::prelude::*;

use crate::{
    DEFAULT_IMAGE_BYTES, Error, ImageBatch, ResolveConfig, SourcePolicy,
    batch::Layout,
    detect::{self, Detected},
    fetch::{self, Fetcher},
    path,
    svg::Drawings,
};

pub(super) const BUDGET: usize = 64 * 1024 * 1024;
const LANES: usize = 4;
const MIN_FRAME: usize = 256 * 1024;
const MAX_FRAME: usize = 16 * 1024 * 1024;
// Stop fetching at 12 MiB. The last file can add up to one more per-file
// allowance. Larger individual limits use the sequential path.
const MAX_BUFFERED: u64 = 12 * 1024 * 1024;

/// A renderer that can reuse its own image decodes in layout.
/// The resolver can prepare several images concurrently.
pub trait LayoutDecoder: Sync {
    /// Fully decode a JPEG or static PNG. Return `None` if the data
    /// couldn't be decoded or to fall back to ordinary validation.
    fn decode_raster(&self, format: ImageFormat, data: EncodedImage) -> Option<Arc<DynamicImage>>;

    /// Parse the entire SVG with the renderer's fonts at its virtual path.
    /// Return `false` to use the ordinary SVG validator.
    fn decode_svg(&self, _path: &str, _data: EncodedImage) -> bool {
        false
    }
}

/// The encoded contents of one image. Cloning this handle shares the
/// allocation with the renderer while the resolver writes the snapshot.
#[derive(Clone, Debug)]
pub struct EncodedImage(pub(super) Arc<Vec<u8>>);

impl AsRef<[u8]> for EncodedImage {
    fn as_ref(&self) -> &[u8] {
        self.0.as_slice()
    }
}

pub(super) struct Fetched {
    pub(super) digest: [u8; 32],
    raw: Vec<u8>,
    prepared: Option<EncodedImage>,
    pub(super) checked: Option<Result<Detected, Error>>,
}

impl Fetched {
    pub(super) fn new(raw: Vec<u8>) -> Self {
        use sha2::{Digest, Sha256};
        Self {
            digest: Sha256::digest(&raw).into(),
            raw,
            prepared: None,
            checked: None,
        }
    }

    pub(super) fn bytes(&self) -> &[u8] {
        self.prepared
            .as_ref()
            .map_or(self.raw.as_slice(), AsRef::as_ref)
    }

    pub(super) fn prepared_bytes(&self) -> Weak<Vec<u8>> {
        self.prepared
            .as_ref()
            .map_or_else(Weak::new, |bytes| Arc::downgrade(&bytes.0))
    }

    fn check(
        &mut self,
        config: &ResolveConfig,
        extension: &'static str,
        decode: impl FnOnce(EncodedImage) -> bool,
    ) {
        let digest = self.digest;
        let validate = || {
            // Share the allocation the resolver will spool with the renderer.
            let bytes = EncodedImage(Arc::new(mem::take(&mut self.raw)));
            self.prepared = Some(bytes.clone());
            if decode(bytes) {
                return Ok(Detected {
                    extension,
                    png_bytes: None,
                });
            }
            // Keep the original per-image diagnostics for every failed attempt.
            detect::detect(self.bytes())
        };
        self.checked = Some(match &config.batch {
            Some(batch) => batch.check(digest, validate),
            None => validate(),
        });
    }
}

struct Frame {
    format: ImageFormat,
    extension: &'static str,
    pixel_bytes: usize,
    decoded_bytes: usize,
}

impl Frame {
    fn check(bytes: &[u8]) -> Option<Self> {
        let format = image::guess_format(bytes).ok()?;
        let extension = format.extensions_str().first().copied()?;
        let (pixels, profile) = if format == ImageFormat::Jpeg {
            let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
            let mut limits = Limits::default();
            limits.max_alloc = Some(MAX_FRAME as u64);
            reader.limits(limits);
            let pixels = usize::try_from(reader.into_decoder().ok()?.total_bytes()).ok()?;
            // Reserve up to the encoded file size for ICC segments.
            (pixels, bytes.len())
        } else if format == ImageFormat::Png {
            let mut decoder =
                png::Decoder::new_with_limits(Cursor::new(bytes), png::Limits { bytes: MAX_FRAME });
            decoder.set_transformations(png::Transformations::EXPAND);
            let reader = decoder.read_info().ok()?;
            let info = reader.info();
            if info.animation_control.is_some() || info.frame_control.is_some() {
                return None;
            }
            (
                reader.output_buffer_size()?,
                info.icc_profile.as_deref().map_or(0, <[u8]>::len),
            )
        } else {
            return None;
        };
        if !(MIN_FRAME..=MAX_FRAME).contains(&pixels) {
            return None;
        }
        Some(Self {
            format,
            extension,
            pixel_bytes: pixels,
            decoded_bytes: pixels.checked_add(profile)?,
        })
    }
}

#[derive(Default)]
pub(super) struct Pending {
    pub(super) inputs: VecDeque<Result<Fetched, Error>>,
    pub(super) used: usize,
    pub(super) layout: Option<Layout>,
}

impl Pending {
    pub(super) fn new(
        urls: &[&str],
        fetcher: &Fetcher,
        config: &ResolveConfig,
        decoder: &dyn LayoutDecoder,
    ) -> Self {
        let mut pending = Self::default();
        // On a repeat, limit read-ahead to one group of workers. A long
        // list may require buffering many unchanged files for a single edit.
        if config.source_policy == SourcePolicy::DenyAll
            || (config.validated.has_sources() && urls.len() > LANES)
            || config.max_bytes == 0
            || config.max_bytes > DEFAULT_IMAGE_BYTES
        {
            return pending;
        }
        // Reserve the entire per-file allowance before reading each next
        // source. No success or failure in this group can change its limit.
        // Even a long list of missing files or tiny icons must not cause
        // unbounded read-ahead. At most this many frames fit the budget.
        let limit = config.max_sources.min(BUDGET / MIN_FRAME);
        let mut seen = BTreeSet::new();
        let mut buffered = 0;
        for &url in urls {
            if !seen.insert(url) {
                continue;
            }
            if seen.len() > limit
                || buffered >= MAX_BUFFERED
                || config.max_total_bytes - buffered < config.max_bytes
                || !fetch::can_prepare_locally(url)
            {
                break;
            }
            let raw = fetcher.fetch(url, config.max_bytes);
            if let Ok(bytes) = &raw {
                buffered += bytes.len() as u64;
            }
            pending.inputs.push_back(raw.map(Fetched::new));
        }
        if !pending.inputs.is_empty() {
            pending.prepare(config, decoder);
        }
        pending
    }

    fn prepare(&mut self, config: &ResolveConfig, decoder: &dyn LayoutDecoder) {
        let mut hashes = HashSet::new();
        let mut drawings = Drawings::default();
        let mut jobs = self
            .inputs
            .iter_mut()
            .filter_map(|input| {
                let item = input.as_mut().ok()?;
                if config.validated.extension(&item.digest).is_some() || !hashes.insert(item.digest)
                {
                    return None;
                }
                let Some(frame) = Frame::check(item.bytes()) else {
                    if drawings.select(item.bytes()) {
                        let digest = item.digest;
                        item.check(config, "svg", |data| {
                            let name = path::content_name(&digest, "svg");
                            decoder.decode_svg(&path::virtual_path(&name), data)
                        });
                    }
                    return None;
                };
                Some((item, frame))
            })
            .collect::<Vec<_>>();
        // Consider expensive streams first. Reserve their full cost before
        // starting any worker, including for unsuccessful attempts.
        jobs.sort_by_key(|(item, _)| std::cmp::Reverse(item.bytes().len()));
        jobs.retain(|(item, frame)| {
            // The renderer shares the whole encoded allocation, including spare capacity.
            let cost = item.raw.capacity().saturating_add(frame.decoded_bytes);
            if cost > BUDGET - self.used {
                return false;
            }
            self.used += cost;
            true
        });
        if !jobs.is_empty() {
            self.layout = config.batch.as_ref().and_then(ImageBatch::start_layout);
        }
        let validate = |(input, frame): (&mut Fetched, Frame)| {
            input.check(config, frame.extension, |bytes| {
                decoder
                    .decode_raster(frame.format, bytes)
                    .is_some_and(|image| image.as_bytes().len() == frame.pixel_bytes)
            });
        };
        // At most four frames per document at once, with the largest
        // streams in different jobs. Leave cores free for other documents.
        if jobs.len() < 2
            || rayon::current_num_threads() == 1
            || config
                .batch
                .as_ref()
                .is_some_and(|batch| batch.decode_in_order(jobs.len()))
        {
            jobs.into_iter().for_each(validate);
        } else {
            let mut lanes: [Vec<_>; LANES] = std::array::from_fn(|_| Vec::new());
            for (index, job) in jobs.into_iter().enumerate() {
                if let Some(lane) = lanes.get_mut(index % LANES) {
                    lane.push(job);
                }
            }
            lanes
                .into_par_iter()
                .for_each(|jobs| jobs.into_iter().for_each(validate));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        error::Error as StdError,
        fs,
        io::Cursor,
        sync::{
            Arc, Mutex, PoisonError,
            atomic::{AtomicUsize, Ordering},
        },
    };

    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use image::{DynamicImage, ImageFormat};

    use super::{BUDGET, EncodedImage, Fetched, Frame, LayoutDecoder, Pending};
    use crate::{Error, ImageBatch, ResolveConfig, SourcePolicy, resolve, resolve_for_layout};

    impl<F> LayoutDecoder for F
    where
        F: Fn(ImageFormat, EncodedImage) -> Option<Arc<DynamicImage>> + Sync,
    {
        fn decode_raster(
            &self,
            format: ImageFormat,
            data: EncodedImage,
        ) -> Option<Arc<DynamicImage>> {
            self(format, data)
        }
    }

    fn sample(format: ImageFormat) -> image::ImageResult<Vec<u8>> {
        let mut bytes = Cursor::new(Vec::new());
        DynamicImage::new_rgb8(384, 256).write_to(&mut bytes, format)?;
        Ok(bytes.into_inner())
    }

    fn decode(format: ImageFormat, data: &EncodedImage) -> Option<Arc<DynamicImage>> {
        image::load_from_memory_with_format(data.as_ref(), format)
            .ok()
            .map(Arc::new)
    }

    #[test]
    fn layout_shares_only_the_bytes_the_renderer_still_owns() -> Result<(), Box<dyn StdError>> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let config = ResolveConfig::new(root, root.join("snapshots"));
        let photo = sample(ImageFormat::Jpeg)?;
        let chart = sample(ImageFormat::Png)?;
        fs::write(root.join("photo"), &photo)?;
        fs::write(root.join("copy"), &photo)?;
        fs::write(root.join("chart"), &chart)?;
        let names = ["chart", "photo", "copy", "photo"];
        let held = Mutex::new(Vec::new());
        let report = resolve_for_layout(&names, &config, &|format, data| {
            let pixels = decode(format, &data)?;
            held.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(data);
            Some(pixels)
        });
        assert!(report.failures.is_empty());
        assert_eq!(report.assets.images().count(), 3);
        assert!(report.assets.remaining_preparation_bytes() < BUDGET);
        assert_eq!(held.lock().unwrap_or_else(PoisonError::into_inner).len(), 2);
        for (image, data) in report.assets.layout_files() {
            let encoded = data.ok_or("missing renderer allocation")?;
            assert_eq!(fs::read(&image.path)?, encoded.as_ref());
        }
        drop(held);
        assert!(report.assets.layout_files().all(|(_, data)| data.is_none()));
        assert_eq!(
            resolve(&names, &config).assets.validated_images(),
            report.assets.validated_images()
        );
        Ok(())
    }

    #[test]
    fn failed_preparation_keeps_the_ordinary_image_diagnostics() -> Result<(), Box<dyn StdError>> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let config = ResolveConfig::new(root, root.join("snapshots"));
        let photo = sample(ImageFormat::Jpeg)?;
        fs::write(root.join("photo"), photo)?;
        let mut chart = sample(ImageFormat::Png)?;
        fs::write(root.join("chart"), &chart)?;
        // Damage the final IDAT checksum after a valid header.
        let index = chart.len().checked_sub(13).ok_or("short PNG")?;
        *chart.get_mut(index).ok_or("missing checksum")? ^= 1;
        fs::write(root.join("damaged"), chart)?;
        let names = ["absent", "damaged", "photo", "chart", "absent"];
        let plain = resolve(&names, &config);
        let attempts = AtomicUsize::new(0);
        let prepared = resolve_for_layout(&names, &config, &|_, _| {
            attempts.fetch_add(1, Ordering::Relaxed);
            None
        });
        assert!(attempts.load(Ordering::Relaxed) >= 2);
        assert_eq!(plain.failures.len(), 2);
        assert_eq!(prepared.failures.len(), plain.failures.len());
        for (left, right) in prepared.failures.iter().zip(&plain.failures) {
            assert_eq!(left.url, right.url);
            assert_eq!(left.error.to_string(), right.error.to_string());
        }
        assert_eq!(
            prepared.assets.validated_images(),
            plain.assets.validated_images()
        );
        Ok(())
    }

    #[test]
    fn layout_prepares_only_changed_images_on_a_repeat() -> Result<(), Box<dyn StdError>> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let config = ResolveConfig::new(root, root.join("snapshots"));
        let names = ["photo", "chart", "alias"];
        let photo = sample(ImageFormat::Jpeg)?;
        let chart = sample(ImageFormat::Png)?;
        fs::write(root.join("photo"), &photo)?;
        fs::write(root.join("chart"), &chart)?;
        fs::write(root.join("alias"), &photo)?;
        let first = resolve(&names, &config);
        assert!(first.failures.is_empty());
        let known = first.assets.validated_images();
        let config = config.with_validated_images(&known);
        let attempts = AtomicUsize::new(0);
        let renderer = |format, data| {
            attempts.fetch_add(1, Ordering::Relaxed);
            decode(format, &data)
        };
        let same = resolve_for_layout(&names, &config, &renderer);
        assert!(known.matches_resolved(&same.assets));

        fs::write(root.join("photo"), &chart)?;
        fs::write(root.join("chart"), &photo)?;
        let swapped = resolve_for_layout(&names, &config, &renderer);
        assert!(swapped.failures.is_empty());
        assert!(!known.matches_resolved(&swapped.assets));
        assert_eq!(attempts.load(Ordering::Relaxed), 0);

        // Both files now contain a new photograph. Validate it once.
        let mut next = Cursor::new(Vec::new());
        DynamicImage::new_rgb8(400, 256).write_to(&mut next, ImageFormat::Jpeg)?;
        fs::write(root.join("photo"), next.get_ref())?;
        fs::write(root.join("alias"), next.get_ref())?;
        let changed = resolve_for_layout(&names, &config, &renderer);
        assert!(changed.failures.is_empty());
        assert!(!known.matches_resolved(&changed.assets));
        assert_eq!(attempts.load(Ordering::Relaxed), 1);

        // A longer list still resolves every source without reading ahead.
        fs::write(root.join("copy"), &photo)?;
        fs::write(root.join("second"), &chart)?;
        let longer = ["photo", "chart", "alias", "copy", "second"];
        let all = resolve_for_layout(&longer, &config, &renderer);
        assert!(all.failures.is_empty());
        assert_eq!(all.assets.images().count(), longer.len());
        assert_eq!(attempts.load(Ordering::Relaxed), 1);

        // A smaller allowance also applies to files that already matched.
        let limited = ResolveConfig::new(root, root.join("limited"))
            .with_validated_images(&known)
            .with_max_bytes(u64::try_from(photo.len())?)
            .with_max_total_bytes(u64::try_from(photo.len())?);
        let report = resolve_for_layout(&["chart", "photo"], &limited, &renderer);
        assert!(report.assets.get("chart").is_some());
        assert!(matches!(
            report.failures.first().map(|f| &f.error),
            Some(Error::TotalBytesLimit { .. })
        ));

        let denied = config.with_source_policy(SourcePolicy::DenyAll);
        let blocked = resolve_for_layout(&names, &denied, &renderer);
        assert_eq!(blocked.failures.len(), names.len());
        assert_eq!(attempts.load(Ordering::Relaxed), 1);
        Ok(())
    }

    #[test]
    fn layout_obeys_source_order_limits_and_fresh_permissions() -> Result<(), Box<dyn StdError>> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let photo = sample(ImageFormat::Jpeg)?;
        let size = u64::try_from(photo.len())?;
        fs::write(root.join("photo"), &photo)?;
        fs::write(root.join("other"), &photo)?;
        let batch = ImageBatch::new(2);
        let config = ResolveConfig::new(root, root.join("snapshots"))
            .with_image_batch(&batch)
            .with_max_bytes(size)
            .with_max_total_bytes(size)
            .with_max_sources(2);
        let names = ["photo", "photo", "other", "absent"];
        let attempts = AtomicUsize::new(0);
        let renderer = |format, data| {
            attempts.fetch_add(1, Ordering::Relaxed);
            decode(format, &data)
        };
        let report = resolve_for_layout(&names, &config, &renderer);
        assert!(report.assets.get("photo").is_some());
        assert!(report.assets.get("other").is_none());
        let mut errors = report.failures.into_iter().map(|failure| failure.error);
        assert!(matches!(errors.next(), Some(Error::TotalBytesLimit { .. })));
        assert!(matches!(errors.next(), Some(Error::SourceLimit { .. })));
        assert!(errors.next().is_none());
        let shared = resolve_for_layout(&["other"], &config, &renderer);
        assert!(shared.assets.get("other").is_some());
        assert_eq!(attempts.load(Ordering::Relaxed), 1);
        let denied = config.with_source_policy(SourcePolicy::DenyAll);
        let blocked = resolve_for_layout(&["photo"], &denied, &renderer);
        assert!(matches!(
            blocked.failures.first().map(|f| &f.error),
            Some(Error::AccessDenied(_))
        ));
        assert_eq!(attempts.load(Ordering::Relaxed), 1);
        Ok(())
    }

    #[test]
    fn one_png_can_be_prepared_once_for_a_concurrent_batch() -> Result<(), Box<dyn StdError>> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::write(root.join("chart"), sample(ImageFormat::Png)?)?;
        let config = ResolveConfig::new(root, root.join("snapshots"));
        let batch = ImageBatch::new(8);
        let mut merged =
            resolve_for_layout(&["chart"], &config, &|format, data| decode(format, &data)).assets;
        assert!(!merged.finish_layout());
        let calls = AtomicUsize::new(0);
        let config = config.with_image_batch(&batch);
        let prepare = || {
            resolve_for_layout(&["chart"], &config, &|format, data| {
                calls.fetch_add(1, Ordering::Relaxed);
                decode(format, &data)
            })
            .assets
        };
        merged.extend(prepare());
        let last = prepare();
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        assert!(merged.get("chart").is_some());
        assert!(merged.finish_layout());
        assert!(!merged.finish_layout());
        assert!(!last.finish_layout());
        assert!(!resolve(&["chart"], &config).assets.finish_layout());
        Ok(())
    }

    #[test]
    fn layout_charges_unsuccessful_decodes_to_the_same_budget() -> Result<(), Box<dyn StdError>> {
        let photo = sample(ImageFormat::Jpeg)?;
        let mut second = photo.clone();
        second.push(0);
        let cost = second.capacity() + Frame::check(&second).ok_or("missing frame")?.decoded_bytes;
        let mut pending = Pending {
            inputs: [Ok(Fetched::new(photo)), Ok(Fetched::new(second))].into(),
            used: BUDGET - cost,
            ..Pending::default()
        };
        let calls = AtomicUsize::new(0);
        pending.prepare(&ResolveConfig::new(".", "."), &|_, _| {
            calls.fetch_add(1, Ordering::Relaxed);
            None
        });
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        assert_eq!(pending.used, BUDGET);
        Ok(())
    }

    #[test]
    fn local_uris_are_prepared_with_the_same_access_and_size_limits()
    -> Result<(), Box<dyn StdError>> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let data = format!(
            "DaTa:image/png;base64,{}",
            STANDARD.encode(sample(ImageFormat::Png)?)
        );
        let path = root.join("a photo.jpg");
        fs::write(&path, sample(ImageFormat::Jpeg)?)?;
        let url = url::Url::from_file_path(path).map_err(|()| "invalid test path")?;
        let file = url.as_str().replacen("file:", "FILE:", 1);
        let names = [data.as_str(), file.as_str()];
        let calls = AtomicUsize::new(0);
        let prepare = |config: &ResolveConfig| {
            resolve_for_layout(&names, config, &|format, data| {
                calls.fetch_add(1, Ordering::Relaxed);
                decode(format, &data)
            })
        };
        let config = || ResolveConfig::new(root, root.join("snapshots"));
        let images = prepare(&config());
        assert_eq!(images.assets.images().count(), 2);
        assert_eq!(calls.load(Ordering::Relaxed), 2);
        assert_eq!(
            images.assets.validated_images(),
            resolve(&names, &config()).assets.validated_images()
        );
        for blocked in [
            config().with_source_policy(SourcePolicy::DenyAll),
            config().with_max_bytes(8),
            config().with_max_total_bytes(8),
        ] {
            let result = prepare(&blocked);
            assert_eq!(result.assets.images().count(), 0);
            let messages = |failures: Vec<crate::ResolveFailure>| {
                failures
                    .into_iter()
                    .map(|f| (f.url, f.error.to_string()))
                    .collect::<Vec<_>>()
            };
            assert_eq!(
                messages(result.failures),
                messages(resolve(&names, &blocked).failures)
            );
        }
        assert_eq!(calls.load(Ordering::Relaxed), 2);
        let other = tempfile::tempdir()?;
        let confined = ResolveConfig::new(other.path(), root.join("snapshots")).with_source_policy(
            SourcePolicy::Confined {
                allow_network: false,
            },
        );
        let result = prepare(&confined);
        assert!(result.assets.get(&data).is_some());
        assert!(result.assets.get(&file).is_none());
        assert_eq!(result.failures.len(), 1);
        assert_eq!(calls.load(Ordering::Relaxed), 3);
        Ok(())
    }

    #[test]
    fn layout_stops_reading_ahead_at_a_remote_uri_and_keeps_each_source_in_order()
    -> Result<(), Box<dyn StdError>> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let config = ResolveConfig::new(root, root.join("snapshots")).with_source_policy(
            SourcePolicy::Confined {
                allow_network: false,
            },
        );
        fs::write(root.join("photo"), sample(ImageFormat::Jpeg)?)?;
        fs::write(root.join("chart"), sample(ImageFormat::Png)?)?;
        let names = [
            "missing",
            "photo",
            "photo",
            "HTTP://example.invalid/x",
            "chart",
            "absent",
        ];
        let calls = AtomicUsize::new(0);
        let prepared = resolve_for_layout(&names, &config, &|format, data| {
            calls.fetch_add(1, Ordering::Relaxed);
            decode(format, &data)
        });
        let plain = resolve(&names, &config);
        assert_eq!(prepared.assets.images().count(), 2);
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        assert_eq!(
            prepared.assets.validated_images(),
            plain.assets.validated_images()
        );
        assert_eq!(prepared.failures.len(), 3);
        assert_eq!(prepared.failures.len(), plain.failures.len());
        for (left, right) in prepared.failures.iter().zip(&plain.failures) {
            assert_eq!(left.url, right.url);
            assert_eq!(left.error.to_string(), right.error.to_string());
        }
        Ok(())
    }

    #[test]
    fn layout_skips_small_icons_large_frames_and_animation() -> Result<(), Box<dyn StdError>> {
        let mut icon = Cursor::new(Vec::new());
        DynamicImage::new_rgb8(32, 32).write_to(&mut icon, ImageFormat::Png)?;
        assert!(Frame::check(icon.get_ref()).is_none());
        let mut photo = sample(ImageFormat::Jpeg)?;
        assert!(Frame::check(&photo).is_some());
        let frame = photo
            .windows(2)
            .position(|w| w == [0xff, 0xc0])
            .ok_or("no frame header")?;
        let size = photo
            .get_mut(frame + 5..frame + 9)
            .ok_or("truncated dimensions")?;
        size.copy_from_slice(&[0x10, 0, 0x10, 0]);
        assert!(Frame::check(&photo).is_none());
        let mut animation = Vec::new();
        let mut encoder = png::Encoder::new(&mut animation, 384, 256);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_animated(1, 0)?;
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&vec![128; 384 * 256 * 3])?;
        writer.finish()?;
        assert!(Frame::check(&animation).is_none());
        Ok(())
    }
}
