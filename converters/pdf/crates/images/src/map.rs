use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, Ordering},
    },
};

use crate::{EncodedImage, ImageBatch, batch::Layout};

/// A resolved image, ready to embed: the on-disk file its bytes live in plus the
/// stable virtual path both the emitter (which references it) and the renderer
/// (which serves the bytes) agree on.
///
/// The renderer reads [`path`] when it needs the image. Only the path and
/// metadata are kept here, even when the renderer prepares a PNG early.
///
/// [`path`]: ResolvedImage::path
#[derive(Debug)]
pub struct ResolvedImage {
    /// The project-root-relative path used in the generated `#image("…")` call
    /// and as the file-resolver key. Content-hashed, so identical images share
    /// a path.
    pub virtual_path: String,
    /// The validated snapshot in the caller-owned spool directory.
    pub path: PathBuf,
}

#[derive(Debug)]
pub(super) struct Snapshot {
    pub(super) image: ResolvedImage,
    pub(super) digest: [u8; 32],
    pub(super) extension: &'static str,
    pub(super) png: Option<Png>,
    pub(super) prepared: Weak<Vec<u8>>,
}

#[derive(Debug)]
pub(super) struct Png {
    encoded: usize,
    decoded: usize,
    referenced: AtomicBool,
}

impl Png {
    pub(super) const fn new(encoded: usize, decoded: usize) -> Self {
        Self {
            encoded,
            decoded,
            referenced: AtomicBool::new(false),
        }
    }
}

/// Successful image digests, formats and source positions from one
/// render, and whether any image failed. A small set of local source
/// names can be kept for refreshing an unchanged editor buffer.
/// Encoded images, pixels and spool paths are never retained.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ValidatedImages {
    // Sorted by digest for validation lookups. Keep each digest's
    // position in source-name order so swapping two files is a change.
    entries: Vec<([u8; 32], &'static str, usize)>,
    sources: Option<Arc<[Box<str>]>>,
    unresolved: bool,
}

impl ValidatedImages {
    /// Storage used by the retained validation records.
    #[must_use]
    pub fn size_bytes(&self) -> usize {
        let names = self.sources.as_deref().unwrap_or_default();
        std::mem::size_of_val(self.entries.as_slice())
            + std::mem::size_of_val(names)
            + names.iter().map(|name| name.len()).sum::<usize>()
    }

    /// Return the local paths from a complete resolution in source-name
    /// order, when available. Resolve them again under the current policy
    /// and quotas. If this returns `None`, collect the sources as usual.
    #[must_use]
    pub fn local_sources(&self) -> Option<Vec<&str>> {
        Some(self.sources.as_ref()?.iter().map(AsRef::as_ref).collect())
    }

    /// Whether a source was requested, including images that could not be
    /// resolved. A missing file can appear between previews.
    #[must_use]
    pub fn has_sources(&self) -> bool {
        self.unresolved || !self.entries.is_empty()
    }

    /// Compare a fresh resolution of the same source names. Require at
    /// least one image and no failures in either render. The caller must
    /// know the names are unchanged.
    #[must_use]
    pub fn matches_resolved(&self, images: &ImageMap) -> bool {
        !self.entries.is_empty()
            && !self.unresolved
            && !images.unresolved
            && self.entries.len() == images.by_url.len()
            && self.sources.as_ref().is_none_or(|names| {
                names
                    .iter()
                    .map(AsRef::as_ref)
                    .eq(images.by_url.keys().map(String::as_str))
            })
            && images.by_url.values().enumerate().all(|(index, image)| {
                self.entries
                    .binary_search(&(image.digest, image.extension, index))
                    .is_ok()
            })
    }

    pub(super) fn extension(&self, digest: &[u8; 32]) -> Option<&'static str> {
        let index = self
            .entries
            .binary_search_by_key(digest, |entry| entry.0)
            .ok()?;
        self.entries.get(index).map(|entry| entry.1)
    }
}

/// Maps each source image URL/path to its resolved, embeddable form.
///
/// Built by [`crate::resolve`]. Emitters and `acdc-pdf-render` read the same
/// [`ResolvedImage::virtual_path`], so the reference and the file can never
/// drift apart.
#[derive(Debug, Default)]
pub struct ImageMap {
    // Comparing a few keys can avoid hashing megabytes of base64 every
    // time we insert or look up an embedded image.
    by_url: BTreeMap<String, Arc<Snapshot>>,
    pub(super) prepare_shared_only: Option<ImageBatch>,
    pub(super) unresolved: bool,
    pub(super) prepared: usize,
    // Only a batch needs a completion flag. Keep it out of the map so
    // a single document carries just the optional pointer.
    pub(super) layout: Option<Box<Layout>>,
}

