use std::{
    ops::Range,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use acdc_parser::{ProcessorTiming, extensions::Registry};

use super::Extensions;

#[derive(Debug)]
pub(super) struct Package {
    pub name: String,
    pub parser: Option<Registry>,
    pub renderers: Range<usize>,
    pub docinfo: Range<usize>,
}

/// Cumulative extension measurements for a pipeline. Parallel calls can
/// overlap, so their sum can exceed the elapsed wall time.
#[derive(Clone, Debug, Default)]
pub struct PipelineTimings {
    extensions: Vec<ExtensionTiming>,
}

/// Calls attributed to a selected package, excluding processor construction.
#[derive(Clone, Debug)]
pub struct ExtensionTiming {
    name: String,
    callbacks: Vec<CallbackTiming>,
}

/// One callback category within an extension.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct CallbackTiming {
    /// Callback role, including the registration name for parser processors.
    pub callback: String,
    /// Number of invocations, including calls that returned errors.
    pub calls: u64,
    /// Cumulative duration, excluding delegated rendering and child traversal.
    pub elapsed: Duration,
}

impl PipelineTimings {
    /// Packages in selection order, including selections with no calls.
    #[must_use]
    pub fn extensions(&self) -> &[ExtensionTiming] {
        &self.extensions
    }

    /// Combine snapshots from separate pipelines by package and callback name.
    pub fn merge(&mut self, other: Self) {
        for extension in other.extensions {
            let entry = self.entry(&extension.name);
            for callback in extension.callbacks {
                entry.add(&callback.callback, callback.calls, callback.elapsed);
            }
        }
    }

    fn entry(&mut self, name: &str) -> &mut ExtensionTiming {
        let index = self
            .extensions
            .iter()
            .position(|entry| entry.name == name)
            .unwrap_or_else(|| {
                let index = self.extensions.len();
                self.extensions.push(ExtensionTiming {
                    name: name.to_owned(),
                    callbacks: Vec::new(),
                });
                index
            });
        #[expect(
            clippy::indexing_slicing,
            reason = "The index refers to an existing entry or the one just appended"
        )]
        &mut self.extensions[index]
    }

    fn add(&mut self, name: &str, callback: &str, calls: u64, elapsed: Duration) {
        self.entry(name).add(callback, calls, elapsed);
    }
}

impl ExtensionTiming {
    /// Catalog name, or the processor name for a directly supplied registry.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Times already included in parsing or conversion.
    #[must_use]
    pub fn total(&self) -> Duration {
        self.callbacks.iter().map(|c| c.elapsed).sum()
    }

    /// Callbacks that ran, ordered by role and registration name.
    #[must_use]
    pub fn callbacks(&self) -> &[CallbackTiming] {
        &self.callbacks
    }

    fn add(&mut self, callback: &str, calls: u64, elapsed: Duration) {
        match self
            .callbacks
            .binary_search_by(|entry| entry.callback.as_str().cmp(callback))
        {
            Ok(index) => {
                if let Some(entry) = self.callbacks.get_mut(index) {
                    entry.calls += calls;
                    entry.elapsed += elapsed;
                }
            }
            Err(index) => self.callbacks.insert(
                index,
                CallbackTiming {
                    callback: callback.to_owned(),
                    calls,
                    elapsed,
                },
            ),
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Recorder {
    totals: Arc<Mutex<PipelineTimings>>,
    package: Arc<str>,
}

impl Recorder {
    pub(super) fn measure<T>(&self, callback: &str, f: impl FnOnce() -> T) -> T {
        let start = Instant::now();
        let result = f();
        self.record(callback, start.elapsed());
        result
    }

    pub(crate) fn record(&self, name: &str, elapsed: Duration) {
        self.totals
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .add(&self.package, name, 1, elapsed);
    }
}

impl Extensions {
    pub(super) fn enable_timings(&mut self) {
        let mut totals = PipelineTimings::default();
        for package in self.packages.as_deref().unwrap_or_default() {
            totals.entry(&package.name);
        }
        self.timings = Some(Arc::new(Mutex::new(totals)));
    }

    pub(super) fn snapshot(&self) -> Option<PipelineTimings> {
        self.timings.as_ref().map(|totals| {
            totals
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
        })
    }

    fn package_name(&self, matches: impl Fn(&Package) -> bool) -> Option<&str> {
        self.packages
            .as_deref()?
            .iter()
            .find(|p| matches(p))
            .map(|p| p.name.as_str())
    }

    pub(super) fn recorder(&self, matches: impl Fn(&Package) -> bool) -> Option<Recorder> {
        let totals = self.timings.as_ref()?;
        let name = self.package_name(matches).unwrap_or("direct");
        Some(Recorder {
            totals: Arc::clone(totals),
            package: Arc::from(name),
        })
    }

    pub(super) fn record_processors(&self, entries: &[ProcessorTiming]) {
        let Some(totals) = &self.timings else { return };
        if entries.is_empty() {
            return;
        }
        let mut totals = totals.lock().unwrap_or_else(PoisonError::into_inner);
        for processor in entries {
            let name = self
                .package_name(|p| {
                    p.parser
                        .as_ref()
                        .is_some_and(|r| r.contains(processor.kind, &processor.name))
                })
                .unwrap_or(&processor.name);
            totals.add(
                name,
                &format!("{} {}", processor.kind, processor.name),
                processor.calls,
                processor.elapsed,
            );
        }
    }
}
