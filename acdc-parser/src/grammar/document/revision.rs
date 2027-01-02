//! Revision values and header attributes.

use crate::{
    CompatibilityMode, DocumentAttributeAssignment, DocumentAttributeValue, DocumentAttributes,
    document_attribute::{AssignmentState, AttributeMissingPolicy},
    grammar::{
        ParserState,
        utf8_utils::{RoundDirection, snap_to_boundary},
    },
    model::{AttributeInlineFragment, AttributeTextFragment, substitution::reference_spans},
};
use std::{borrow::Cow, ops::Range, rc::Rc};

#[derive(Debug)]
pub(super) struct IgnoredRevisionFields {
    pub(super) number: bool,
    pub(super) date: bool,
    pub(super) remark: bool,
}

pub(super) fn process_revision_line<'a>(
    state: &mut ParserState<'a>,
    line: &'a str,
    offset: usize,
) -> Option<IgnoredRevisionFields> {
    let draft = state.options.compatibility_mode == CompatibilityMode::Draft;
    let gap = |c| matches!(c, ' ' | '\t') || (!draft && matches!(c, '\r' | '\x0b' | '\x0c' | '\0'));
    let source_end = offset + line.len();
    let (line, expanded) = revision_source(state, line);
    let (mut number, date) = split_number(line);
    if date.starts_with(':') || line.trim_matches(gap).is_empty() {
        return None;
    }

    let date = date.trim_start_matches(gap);
    let date_start = line.len() - date.len();
    let (date, remark) = match date.split_once(':') {
        Some((date, remark)) => {
            let date = date
                .strip_suffix(',')
                .filter(|s| !s.is_empty() || date_start != 0)
                .unwrap_or(date);
            let remark = remark.trim_start_matches(|c| c == ' ' || (draft && c == '\t'));
            let remark_start = line.len() - remark.len();
            (date, Some((remark.trim_end_matches(gap), remark_start)))
        }
        None => (date, None),
    };
    let date = date.trim_end_matches(gap);
    let mut date_field = None;
    if number.is_none()
        && let Some(version) = date.strip_prefix('v')
    {
        number = Some((version, date_start + 1));
    } else if !date.is_empty() {
        date_field = Some((date, date_start));
    }

    // Only the authored suffix needs substitution. Assign in source order so
    // later fields see the effective values, including earlier overrides.
    let mut assign = |key: &'static str, field: Option<(&'a str, usize)>| {
        let Some((field, start)) = field else {
            return false;
        };
        let attrs = &state.document_attributes;
        if attrs.contains_key(key) {
            return true;
        }
        if attrs.directive_locked(key) {
            return false;
        }
        let prefix = expanded.and_then(|(name, end)| {
            (start < end).then_some((name, start..end.min(start + field.len())))
        });
        let value = expand_field(attrs, field, prefix, {
            let mut warn = state.missing_attribute_warnings_on_line();
            move |name, pos| {
                // The authored suffix has the same distance from the end of
                // the line even when a reference supplied a longer prefix.
                let at = source_end - (line.len() - (start + pos));
                warn(name, at);
            }
        });
        Rc::make_mut(&mut state.document_attributes).set_entry(
            key.into(),
            DocumentAttributeAssignment::Set(value),
            AssignmentState::document(),
        );
        false
    };
    Some(IgnoredRevisionFields {
        number: assign(
            "revnumber",
            number.map(|(n, start)| (n.trim_end_matches(gap), start)),
        ),
        date: assign("revdate", date_field),
        remark: assign("revremark", remark),
    })
}

#[derive(Default)]
struct FieldFragments {
    text: Vec<AttributeTextFragment>,
    inline: Vec<AttributeInlineFragment>,
}

