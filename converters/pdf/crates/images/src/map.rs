use std::{collections::HashMap, path::PathBuf, sync::Arc};

/// A resolved image, ready to embed: the on-disk file its bytes live in plus the
/// stable virtual path both the emitter (which references it) and the renderer
/// (which serves the bytes) agree on.
///
/// The bytes are deliberately **not** held here. The renderer reads [`path`]
/// on demand, so a document with many large images does not pin every image's
/// bytes in memory — the Typst compiler becomes the sole holder once it loads
/// one.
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
}

/// Successful image validations from one render. Only the full SHA-256
/// digests and detected formats are kept. File names, paths and encoded
/// or decoded image bytes are released with the document.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ValidatedImages(Vec<([u8; 32], &'static str)>);

impl ValidatedImages {
    /// Storage used by the retained validation records.
    #[must_use]
    pub fn size_bytes(&self) -> usize {
        std::mem::size_of_val(self.0.as_slice())
    }

    pub(super) fn extension(&self, digest: &[u8; 32]) -> Option<&'static str> {
        let index = self.0.binary_search_by_key(digest, |entry| entry.0).ok()?;
        self.0.get(index).map(|entry| entry.1)
    }
}

/// Maps each source image URL/path to its resolved, embeddable form.
///
/// Built by [`crate::resolve`]. Emitters and `acdc-pdf-render` read the same
/// [`ResolvedImage::virtual_path`], so the reference and the file can never
/// drift apart.
#[derive(Debug, Default)]
pub struct ImageMap {
    by_url: HashMap<String, Arc<Snapshot>>,
}

impl ImageMap {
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
            .map(|s| (s.digest, s.extension))
            .collect();
        entries.sort_unstable();
        ValidatedImages(entries)
    }

    /// Merge another map's entries into this one.
    pub fn extend(&mut self, other: ImageMap) {
        self.by_url.extend(other.by_url);
    }

    /// Insert a resolved image under its source URL. Used by [`crate::resolve`].
    pub(super) fn insert(&mut self, url: String, snapshot: Arc<Snapshot>) {
        self.by_url.insert(url, snapshot);
    }
}
