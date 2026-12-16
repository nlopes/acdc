//! Resolves image references (local paths, remote URLs, `data:` URIs) to
//! validated snapshots on disk, keyed by a stable, content-hashed virtual path
//! (identical bytes share one path).
//!
//! Each distinct image is validated and spooled once per resolution to the
//! caller-owned directory. [`resolve`] holds one local image at a time.
//! [`resolve_for_layout`] can validate a bounded group of local images in
//! parallel. Both methods write snapshots in source order. Parallel remote
//! fetching holds one capped response per worker in the batch.
//!
//! This crate is IR-agnostic: it takes a slice of URL strings and returns a
//! map. The tree walk that collects those URLs lives in the consuming converter.
#![forbid(unsafe_code)]

mod batch;
mod detect;
mod error;
mod fetch;
mod layout;
mod map;
mod path;
mod spool;
mod svg;

use std::{
    collections::{BTreeSet, HashMap, hash_map::Entry},
    path::PathBuf,
    sync::Arc,
    time::Duration,
};

use layout::{Fetched, Pending};

pub use batch::ImageBatch;
pub use error::Error;
pub use layout::{EncodedImage, LayoutDecoder};
pub use map::{ImageMap, ResolvedImage, ValidatedImages};

const DEFAULT_IMAGE_BYTES: u64 = 20 * 1024 * 1024;

/// Which image sources the resolver may access.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SourcePolicy {
    /// Allow local files, `data:` URIs, and remote URLs.
    Unrestricted,
    /// Restrict local files to the configured base directory and optionally allow
    /// remote URLs. `data:` URIs remain available.
    Confined { allow_network: bool },
    /// Reject every image source.
    DenyAll,
}

/// Options controlling image resolution.
///
/// Both directories are required by [`Self::new`]. Use the `with_...` methods
/// to set optional limits and source access. The caller owns the spool directory
/// and must keep it until rendering finishes, then clean it up.
///
/// # Examples
///
/// ```
/// use std::time::Duration;
/// use acdc_pdf_images::{ResolveConfig, SourcePolicy};
///
/// let unrestricted = ResolveConfig::new("project", "private-spool")
///     .with_remote_concurrency(4);
///
/// let confined = ResolveConfig::new("project", "private-spool")
///     .with_source_policy(SourcePolicy::Confined { allow_network: false })
///     .with_timeout(Duration::from_secs(10))
///     .with_max_bytes(5 * 1024 * 1024)
///     .with_max_sources(100)
///     .with_max_total_bytes(25 * 1024 * 1024);
///
/// let disabled = ResolveConfig::new("project", "private-spool")
///     .with_source_policy(SourcePolicy::DenyAll);
/// ```
#[derive(Debug)]
pub struct ResolveConfig {
    base_dir: PathBuf,
    spool_dir: PathBuf,
    timeout: Duration,
    max_bytes: u64,
    max_sources: usize,
    max_total_bytes: u64,
    source_policy: SourcePolicy,
    remote_concurrency: usize,
    validated: ValidatedImages,
    batch: Option<ImageBatch>,
}

impl ResolveConfig {
    /// Create a configuration that resolves relative image paths against
    /// `base_dir` and writes validated snapshots into `spool_dir`.
    #[must_use]
    pub fn new(base_dir: impl Into<PathBuf>, spool_dir: impl Into<PathBuf>) -> Self {
        ResolveConfig {
            base_dir: base_dir.into(),
            spool_dir: spool_dir.into(),
            timeout: Duration::from_secs(30),
            max_bytes: DEFAULT_IMAGE_BYTES,
            max_sources: 1024,
            max_total_bytes: 100 * 1024 * 1024,
            source_policy: SourcePolicy::Unrestricted,
            remote_concurrency: 2,
            validated: ValidatedImages::default(),
            batch: None,
        }
    }

    /// Reuse successful format and decode checks from the preceding render.
    /// Sources are still read under the current policy and quotas. Only
    /// identical content can skip decoding.
    #[must_use]
    pub fn with_validated_images(mut self, previous: &ValidatedImages) -> Self {
        self.validated.clone_from(previous);
        self
    }

    /// Share successful validation of identical bytes across a batch.
    /// The caller still supplies a separate spool directory per document.
    #[must_use]
    pub fn with_image_batch(mut self, batch: &ImageBatch) -> Self {
        self.batch = Some(batch.clone());
        self
    }

    /// Set the per-request HTTP deadline, from DNS lookup through the response
    /// body. Defaults to 30 seconds. Image validation and the complete document
    /// have no deadline from this setting.
    /// This setting has no effect without the `network` feature.
    #[must_use]
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Set the maximum encoded bytes accepted for one image, from any source.
    /// Larger images fail individually. Defaults to 20 MiB.
    #[must_use]
    pub fn with_max_bytes(mut self, max_bytes: u64) -> Self {
        self.max_bytes = max_bytes;
        self
    }

    /// Set the maximum distinct source strings attempted in one [`resolve`] call.
    /// Failed attempts count. Repeated strings count once. Defaults to 1,024.
    /// A zero limit prevents all fetches.
    #[must_use]
    pub fn with_max_sources(mut self, max_sources: usize) -> Self {
        self.max_sources = max_sources;
        self
    }

    /// Set the maximum accepted encoded image bytes in one [`resolve`] call.
    /// Different source strings each count, even if their bytes match.
    /// Failed images do not count. Defaults to 100 MiB.
    /// A zero limit prevents all fetches.
    #[must_use]
    pub fn with_max_total_bytes(mut self, max_total_bytes: u64) -> Self {
        self.max_total_bytes = max_total_bytes;
        self
    }

    /// Set which image sources the resolver may access.
    /// Defaults to [`SourcePolicy::Unrestricted`].
    #[must_use]
    pub fn with_source_policy(mut self, source_policy: SourcePolicy) -> Self {
        self.source_policy = source_policy;
        self
    }

