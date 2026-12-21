use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use crate::{Error, extensions::ExtensionKind};

const HAS_MONOTONIC_CLOCK: bool = !cfg!(all(target_family = "wasm", target_os = "unknown"));

/// Elapsed time in one registered processor, summed over its invocations.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct ProcessorTiming {
    pub kind: ExtensionKind,
    pub name: String,
    /// Includes the invocation that returned an error.
    pub calls: u64,
    pub elapsed: Duration,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct ProcessorTimer(Option<Rc<RefCell<Vec<ProcessorTiming>>>>);

impl ProcessorTimer {
    pub(crate) fn new(enabled: bool) -> Self {
        Self((enabled && HAS_MONOTONIC_CLOCK).then(Rc::default))
    }

    pub(crate) fn measure<T>(
        &self,
        kind: ExtensionKind,
        name: &str,
        call: impl FnOnce() -> T,
    ) -> T {
        let Some(entries) = &self.0 else {
            return call();
        };
        let start = Instant::now();
        let result = call();
        let elapsed = start.elapsed();
        let mut entries = entries.borrow_mut();
        if let Some(entry) = entries
            .iter_mut()
            .find(|entry| entry.kind == kind && entry.name == name)
        {
            entry.calls += 1;
            entry.elapsed += elapsed;
        } else {
            entries.push(ProcessorTiming {
                kind,
                name: name.to_owned(),
                calls: 1,
                elapsed,
            });
        }
        result
    }

    pub(crate) fn take(self) -> Vec<ProcessorTiming> {
        self.0.map_or_else(Vec::new, |entries| entries.take())
    }
}

/// Elapsed times for one parse attempt, at the host clock's resolution.
/// A stage that failed includes time until failure. Unreached stages are absent.
///
/// [`Self::total`] includes setup, the measured stages, and extension processing.
/// Stage durations exclude setup and any subsequent tree processors, so their
/// sum can be smaller than the total.
#[derive(Clone, Debug)]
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
    pub parse: Option<Duration>,
    processors: Box<[ProcessorTiming]>,
}

impl ParseTimings {
    /// Called processors in order of first use. These durations are included
    /// in the total. Inline macros run later, during display preparation.
    #[must_use]
    pub fn processors(&self) -> &[ProcessorTiming] {
        &self.processors
    }
}

pub(crate) struct Timer {
    start: Option<Instant>,
    pub(crate) processors: ProcessorTimer,
    pub(crate) read: Option<Duration>,
    pub(crate) preprocess: Option<Duration>,
    parse: Option<Duration>,
}

impl Timer {
    pub(crate) fn new(enabled: bool, extensions: bool) -> Self {
        Self {
            processors: ProcessorTimer::new(enabled && extensions),
            start: (enabled && HAS_MONOTONIC_CLOCK).then(Instant::now),
            read: None,
            preprocess: None,
            parse: None,
        }
    }

    pub(crate) fn start_stage(&self) -> Option<Instant> {
        self.start.map(|_| Instant::now())
    }

    pub(crate) fn time_parse<T>(&mut self, parse: impl FnOnce(ProcessorTimer) -> T) -> T {
        self.time_parse_from(self.start_stage(), parse)
    }

    pub(crate) fn time_parse_from<T>(
        &mut self,
        start: Option<Instant>,
        parse: impl FnOnce(ProcessorTimer) -> T,
    ) -> T {
        let result = parse(self.processors.clone());
        if let Some(start) = start {
            self.parse = Some(start.elapsed());
        }
        result
    }

    pub(crate) fn finish<T>(
        self,
        result: Result<T, Error>,
        attach: impl FnOnce(&mut T, Box<ParseTimings>),
    ) -> Result<T, Error> {
        let Some(start) = self.start else {
            return result;
        };
        let timings = ParseTimings {
            total: start.elapsed(),
            read: self.read,
            preprocess: self.preprocess,
            parse: self.parse,
            processors: self.processors.take().into_boxed_slice(),
        };
        match result {
            Ok(mut parsed) => {
                attach(&mut parsed, Box::new(timings));
                Ok(parsed)
            }
            Err(error) => Err(error.with_timings(timings)),
        }
    }
}
