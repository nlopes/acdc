use std::{path::PathBuf, time::Duration};

use acdc_converters_core::{TimingFormat, pipeline::PipelineTimings};

pub(crate) struct TimingEntry {
    pub(crate) path: PathBuf,
    pub(crate) parse: Duration,
    pub(crate) convert: Option<Duration>,
}

pub(crate) fn render_summary(
    entries: &[TimingEntry],
    wall_clock: Option<Duration>,
    units: TimingFormat,
) {
    if entries.is_empty() {
        return;
    }

    let mut sorted: Vec<_> = entries.iter().collect();
    sorted.sort_by_key(|entry| entry.parse + entry.convert.unwrap_or_default());

    let name_width = sorted
        .iter()
        .map(|entry| {
            entry
                .path
                .file_name()
                .map_or(0, |name| name.to_string_lossy().len())
        })
        .max()
        .unwrap_or(4)
        .max(4);

    let col = 14;
    let separator_len = name_width + 2 + col * 3 + 4;

    eprintln!(
        "\n{:<nw$}  {:>cw$}  {:>cw$}  {:>cw$}",
        "File",
        "Parse",
        "Convert",
        "Total",
        nw = name_width,
        cw = col
    );
    eprintln!("{}", "\u{2500}".repeat(separator_len));

    for entry in &sorted {
        let total = entry.parse + entry.convert.unwrap_or_default();
        let name = entry.path.file_name().map_or_else(
            || entry.path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        eprintln!(
            "{:<nw$}  {:>cw$}  {:>cw$}  {:>cw$}",
            name,
            units.format(entry.parse),
            entry
                .convert
                .map_or_else(|| "-".to_owned(), |d| units.format(d)),
            units.format(total),
            nw = name_width,
            cw = col
        );
    }

    eprintln!("{}", "\u{2500}".repeat(separator_len));
    let total_parse: Duration = entries.iter().map(|entry| entry.parse).sum();
    let total_convert: Duration = entries.iter().filter_map(|entry| entry.convert).sum();
    let total_all = total_parse + total_convert;
    let label = format!("Total ({} files)", entries.len());
    eprintln!(
        "{:<nw$}  {:>cw$}  {:>cw$}  {:>cw$}",
        label,
        units.format(total_parse),
        units.format(total_convert),
        units.format(total_all),
        nw = name_width,
        cw = col
    );

    if let Some(wall) = wall_clock {
        eprintln!(
            "{:<nw$}  {:>cw$}",
            "Wall clock",
            units.format(wall),
            nw = name_width + 2 + col * 2 + 2,
            cw = col
        );
    }
}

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
