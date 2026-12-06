//! Inline syntax recognition and substitution-order checks.

#[cfg(test)]
mod tests;

use crate::{
    InlineMacro, InlineNode, Substitution,
    grammar::{
        ParserState,
        inline_boundaries::check_constrained_opening_boundary,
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
        Some(b'*' | b'_' | b'#' | b'`' | b'^' | b'~') => state
            .inline_ctx
            .substitutions
            .enabled(&Substitution::Quotes),
        Some(b'{') => state
            .inline_ctx
            .substitutions
            .enabled(&Substitution::Attributes),
        _ => true,
    }
}

/// Scan ordinary ASCII without entering the grammar at every character.
/// Candidates still go through the grammar's substitution and boundary checks.
pub(super) fn plain_text_end(state: &ParserState<'_>, start: usize) -> usize {
    let bytes = state.input.as_bytes();
    // Every iteration consumes a byte, so the loop is bounded by the input.
    let mut scan = bytes.iter().enumerate().skip(start);
    while let Some((end, &byte)) = scan.next() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' => {
                if has_at_sign_ahead(state, end) || macro_prefix(&state.input[end..]) {
                    return end;
                }
            }
            b' ' if bytes.get(end + 1) == Some(&b'+') => return end,
            b' ' | b'\t' | b',' | b';' | b'.' | b'?' | b'!' | b':' | b'/' | b'>' | b')' | b']'
            | b'}' | b'|' | b'@' | b'&' | b'=' | b'{' | b'-' => {}
            0xef => {
                let Some(next) = plain_placeholder_end(state, end) else {
                    return end;
                };
                // Skip the rest of the accepted placeholder, ending before `next`.
                if let Some(rest) = next.checked_sub(end + 2) {
                    scan.nth(rest);
                }
            }
            _ => return end,
        }
    }
    bytes.len().max(start)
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
    const MARKER: &str = "���";
    let tail = state.input.get(start..)?.strip_prefix(MARKER)?;
    let digits = tail.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 || !tail.get(digits..)?.starts_with(MARKER) {
        return None;
    }
    if let Some(pass) = tail
        .get(..digits)?
        .parse::<usize>()
        .ok()
        .and_then(|index| state.attribute_passthroughs.get(index))
        && !pass.attribute_fragments.is_empty()
    {
        return None;
    }
    Some(start + MARKER.len() * 2 + digits)
}

