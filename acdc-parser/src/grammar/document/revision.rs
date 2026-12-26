//! Revision values and header attributes.

use crate::{DocumentAttributes, grammar::ParserState};
use std::borrow::Cow;

#[derive(Debug)]
pub(super) struct RevisionInfo<'a> {
    number: Option<Cow<'a, str>>,
    date: Option<Cow<'a, str>>,
    remark: Option<Cow<'a, str>>,
}

impl<'a> RevisionInfo<'a> {
    pub(super) fn parse(state: &ParserState<'a>, line: &'a str) -> Option<Self> {
        let attributes = &state.document_attributes;
        let (line, expanded_end) = revision_source(state, line);
        let expand = |field: &'a str, start: usize| {
            let split = expanded_end.saturating_sub(start).min(field.len());
            let (expanded, authored) = field.split_at(split);
            match attributes.substitute_attributes(authored) {
                Cow::Borrowed(_) => Cow::Borrowed(field),
                Cow::Owned(value) if expanded.is_empty() => Cow::Owned(value),
                Cow::Owned(value) => Cow::Owned(format!("{expanded}{value}")),
            }
        };

        // The first number separator takes precedence over a colon in
        // the number. A comma directly before a colon belongs to the remark.
        let number_start = line.find(|c: char| c.is_ascii_digit() || c == '{')?;
        let candidate = &line[number_start..];
        let mut number = None;
        let mut date = line;
        if let Some((comma, _)) = candidate
            .match_indices(',')
            .find(|(i, _)| !candidate[i + 1..].starts_with(':'))
        {
            number = Some(expand(candidate[..comma].trim_end(), number_start));
            date = candidate[comma + 1..].trim_start();
        }
        let date_start = line.len() - date.len();
        let remark = date.split_once(':').map(|(field, remark)| {
            date = field.strip_suffix(',').unwrap_or(field);
            let remark = remark.trim_start();
            expand(remark, line.len() - remark.len())
        });
        date = date.trim_end();
        if number.is_none() {
            if let Some(version) = date.strip_prefix('v') {
                number = Some(expand(version, 1));
                date = "";
            } else if number_start >= date.len() || (number_start > 0 && remark.is_none()) {
                return None;
            }
        }
        let date = (!date.is_empty()).then(|| expand(date, date_start));
        Some(Self {
            number,
            date,
            remark,
        })
    }
}

// A reference can supply a complete revision in acdc. Resolve only that
// prefix early. Punctuation introduced inside a date stays in the date.
fn revision_source<'a>(state: &ParserState<'a>, line: &'a str) -> (&'a str, usize) {
    if line.starts_with('{') {
        let (prefix, rest) = line.split_at(line.find([',', ':']).unwrap_or(line.len()));
        if let Cow::Owned(mut value) = state.document_attributes.substitute_attributes(prefix)
            && let Some((version, _)) = value.split_once(',')
            && is_version(version.trim_end())
        {
            let end = value.len();
            value.push_str(rest);
            return (state.intern_str(&value), end);
        }
    }
    (line, 0)
}

fn is_version(field: &str) -> bool {
    let digits = field.trim_start_matches(|c: char| !c.is_ascii_digit());
    (field == digits || field.starts_with('v') || digits.contains('.'))
        && digits
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|c| c.is_ascii_digit()))
}

/// Which fields on the revision line were ignored because the
/// corresponding document attribute was already set via an earlier
/// attribute entry. The caller turns each `true` flag into a warning.
#[derive(Debug, Default)]
pub(super) struct IgnoredRevisionFields {
    pub(super) number: bool,
    pub(super) date: bool,
    pub(super) remark: bool,
}

/// Apply revision values and return the fields blocked by earlier attribute entries.
/// The caller reports a warning for each blocked field at the revision line.
pub(super) fn process_revision_info<'a>(
    revision_info: RevisionInfo<'a>,
    document_attributes: &mut DocumentAttributes<'a>,
) -> IgnoredRevisionFields {
    let mut ignored = IgnoredRevisionFields::default();

    if let Some(number) = revision_info.number {
        if document_attributes.contains_key("revnumber") {
            ignored.number = true;
        } else {
            document_attributes.insert_text("revnumber".into(), number);
        }
    }

    if let Some(date) = revision_info.date {
        if document_attributes.contains_key("revdate") {
            ignored.date = true;
        } else {
            document_attributes.insert_text("revdate".into(), date);
        }
    }

    if let Some(remark) = revision_info.remark {
        if document_attributes.contains_key("revremark") {
            ignored.remark = true;
        } else {
            document_attributes.insert_text("revremark".into(), remark);
        }
    }

    ignored
}
