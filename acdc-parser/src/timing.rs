use std::time::{Duration, Instant};

/// Monotonic elapsed times for one successful parse, at the host clock's resolution.
///
/// [`Self::total`] includes setup, the measured stages, and extension processing.
/// Stage durations exclude setup and any subsequent tree processors, so their
/// sum can be smaller than the total.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct ParseTimings {
    pub total: Duration,
    /// Reading and decoding the entry file or reader. String input has no read stage.
    pub read: Option<Duration>,
    /// Separate preprocessing, including includes. Absent for inline fragments
    /// and when source-order extensions interleave preprocessing and parsing.
    pub preprocess: Option<Duration>,
    /// Tree construction, reference resolution and source mapping. Includes
    /// preprocessing and block callbacks when the source is processed in order.
    pub parse: Duration,
}

pub(crate) struct Timer {
    start: Option<Instant>,
    pub(crate) read: Option<Duration>,
    pub(crate) preprocess: Option<Duration>,
    parse: Duration,
}

impl Timer {
    pub(crate) fn new(enabled: bool) -> Self {
        Self {
            start: (enabled && !cfg!(all(target_family = "wasm", target_os = "unknown")))
                .then(Instant::now),
            read: None,
            preprocess: None,
            parse: Duration::ZERO,
        }
    }

    pub(crate) fn start_stage(&self) -> Option<Instant> {
        self.start.map(|_| Instant::now())
    }

    pub(crate) fn time_parse<T>(&mut self, parse: impl FnOnce() -> T) -> T {
        let start = self.start_stage();
        let result = parse();
        if let Some(start) = start {
            self.parse = start.elapsed();
        }
        result
    }

    pub(crate) fn finish(self) -> Option<Box<ParseTimings>> {
        self.start.map(|start| {
            Box::new(ParseTimings {
                total: start.elapsed(),
                read: self.read,
                preprocess: self.preprocess,
                parse: self.parse,
            })
        })
    }
}
