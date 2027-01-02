//! Inline syntax recognition and substitution-order checks.

#[cfg(test)]
mod tests;

use peg::RuleResult;
use std::{cell::Cell, ops::Range};

use crate::{
    CharacterReferenceKind, FormatKind, FormattingForm, InlineNode, Source, Substitution,
    grammar::{
        ParserState,
        brackets::{bracket_end, escaped_bracket_end},
        inline_boundaries::{check_constrained_opening_boundary, pass_macro_open},
        inline_preprocessor::{passthrough_marker, passthrough_markers},
        inlines::links::{self, TargetKind},
        passthrough_processing::{special_char_count, target_edges},
        state::{InlineRules, InlineUrlBoundary, LabelKind, ResolvedKind},
    },
    model::AttributeInlineFragment,
};

/// RFC 5321 max local-part length. An email address must have `@` within this
/// many bytes of the start of the local part.
pub(in crate::grammar) const EMAIL_LOCAL_PART_MAX: usize = 64;

pub(super) fn macro_context_allowed(state: &ParserState<'_>, start: usize) -> bool {
    if start < state.escaped_labels.url && empty_macro_label(state, start) {
        return false;
    }
    if start < state.escaped_labels.media {
        let text = &state.input[start..];
        if text.starts_with("image:") || text.starts_with("icon:") {
            return false;
        }
    }
    !state.inline_ctx.rules.contains(InlineRules::INDEX_CATALOG)
        || [
            "image:",
            "icon:",
            "kbd:",
            "btn:",
            "menu:",
            "stem:",
            "latexmath:",
            "asciimath:",
            "pass:",
        ]
        .iter()
        .any(|prefix| state.input[start..].starts_with(prefix))
}

pub(super) fn catalog_escape_allowed(state: &ParserState<'_>, start: usize) -> bool {
    if !state.inline_ctx.rules.contains(InlineRules::INDEX_CATALOG) {
        return true;
    }
    let tail = state.input[start..].trim_start_matches('\\');
    match tail.as_bytes().first() {
        Some(b'*' | b'_' | b'#' | b'`' | b'^' | b'~') => {
            state.inline_ctx.substitutions.enabled(Substitution::Quotes)
        }
        Some(b'{') => state
            .inline_ctx
            .substitutions
            .enabled(Substitution::Attributes),
        _ => true,
    }
}

#[expect(
    clippy::indexing_slicing,
    reason = "ASCII byte values index the 256-element table"
)]
const ORDINARY: [bool; 256] = {
    let mut bytes = [false; 256];
    let mut b = 0u8;
    while b < 128 {
        bytes[b as usize] = b.is_ascii_alphanumeric()
            || matches!(
                b,
                b' ' | b'\t'
                    | b','
                    | b';'
                    | b'.'
                    | b'?'
                    | b'!'
                    | b':'
                    | b'/'
                    | b'>'
                    | b')'
                    | b']'
                    | b'}'
                    | b'|'
                    | b'@'
                    | b'&'
                    | b'='
                    | b'{'
                    | b'-'
            );
        b += 1;
    }
    bytes
};

/// Scan ordinary ASCII without entering the grammar at every character.
/// Candidates still go through the grammar's substitution and boundary checks.
#[expect(
    clippy::indexing_slicing,
    reason = "the window is bounded by the input and position returns an index in that window"
)]
pub(super) fn plain_text_end(state: &ParserState<'_>, start: usize) -> usize {
    let bytes = state.input.as_bytes();
    // Bound the lookahead even if the grammar repeatedly finds short runs.
    // Every macro needs a colon, and even the longest prefix (indexterm2)
    // is shorter than the email window. Most runs contain neither trigger.
    let mut end = start;
    while end < bytes.len() {
        let checked = (end + 256).min(bytes.len());
        let limit = (checked + EMAIL_LOCAL_PART_MAX - 1).min(bytes.len());
        let window = &bytes[end..limit];
        let stop = first_macro(window).map_or(checked, |i| (end + i).min(checked));
        // Only a contiguous local part can reach an unquoted @. A quoted
        // address starts at a quote, which already terminates the run.
        let stop = memchr::memchr(b'@', window).map_or(stop, |at| {
            let local = &window[at.saturating_sub(EMAIL_LOCAL_PART_MAX - 1)..at];
            let length = local
                .iter()
                .rev()
                .take_while(|&&b| {
                    b.is_ascii_alphanumeric()
                        || matches!(b, b'.' | b'_' | b'%' | b'+' | b'-' | b'&')
                })
                .count();
            if length == 0 {
                stop.min(end + at + 1)
            } else {
                stop.min(end + at - length)
            }
        });
        let run = &bytes[end..stop];
        if let Some(i) = run.iter().position(|&b| !ORDINARY[usize::from(b)]) {
            end += i;
            match bytes[end] {
                b'+' if i != 0 && bytes[end - 1] == b' ' => return end - 1,
                0xef => {
                    let Some(next) = plain_placeholder_end(state, end) else {
                        return end;
                    };
                    end = next;
                }
                _ => return end,
            }
        } else {
            if run.last() == Some(&b' ') && bytes.get(stop) == Some(&b'+') {
                return stop - 1;
            }
            if stop < checked {
                if run.last() == Some(&b'@') {
                    end = stop;
                    continue;
                }
                return stop;
            }
            end = checked;
        }
    }
    end
}

