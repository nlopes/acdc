use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};

use crate::{Error, detect::Detected};

// Limit the number of records across the entire batch to one document's
// default source count. A full table never prevents loading an image.
const MAX_RECORDS: usize = 1024;
type Check = Arc<Mutex<Option<Detected>>>;

#[derive(Debug, Default)]
struct Record {
    check: Check,
    shared: bool,
}

#[derive(Debug, Default)]
struct State {
    entries: HashMap<[u8; 32], Record>,
    pending: usize,
    deferred: usize,
}

/// One document between the start of decoding and the end of layout.
/// A failed conversion can drop its map without ever reaching layout.
#[derive(Debug)]
pub(super) struct Layout {
    batch: ImageBatch,
    done: AtomicBool,
}

impl Layout {
    pub(super) fn finish(&self) -> bool {
        if self.done.swap(true, Ordering::Relaxed) {
            return false;
        }
        let mut state = self
            .batch
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        state.pending -= 1;
        // Don't keep the cache for the lifetime of a continuous stream of
        // small documents. Request a cleanup at least once per group of
        // concurrent layouts, even if a large document is still busy.
        state.deferred += 1;
        if state.pending == 0 || state.deferred >= self.batch.concurrent_documents.min(8) {
            state.deferred = 0;
            return false;
        }
        true
    }
}

impl Drop for Layout {
    fn drop(&mut self) {
        self.finish();
    }
}

/// Share successful image checks among documents in one batch.
///
/// Create one value per batch. Clones refer to the same checks. Every source
/// is still read under its own permissions and quotas. Records contain
/// digests, format, PNG size and a reuse flag, never bytes, paths or errors.
#[derive(Clone, Debug, Default)]
pub struct ImageBatch {
    state: Arc<Mutex<State>>,
    concurrent_documents: usize,
}

impl ImageBatch {
    /// Share checks and tune early image decoding for the number of
    /// documents that can render at once. This is a scheduling hint.
    /// Zero, like [`Self::default`], leaves early decoding unchanged.
    #[must_use]
    pub fn new(concurrent_documents: usize) -> Self {
        Self {
            concurrent_documents,
            ..Self::default()
        }
    }

    pub(super) fn start_layout(&self) -> Option<Layout> {
        if self.concurrent_documents < 2 {
            return None;
        }
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pending += 1;
        Some(Layout {
            batch: self.clone(),
            done: AtomicBool::new(false),
        })
    }

    // With several documents already decoding in parallel, splitting
    // short runs of images among more workers costs extra CPU and memory.
    pub(super) const fn decode_in_order(&self, figures: usize) -> bool {
        self.concurrent_documents >= 3 && figures / 2 < self.concurrent_documents
    }

    // Completing a PDF can evict another document's early decodes before
    // layout uses them. In batch measurements this outweighed the benefit
    // of a separate preparation pass for distinct PNGs with four
    // or more documents in flight. Allow early decoding when the file
    // has at least two figures per concurrent document, or for pictures
    // that several documents need.
    pub(super) const fn defer_unique(&self, figures: usize) -> bool {
        self.concurrent_documents >= 4 && figures / 2 < self.concurrent_documents
    }

    pub(super) fn is_shared(&self, digest: &[u8; 32]) -> bool {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entries
            .get(digest)
            .is_some_and(|record| record.shared)
    }

    fn slot(&self, digest: [u8; 32]) -> Option<Check> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let entries = &mut state.entries;
        if entries.len() >= MAX_RECORDS && !entries.contains_key(&digest) {
            return None;
        }
        let record = entries
            .entry(digest)
            .and_modify(|record| record.shared = true)
            .or_default();
        Some(Arc::clone(&record.check))
    }

    pub(super) fn check(
        &self,
        digest: [u8; 32],
        validate: impl FnOnce() -> Result<Detected, Error>,
    ) -> Result<Detected, Error> {
        let Some(slot) = self.slot(digest) else {
            return validate();
        };
        // Hold only the lock for these bytes during decoding. Other
        // images and all file access can proceed independently.
        let mut known = slot.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(result) = *known {
            return Ok(result);
        }
        let result = validate()?;
        *known = Some(result);
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{
            Barrier,
            atomic::{AtomicUsize, Ordering},
        },
        thread,
    };

    use super::{Detected, Error, ImageBatch, MAX_RECORDS};

    const FIGURE: Detected = Detected {
        extension: "png",
        png_bytes: Some(300_000),
    };

    #[test]
    fn only_defer_small_sets_when_several_documents_can_render_together() {
        assert!(!ImageBatch::default().defer_unique(2));
        assert!(!ImageBatch::new(3).defer_unique(2));
        assert!(ImageBatch::new(4).defer_unique(7));
        assert!(!ImageBatch::new(4).defer_unique(8));
        assert!(ImageBatch::new(8).defer_unique(8));
    }

    #[test]
    fn layout_finishes_once_even_on_early_return() -> Result<(), &'static str> {
        assert!(ImageBatch::new(1).start_layout().is_none());
        let batch = ImageBatch::new(4);
        let first = batch.start_layout().ok_or("missing first layout")?;
        let last = batch.start_layout().ok_or("missing last layout")?;
        drop(batch.start_layout());
        assert!(first.finish());
        assert!(!first.finish());
        drop(first);
        assert!(!last.finish());
        Ok(())
    }

    #[test]
    fn a_stream_of_short_layouts_cannot_keep_the_cache_indefinitely() -> Result<(), &'static str> {
        for workers in [2, 4, 8, 24] {
            let batch = ImageBatch::new(workers);
            let long = batch.start_layout().ok_or("missing long layout")?;
            for i in 1_usize..=32 {
                let short = batch.start_layout().ok_or("missing short layout")?;
                assert_eq!(short.finish(), !i.is_multiple_of(workers.min(8)));
            }
            assert!(!long.finish());
        }
        Ok(())
    }

    #[test]
    fn concurrent_documents_validate_the_same_bytes_only_once() {
        let batch = ImageBatch::default();
        let calls = AtomicUsize::new(0);
        let start = Barrier::new(4);
        thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    start.wait();
                    let checked = batch.check([0; 32], || {
                        calls.fetch_add(1, Ordering::Relaxed);
                        Ok(FIGURE)
                    });
                    assert!(matches!(
                        checked,
                        Ok(Detected {
                            extension: "png",
                            png_bytes: Some(300_000)
                        })
                    ));
                });
            }
        });
        assert_eq!(calls.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn failed_checks_and_full_batches_still_allow_validation() -> Result<(), Error> {
        let batch = ImageBatch::default();
        assert!(matches!(
            batch.check([0; 32], || Err(Error::Empty)),
            Err(Error::Empty)
        ));
        batch.check([0; 32], || Ok(FIGURE))?;
        batch.clone().check([0; 32], || Err(Error::Empty))?;
        for i in 1..MAX_RECORDS {
            let mut digest = [0; 32];
            for (byte, value) in digest.iter_mut().zip(i.to_le_bytes()) {
                *byte = value;
            }
            batch.check(digest, || Ok(FIGURE))?;
        }
        batch.check([255; 32], || Ok(FIGURE))?;
        assert!(matches!(
            batch.check([255; 32], || Err(Error::Empty)),
            Err(Error::Empty)
        ));
        batch.check([0; 32], || Err(Error::Empty))?;
        Ok(())
    }
}
