//! Builds the decision-record site for the upstream spec.

use std::{any::Any, panic::Location};

mod check_links;
mod collect;
mod error;
mod escape;
mod git;
mod index;
mod stage;
mod status;
mod upstream;

pub use check_links::{BrokenLink, check_links};
pub use collect::{Annotation, Collected, DocSource, SdrSource, StagedImage, collect, sdr_number};
pub use error::Error;
pub use escape::{escape_attribute, passthrough};
pub use git::GitClone;
pub use index::{index_source, write_index};
pub use stage::{IndexRow, PageEntry, PageKind, ReviewRow, stage};
pub use status::{
    MAX_REVIEW_PERIOD_DAYS, REVIEW_WINDOW_DAYS, Status, Window, opened_from_description,
    review_status,
};
pub use upstream::{Author, EntryKind, MergeRequest, TreeEntry, Upstream};

/// Escapes `\r` and `\n` (and `%`, so the escaping is unambiguous) in data that is printed on one line.
///
/// This is also how GitHub Actions expects workflow-command data to be escaped.
fn escape_data(text: &str) -> String {
    text.replace('%', "%25")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
}

/// Like [`escape_data`], plus the `:` and `,` that delimit workflow-command properties.
fn escape_property(text: &str) -> String {
    escape_data(text).replace(':', "%3A").replace(',', "%2C")
}

/// Escapes data for a single output line: `\r`, `\n` and `%` become `%0D`, `%0A` and `%25`.
///
/// Annotation text comes from merge requests, so it must never be able to start a line of its own.
#[must_use]
pub fn single_line(text: &str) -> String {
    escape_data(text)
}

/// The message a panic carries: the `&str` or `String` that `panic!` was given.
#[must_use]
pub fn panic_message(payload: &(dyn Any + Send)) -> &str {
    payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("non-string panic payload")
}

/// The one line the panic hook prints: `acdc-spec-site: panicked at <location>: <message>`.
///
/// A panic message can quote merge request text, so it never contributes a raw line break.
#[must_use]
pub fn panic_line(payload: &(dyn Any + Send), location: Option<&Location<'_>>) -> String {
    let at = location.map_or_else(String::new, |location| format!(" at {location}"));
    format!(
        "acdc-spec-site: {}",
        single_line(&format!("panicked{at}: {}", panic_message(payload)))
    )
}

/// One output line for an [`Annotation`].
///
/// With `github` it's a `::warning` workflow command; otherwise `warning: file:line: message`.
/// Data from the annotation never contributes a raw line break in either form.
#[must_use]
pub fn annotation_line(a: &Annotation, github: bool) -> String {
    if github {
        let line = a.line.map_or_else(String::new, |n| format!(",line={n}"));
        format!(
            "::warning file={}{line}::{}",
            escape_property(&a.file),
            escape_data(&a.message)
        )
    } else {
        let line = a.line.map_or_else(String::new, |n| format!(":{n}"));
        format!(
            "warning: {}{line}: {}",
            escape_data(&a.file),
            escape_data(&a.message)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ann(file: &str, line: Option<u32>, message: &str) -> Annotation {
        Annotation {
            file: file.to_string(),
            line,
            message: message.to_string(),
        }
    }

    #[test]
    fn annotation_line_formats() {
        let a = ann(
            "spec/sdrs/sdr-010-x.adoc",
            Some(12),
            "invalid reference: foo",
        );
        assert_eq!(
            annotation_line(&a, true),
            "::warning file=spec/sdrs/sdr-010-x.adoc,line=12::invalid reference: foo"
        );
        assert_eq!(
            annotation_line(&a, false),
            "warning: spec/sdrs/sdr-010-x.adoc:12: invalid reference: foo"
        );
    }

    #[test]
    fn annotation_without_line() {
        let a = ann("a.adoc", None, "m");
        assert_eq!(annotation_line(&a, true), "::warning file=a.adoc::m");
        assert_eq!(annotation_line(&a, false), "warning: a.adoc: m");
    }

    #[test]
    fn newline_in_message_cannot_start_a_command() {
        let a = ann("a.adoc", Some(1), "x\n::error::pwned\r::warning::y");
        for github in [true, false] {
            let out = annotation_line(&a, github);
            assert!(!out.contains('\n') && !out.contains('\r'), "{out}");
            assert_eq!(out.lines().count(), 1);
        }
        assert!(annotation_line(&a, true).ends_with("x%0A::error::pwned%0D::warning::y"));
    }

    #[test]
    fn newline_in_file_cannot_start_a_command() {
        let a = ann("a\n::error::pwned", None, "m");
        for github in [true, false] {
            assert!(!annotation_line(&a, github).contains('\n'));
        }
    }

    #[test]
    fn percent_is_escaped() {
        let a = ann("a.adoc", None, "100% done %0A");
        assert_eq!(
            annotation_line(&a, true),
            "::warning file=a.adoc::100%25 done %250A"
        );
    }

    #[test]
    fn property_escapes_colon_and_comma() {
        let a = ann("dir/a,b:c.adoc", Some(3), "m");
        assert_eq!(
            annotation_line(&a, true),
            "::warning file=dir/a%2Cb%3Ac.adoc,line=3::m"
        );
    }

    #[test]
    fn panic_message_reads_both_string_payloads() {
        let text: &(dyn Any + Send) = &"text";
        let owned: &(dyn Any + Send) = &String::from("owned");
        let other: &(dyn Any + Send) = &7_u8;
        assert_eq!(panic_message(text), "text");
        assert_eq!(panic_message(owned), "owned");
        assert_eq!(panic_message(other), "non-string panic payload");
    }

    #[test]
    fn panic_line_is_one_prefixed_line() {
        let payload: &(dyn Any + Send) = &String::from("boom\n::error::pwned\r%");
        let location = Location::caller();
        let line = panic_line(payload, Some(location));
        assert_eq!(
            line,
            format!("acdc-spec-site: panicked at {location}: boom%0A::error::pwned%0D%25")
        );
        assert_eq!(
            panic_line(payload, None),
            "acdc-spec-site: panicked: boom%0A::error::pwned%0D%25"
        );
    }

    #[test]
    fn single_line_escapes_breaks() {
        assert_eq!(single_line("a\n::b\r%"), "a%0A::b%0D%25");
    }
}