/// Avoid trying every node recognizer when the first character is ordinary text.
pub(super) fn plain_text_start(state: &ParserState<'_>, start: usize) -> bool {
    match state.input.as_bytes().get(start) {
        Some(b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9') => {
            !macro_prefix(&state.input[start..]) && !has_at_sign_ahead(state, start)
        }
        // A space before '+' can start a hard break; '.' and '-' can start an email.
        Some(b' ') => state.input.as_bytes().get(start + 1) != Some(&b'+'),
        Some(b'.' | b'-') => !has_at_sign_ahead(state, start),
        Some(
            b'\t' | b',' | b';' | b'?' | b'!' | b':' | b'/' | b'>' | b')' | b']' | b'}' | b'|'
            | b'@' | b'&' | b'=' | b'{',
        ) => true,
        Some(0xef) => plain_placeholder_end(state, start).is_some(),
        _ => false,
    }
}

/// Unprofiled placeholders remain plain text until source mapping expands them.
/// Attribute profiles must still run at their grammar position for side effects.
fn plain_placeholder_end(state: &ParserState<'_>, start: usize) -> Option<usize> {
    let (index, len) = passthrough_marker(state.input.get(start..)?)?;
    if let Some(pass) = index
        .parse::<usize>()
        .ok()
        .and_then(|index| state.attribute_passthroughs.get(index))
        && !pass.attribute_fragments.is_empty()
    {
        return None;
    }
    Some(start + len)
}

// A plain run can contain many words that look like macro names. Check
// the suffix at each colon once instead of testing every letter of each word.
// None of the recognized names is a suffix of another name.
pub(super) fn first_macro(window: &[u8]) -> Option<usize> {
    macro_starts(window).next()
}

fn macro_starts(window: &[u8]) -> impl DoubleEndedIterator<Item = usize> + '_ {
    memchr::memchr_iter(b':', window).filter_map(move |colon| {
        let (word, rest) = window.split_at(colon);
        let names: &[&str] = match *word.last()? {
            b'r' => &["anchor"],
            b'h' => &["asciimath", "latexmath"],
            b'n' => &["btn", "icon"],
            b'e' => &["footnote", "image"],
            b'm' => &["indexterm", "stem"],
            b'2' => &["indexterm2"],
            b'd' => &["kbd"],
            b'k' => &["link"],
            b'u' => &["menu"],
            b'o' => &["mailto"],
            b'f' => &["xref"],
            b's' if word.ends_with(b"pass") => return Some(colon - "pass".len()),
            b's' if rest.starts_with(b"://") => &["https"],
            b'p' if rest.starts_with(b"://") => &["ftp", "http"],
            b'c' if rest.starts_with(b"://") => &["irc"],
            _ => return None,
        };
        names
            .iter()
            .find_map(|name| word.strip_suffix(name.as_bytes()).map(<[u8]>::len))
    })
}

pub(super) fn label_macro_position(
    state: &ParserState<'_>,
    start: usize,
    end: usize,
    kind: TargetKind,
) -> Option<usize> {
    if !matches!(kind, TargetKind::Labeled | TargetKind::Xref) {
        return None;
    }
    let path = state.input.get(start..end)?;
    let named = kind == TargetKind::Labeled;
    let url = named
        && (url_prefix(path)
            || state
                .inline_ctx
                .substitutions
                .precedes(Substitution::Attributes, Substitution::Macros)
                && attribute_starts_url(state, path));
    // An expanded URL keeps later macro names in its path. Images, UI
    // macros and index terms can take the brackets before the URI pass.
    let mut candidates = macro_starts(path.as_bytes()).filter_map(|offset| {
        let (name, target) = path[offset..].split_once(':')?;
        // These macros need an immediate opening bracket. In a path
        // such as system:linux/image:logo, keep looking past "stem:".
        let candidate = match name {
            "btn" | "kbd" | "stem" | "latexmath" | "asciimath" | "indexterm" | "indexterm2" => {
                target.is_empty()
            }
            "pass" => matches!(
                pass_macro_open(state.input, start + offset),
                RuleResult::Matched(..)
            ),
            "image" | "icon" | "menu" => true,
            _ => !url,
        };
        candidate.then_some((start + offset, name))
    });
    let first = candidates.next()?;
    // UI and formula macros consume their labels before inline media.
    let (pos, name) = if url && matches!(first.1, "image" | "icon") {
        candidates
            .find(|(_, name)| {
                matches!(
                    *name,
                    "kbd" | "btn" | "menu" | "stem" | "asciimath" | "latexmath"
                )
            })
            .unwrap_or(first)
    } else {
        first
    };
    if !macro_token_allowed(state, pos, name.len() + 1)
        || url && !links::expanded_target(state, start, pos)
        || empty_macro_label(state, pos)
    {
        return None;
    }
    // A space can end the URL in the middle of an escaped filename.
    // Leave the escape for the complete image or icon.
    if state.input[..pos].ends_with('\\')
        && !(url && matches!(name, "image" | "icon") && state.input[end..].starts_with([' ', '\t']))
    {
        return None;
    }
    Some(pos)
}

// A later attribute can leave empty brackets even though the macro
// already consumed a nonempty label at its substitution step.
fn empty_macro_label(state: &ParserState<'_>, start: usize) -> bool {
    let text = &state.input[start..];
    [
        "kbd:[]",
        "btn:[]",
        "stem:[]",
        "latexmath:[]",
        "asciimath:[]",
    ]
    .iter()
    .any(|token| text.starts_with(token) && macro_token_allowed(state, start, token.len()))
}

