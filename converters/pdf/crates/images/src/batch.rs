use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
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

/// Share successful image checks among documents in one batch.
///
/// Create one value per batch. Clones refer to the same checks. Every source
/// is still read under its own permissions and quotas. Records contain
/// digests, format, PNG size and a reuse flag, never bytes, paths or errors.
#[derive(Clone, Debug, Default)]
pub struct ImageBatch {
    entries: Arc<Mutex<HashMap<[u8; 32], Record>>>,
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

    // Completing a PDF can evict another document's early decodes before
    // layout uses them. In batch measurements this outweighed the benefit
    // of parallel decoding for short sets of distinct figures with four
    // or more documents in flight. Allow early decoding when the file
    // has at least two figures per concurrent document, or for pictures
    // that several documents need.
    pub(super) const fn defer_unique(&self, figures: usize) -> bool {
        self.concurrent_documents >= 4 && figures / 2 < self.concurrent_documents
    }

    pub(super) fn is_shared(&self, digest: &[u8; 32]) -> bool {
        self.entries
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(digest)
            .is_some_and(|record| record.shared)
    }

    fn slot(&self, digest: [u8; 32]) -> Option<Check> {
        let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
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