impl FieldFragments {
    // Both field separators and the byte limit can cut through a supplied
    // value. Project only the retained parts onto the field's own offsets.
    fn retain(
        &mut self,
        attrs: &DocumentAttributes<'_>,
        name: &str,
        source: Range<usize>,
        offset: usize,
    ) {
        if source.is_empty() {
            return;
        }
        let Some(value) = attrs.get(name) else { return };
        if let Some(text) = value.text()
            && let Some(part) = attrs.prepared_reference(name, &text[source.clone()], offset)
        {
            self.text.push(part);
            return;
        }
        let project = |part: &Range<usize>| {
            let start = source.start.max(part.start);
            let end = source.end.min(part.end);
            (start < end).then(|| offset + (start - source.start)..offset + (end - source.start))
        };
        for part in value.text_fragments() {
            if part.range.start >= source.end {
                break;
            }
            if let Some(range) = project(&part.range) {
                self.text.push(AttributeTextFragment {
                    range,
                    ..part.clone()
                });
            }
        }
        for part in value.inline_fragments() {
            if part.range.start >= source.end {
                break;
            }
            let mut retained = part.clone();
            if retained.retain_slice(&source, offset, attrs) {
                self.inline.push(retained);
            }
        }
    }
}

// Bound each substitution before copying it. A date can repeat the
// number and a remark can repeat that expanded date.
fn expand_field<'a>(
    attrs: &DocumentAttributes<'_>,
    field: &'a str,
    prefix: Option<(&str, Range<usize>)>,
    mut warn: impl FnMut(&str, usize),
) -> DocumentAttributeValue<'a> {
    let limit = attrs.attribute_value_limit().unwrap_or(usize::MAX);
    let mut fragments = FieldFragments::default();
    let split = prefix.map_or(0, |(name, range)| {
        let len = range.len();
        let end = snap_to_boundary(field, limit.min(len), RoundDirection::Backward);
        fragments.retain(attrs, name, range.start..range.start + end, 0);
        len
    });
    let authored = &field[split..];
    if !authored.contains('{') {
        let end = snap_to_boundary(field, limit, RoundDirection::Backward);
        return DocumentAttributeValue::with_inline_fragments(
            Cow::Borrowed(&field[..end]),
            fragments.text,
            fragments.inline,
        );
    }
    let policy = AttributeMissingPolicy::from_attributes(attrs);
    let mut out = String::new();
    let mut formatted = String::new();
    let mut remaining = limit;
    let mut append = |text: &str, name: Option<&str>| {
        let end = snap_to_boundary(text, remaining, RoundDirection::Backward);
        if let Some(name) = name {
            fragments.retain(attrs, name, 0..end, out.len());
        }
        out.push_str(&text[..end]);
        remaining = remaining.saturating_sub(text.len());
    };
    let mut cursor = 0;
    for (range, name, escaped) in reference_spans(authored) {
        let start = split + range.start;
        append(&field[cursor..start - usize::from(escaped)], None);
        cursor = split + range.end;
        if escaped {
            append(&field[start..cursor], None);
        } else if let Some(value) = attrs.get(name) {
            if let Some(text) = value.text() {
                append(text, Some(name));
            } else {
                // A flag and an explicit zero can have the same integer
                // value but different reference text.
                formatted.clear();
                let _ = value.write_text(&mut formatted);
                append(&formatted, None);
            }
        } else {
            match policy {
                AttributeMissingPolicy::DropLine => {
                    return DocumentAttributeValue::from(Cow::Borrowed(""));
                }
                AttributeMissingPolicy::Drop => continue,
                AttributeMissingPolicy::Warn => warn(name, start),
                AttributeMissingPolicy::Skip => {}
            }
            append(&field[start..cursor], None);
        }
    }
    append(&field[cursor..], None);
    DocumentAttributeValue::with_inline_fragments(Cow::Owned(out), fragments.text, fragments.inline)
}

// Asciidoctor skips a label up to the first digit or reference, then takes
// the first comma that isn't part of ",:". If only the label contains a
// separator, its last such comma gives an empty number.
fn split_number(line: &str) -> (Option<(&str, usize)>, &str) {
    let start = line
        .find(|c: char| c.is_ascii_digit() || c == '{')
        .unwrap_or(line.len());
    let (label, candidate) = line.split_at(start);
    if let Some(comma) = number_separator(candidate) {
        (Some((&candidate[..comma], start)), &candidate[comma + 1..])
    } else if let Some((comma, _)) = label
        .rmatch_indices(',')
        .find(|&(i, _)| !line[i + 1..].starts_with(':'))
    {
        (Some(("", comma)), &line[comma + 1..])
    } else {
        (None, line)
    }
}