pub(super) fn media_macro_position(input: &str, start: usize, first_open: usize) -> Option<usize> {
    let open = if start < first_open {
        first_open
    } else {
        let next = start + input[start..].find(['[', '\n'])?;
        if input.as_bytes().get(next) != Some(&b'[') {
            return None;
        }
        next
    };
    let pos = start + macro_starts(input.as_bytes().get(start..open)?).next_back()?;
    (!input[..pos].ends_with('\\')).then_some(pos)
}

fn macro_prefix(text: &str) -> bool {
    let bytes = text.as_bytes();
    first_macro(bytes.get(.."indexterm2:".len()).unwrap_or(bytes)) == Some(0)
}

pub(super) fn autolink_start(state: &ParserState<'_>, start: usize) -> bool {
    let text = &state.input[start..];
    match text.as_bytes().first() {
        Some(b'<') => true,
        Some(b'h' | b'f' | b'i') if url_prefix(text) => true,
        Some(b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'.' | b'_' | b'%' | b'+' | b'-' | b'"') => {
            has_at_sign_ahead(state, start)
        }
        _ => false,
    }
}

fn url_prefix(text: &str) -> bool {
    match text.as_bytes().first() {
        Some(b'h') => text.starts_with("http://") || text.starts_with("https://"),
        Some(b'f') => text.starts_with("ftp://"),
        Some(b'i') => text.starts_with("irc://"),
        _ => false,
    }
}

pub(super) fn formatting_link_prefix(text: &str) -> bool {
    match text.as_bytes().first() {
        Some(b'h' | b'f' | b'i') => url_prefix(text),
        Some(b'l') => text.starts_with("link:"),
        Some(b'm') => text.starts_with("mailto:"),
        Some(b'x') => text.starts_with("xref:"),
        Some(b'<') => text.starts_with("<<"),
        _ => false,
    }
}

/// Links own the formatting markers in their labels. Stop before either a link
/// candidate or the outer delimiter so the grammar can check its full context.
pub(super) fn formatting_text_end(input: &str, start: usize, marker: char) -> usize {
    let text = &input[start..];
    text.char_indices()
        .find(|(offset, ch)| *ch == marker || formatting_link_prefix(&text[*offset..]))
        .map_or(input.len(), |(offset, _)| start + offset)
}

/// End of the unconstrained span, such as `**text**`, that opens at `start`.
pub(super) fn unconstrained_pair_end(
    state: &ParserState<'_>,
    start: usize,
    marker: char,
) -> Option<usize> {
    let pair = match marker {
        '*' => "**",
        '_' => "__",
        '`' => "``",
        '#' => "##",
        _ => return None,
    };
    let (before, rest) = state.input.split_at_checked(start)?;
    // An escaped opener is literal. Pairing it with a later marker would
    // skip the single delimiter that closes the surrounding span.
    if !rest.starts_with(pair) || before.ends_with('\\') || skip_quote_marker(state, start, 2) {
        return None;
    }
    let body = start + pair.len();
    let mut cursor = body;
    loop {
        let close = cursor + state.input.get(cursor..)?.find(pair)?;
        // A nested pair must skip the same resolved markers as the grammar.
        if let Some(range) = state
            .resolved_references_in(close..close + pair.len())
            .find(|range| range.kind != ResolvedKind::Literal)
        {
            cursor = range.end;
        } else if late_attribute_in_token(state, Substitution::Quotes, close, pair.len()) {
            cursor = close + 1;
        } else {
            return (close > body).then_some(close + pair.len());
        }
    }
}

pub(super) fn visible_label_bracket(
    state: &ParserState<'_>,
    substitution: Substitution,
    pos: usize,
) -> bool {
    let visible = structural_token_allowed(state, substitution, pos, 1);
    #[cfg(test)]
    if !visible && state.input.as_bytes().get(pos) == Some(&b']') {
        super::tests::LATE_CLOSE_SCANS.with(|n| n.set(n.get() + 1));
    }
    visible
}

pub(super) fn balanced_bracket_end(
    state: &mut ParserState<'_>,
    start: usize,
    escaped: bool,
) -> Option<usize> {
    let kind = LabelKind::Bracket { escaped };
    let incomplete = &mut state.labels.incomplete;
    if incomplete.contains(&(kind, start)) {
        return None;
    }
    let end = if escaped {
        escaped_bracket_end(state.input, start)
    } else {
        bracket_end(state.input, start)
    };
    #[cfg(test)]
    super::tests::LABEL_BYTES.with(|n| n.set(n.get() + end.unwrap_or(state.input.len()) - start));
    if end.is_none() {
        // The first unmatched opener would make every nested unmatched
        // opener scan to EOF. Find them all in one reverse pass.
        let mut depth = 0usize;
        #[cfg(test)]
        super::tests::LABEL_BYTES.with(|n| n.set(n.get() + state.input.len()));
        for pos in memchr::memchr2_iter(b'[', b']', state.input.as_bytes()).rev() {
            if escaped && state.input[..pos].ends_with('\\') {
                continue;
            }
            if state.input.as_bytes().get(pos) == Some(&b']') {
                depth += 1;
            } else if depth > 0 {
                depth -= 1;
            } else {
                incomplete.insert((kind, pos + 1));
            }
        }
    }
    end
}