    /// Set the maximum simultaneous remote image fetches. Defaults to two.
    /// Zero or one selects sequential fetching. Local files and data URIs remain
    /// sequential. Source and byte quotas can reduce the batch size.
    /// Each batch waits for all its requests to finish or time out.
    /// This setting has no effect without the `network` feature.
    #[must_use]
    pub fn with_remote_concurrency(mut self, count: usize) -> Self {
        self.remote_concurrency = count.max(1);
        self
    }
}

/// A single image reference that could not be resolved.
#[derive(Debug)]
pub struct ResolveFailure {
    pub url: String,
    pub error: Error,
}

/// The outcome of resolving a set of image references.
#[derive(Debug)]
pub struct ImageResolutionReport {
    pub assets: ImageMap,
    pub failures: Vec<ResolveFailure>,
}

type Snapshots = HashMap<[u8; 32], Arc<map::Snapshot>>;

/// Resolve every image reference, embedding what it can and recording per-URL
/// failures so a single broken image never aborts the document.
///
/// Repeated references to the same source string are resolved once: a document
/// that uses one logo in fifty places fetches and decodes it a single time, and
/// a broken reference is reported once rather than once per occurrence.
///
/// Sources are processed in input order. After a quota is reached, or an image
/// would exceed the remaining byte allowance, later sources fail without being
/// fetched. Images already resolved remain available. Different source strings
/// count separately toward both quotas, even when they share a snapshot.
///
/// Remote fetching can overlap when [`ResolveConfig::with_remote_concurrency`]
/// permits it. Consecutive remote sources form bounded batches. Validation,
/// snapshot writes, and failure reporting retain source-input order.
#[must_use]
pub fn resolve(urls: &[&str], config: &ResolveConfig) -> ImageResolutionReport {
    resolve_inputs(urls, config, None)
}

/// Resolve images for a renderer that can reuse its own decoded pixels.
///
/// Only local images within the preparation budget go to the renderer.
/// Snapshot writes and diagnostics stay in source order. The same source
/// policies and quotas apply as in [`resolve`].
#[must_use]
pub fn resolve_for_layout(
    urls: &[&str],
    config: &ResolveConfig,
    decoder: &dyn LayoutDecoder,
) -> ImageResolutionReport {
    resolve_inputs(urls, config, Some(decoder))
}

fn resolve_inputs(
    urls: &[&str],
    config: &ResolveConfig,
    decoder: Option<&dyn LayoutDecoder>,
) -> ImageResolutionReport {
    let fetcher = fetch::Fetcher::new(config);
    let mut pending = decoder.map_or_else(Pending::default, |decode| {
        Pending::new(urls, &fetcher, config, decode)
    });
    let mut resolved = ImageResolutionReport {
        assets: ImageMap::new(),
        failures: Vec::new(),
    };
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut snapshots = Snapshots::new();
    let mut accepted_bytes = 0;
    let mut bytes_exhausted = false;
    let mut urls = urls.iter().copied().peekable();
    #[cfg_attr(
        not(feature = "network"),
        expect(
            clippy::while_let_on_iterator,
            reason = "with `network`, remote batching advances `urls` inside the loop"
        )
    )]
    while let Some(url) = urls.next() {
        if !seen.insert(url) {
            continue;
        }
        let result = if seen.len() > config.max_sources {
            Err(Error::SourceLimit {
                limit: config.max_sources,
            })
        } else if bytes_exhausted || accepted_bytes == config.max_total_bytes {
            Err(Error::TotalBytesLimit {
                limit: config.max_total_bytes,
            })
        } else {
            #[cfg(feature = "network")]
            {
                let remaining_bytes = config.max_total_bytes - accepted_bytes;
                let limit = remote_batch_limit(config, remaining_bytes, seen.len());
                if limit > 1 && fetch::is_remote(url) {
                    let mut batch = vec![url];
                    while batch.len() < limit {
                        let Some(&next) = urls.peek().filter(|next| fetch::is_remote(next)) else {
                            break;
                        };
                        urls.next();
                        if seen.insert(next) {
                            batch.push(next);
                        }
                    }
                    let responses = fetcher.fetch_parallel(&batch, config.max_bytes);
                    for (url, raw) in batch.into_iter().zip(responses) {
                        let result = finish_image(
                            raw.map(Fetched::new),
                            config,
                            config.max_total_bytes - accepted_bytes,
                            &mut snapshots,
                        );
                        record_image(
                            url,
                            result,
                            &mut resolved,
                            &mut accepted_bytes,
                            &mut bytes_exhausted,
                        );
                    }
                    continue;
                }
            }
            let remaining = config.max_total_bytes - accepted_bytes;
            let raw = pending.inputs.pop_front().unwrap_or_else(|| {
                fetcher
                    .fetch(url, config.max_bytes.min(remaining))
                    .map(Fetched::new)
            });
            finish_image(raw, config, remaining, &mut snapshots)
        };
        record_image(
            url,
            result,
            &mut resolved,
            &mut accepted_bytes,
            &mut bytes_exhausted,
        );
    }
    if let Some(batch) = &config.batch
        && batch.defer_unique(snapshots.values().filter(|s| s.png.is_some()).count())
    {
        resolved.assets.prepare_shared_only = Some(batch.clone());
    }
    resolved.assets.prepared = pending.used;
    resolved.assets.layout = pending.layout.map(Box::new);
    resolved.assets.unresolved = !resolved.failures.is_empty();
    resolved
}

