//! Builds the decision-record site for the upstream spec.

mod collect;
mod error;
mod git;
mod status;
mod upstream;

pub use collect::{Annotation, Collected, DocSource, SdrSource, StagedImage, collect, sdr_number};
pub use error::Error;
pub use git::GitClone;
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
}
