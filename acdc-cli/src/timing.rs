use std::{path::PathBuf, time::Duration};

use acdc_converters_core::{PrettyDuration, pipeline::PipelineTimings};

pub(crate) struct TimingEntry {
    pub(crate) path: PathBuf,
    pub(crate) parse: Duration,
    pub(crate) convert: Option<Duration>,
}

pub(crate) fn render_summary(entries: &[TimingEntry], wall_clock: Option<Duration>) {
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

    let col = 12;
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
            entry.parse.format_human(),
            entry
                .convert
                .map_or_else(|| "-".to_owned(), |d| d.format_human()),
            total.format_human(),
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
        total_parse.format_human(),
        total_convert.format_human(),
        total_all.format_human(),
        nw = name_width,
        cw = col
    );

    if let Some(wall) = wall_clock {
        eprintln!(
            "{:<nw$}  {:>cw$}",
            "Wall clock",
            wall.format_human(),
            nw = name_width + 2 + col * 2 + 2,
            cw = col
        );
    }
}

pub(crate) fn render_extension_timings(timings: &PipelineTimings, precise: bool) {
    let packages = timings.extensions();
    if packages.is_empty() {
        return;
    }
    eprintln!("\nExtension callbacks");
    for package in packages {
        let callbacks = package.callbacks();
        let calls = callbacks.iter().map(|c| c.calls).sum();
        render_callback(package.name(), package.total(), calls, precise);
        if precise {
            for callback in callbacks {
                render_callback(
                    &format!("  {}", callback.callback),
                    callback.elapsed,
                    callback.calls,
                    true,
                );
            }
        }
    }
}

fn render_callback(name: &str, elapsed: Duration, calls: u64, precise: bool) {
    let time = if precise {
        format!("{}ns", elapsed.as_nanos())
    } else {
        elapsed.format_human()
    };
    let unit = if calls == 1 { "call" } else { "calls" };
    eprintln!("  {name:<32} {time:>12}  ({calls} {unit})");
}