#[cfg(feature = "network")]
fn remote_batch_limit(config: &ResolveConfig, remaining_bytes: u64, seen: usize) -> usize {
    if config.max_bytes == 0
        || !matches!(
            config.source_policy,
            SourcePolicy::Unrestricted
                | SourcePolicy::Confined {
                    allow_network: true
                }
        )
    {
        return 1;
    }
    // Reserve the full per-image cap for each request before starting a batch.
    // Its responses must fit the remaining document allowance, even if every
    // image is accepted. A smaller allowance therefore stays sequential and
    // can stop before fetching any later source.
    config
        .remote_concurrency
        .min(usize::try_from(remaining_bytes / config.max_bytes).unwrap_or(usize::MAX))
        .min(config.max_sources.saturating_sub(seen).saturating_add(1))
}

fn record_image(
    url: &str,
    result: Result<(Arc<map::Snapshot>, u64), Error>,
    resolved: &mut ImageResolutionReport,
    accepted_bytes: &mut u64,
    bytes_exhausted: &mut bool,
) {
    match result {
        Ok((image, size)) => {
            *accepted_bytes += size;
            resolved.assets.insert(url.to_string(), image);
        }
        Err(error) => {
            *bytes_exhausted |= matches!(error, Error::TotalBytesLimit { .. });
            resolved.failures.push(ResolveFailure {
                url: url.to_string(),
                error,
            });
        }
    }
}