// The parser may later reach a nested label inside an escape. The
// escape changes which child macros can consume closing brackets.
pub(super) fn label_tail_available(state: &ParserState<'_>, kind: LabelKind, pos: usize) -> bool {
    state.escaped_labels.contains(pos)
        || pos < state.escaped_labels.url
        || !state.labels.incomplete.contains(&(kind, pos))
}

pub(super) fn remember_incomplete_label(
    state: &mut ParserState<'_>,
    kind: LabelKind,
    start: usize,
    positions: impl Iterator<Item = usize>,
) {
    if !state.escaped_labels.contains(start) && start >= state.escaped_labels.url {
        state
            .labels
            .incomplete
            .extend(positions.map(|pos| (kind, pos)));
    }
}

// A later label can rejoin a failed search after a child macro. Cache
// only those exact positions. A label inside the child can still close.
pub(super) fn finish_label(
    state: &mut ParserState<'_>,
    kind: LabelKind,
    start: usize,
    end: usize,
    parts: &[Option<Range<usize>>],
) -> Result<(), &'static str> {
    #[cfg(test)]
    super::tests::LABEL_BYTES.with(|n| n.set(n.get() + end - start));
    if state.input.as_bytes().get(end) == Some(&b']') && macro_token_allowed(state, end, 1) {
        return Ok(());
    }
    remember_incomplete_label(state, kind, start, parts.iter().flatten().map(|r| r.end));
    Err("incomplete macro label")
}

// All openers before the next visible delimiter share the same search.
// In particular, a paragraph of late brackets may have no delimiter at all.
pub(super) fn label_close(
    state: &ParserState<'_>,
    start: usize,
    substitution: Substitution,
) -> Option<usize> {
    let cache = if substitution == Substitution::Quotes {
        &state.labels.quotes
    } else {
        &state.labels.macros
    };
    let close = next_delimiter(state.input, cache, start, |tail| {
        memchr::memchr_iter(b']', tail.as_bytes())
            .map(|offset| start + offset)
            .find(|&pos| {
                if substitution == Substitution::Macros
                    && pos > 0
                    && state.input.as_bytes().get(pos - 1) == Some(&b'\\')
                {
                    return false;
                }
                visible_label_bracket(state, substitution, pos)
            })
    })?;
    // A prepared value can close the role list before the formatting
    // markers after a label. All earlier openers share that boundary.
    if substitution == Substitution::Quotes
        && !state.attribute_passthroughs.is_empty()
        && state
            .inline_ctx
            .substitutions
            .precedes(Substitution::Attributes, Substitution::Quotes)
        && next_delimiter(state.input, &state.labels.attribute_close, start, |tail| {
            passthrough_markers(tail).find_map(|(range, index)| {
                let pass = state.attribute_passthroughs.get(index)?;
                (!pass.attribute_fragments.is_empty() && pass.text.as_deref()?.contains(']'))
                    .then_some(start + range.start)
            })
        })
        .is_some_and(|earlier| earlier < close)
    {
        return None;
    }
    Some(close)
}

pub(super) fn anchor_close(state: &ParserState<'_>, start: usize) -> Option<usize> {
    next_delimiter(state.input, &state.labels.anchor, start, |tail| {
        #[cfg(test)]
        super::tests::ANCHOR_SCANS.with(|n| n.set(n.get() + 1));
        memchr::memchr_iter(b']', tail.as_bytes())
            .filter(|offset| tail.as_bytes().get(*offset + 1) == Some(&b']'))
            .map(|offset| start + offset)
            .find(|&pos| macro_token_allowed(state, pos, 2))
    })
}

fn next_delimiter(
    input: &str,
    cache: &Cell<Option<(usize, usize)>>,
    start: usize,
    find: impl FnOnce(&str) -> Option<usize>,
) -> Option<usize> {
    if let Some((from, end)) = cache.get()
        && from <= start
        && start <= end
    {
        return (end < input.len()).then_some(end);
    }
    let close = find(input.get(start..)?);
    cache.set(Some((start, close.unwrap_or(input.len()))));
    close
}

// An incomplete span can have many candidate attribute lists that share
// a closing bracket. Their first fields also share the next comma.
pub(super) fn first_role_field<'a>(state: &ParserState<'a>, start: usize, end: usize) -> &'a str {
    let cache = &state.labels.first_field;
    let limit = if let Some((from, limit)) = cache.get()
        && from <= start
        && start <= limit
        && limit <= end
    {
        limit
    } else {
        let limit = state.input[start..end]
            .find(',')
            .map_or(end, |offset| start + offset);
        cache.set(Some((start, limit)));
        limit
    };
    state.input[start..limit].trim()
}

// Empty formatted references can hide the space that separates a
// filename from its label. Before expansion the reference ends in '}'.
fn space_before_label(state: &ParserState<'_>, mut open: usize) -> bool {
    if state
        .inline_ctx
        .substitutions
        .precedes(Substitution::Attributes, Substitution::Macros)
    {
        while let Some((before, value, _)) = attribute_before(state, open) {
            if !value.is_empty() {
                return value.ends_with(char::is_whitespace);
            }
            open = before.len();
        }
    }
    state.input[..open].ends_with(' ')
}