fn number_separator(text: &str) -> Option<usize> {
    text.match_indices(',')
        .find_map(|(i, _)| (!text[i + 1..].starts_with(':')).then_some(i))
}

// A reference can supply a whole revision in acdc. Keep an authored
// number separator authoritative, except when a comma continues an
// already complete remark, as in `{revision}, by {name}`.
fn revision_source<'a>(
    state: &ParserState<'a>,
    line: &'a str,
) -> (&'a str, Option<(&'a str, usize)>) {
    let source = line.trim_start_matches([' ', '\t']);
    if source.starts_with('{')
        && let Some((range, name)) = state
            .options
            .compatibility_mode
            .attribute_references(source)
            .next()
        && range.start == 0
        && let Some(value) = state.document_attributes.text(name)
        && is_revision(value, &source[range.end..])
    {
        let rest = &source[range.end..];
        let source = if rest.is_empty() {
            state.intern_str(value)
        } else {
            state.intern_fmt(format_args!("{value}{rest}"))
        };
        return (source, Some((name, value.len())));
    }
    (line, None)
}

fn is_revision(value: &str, rest: &str) -> bool {
    let (version, tail) = value.split_at(value.find([',', ':']).unwrap_or(value.len()));
    let version = version.trim_end_matches([' ', '\t']);
    let suffix = rest.trim_start_matches([' ', '\t']);
    if number_separator(suffix).is_some() {
        let after_date = suffix.starts_with(':') || suffix.starts_with(",:");
        if !tail.starts_with(',') || !(after_date || continues_remark(tail, suffix)) {
            return false;
        }
    }

    let digits = version.trim_start_matches(|c: char| !c.is_ascii_digit());
    let prefix = &version[..version.len() - digits.len()];
    if prefix == "v" || prefix.eq_ignore_ascii_case("version ") {
        return !digits.is_empty();
    }
    let Some(date) = tail.strip_prefix(',') else {
        return false;
    };

    // A dotted calendar date can also look like a version. A time
    // after the comma belongs to that date unless a version is explicit.
    let decimal = |part: &str| !part.is_empty() && part.bytes().all(|c| c.is_ascii_digit());
    let time = date
        .trim_start_matches([' ', '\t'])
        .split_once(':')
        .filter(|(date, remark)| {
            date.ends_with(|c: char| c.is_ascii_digit())
                && remark.starts_with(|c: char| c.is_ascii_digit())
        });
    if !digits.contains('.') {
        return prefix.is_empty() && decimal(digits) && time.is_none();
    }
    // The weekday can precede the date or the hour. A second date after
    // the comma, as in "1.2.2026, 2026-01-03 12:00", starts a new field.
    let clock = time.is_some_and(|(before, _)| {
        let hour = before.trim_start_matches(|c: char| !c.is_ascii_digit());
        hour.len() <= 2 && decimal(hour)
    });
    if clock && dotted_date(digits) && !prefix.eq_ignore_ascii_case("release ") {
        return false;
    }
    digits.split('.').all(decimal)
}

// A plain date or a second reference is its own field. Only a
// continuation with prose before a reference extends a supplied remark.
fn continues_remark(tail: &str, suffix: &str) -> bool {
    let Some(text) = suffix.strip_prefix(',') else {
        return false;
    };
    if !tail.contains(':') || text.contains(':') {
        return false;
    }
    let Some((range, _, false)) = reference_spans(text).next() else {
        return false;
    };
    let before = text[..range.start].trim_matches([' ', '\t']);
    !before.is_empty() && !before.bytes().any(|b| b.is_ascii_digit())
}

fn dotted_date(text: &str) -> bool {
    let mut parts = text.split('.');
    let (Some(first), Some(middle), Some(last), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    let (day, year) = if first.len() == 4 {
        (last, first)
    } else {
        (first, last)
    };
    let day_month = |d: &str, m: &str| {
        d.len() <= 2
            && matches!(d.parse::<u8>(), Ok(1..=31))
            && m.len() <= 2
            && matches!(m.parse::<u8>(), Ok(1..=12))
    };
    // A four-digit year also disambiguates month.day.year from a
    // three-part version such as 2.14.27.
    matches!(year.len(), 2 | 4) && day_month(day, middle)
        || last.len() == 4 && day_month(middle, first)
}