fn finish_image(
    raw: Result<Fetched, Error>,
    config: &ResolveConfig,
    remaining_bytes: u64,
    snapshots: &mut Snapshots,
) -> Result<(Arc<map::Snapshot>, u64), Error> {
    let mut input = raw.map_err(|error| {
        if remaining_bytes < config.max_bytes && matches!(error, Error::TooLarge { .. }) {
            Error::TotalBytesLimit {
                limit: config.max_total_bytes,
            }
        } else {
            error
        }
    })?;
    let checked = input.checked.take();
    let digest = input.digest;
    let raw = input.bytes();
    // Every distinct source is fetched under the active policy and charged
    // to the byte quota. Only successful snapshots from this call can be
    // reused without writing a fresh file in the caller's spool directory.
    let entry = match snapshots.entry(digest) {
        Entry::Occupied(entry) => return Ok((Arc::clone(entry.get()), raw.len() as u64)),
        Entry::Vacant(entry) => entry,
    };
    let detect::Detected {
        extension,
        png_bytes,
    } = if let Some(checked) = checked {
        checked?
    } else if let Some(extension) = config.validated.extension(&digest) {
        detect::Detected {
            extension,
            png_bytes: None,
        }
    } else {
        match &config.batch {
            Some(batch) => batch.check(digest, || detect::detect(raw))?,
            None => detect::detect(raw)?,
        }
    };
    let name = path::content_name(&digest, extension);
    let virtual_path = path::virtual_path(&name);
    let path = spool::write(&config.spool_dir, &name, raw)?;
    let image = ResolvedImage { virtual_path, path };
    let snapshot = entry.insert(Arc::new(map::Snapshot {
        image,
        digest,
        extension,
        png: png_bytes.map(|size| map::Png::new(raw.len(), size)),
        prepared: input.prepared_bytes(),
    }));
    Ok((Arc::clone(snapshot), raw.len() as u64))
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine as _;

    // A valid 1×1 PNG.
    const PNG_1X1_B64: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABAQMAAAAl21bKAAAAA1BMVEXyVTNpJlJjAAAACklEQVQI12NgAAAAAgAB4iG8MwAAAABJRU5ErkJggg==";

    fn png_bytes() -> Result<Vec<u8>, base64::DecodeError> {
        base64::engine::general_purpose::STANDARD.decode(PNG_1X1_B64)
    }

    fn missing_image(url: &str) -> std::io::Error {
        std::io::Error::other(format!("image {url} was not resolved"))
    }

    fn has_extension(path: &str, extension: &str) -> bool {
        std::path::Path::new(path)
            .extension()
            .is_some_and(|ext| ext == extension)
    }

    fn spool() -> std::io::Result<tempfile::TempDir> {
        tempfile::tempdir()
    }

    fn spooled_config(spool: &tempfile::TempDir) -> ResolveConfig {
        ResolveConfig::new(".", spool.path())
    }

    fn assets_are_empty(assets: &ImageMap) -> bool {
        assets.images().next().is_none()
    }

    #[test]
    fn failed_image_requests_still_make_a_preview_depend_on_its_sources()
    -> Result<(), Box<dyn std::error::Error>> {
        let project = tempfile::tempdir()?;
        let output = spool()?;
        let config = ResolveConfig::new(project.path(), output.path());
        let mut assets = resolve(&[], &config).assets;
        assert!(!assets.validated_images().has_sources());
        let missing = resolve(&["plot.png"], &config);
        assert!(assets_are_empty(&missing.assets));
        assert_eq!(missing.failures.len(), 1);
        assets.extend(missing.assets);
        assert!(assets.validated_images().has_sources());
        std::fs::write(project.path().join("plot.png"), png_bytes()?)?;
        let available = resolve(&["plot.png"], &config);
        assert!(available.failures.is_empty());
        assert!(available.assets.validated_images().has_sources());
        Ok(())
    }

    #[test]
    fn refresh_remembers_only_complete_small_sets_of_file_names()
    -> Result<(), Box<dyn std::error::Error>> {
        let project = tempfile::tempdir()?;
        let spool = spool()?;
        let config = ResolveConfig::new(project.path(), spool.path());
        let png = png_bytes()?;
        for name in ["a.png", "b.png", "c.png"] {
            std::fs::write(project.path().join(name), &png)?;
        }
        let addresses = ["c.png", "a.png", "c.png"];
        let key = resolve(&addresses, &config).assets.validated_images();
        assert_eq!(key.local_sources(), Some(vec!["a.png", "c.png"]));
        assert!(key.matches_resolved(&resolve(&["a.png", "c.png"], &config).assets));
        assert!(!key.matches_resolved(&resolve(&["b.png", "c.png"], &config).assets));
        let mixed = format!("data:image/png;base64,{PNG_1X1_B64}");
        let mixed = resolve(&["a.png", &mixed], &config);
        assert!(mixed.failures.is_empty());
        assert!(mixed.assets.validated_images().local_sources().is_none());
        let missing = resolve(&["a.png", "missing.png"], &config);
        assert_eq!(missing.failures.len(), 1);
        assert!(missing.assets.validated_images().local_sources().is_none());
        assert!(ImageMap::new().validated_images().local_sources().is_none());
        Ok(())
    }

    #[test]
    fn refresh_drops_long_lists_of_names_without_losing_validation()
    -> Result<(), Box<dyn std::error::Error>> {
        let project = tempfile::tempdir()?;
        let spool = spool()?;
        let config = ResolveConfig::new(project.path(), spool.path());
        let png = png_bytes()?;
        let names: Vec<_> = (0..48)
            .map(|i| format!("{}-{i}.png", "x".repeat(90)))
            .collect();
        for name in &names {
            std::fs::write(project.path().join(name), &png)?;
        }
        let urls: Vec<_> = names.iter().map(String::as_str).collect();
        let report = resolve(&urls, &config);
        assert!(report.failures.is_empty());
        let key = report.assets.validated_images();
        assert!(key.local_sources().is_none());
        assert!(key.matches_resolved(&report.assets));
        Ok(())
    }

    #[test]
    fn a_refresh_detects_swapped_pictures_with_the_same_set_of_digests()
    -> Result<(), Box<dyn std::error::Error>> {
        let project = tempfile::tempdir()?;
        let first = project.path().join("first.svg");
        let second = project.path().join("second.svg");
        let red = r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><path fill="red" d="M0 0h8v8Z"/></svg>"#;
        let tan = red.replace("red", "tan");
        std::fs::write(&first, red)?;
        std::fs::write(&second, &tan)?;
        let spool = spool()?;
        let config = ResolveConfig::new(project.path(), spool.path());
        let urls = ["first.svg", "second.svg"];
        let key = resolve(&urls, &config).assets.validated_images();
        let config = config.with_validated_images(&key);
        let fresh = resolve(&["second.svg", "first.svg"], &config);
        assert!(key.matches_resolved(&fresh.assets));
        std::fs::write(&first, tan)?;
        std::fs::write(&second, red)?;
        let swapped = resolve(&urls, &config);
        assert!(swapped.failures.is_empty());
        assert!(!key.matches_resolved(&swapped.assets));

        let missing = resolve(&["missing.svg", "second.svg"], &config);
        assert!(
            !missing
                .assets
                .validated_images()
                .matches_resolved(&missing.assets)
        );
        assert!(!key.matches_resolved(&missing.assets));
        let empty = ImageMap::new();
        assert!(!empty.validated_images().matches_resolved(&empty));
        Ok(())
    }

    #[test]
    fn snapshot_fingerprint_tracks_the_bytes_across_resolutions()
    -> Result<(), Box<dyn std::error::Error>> {
        let project = tempfile::tempdir()?;
        let file = project.path().join("plot.svg");
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10" fill="red"/></svg>"#;
        std::fs::write(&file, svg)?;
        std::fs::write(project.path().join("pic.png"), png_bytes()?)?;
        let first = spool()?;
        let second = spool()?;
        let old = ResolveConfig::new(project.path(), first.path());
        let new = ResolveConfig::new(project.path(), second.path());
        let original = resolve(&["pic.png", "plot.svg"], &old).assets;
        let key = original.validated_images();
        assert!(key.size_bytes() > 0);
        let new = new.with_validated_images(&key);
        let mut refreshed = resolve(&["plot.svg", "pic.png"], &new).assets;
        assert_eq!(key, refreshed.validated_images());
        std::fs::write(&file, svg.replace("red", "tan"))?;
        refreshed.extend(resolve(&["plot.svg"], &new).assets);
        assert_ne!(key, refreshed.validated_images());
        assert_ne!(key, resolve(&["pic.png"], &old).assets.validated_images());
        assert_eq!(ImageMap::new().validated_images().size_bytes(), 0);
        std::fs::write(&file, "<svg")?;
        let broken = resolve(&["plot.svg"], &new);
        assert!(assets_are_empty(&broken.assets));
        assert_eq!(broken.failures.len(), 1);
        Ok(())
    }

    #[test]
    fn batch_validation_rechecks_permissions_quotas_and_file_contents()
    -> Result<(), Box<dyn std::error::Error>> {
        let project = tempfile::tempdir()?;
        let file = project.path().join("plot.svg");
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10" fill="red"/></svg>"#;
        std::fs::write(&file, svg)?;
        let batch = ImageBatch::default();
        let first = spool()?;
        let second = spool()?;
        let config = |dir: &tempfile::TempDir| {
            ResolveConfig::new(project.path(), dir.path()).with_image_batch(&batch)
        };
        let original = resolve(&["plot.svg"], &config(&first));
        let copy = resolve(&["plot.svg"], &config(&second));
        let original = original.assets.get("plot.svg").ok_or("missing original")?;
        let copy = copy.assets.get("plot.svg").ok_or("missing copy")?;
        assert_eq!(original.virtual_path, copy.virtual_path);
        assert_ne!(original.path, copy.path);
        let restricted = config(&second).with_source_policy(SourcePolicy::DenyAll);
        assert!(matches!(
            resolve(&["plot.svg"], &restricted).failures.as_slice(),
            [ResolveFailure {
                error: Error::AccessDenied(_),
                ..
            }]
        ));
        let small = config(&second).with_max_total_bytes(10);
        assert!(matches!(
            resolve(&["plot.svg"], &small).failures.as_slice(),
            [ResolveFailure {
                error: Error::TotalBytesLimit { .. },
                ..
            }]
        ));

        std::fs::write(&file, svg.replace("red", "tan"))?;
        let revised = resolve(&["plot.svg"], &config(&second));
        let revised = revised.assets.get("plot.svg").ok_or("missing revision")?;
        assert_ne!(original.virtual_path, revised.virtual_path);
        assert_eq!(std::fs::read_to_string(&original.path)?, svg);
        std::fs::remove_file(file)?;
        let missing = resolve(&["plot.svg"], &config(&second));
        assert!(assets_are_empty(&missing.assets));
        assert_eq!(missing.failures.len(), 1);
        Ok(())
    }

    #[test]
    fn prior_validation_still_checks_access_and_charges_each_source()
    -> Result<(), Box<dyn std::error::Error>> {
        let data = format!("data:image/png;base64,{PNG_1X1_B64}");
        let original = spool()?;
        let initial = resolve(&[&data], &spooled_config(&original));
        let next = spool()?;
        let known = initial.assets.validated_images();
        let config = spooled_config(&next).with_validated_images(&known);
        let size = u64::try_from(png_bytes()?.len())?;
        let other = format!("data:image/png;base64, {PNG_1X1_B64}");
        let limited = resolve(&[&data, &other], &config.with_max_total_bytes(size));
        assert!(limited.assets.get(&data).is_some());
        assert!(matches!(
            limited.failures.as_slice(),
            [ResolveFailure {
                error: Error::TotalBytesLimit { .. },
                ..
            }]
        ));
        let denied = spooled_config(&next)
            .with_validated_images(&known)
            .with_source_policy(SourcePolicy::DenyAll);
        let blocked = resolve(&[&data], &denied);
        assert!(assets_are_empty(&blocked.assets));
        assert_eq!(blocked.failures.len(), 1);
        Ok(())
    }

    #[test]
    fn busy_batches_wait_for_a_second_request_before_preparing_small_sets()
    -> Result<(), Box<dyn std::error::Error>> {
        let url = format!("data:image/png;base64,{PNG_1X1_B64}");
        let alias = format!("data:image/png;base64, {PNG_1X1_B64}");
        let batch = ImageBatch::new(4);
        let first = spool()?;
        let second = spool()?;
        let images = resolve(
            &[&url, &alias],
            &spooled_config(&first).with_image_batch(&batch),
        )
        .assets;
        assert!(images.for_layout(&url).is_some());
        assert_eq!(images.layout_pngs().count(), 0);

        let other = resolve(&[&alias], &spooled_config(&second).with_image_batch(&batch)).assets;
        assert!(other.for_layout(&alias).is_some());
        assert_eq!(other.layout_pngs().count(), 1);
        assert_eq!(images.layout_pngs().count(), 2);
        assert_ne!(
            images.get(&url).ok_or("missing first")?.path,
            other.get(&alias).ok_or("missing second")?.path
        );

        let small = ImageBatch::new(2);
        let images = resolve(&[&url], &spooled_config(&second).with_image_batch(&small)).assets;
        assert!(images.for_layout(&url).is_some());
        assert_eq!(images.layout_pngs().count(), 1);
        Ok(())
    }

    #[test]
    fn only_referenced_fresh_pngs_are_candidates_for_early_layout()
    -> Result<(), Box<dyn std::error::Error>> {
        let url = format!("data:image/png;base64,{PNG_1X1_B64}");
        let first = spool()?;
        let images = resolve(&[&url], &spooled_config(&first)).assets;
        let validated = images.validated_images();
        let png = images.get(&url).ok_or("missing snapshot")?;
        assert_eq!(images.layout_pngs().count(), 0);
        assert!(images.for_layout("unknown").is_none());
        assert!(images.for_layout(&url).is_some());
        let (figure, encoded, decoded) = images.layout_pngs().next().ok_or("missing figure")?;
        assert!(std::ptr::eq(png, figure));
        assert_eq!((encoded, decoded), (png_bytes()?.len(), 3));
        assert_eq!(images.validated_images(), validated);

        let second = spool()?;
        let config = spooled_config(&second).with_validated_images(&validated);
        let next = resolve(&[&url], &config).assets;
        assert!(next.for_layout(&url).is_some());
        assert_eq!(next.layout_pngs().count(), 0);
        Ok(())
    }

    #[test]
    fn resolves_data_uri_png() -> Result<(), Box<dyn std::error::Error>> {
        let url = format!("data:image/png;base64,{PNG_1X1_B64}");
        let spool = spool()?;
        let resolved = resolve(&[url.as_str()], &spooled_config(&spool));
        assert!(resolved.failures.is_empty(), "{:?}", resolved.failures);
        let image = resolved
            .assets
            .get(&url)
            .ok_or_else(|| missing_image(&url))?;
        assert!(has_extension(&image.virtual_path, "png"));
        Ok(())
    }

    #[test]
    fn resolves_local_file_relative_to_base_dir() -> Result<(), Box<dyn std::error::Error>> {
        let base = tempfile::tempdir()?;
        std::fs::write(base.path().join("pic.png"), png_bytes()?)?;
        let spool = spool()?;
        let config = ResolveConfig::new(base.path(), spool.path()).with_source_policy(
            SourcePolicy::Confined {
                allow_network: false,
            },
        );
        let resolved = resolve(&["pic.png"], &config);
        assert!(resolved.failures.is_empty(), "{:?}", resolved.failures);
        assert!(resolved.assets.get("pic.png").is_some());
        Ok(())
    }

    #[test]
    fn resolves_percent_encoded_local_file() -> Result<(), Box<dyn std::error::Error>> {
        let base = tempfile::tempdir()?;
        std::fs::write(base.path().join("pic one.png"), png_bytes()?)?;
        let spool = spool()?;
        let resolved = resolve(
            &["pic%20one.png"],
            &ResolveConfig::new(base.path(), spool.path()),
        );

        assert!(resolved.failures.is_empty(), "{:?}", resolved.failures);
        assert!(resolved.assets.get("pic%20one.png").is_some());
        Ok(())
    }

    #[test]
    fn local_file_is_spooled_as_a_stable_snapshot() -> Result<(), Box<dyn std::error::Error>> {
        let base = tempfile::tempdir()?;
        let source = base.path().join("pic.png");
        let original = png_bytes()?;
        std::fs::write(&source, &original)?;
        let spool = spool()?;
        let config = ResolveConfig::new(base.path(), spool.path());
        let resolved = resolve(&["pic.png"], &config);
        let image = resolved
            .assets
            .get("pic.png")
            .ok_or_else(|| missing_image("pic.png"))?;
        assert!(image.path.starts_with(spool.path()));

        std::fs::remove_file(source)?;
        assert_eq!(std::fs::read(&image.path)?, original);
        Ok(())
    }

    #[test]
    fn data_uri_is_spooled_to_disk() -> Result<(), Box<dyn std::error::Error>> {
        // A `data:` image has no on-disk home, so it is written into the spool
        // and the resolved path points there — the bytes are not kept in memory.
        let url = format!("data:image/png;base64,{PNG_1X1_B64}");
        let spool = spool()?;
        let resolved = resolve(&[url.as_str()], &spooled_config(&spool));
        let image = resolved
            .assets
            .get(&url)
            .ok_or_else(|| missing_image(&url))?;
        assert!(image.path.starts_with(spool.path()));
        assert!(image.path.exists(), "spooled file should be on disk");
        Ok(())
    }

    #[test]
    fn image_over_max_bytes_is_a_failure() -> Result<(), Box<dyn std::error::Error>> {
        // A well-formed PNG that is rejected purely for exceeding the size cap,
        // proving the limit is enforced on local files, not just remote ones.
        let base = tempfile::tempdir()?;
        std::fs::write(base.path().join("big.png"), png_bytes()?)?;
        let spool = spool()?;
        let config = ResolveConfig::new(base.path(), spool.path()).with_max_bytes(4);
        let resolved = resolve(&["big.png"], &config);
        assert_eq!(resolved.failures.len(), 1);
        assert!(assets_are_empty(&resolved.assets));
        Ok(())
    }

    #[test]
    fn missing_local_file_is_a_failure_not_a_panic() -> Result<(), Box<dyn std::error::Error>> {
        let spool = spool()?;
        let resolved = resolve(&["does-not-exist.png"], &spooled_config(&spool));
        assert_eq!(resolved.failures.len(), 1);
        assert!(assets_are_empty(&resolved.assets));
        Ok(())
    }

    #[test]
    fn image_aliases_share_a_snapshot_only_within_the_current_resolution()
    -> Result<(), Box<dyn std::error::Error>> {
        let project = tempfile::tempdir()?;
        let path = project.path().join("logo.png");
        let data = format!("data:image/png;base64,{PNG_1X1_B64}");
        std::fs::write(&path, png_bytes()?)?;
        let first = spool()?;
        let inputs = ["logo.png", data.as_str()];
        let report = resolve(&inputs, &ResolveConfig::new(project.path(), first.path()));
        assert!(report.failures.is_empty());
        let file = report.assets.get("logo.png").ok_or("missing logo")?;
        let inline = report.assets.get(&data).ok_or("missing inline image")?;
        assert!(std::ptr::eq(file, inline));
        assert_eq!(report.assets.images().count(), 2);

        let next = spool()?;
        std::fs::write(&path, b"broken")?;
        let config = ResolveConfig::new(project.path(), next.path())
            .with_validated_images(&report.assets.validated_images());
        let changed = resolve(&inputs, &config);
        assert_eq!(changed.failures.len(), 1);
        assert!(changed.assets.get("logo.png").is_none());
        let remaining = changed.assets.get(&data).ok_or("missing inline image")?;
        assert!(remaining.path.starts_with(next.path()));
        assert_eq!(std::fs::read(&remaining.path)?, png_bytes()?);
        Ok(())
    }

    #[test]
    fn identical_bytes_share_a_virtual_path() -> Result<(), Box<dyn std::error::Error>> {
        let a = format!("data:image/png;base64,{PNG_1X1_B64}");
        let b = format!("data:image/png;base64, {PNG_1X1_B64}"); // whitespace ignored
        let spool = spool()?;
        let resolved = resolve(&[a.as_str(), b.as_str()], &spooled_config(&spool));
        let path_a = &resolved
            .assets
            .get(&a)
            .ok_or_else(|| missing_image(&a))?
            .virtual_path;
        let path_b = &resolved
            .assets
            .get(&b)
            .ok_or_else(|| missing_image(&b))?
            .virtual_path;
        assert_eq!(path_a, path_b);
        Ok(())
    }

    #[test]
    fn detects_svg_by_content() -> Result<(), Box<dyn std::error::Error>> {
        let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"10\" height=\"10\"></svg>";
        let url = format!("data:image/svg+xml,{svg}");
        let spool = spool()?;
        let resolved = resolve(&[url.as_str()], &spooled_config(&spool));
        assert!(resolved.failures.is_empty(), "{:?}", resolved.failures);
        let image = resolved
            .assets
            .get(&url)
            .ok_or_else(|| missing_image(&url))?;
        assert!(has_extension(&image.virtual_path, "svg"));
        Ok(())
    }

    #[test]
    fn malformed_svg_is_a_failure_not_embedded() -> Result<(), Box<dyn std::error::Error>> {
        // Sniffs as SVG but is malformed XML (mismatched tags): `usvg` rejects
        // it, so Typst would too. Catch it here as a per-image failure instead
        // of letting it abort the whole compile.
        let url = "data:image/svg+xml,<svg xmlns=\"http://www.w3.org/2000/svg\"><g></svg>";
        let spool = spool()?;
        let resolved = resolve(&[url], &spooled_config(&spool));
        assert_eq!(resolved.failures.len(), 1, "{:?}", resolved.failures);
        assert!(assets_are_empty(&resolved.assets));
        assert!(
            resolved
                .failures
                .first()
                .is_some_and(|failure| matches!(failure.error, Error::Svg(_)))
        );
        Ok(())
    }

    #[test]
    fn percent_encoded_data_uri_svg_resolves() -> Result<(), Box<dyn std::error::Error>> {
        // A non-base64 `data:` payload is percent-encoded (RFC 2397); the escapes
        // must be decoded before format detection.
        let url = "data:image/svg+xml,%3Csvg%20xmlns=%22http://www.w3.org/2000/svg%22%20width=%2210%22%20height=%2210%22/%3E";
        let spool = spool()?;
        let resolved = resolve(&[url], &spooled_config(&spool));
        assert!(resolved.failures.is_empty(), "{:?}", resolved.failures);
        let image = resolved.assets.get(url).ok_or_else(|| missing_image(url))?;
        assert!(has_extension(&image.virtual_path, "svg"));
        Ok(())
    }

    #[test]
    fn svg_external_image_references_are_not_loaded() -> Result<(), Box<dyn std::error::Error>> {
        let external = tempfile::NamedTempFile::new()?;
        std::fs::write(external.path(), b"not an image")?;
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"1\" height=\"1\"><image href=\"{}\"/></svg>",
            external.path().display()
        );
        let url = format!("data:image/svg+xml,{svg}");
        let spool = spool()?;
        let resolved = resolve(&[url.as_str()], &spooled_config(&spool));

        assert!(resolved.failures.is_empty(), "{:?}", resolved.failures);
        assert!(resolved.assets.get(&url).is_some());
        Ok(())
    }

    #[test]
    fn deny_all_policy_rejects_data_uris() -> Result<(), Box<dyn std::error::Error>> {
        let url = format!("data:image/png;base64,{PNG_1X1_B64}");
        let spool = spool()?;
        let config = spooled_config(&spool).with_source_policy(SourcePolicy::DenyAll);
        let resolved = resolve(&[url.as_str()], &config);

        assert!(
            resolved
                .failures
                .first()
                .is_some_and(|failure| { matches!(failure.error, Error::AccessDenied(_)) })
        );
        Ok(())
    }

    #[test]
    fn confined_policy_rejects_files_outside_base() -> Result<(), Box<dyn std::error::Error>> {
        let base = tempfile::tempdir()?;
        let outside = tempfile::tempdir()?;
        let outside_image = outside.path().join("outside.png");
        std::fs::write(&outside_image, png_bytes()?)?;
        let outside_url = url::Url::from_file_path(&outside_image)
            .map_err(|()| std::io::Error::other("could not build file URL"))?;
        let spool = spool()?;
        let config = ResolveConfig::new(base.path(), spool.path()).with_source_policy(
            SourcePolicy::Confined {
                allow_network: true,
            },
        );
        let resolved = resolve(&[outside_url.as_str()], &config);

        assert!(
            resolved
                .failures
                .first()
                .is_some_and(|failure| { matches!(failure.error, Error::AccessDenied(_)) })
        );
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn confined_policy_rejects_symlinks_outside_base() -> Result<(), Box<dyn std::error::Error>> {
        let base = tempfile::tempdir()?;
        let outside = tempfile::tempdir()?;
        let outside_image = outside.path().join("outside.png");
        std::fs::write(&outside_image, png_bytes()?)?;
        std::os::unix::fs::symlink(&outside_image, base.path().join("link.png"))?;
        let spool = spool()?;
        let config = ResolveConfig::new(base.path(), spool.path()).with_source_policy(
            SourcePolicy::Confined {
                allow_network: true,
            },
        );
        let resolved = resolve(&["link.png"], &config);

        assert!(
            resolved
                .failures
                .first()
                .is_some_and(|failure| { matches!(failure.error, Error::AccessDenied(_)) })
        );
        Ok(())
    }

    #[test]
    fn confined_policy_can_disable_network() -> Result<(), Box<dyn std::error::Error>> {
        let spool = spool()?;
        let config = spooled_config(&spool).with_source_policy(SourcePolicy::Confined {
            allow_network: false,
        });
        let resolved = resolve(&["https://example.com/pic.png"], &config);

        assert!(
            resolved
                .failures
                .first()
                .is_some_and(|failure| { matches!(failure.error, Error::AccessDenied(_)) })
        );
        Ok(())
    }

    #[test]
    fn base64_data_uri_over_cap_is_too_large() -> Result<(), Box<dyn std::error::Error>> {
        // The oversized payload is rejected from its length before it is decoded.
        let url = format!("data:image/png;base64,{PNG_1X1_B64}");
        let spool = spool()?;
        let config = spooled_config(&spool).with_max_bytes(4);
        let resolved = resolve(&[url.as_str()], &config);
        assert_eq!(resolved.failures.len(), 1, "{:?}", resolved.failures);
        assert!(
            resolved
                .failures
                .first()
                .is_some_and(|failure| matches!(failure.error, Error::TooLarge { .. }))
        );
        Ok(())
    }

    #[test]
    fn duplicate_references_are_reported_once() -> Result<(), Box<dyn std::error::Error>> {
        // The same broken reference used twice yields a single failure, proving
        // resolution deduplicates by source string.
        let spool = spool()?;
        let resolved = resolve(&["missing.png", "missing.png"], &spooled_config(&spool));
        assert_eq!(resolved.failures.len(), 1, "{:?}", resolved.failures);
        Ok(())
    }

    #[cfg(feature = "network")]
    #[test]
    fn fetches_remote_image() -> Result<(), Box<dyn std::error::Error>> {
        let mut server = mockito::Server::new();
        let mock = server
            .mock("GET", "/pic.png")
            .with_status(200)
            .with_header("content-type", "image/png")
            .with_body(png_bytes()?)
            .create();
        let url = format!("{}/pic.png", server.url());

        let spool = spool()?;
        let resolved = resolve(&[url.as_str()], &spooled_config(&spool));
        mock.assert();
        assert!(resolved.failures.is_empty(), "{:?}", resolved.failures);
        let image = resolved
            .assets
            .get(&url)
            .ok_or_else(|| missing_image(&url))?;
        assert!(has_extension(&image.virtual_path, "png"));
        Ok(())
    }

    #[cfg(feature = "network")]
    #[test]
    fn remote_404_is_reported_as_http_status() -> Result<(), Box<dyn std::error::Error>> {
        let mut server = mockito::Server::new();
        let _mock = server.mock("GET", "/missing.png").with_status(404).create();
        let url = format!("{}/missing.png", server.url());

        let spool = spool()?;
        let resolved = resolve(&[url.as_str()], &spooled_config(&spool));
        assert_eq!(resolved.failures.len(), 1);
        assert!(assets_are_empty(&resolved.assets));
        assert!(
            resolved
                .failures
                .first()
                .is_some_and(|failure| matches!(failure.error, Error::HttpStatus(404)))
        );
        Ok(())
    }

    #[cfg(feature = "network")]
    #[test]
    fn remote_body_over_cap_is_too_large() -> Result<(), Box<dyn std::error::Error>> {
        let mut server = mockito::Server::new();
        let _mock = server
            .mock("GET", "/big.png")
            .with_status(200)
            .with_header("content-type", "image/png")
            .with_body(png_bytes()?)
            .create();
        let url = format!("{}/big.png", server.url());
        let spool = spool()?;
        let config = spooled_config(&spool).with_max_bytes(4);

        let resolved = resolve(&[url.as_str()], &config);
        assert_eq!(resolved.failures.len(), 1, "{:?}", resolved.failures);
        assert!(
            resolved
                .failures
                .first()
                .is_some_and(|failure| matches!(failure.error, Error::TooLarge { .. })),
            "expected TooLarge, got {:?}",
            resolved.failures.first().map(|f| &f.error)
        );
        Ok(())
    }

    #[cfg(feature = "network")]
    #[test]
    fn decompressed_remote_body_is_capped() -> Result<(), Box<dyn std::error::Error>> {
        const GZIP_SVG: &[u8] = &[
            0x1f, 0x8b, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03, 0xb3, 0x29, 0x2e, 0x4b,
            0x57, 0xa8, 0xc8, 0xcd, 0xc9, 0x2b, 0xb6, 0x55, 0xca, 0x28, 0x29, 0x29, 0xb0, 0xd2,
            0xd7, 0x2f, 0x2f, 0x2f, 0xd7, 0x2b, 0x37, 0xd6, 0xcb, 0x2f, 0x4a, 0xd7, 0x37, 0x32,
            0x30, 0x30, 0xd0, 0x07, 0xaa, 0x50, 0x52, 0x28, 0xcf, 0x4c, 0x29, 0xc9, 0xb0, 0x55,
            0x32, 0x54, 0x52, 0xc8, 0x48, 0xcd, 0x4c, 0xcf, 0x28, 0x01, 0x31, 0xed, 0x14, 0x46,
            0xc1, 0x88, 0x06, 0x36, 0xa0, 0xb4, 0x61, 0x07, 0x00, 0x73, 0x78, 0x80, 0xe1, 0x43,
            0x02, 0x00, 0x00,
        ];
        let mut server = mockito::Server::new();
        let _mock = server
            .mock("GET", "/large.svg")
            .with_status(200)
            .with_header("content-type", "image/svg+xml")
            .with_header("content-encoding", "gzip")
            .with_body(GZIP_SVG)
            .create();
        let url = format!("{}/large.svg", server.url());
        let spool = spool()?;
        let config = spooled_config(&spool).with_max_bytes(100);
        let resolved = resolve(&[url.as_str()], &config);

        assert!(
            resolved
                .failures
                .first()
                .is_some_and(|failure| { matches!(failure.error, Error::TooLarge { .. }) })
        );

        let config = config
            .with_max_bytes(20 * 1024 * 1024)
            .with_max_total_bytes(100);
        let data = format!("data:image/png;base64,{PNG_1X1_B64}");
        let resolved = resolve(&[&data, url.as_str()], &config);
        assert!(resolved.assets.get(&data).is_some());
        assert_eq!(resolved.failures.len(), 1);
        assert!(resolved.failures.first().is_some_and(|failure| {
            matches!(failure.error, Error::TotalBytesLimit { limit: 100 })
        }));
        Ok(())
    }

    #[cfg(not(feature = "network"))]
    #[test]
    fn remote_url_without_network_feature_is_a_failure() -> Result<(), Box<dyn std::error::Error>> {
        let spool = spool()?;
        let config = spooled_config(&spool).with_remote_concurrency(4);
        let resolved = resolve(&["https://example.com/pic.png"], &config);
        assert_eq!(resolved.failures.len(), 1);
        assert!(assets_are_empty(&resolved.assets));
        Ok(())
    }

    #[test]
    fn corrupt_image_is_a_failure_not_embedded() -> Result<(), Box<dyn std::error::Error>> {
        // Valid PNG magic + IHDR, but the pixel data is garbage: a decode-time
        // failure that must be caught here rather than aborting the render.
        let mut bytes = png_bytes()?;
        for byte in bytes.iter_mut().skip(40) {
            *byte = 0xff;
        }
        let url = format!("data:image/png;base64,{}", {
            base64::engine::general_purpose::STANDARD.encode(&bytes)
        });
        let spool = spool()?;
        let resolved = resolve(&[url.as_str()], &spooled_config(&spool));
        assert_eq!(resolved.failures.len(), 1, "expected a decode failure");
        assert!(assets_are_empty(&resolved.assets));
        Ok(())
    }
}