// Spaced targets on the same line share the next possible label. A
// formatted value elsewhere in the paragraph cannot supply this target.
pub(super) fn spaced_target_open(
    state: &ParserState<'_>,
    start: usize,
    require_profile: bool,
) -> Option<usize> {
    let open = next_delimiter(state.input, &state.labels.target_open, start, |tail| {
        let open = start + memchr::memchr2(b'[', b'\n', tail.as_bytes())?;
        state
            .labels
            .target_ends_in_space
            .set(space_before_label(state, open));
        Some(open)
    })?;
    if open == start
        || state.input.as_bytes().get(open) != Some(&b'[')
        || state.labels.target_ends_in_space.get()
    {
        return None;
    }
    label_close(state, open + 1, Substitution::Macros)?;
    if require_profile {
        let marker = next_delimiter(state.input, &state.labels.target_profile, start, |tail| {
            passthrough_markers(tail)
                .next()
                .map(|(range, _)| start + range.start)
        })?;
        if marker >= open {
            return None;
        }
    }
    Some(open)
}

pub(super) fn link_label_opening_ahead(state: &ParserState<'_>, position: usize) -> bool {
    if state
        .failed_link_target_range
        .get()
        .is_some_and(|(start, end)| start <= position && position <= end)
    {
        return false;
    }
    let input = state.input.as_bytes();
    let Some(remaining) = input.get(position..) else {
        return false;
    };
    let end = remaining
        .iter()
        .position(|byte| matches!(byte, b'[' | b' ' | b'\t' | b'\r' | b'\n' | 0x0b | 0x0c))
        .map_or(input.len(), |offset| position + offset);
    if input.get(end) == Some(&b'[') {
        return true;
    }
    state.failed_link_target_range.set(Some((position, end)));
    false
}

/// Check whether `@` appears within [`EMAIL_LOCAL_PART_MAX`] bytes from `pos`.
pub(super) fn has_at_sign_ahead(state: &ParserState, pos: usize) -> bool {
    let bytes = state.input.as_bytes();
    let end = (pos + EMAIL_LOCAL_PART_MAX).min(bytes.len());
    bytes
        .get(pos..end)
        .is_some_and(|window| memchr::memchr(b'@', window).is_some())
}

pub(super) fn byte_came_from_attribute(state: &ParserState<'_>, position: usize) -> bool {
    attribute_value_end(state, position).is_some()
}

pub(super) fn attribute_value_end(state: &ParserState<'_>, position: usize) -> Option<usize> {
    let range_index = state
        .attribute_value_ranges
        .partition_point(|range| range.end <= position);
    state
        .attribute_value_ranges
        .get(range_index)
        .filter(|range| range.contains(&position))
        .map(|range| range.end)
}

// An empty reference has a source position but no value range.
pub(super) fn first_reference_end(state: &ParserState<'_>, start: usize) -> Option<usize> {
    let values = &state.attribute_value_ranges;
    let empty = &state.empty_attribute_offsets;
    let next = values.partition_point(|range| range.end <= start);
    let gap = empty.partition_point(|offset| *offset <= start);
    values
        .get(next)
        .map(|range| range.end)
        .into_iter()
        .chain(empty.get(gap).copied())
        .min()
}

// An empty substitution can join the two halves of a token. Empty
// references just before or after it leave the token intact.
pub(super) fn attribute_in_token(state: &ParserState<'_>, start: usize, end: usize) -> bool {
    let ranges = &state.attribute_value_ranges;
    let next = ranges.partition_point(|range| range.end <= start);
    removed_attribute(state, start + 1, end)
        || ranges.get(next).is_some_and(|range| range.start < end)
}

pub(super) fn removed_attribute(state: &ParserState<'_>, start: usize, end: usize) -> bool {
    let offsets = &state.empty_attribute_offsets;
    let next = offsets.partition_point(|offset| *offset < start);
    offsets.get(next).is_some_and(|offset| *offset < end)
}

pub(super) fn resolved_formatting(state: &ParserState<'_>, start: usize, len: usize) -> bool {
    state
        .resolved_references_in(start..start + len)
        .any(|range| range.kind != ResolvedKind::Literal)
}

fn late_attribute_in_token(
    state: &ParserState<'_>,
    substitution: Substitution,
    start: usize,
    len: usize,
) -> bool {
    state
        .inline_ctx
        .substitutions
        .precedes(substitution, Substitution::Attributes)
        && attribute_in_token(state, start, start + len)
}

// Search past formatting and later attribute values. A character
// reference still ends the search even if it cannot form a delimiter.
pub(super) fn skip_quote_marker(state: &ParserState<'_>, start: usize, len: usize) -> bool {
    resolved_formatting(state, start, len)
        || late_attribute_in_token(state, Substitution::Quotes, start, len)
}

pub(super) fn structural_token_allowed(
    state: &ParserState<'_>,
    substitution: Substitution,
    start: usize,
    len: usize,
) -> bool {
    if state
        .resolved_references_in(start..start + len)
        .any(|range| {
            range.kind != ResolvedKind::QuoteMarker || substitution == Substitution::Quotes
        })
    {
        return false;
    }
    !late_attribute_in_token(state, substitution, start, len)
}

pub(super) fn macro_token_allowed(state: &ParserState<'_>, start: usize, len: usize) -> bool {
    structural_token_allowed(state, Substitution::Macros, start, len)
}