fn macro_prefix(text: &str) -> bool {
    match text.as_bytes().first() {
        Some(b'a') => text.starts_with("anchor:") || text.starts_with("asciimath:"),
        Some(b'b') => text.starts_with("btn:"),
        Some(b'f') => text.starts_with("footnote:") || text.starts_with("ftp://"),
        Some(b'h') => text.starts_with("http://") || text.starts_with("https://"),
        Some(b'i') => {
            text.starts_with("image:")
                || text.starts_with("icon:")
                || text.starts_with("indexterm:")
                || text.starts_with("indexterm2:")
                || text.starts_with("irc://")
        }
        Some(b'k') => text.starts_with("kbd:"),
        Some(b'l') => text.starts_with("link:") || text.starts_with("latexmath:"),
        Some(b'm') => text.starts_with("menu:") || text.starts_with("mailto:"),
        Some(b'p') => text.starts_with("pass:"),
        Some(b's') => text.starts_with("stem:"),
        Some(b'x') => text.starts_with("xref:"),
        _ => false,
    }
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

/// The byte length of an inline `image:` or `icon:` target at the start of `text`.
///
/// The target follows Asciidoctor's `InlineImageMacroRx` target,
/// `[^:\s\[](?:[^\n\[]*[^\s\[])?`, and must be followed by the attribute
/// list's `[`. A target can run to the end of its line, so this scans natively
/// instead of matching each character in the grammar.
pub(super) fn media_target_len(text: &str) -> Option<usize> {
    let is_blank = |c: char| matches!(c, ' ' | '\t' | '\u{0B}' | '\u{0C}');
    let len = text.find(['[', '\n', '\r'])?;
    let target = text.get(..len)?;
    (text.get(len..)?.starts_with('[')
        && target.starts_with(|c: char| c != ':' && !is_blank(c))
        && target.ends_with(|c: char| !is_blank(c)))
    .then_some(len)
}

/// Check whether `@` appears within [`EMAIL_LOCAL_PART_MAX`] bytes from `pos`.
pub(super) fn has_at_sign_ahead(state: &ParserState, pos: usize) -> bool {
    use crate::grammar::state::AtLookahead;

    if let Some(cache) = state.next_at_sign_cache.get() {
        match cache.first_at {
            Some(at) if at >= pos => return at < pos + EMAIL_LOCAL_PART_MAX,
            None if pos + EMAIL_LOCAL_PART_MAX <= cache.scanned_up_to => return false,
            // Cached `@` is behind us, or the cached range doesn't cover the
            // full lookahead window; fall through and rescan.
            Some(_) | None => {}
        }
    }

    let input = state.input.as_bytes();
    let start = pos.min(input.len());
    let scan_end = (pos + 1024).min(input.len());
    let window = input.get(start..scan_end).unwrap_or(&[]);
    let first_at = window
        .iter()
        .position(|&b| b == b'@')
        .map(|off| start + off);
    state.next_at_sign_cache.set(Some(AtLookahead {
        scanned_up_to: scan_end,
        first_at,
    }));
    first_at.is_some_and(|at| at < pos + EMAIL_LOCAL_PART_MAX)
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

pub(super) fn structural_token_allowed(
    state: &ParserState<'_>,
    substitution: &Substitution,
    start: usize,
    len: usize,
) -> bool {
    let index = state
        .resolved_reference_ranges
        .partition_point(|range| range.end <= start);
    if state
        .resolved_reference_ranges
        .get(index)
        .is_some_and(|range| range.start < start + len)
    {
        return false;
    }
    !state
        .inline_ctx
        .substitutions
        .precedes(substitution, &Substitution::Attributes)
        || (!(start..start + len).any(|position| byte_came_from_attribute(state, position))
            // Removing an attribute can join separate characters into a marker
            // that did not exist when the earlier substitution ran.
            && !state.empty_attribute_offsets.iter()
                .any(|offset| start < *offset && *offset < start + len))
}

pub(super) fn macro_token_allowed(state: &ParserState<'_>, start: usize, len: usize) -> bool {
    structural_token_allowed(state, &Substitution::Macros, start, len)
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
        .precedes(&Substitution::Macros, &Substitution::Attributes)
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
    substitution: &Substitution,
) {
    // Only completed inline nodes establish this boundary. Lookahead does not
    // call this helper, and each nested inline parse starts with no prior node.
    let formatted = matches!(
        node,
        InlineNode::BoldText(_)
            | InlineNode::ItalicText(_)
            | InlineNode::MonospaceText(_)
            | InlineNode::HighlightText(_)
            | InlineNode::SubscriptText(_)
            | InlineNode::SuperscriptText(_)
    ) && state
        .inline_ctx
        .substitutions
        .precedes(substitution, &Substitution::Macros);
    state.last_url_boundary = if formatted {
        Some(InlineUrlBoundary::Formatted(end))
    } else if matches!(node, InlineNode::Macro(InlineMacro::Passthrough(_))) {
        Some(InlineUrlBoundary::Protected(end))
    } else if *substitution == Substitution::Attributes {
        let text = if let InlineNode::PlainText(text) = node {
            Some(text.content)
        } else if let InlineNode::RawText(text) = node {
            Some(text.content)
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
            .precedes(&Substitution::Macros, &Substitution::Attributes)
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
        .precedes(&Substitution::Quotes, &Substitution::Attributes)
        && state
            .late_attribute_sources
            .iter()
            .any(|(range, _)| range.start == position)
}

pub(super) fn check_code_opening_boundary(state: &ParserState<'_>, position: usize) -> bool {
    // A reference ended in `}` when quotes ran. Its later value must not turn
    // a literal closing backtick into a new opening delimiter.
    if state
        .inline_ctx
        .substitutions
        .precedes(&Substitution::Quotes, &Substitution::Attributes)
        && state
            .late_attribute_sources
            .iter()
            .any(|(range, _)| range.end == position)
    {
        return false;
    }
    check_constrained_opening_boundary(
        position,
        state.input.as_bytes(),
        state.outer_constrained_delimiter,
        b'`',
    )
}
