use std::time::Duration;

use acdc_converters_core::{TimingFormat, pipeline::PipelineTimings};

pub(crate) fn render_extension_timings(
    timings: &PipelineTimings,
    detailed: bool,
    units: TimingFormat,
) {
    let packages = timings.extensions();
    if packages.is_empty() {
        return;
    }
    eprintln!("\nExtension callbacks");
    for package in packages {
        let callbacks = package.callbacks();
        let calls = callbacks.iter().map(|c| c.calls).sum();
        render_callback(package.name(), package.total(), calls, units);
        if detailed {
            for callback in callbacks {
                render_callback(
                    &format!("  {}", callback.callback),
                    callback.elapsed,
                    callback.calls,
                    units,
                );
            }
        }
    }
}

fn render_callback(name: &str, elapsed: Duration, calls: u64, units: TimingFormat) {
    let row = super::row(name, elapsed, units);
    let unit = if calls == 1 { "call" } else { "calls" };
    eprintln!("{row}  ({calls} {unit})");
}