// An escaped label is still paragraph text. Its angle brackets can
// delimit a macro only after special character substitution.
pub(super) fn angle_macro_allowed(state: &ParserState<'_>, start: usize) -> bool {
    !state.escaped_labels.contains(start)
        || state
            .inline_ctx
            .substitutions
            .precedes(Substitution::SpecialChars, Substitution::Macros)
}

pub(super) fn profiled_url_end(state: &ParserState<'_>, position: usize) -> Option<usize> {
    let end = attribute_value_end(state, position)?;
    let (before, _, _) = attribute_before(state, end)?;
    before
        .get(position..)
        .is_some_and(url_prefix)
        .then_some(end)
}

pub(super) fn url_opening_allowed(
    state: &ParserState<'_>,
    position: usize,
    bare: bool,
    escaped: bool,
) -> bool {
    let prefix = &state.input[..position];
    let prefix = if escaped {
        prefix.trim_end_matches('\\')
    } else {
        prefix
    };
    // The URL pass already consumed the escaped label's closing bracket.
    // Only a separate bracket can introduce the next URI.
    if prefix.len() == state.escaped_labels.url && prefix.ends_with(']') {
        return false;
    }
    if prefix.len() < state.escaped_labels.url {
        return prefix.len() >= state.escaped_labels.url_label
            && matches!(state.last_url_boundary, Some(InlineUrlBoundary::Formatted(end)) if end == prefix.len());
    }
    // A later attribute value cannot replace the original reference's `}` with
    // a URI boundary. The same check covers references that expand to nothing.
    if state
        .inline_ctx
        .substitutions
        .precedes(Substitution::Macros, Substitution::Attributes)
        && state
            .late_attribute_sources
            .iter()
            .any(|(range, _)| range.end == prefix.len())
    {
        return false;
    }
    let previous = match state.last_url_boundary {
        Some(InlineUrlBoundary::Formatted(end)) if end == prefix.len() => return true,
        Some(InlineUrlBoundary::Protected(end)) if end == prefix.len() => return false,
        Some(InlineUrlBoundary::UrlMacro(end)) if end == prefix.len() => {
            // A formatted value can expose its scheme but keep the path
            // under its own substitutions. It still needs an opening
            // boundary. Complete adjacent URL macros stay independent.
            return profiled_url_end(state, position).is_none();
        }
        // A less-than sign at the end of a prepared value can introduce an
        // angle URL. Do not retry an unmatched opener as a bare link.
        Some(InlineUrlBoundary::EncodedLessThan(end)) if end == prefix.len() => {
            return !bare || escaped;
        }
        Some(InlineUrlBoundary::Text(end, previous)) if end == prefix.len() => previous,
        _ => prefix
            .chars()
            .next_back()
            .or_else(|| state.pending_quote.map(char::from)),
    };
    previous.is_none_or(|previous| {
        match previous {
            '"' | '\'' => !bare || escaped,
            // A rejected or incomplete <url> must not become a bare
            // link on retry. A labeled URL has its own closing bracket.
            '<' if state.escaped_labels.contains(position) => {
                !bare && angle_macro_allowed(state, position)
            }
            '<' if !bare && !escaped => state
                .inline_ctx
                .substitutions
                .precedes(Substitution::SpecialChars, Substitution::Macros),
            '<' | '>' | '(' | ')' | '[' | ']' | ';' => true,
            // URI prefixes accept horizontal Unicode blanks and line starts,
            // but not vertical tabs, form feeds or Unicode line separators.
            _ => {
                previous.is_whitespace()
                    && !matches!(
                        previous,
                        '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}'
                    )
            }
        }
    })
}

// An explicit link can name either a local path or a URL held in an
// attribute. Only the latter consumes its bracket in the URL pass.
fn link_targets_url(state: &ParserState<'_>, target: &Source<'_>) -> bool {
    match target {
        Source::Url(url) => url_prefix(url.as_str()),
        Source::Name(name) => attribute_starts_url(state, name),
        Source::Path(_) => false,
    }
}

fn attribute_starts_url(state: &ParserState<'_>, target: &str) -> bool {
    passthrough_marker(target)
        .and_then(|(digits, _)| digits.parse::<usize>().ok())
        .and_then(|index| state.attribute_passthroughs.get(index))
        .and_then(|pass| pass.text.as_deref())
        .is_some_and(url_prefix)
}

