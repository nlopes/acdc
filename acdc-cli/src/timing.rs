use std::{path::Path, time::Duration};

use acdc_converters_core::TimingFormat;
use acdc_parser::ParseTimings;

#[cfg(any(
    feature = "html",
    feature = "manpage",
    feature = "markdown",
    feature = "pdf"
))]
pub(crate) mod batch;
#[cfg(any(
    feature = "html",
    feature = "manpage",
    feature = "markdown",
    feature = "pdf",
    feature = "terminal"
))]
pub(crate) mod convert;

pub(crate) fn timing_format(human_readable: bool) -> TimingFormat {
    if human_readable {
        TimingFormat::HumanReadable
    } else {
        TimingFormat::Nanoseconds
    }
}

fn row(label: &str, duration: Duration, units: TimingFormat) -> String {
    format!("  {label:<32} {:>14}", units.format(duration))
}

pub(crate) fn report_timings(input: &Path, timings: Option<&ParseTimings>, units: TimingFormat) {
    if let Some(timings) = timings {
        eprintln!("{}", parser_report(input, timings, units));
    }
}

pub(crate) fn parser_report(input: &Path, timings: &ParseTimings, units: TimingFormat) -> String {
    let parse_stage = if timings.read.is_some() && timings.preprocess.is_none() {
        "preprocess+parse"
    } else {
        "parse"
    };
    let mut report = format!("Parser {}", input.display());
    for (stage, duration) in [
        ("read", timings.read),
        ("preprocess", timings.preprocess),
        (parse_stage, timings.parse),
        ("total", Some(timings.total)),
    ] {
        if let Some(duration) = duration {
            report.push('\n');
            report.push_str(&row(stage, duration, units));
        }
    }
    report
}
