//! Inline syntax recognition and substitution-order checks.

#[cfg(test)]
mod tests;

use crate::{
    FormatKind, InlineNode, Substitution,
    grammar::{
        ParserState,
        inline_boundaries::check_constrained_opening_boundary,
        inline_preprocessor::passthrough_marker,
        state::{InlineRules, InlineUrlBoundary},
    },
};

/// RFC 5321 max local-part length. An email address must have `@` within this
/// many bytes of the start of the local part.
const EMAIL_LOCAL_PART_MAX: usize = 64;

pub(super) fn catalog_macro_allowed(state: &ParserState<'_>, start: usize) -> bool {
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
                    b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'%' | b'+' | b'-')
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
fn first_macro(window: &[u8]) -> Option<usize> {
    memchr::memchr_iter(b':', window).find_map(|colon| {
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

fn macro_prefix(text: &str) -> bool {
    let bytes = text.as_bytes();
    first_macro(bytes.get(.."indexterm2:".len()).unwrap_or(bytes)) == Some(0)
}

pub(super) fn autolink_start(state: &ParserState<'_>, start: usize) -> bool {
    let text = &state.input[start..];
    match text.as_bytes().first() {
        Some(b'<') => true,
        Some(b'h') if text.starts_with("http://") || text.starts_with("https://") => true,
        Some(b'f') if text.starts_with("ftp://") => true,
        Some(b'i') if text.starts_with("irc://") => true,
        Some(b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'.' | b'_' | b'%' | b'+' | b'-' | b'"') => {
            has_at_sign_ahead(state, start)
        }
        _ => false,
    }
}

pub(super) fn formatting_link_prefix(text: &str) -> bool {
    match text.as_bytes().first() {
        Some(b'h') => text.starts_with("http://") || text.starts_with("https://"),
        Some(b'f') => text.starts_with("ftp://"),
        Some(b'i') => text.starts_with("irc://"),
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
    if !rest.starts_with(pair) || before.ends_with('\\') || resolved_formatting(state, start, 2) {
        return None;
    }
    let body = start + pair.len();
    let mut cursor = body;
    loop {
        let close = cursor + state.input.get(cursor..)?.find(pair)?;
        // A nested pair must skip the same resolved markers as the grammar.
        if let Some(range) = state
            .resolved_references_in(close..close + pair.len())
            .find(|range| range.formatted)
        {
            cursor = range.end;
        } else {
            return (close > body).then_some(close + pair.len());
        }
    }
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
    let range_index = state
        .attribute_value_ranges
        .partition_point(|range| range.end <= position);
    state
        .attribute_value_ranges
        .get(range_index)
        .is_some_and(|range| range.contains(&position))
}

pub(super) fn resolved_formatting(state: &ParserState<'_>, start: usize, len: usize) -> bool {
    state
        .resolved_references_in(start..start + len)
        .any(|range| range.formatted)
}

pub(super) fn structural_token_allowed(
    state: &ParserState<'_>,
    substitution: Substitution,
    start: usize,
    len: usize,
) -> bool {
    if state
        .resolved_references_in(start..start + len)
        .next()
        .is_some()
    {
        return false;
    }
    !state
        .inline_ctx
        .substitutions
        .precedes(substitution, Substitution::Attributes)
        || (!(start..start + len).any(|position| byte_came_from_attribute(state, position))
            // Removing an attribute can join separate characters into a marker
            // that did not exist when the earlier substitution ran.
            && !state.empty_attribute_offsets.iter()
                .any(|offset| start < *offset && *offset < start + len))
}

pub(super) fn macro_token_allowed(state: &ParserState<'_>, start: usize, len: usize) -> bool {
    structural_token_allowed(state, Substitution::Macros, start, len)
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
        Some(InlineUrlBoundary::Text(end, previous)) if end == prefix.len() => previous,
        _ => prefix.chars().next_back(),
    };
    previous.is_none_or(|previous| {
        match previous {
            '"' | '\'' => !bare || escaped,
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

pub(super) fn record_url_boundary(
    state: &mut ParserState<'_>,
    node: &InlineNode<'_>,
    end: usize,
    substitution: Substitution,
) {
    // Only completed inline nodes establish this boundary. Lookahead does not
    // call this helper, and each nested inline parse starts with no prior node.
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
    state.last_url_boundary = if formatted {
        Some(InlineUrlBoundary::Formatted(end))
    } else if matches!(node, InlineNode::Passthrough(_)) {
        Some(InlineUrlBoundary::Protected(end))
    } else if substitution == Substitution::Attributes {
        let text = if let InlineNode::Plain(text) = node {
            Some(text.content.clone())
        } else if let InlineNode::Raw(text) = node {
            Some(text.content.clone())
        } else {
            None
        };
        text.map(|text| InlineUrlBoundary::Text(end, text.chars().next_back()))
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

pub(super) fn code_followed_by_attribute(state: &ParserState<'_>, position: usize) -> bool {
    state
        .inline_ctx
        .substitutions
        .precedes(Substitution::Quotes, Substitution::Attributes)
        && state
            .late_attribute_sources
            .iter()
            .any(|(range, _)| range.start == position)
}

pub(super) fn check_quote_opening_boundary(
    state: &ParserState<'_>,
    position: usize,
    marker: u8,
) -> bool {
    // The closing underscore of an expanded italic span is punctuation
    // here, even though a literal underscore belongs to the preceding word.
    check_constrained_opening_boundary(
        position,
        state.input.as_bytes(),
        state.outer_constrained_delimiter,
        marker,
    ) || position > 0
        && state.input.as_bytes().get(position - 1) == Some(&b'_')
        && resolved_formatting(state, position - 1, 1)
}

pub(super) fn check_code_opening_boundary(state: &ParserState<'_>, position: usize) -> bool {
    // A reference ended in `}` when quotes ran. Its later value must not turn
    // a literal closing backtick into a new opening delimiter.
    if state
        .inline_ctx
        .substitutions
        .precedes(Substitution::Quotes, Substitution::Attributes)
        && state
            .late_attribute_sources
            .iter()
            .any(|(range, _)| range.end == position)
    {
        return false;
    }
    check_quote_opening_boundary(state, position, b'`')
}