pub(super) fn record_url_boundary(
    state: &mut ParserState<'_>,
    node: &InlineNode<'_>,
    end: usize,
    substitution: Substitution,
) {
    // Only completed inline nodes establish this boundary. Lookahead does not
    // call this helper, and each nested inline parse starts with no prior node.
    if matches!(node, InlineNode::Autolink(_)) {
        state.last_autolink_end = Some(end);
    }
    let formatted = matches!(
        node,
        InlineNode::Formatted(span) if matches!(
            span.kind,
            FormatKind::Bold
                | FormatKind::Italic
                | FormatKind::Monospace
                | FormatKind::Highlight
                | FormatKind::Subscript
                | FormatKind::Superscript
        )
    ) && state
        .inline_ctx
        .substitutions
        .precedes(substitution, Substitution::Macros);
    // These macros close before automatic email recognition. A bare
    // address immediately after the closing tag needs a separator.
    let closes_macro = matches!(
        node,
        InlineNode::UrlMacro(_)
            | InlineNode::Link(_)
            | InlineNode::Mailto(_)
            | InlineNode::Image(_)
            | InlineNode::Icon(_)
            | InlineNode::KeyboardShortcut(_)
            | InlineNode::Button(_)
            | InlineNode::MenuPath(_)
    ) || matches!(node, InlineNode::Autolink(link)
        // Email keeps its literal angle brackets. The closing one may
        // already be escaped at the start of the next recipient.
        if substitution == Substitution::Attributes
            || link.bracketed && !matches!(&link.url, Source::Url(url) if url.as_str().starts_with("mailto:")));
    let consumed_url = !state.attribute_value_ranges.is_empty()
        && substitution != Substitution::Attributes
        && (matches!(node, InlineNode::UrlMacro(_))
            || matches!(node, InlineNode::Link(link) if link_targets_url(state, &link.target))
            || matches!(node, InlineNode::Autolink(link) if link.bracketed && link_targets_url(state, &link.url)));
    state.last_url_boundary = if consumed_url {
        Some(InlineUrlBoundary::UrlMacro(end))
    } else if formatted || closes_macro {
        Some(InlineUrlBoundary::Formatted(end))
    } else if matches!(node, InlineNode::Passthrough(_)) {
        Some(InlineUrlBoundary::Protected(end))
    } else if substitution == Substitution::Attributes
        && let InlineNode::CharacterReference(reference) = node
    {
        if matches!(reference.kind(), CharacterReferenceKind::Named("lt")) {
            Some(InlineUrlBoundary::EncodedLessThan(end))
        } else {
            Some(InlineUrlBoundary::Text(end, Some(';')))
        }
    } else if substitution == Substitution::Attributes {
        let plan = state.inline_ctx.substitutions;
        let later_escape = plan.precedes(Substitution::Attributes, Substitution::SpecialChars)
            && plan.precedes(Substitution::SpecialChars, Substitution::Macros);
        let text = if let InlineNode::Plain(text) = node {
            Some((text.content.chars().next_back(), false))
        } else if let InlineNode::Raw(text) = node {
            // Raw text also records escaping scheduled after macros.
            let pending = plan.precedes(Substitution::Macros, Substitution::SpecialChars);
            Some((
                text.content.chars().next_back(),
                special_char_count(text) > usize::from(pending),
            ))
        } else {
            None
        };
        text.map(|(last, escaped)| InlineUrlBoundary::text(end, last, escaped || later_escape))
    } else {
        None
    };
}

pub(super) fn index_content_present(state: &ParserState<'_>, start: usize, text: &str) -> bool {
    !text.is_empty()
        || (state
            .inline_ctx
            .substitutions
            .precedes(Substitution::Macros, Substitution::Attributes)
            && state
                .late_attribute_sources
                .iter()
                .any(|(range, _)| range.start == start && range.is_empty()))
}

pub(super) fn has_inline_line_break_prefix(state: &ParserState<'_>, span_start: usize) -> bool {
    if !structural_token_allowed(state, Substitution::PostReplacements, span_start, 2) {
        return false;
    }
    let absolute_pos = span_start + state.inline_ctx.offset;
    let preceded_by_content_or_line_end = absolute_pos > 0
        && state
            .input
            .as_bytes()
            .get(absolute_pos.saturating_sub(1))
            .is_some_and(|&byte| !byte.is_ascii_whitespace() || matches!(byte, b'\n' | b'\r'));
    preceded_by_content_or_line_end
        || state
            .empty_attribute_offsets
            .binary_search(&span_start)
            .is_ok()
}

pub(super) fn quote_may_precede_macro(state: &ParserState<'_>, pos: usize) -> bool {
    let plan = state.inline_ctx.substitutions;
    plan.precedes(Substitution::Attributes, Substitution::Quotes)
        && plan.enabled(Substitution::Macros)
        && (byte_came_from_attribute(state, pos)
            || state.empty_attribute_offsets.binary_search(&pos).is_ok())
}

// A failed search can skip a complete link or a doubled span. Only reuse
// failures at the markers we actually visited, never inside the skipped text.
pub(super) fn finish_quote_search(
    state: &mut ParserState<'_>,
    marker: char,
    start: usize,
    end: usize,
    tried: &[usize],
) -> Result<(), &'static str> {
    let kind = LabelKind::Quote(marker);
    if end < state.input.len() && label_tail_available(state, kind, end) {
        return Ok(());
    }
    remember_incomplete_label(state, kind, start, tried.iter().copied());
    Err("no later closing marker")
}

pub(super) fn quote_followed_by_attribute(state: &ParserState<'_>, position: usize) -> bool {
    state
        .inline_ctx
        .substitutions
        .precedes(Substitution::Quotes, Substitution::Attributes)
        && state
            .late_attribute_sources
            .binary_search_by_key(&position, |(range, _)| range.start)
            .is_ok()
}

// Plus passthroughs are extracted before attribute expansion. A reference
// ends in punctuation even when its value would join two words.
pub(super) fn passthrough_opening_boundary(state: &ParserState<'_>, start: usize) -> bool {
    check_constrained_opening_boundary(
        start,
        state.input.as_bytes(),
        state.outer_constrained_delimiter,
        b'+',
    ) || start > 0 && attribute_value_end(state, start - 1) == Some(start)
        || state.empty_attribute_offsets.binary_search(&start).is_ok()
}