impl ImageMap {
    /// Mark these images as consumed by layout. Returns `true` if
    /// another layout in the batch may still need the renderer's cache
    /// and cleanup can wait. Only the first call can defer cleanup.
    #[must_use]
    pub fn finish_layout(&self) -> bool {
        self.layout.as_deref().is_some_and(Layout::finish)
    }

    /// Remaining memory budget for decoding figures before layout.
    #[must_use]
    pub fn remaining_preparation_bytes(&self) -> usize {
        crate::layout::BUDGET.saturating_sub(self.prepared)
    }

    /// Snapshots for layout, with any bytes still owned by the renderer.
    /// Always read the current snapshot before reusing its allocation.
    /// The map itself keeps no image data alive.
    pub fn layout_files(&self) -> impl Iterator<Item = (&ResolvedImage, Option<EncodedImage>)> {
        self.by_url.values().map(|snapshot| {
            (
                &snapshot.image,
                snapshot.prepared.upgrade().map(EncodedImage),
            )
        })
    }

    /// An empty map (no images resolved).
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Look up a resolved image by its original source URL/path.
    #[must_use]
    pub fn get(&self, url: &str) -> Option<&ResolvedImage> {
        self.by_url.get(url).map(|snapshot| &snapshot.image)
    }

    /// Look up an image for a figure being emitted. This tells the renderer
    /// it may start decoding the image before layout. Use [`Self::get`] to
    /// check availability without requesting a decode.
    #[must_use]
    pub fn for_layout(&self, url: &str) -> Option<&ResolvedImage> {
        let snapshot = self.by_url.get(url)?;
        if let Some(png) = &snapshot.png {
            // A hint on this immutable snapshot. The renderer can always
            // fall back to reading the file on demand.
            png.referenced.store(true, Ordering::Relaxed);
        }
        Some(&snapshot.image)
    }

    /// Static PNGs eligible for early decoding, with encoded and expanded
    /// sizes in bytes. In a busy batch, a figure may become eligible when
    /// another document requests it. Aliases can refer to the same snapshot.
    pub fn layout_pngs(&self) -> impl Iterator<Item = (&ResolvedImage, usize, usize)> {
        self.by_url.values().filter_map(|snapshot| {
            let png = snapshot.png.as_ref()?;
            if !png.referenced.load(Ordering::Relaxed)
                || self
                    .prepare_shared_only
                    .as_ref()
                    .is_some_and(|batch| !batch.is_shared(&snapshot.digest))
            {
                return None;
            }
            Some((&snapshot.image, png.encoded, png.decoded))
        })
    }

    /// Every resolved image, for registration with the renderer's file resolver.
    pub fn images(&self) -> impl Iterator<Item = &ResolvedImage> {
        self.by_url.values().map(|snapshot| &snapshot.image)
    }

    /// Identify a set of validated snapshots independently of the temporary
    /// directory and of the order in which the images were resolved. Keep
    /// the full SHA-256 digests here even though file names use a prefix.
    #[must_use]
    pub fn validated_images(&self) -> ValidatedImages {
        let mut entries: Vec<_> = self
            .by_url
            .values()
            .enumerate()
            .map(|(position, s)| (s.digest, s.extension, position))
            .collect();
        entries.sort_unstable();
        ValidatedImages {
            sources: self.local_sources(),
            entries,
            unresolved: self.unresolved,
        }
    }

    // The converter resolves images in source-name order. A refresh
    // can use the same list without visiting every paragraph. Keep
    // at most 4 KiB of names. Exclude all URIs, including inline data.
    fn local_sources(&self) -> Option<Arc<[Box<str>]>> {
        if self.unresolved || self.by_url.is_empty() {
            return None;
        }
        let mut budget = 4096_usize;
        for url in self.by_url.keys() {
            budget = budget.checked_sub(std::mem::size_of::<Box<str>>() + url.len())?;
            if url.contains(':') {
                return None;
            }
        }
        Some(
            self.by_url
                .keys()
                .map(|name| Box::from(name.as_str()))
                .collect(),
        )
    }

    /// Merge another map's entries into this one.
    pub fn extend(&mut self, other: ImageMap) {
        self.prepared = self.prepared.saturating_add(other.prepared);
        if self.layout.is_none() {
            self.layout = other.layout;
        }
        self.unresolved |= other.unresolved;
        self.by_url.extend(other.by_url);
    }

    /// Insert a resolved image under its source URL. Used by [`crate::resolve`].
    pub(super) fn insert(&mut self, url: String, snapshot: Arc<Snapshot>) {
        self.by_url.insert(url, snapshot);
    }
}