pub(super) fn check_quote_closing_boundary(
    state: &ParserState<'_>,
    position: usize,
    marker: char,
    next: char,
) -> bool {
    #[cfg(test)]
    super::tests::CLOSING_QUOTE_CHECKS.with(|n| n.set(n.get() + 1));
    let plan = state.inline_ctx.substitutions;
    // Before expansion, even a reference to an empty value starts with '{'.
    if quote_followed_by_attribute(state, position) {
        return true;
    }
    if next == '\u{fffd}'
        && plan.precedes(Substitution::Attributes, Substitution::Quotes)
        && let Some((digits, _)) = passthrough_marker(&state.input[position..])
        && let Some(pass) = digits
            .parse::<usize>()
            .ok()
            .and_then(|index| state.attribute_passthroughs.get(index))
        && let Some(part) = pass.attribute_fragments.first()
        && let Some(value) = pass.text.as_deref()
    {
        // A placeholder can start with ordinary text or an already formatted span.
        return !value.starts_with(|c: char| c == '_' || c.is_alphanumeric())
            || part.range.start == 0
                && target_edges(&part.profile, Some(state), Some(&value[part.range.clone()]))
                    .is_some_and(|(_, prefix, _)| prefix == 0);
    }
    if next == '_' || next == marker {
        return formatted_at(state, position);
    }
    !next.is_alphanumeric()
}

// A protected literal marker still belongs to the surrounding word.
fn formatted_at(state: &ParserState<'_>, position: usize) -> bool {
    state
        .resolved_references_in(position..position + 1)
        .any(|range| range.kind == ResolvedKind::Formatted)
}

pub(super) fn attribute_before<'a>(
    state: &'a ParserState<'_>,
    edge: usize,
) -> Option<(&'a str, &'a str, &'a AttributeInlineFragment)> {
    let (before, digits) = state.input[..edge]
        .strip_suffix("���")?
        .rsplit_once("���")?;
    let pass = state
        .attribute_passthroughs
        .get(digits.parse::<usize>().ok()?)?;
    Some((
        before,
        pass.text.as_deref()?,
        pass.attribute_fragments.last()?,
    ))
}

pub(super) fn ends_in_italic(
    state: &ParserState<'_>,
    value: &str,
    part: &AttributeInlineFragment,
) -> bool {
    value.ends_with('_')
        && part.range.end == value.len()
        && target_edges(&part.profile, Some(state), Some(&value[part.range.clone()]))
            .is_some_and(|(_, _, suffix)| suffix == 0)
}

// Label lookahead runs before the paragraph records its last italic span.
// Limit the search to this target. The grammar verifies the pair and its end.
pub(super) fn target_italic_start(
    state: &ParserState<'_>,
    start: usize,
    edge: usize,
    marker: char,
) -> Option<usize> {
    let path = state.input.get(start..edge)?;
    if !matches!(marker, '_' | '#')
        || !path.ends_with('_')
        || state
            .inline_ctx
            .substitutions
            .precedes(Substitution::Quotes, Substitution::Attributes)
            && state.empty_attribute_offsets.binary_search(&edge).is_ok()
    {
        return None;
    }
    let delimiter = if path.ends_with("__") {
        "__"
    } else if marker == '#' {
        "_"
    } else {
        return None;
    };
    let (before, _) = path.strip_suffix(delimiter)?.rsplit_once(delimiter)?;
    (!before.ends_with('\\')).then_some(start + before.len())
}

pub(super) fn check_quote_opening_boundary(
    state: &ParserState<'_>,
    mut edge: usize,
    marker: u8,
) -> bool {
    // When quotes ran first, an adjacent reference still ended with '}'.
    if state
        .inline_ctx
        .substitutions
        .precedes(Substitution::Quotes, Substitution::Attributes)
    {
        let sources = &state.late_attribute_sources;
        let next = sources.partition_point(|(range, _)| range.start < edge);
        if state.empty_attribute_offsets.binary_search(&edge).is_ok()
            || sources
                .get(..next)
                .and_then(<[_]>::last)
                .is_some_and(|(range, _)| range.end == edge)
        {
            return false;
        }
    } else {
        // With attributes first, inspect the end of the actual value.
        // An empty value leaves the preceding character at the boundary.
        while let Some((before, value, part)) = attribute_before(state, edge) {
            if !value.is_empty() {
                if state.last_autolink_end == Some(edge) {
                    return !before
                        .strip_suffix(char::from(marker))
                        .is_some_and(|s| s.ends_with('\\'));
                }
                if ends_in_italic(state, value, part) {
                    return true;
                }
                return check_constrained_opening_boundary(
                    value.len(),
                    value.as_bytes(),
                    None,
                    marker,
                );
            }
            edge = before.len();
        }
    }

    if state.last_autolink_end == Some(edge)
        && state
            .inline_ctx
            .substitutions
            .precedes(Substitution::Macros, Substitution::Quotes)
    {
        return true;
    }

    // Double underscores are processed before single underscores. Both
    // precede highlighting, but neither precedes bold or monospace.
    if let Some((end, form)) = state.last_italic
        && end == edge
        && (marker == b'#' || marker == b'_' && form == FormattingForm::Unconstrained)
    {
        return true;
    }

    // The closing underscore of an expanded italic span is punctuation
    // here, even though a literal underscore belongs to the preceding word.
    check_constrained_opening_boundary(
        edge,
        state.input.as_bytes(),
        state.outer_constrained_delimiter,
        marker,
    ) || edge > 0
        && state.input.as_bytes().get(edge - 1) == Some(&b'_')
        && formatted_at(state, edge - 1)
}
