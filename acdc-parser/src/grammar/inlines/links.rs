//! Link attributes and cross-reference labels.

use crate::{
    CompatibilityMode, Content, InlineMetadata, InlineNode, Source, Substitution,
    document_attribute::is_name_word_char,
    grammar::{
        ParserState,
        attributes::{AttributeQuote, ScannedAttribute},
        helpers::{BlockParsingMetadata, restore_url_path, strip_url_backslash_escapes},
        inline_parser,
        inline_preprocessor::{self, InlinePreprocessorParserState, ProcessedKind, SourceMap},
        inline_processing::plain_escaped_label,
        inlines::{
            attributes::insert_named_metadata,
            index_terms::IndexTermSegment,
            recognition::{
                attribute_before, attribute_in_token, attribute_value_end,
                byte_came_from_attribute, ends_in_italic, label_close, macro_token_allowed,
                quote_followed_by_attribute, removed_attribute, resolved_formatting,
                structural_token_allowed,
            },
            text::{
                RestoredRange, parse_bracket_label, registration_source, restored_label_offset,
            },
            typography::has_replacement,
        },
        passthrough_processing::{
            plain_attribute_target, plain_quote_text, restore_placeholders, target_edges,
        },
        replace_passthrough_placeholders,
        state::{InlineRules, InlineUrlBoundary, ParserScope, ResolvedKind},
    },
    model::{
        AttributeInlineFragment, AttributeProfile, MacroAttributes, substitution::SubstitutionPlan,
    },
};
use std::{borrow::Cow, ops::Range};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TargetKind {
    Plain,
    Labeled,
    Media,
    Xref,
    Id,
}

// An explicit path accepts punctuation and autolinks as text, but
// formatted nodes in an attribute still end the target.
pub(super) fn link_target_len(state: &ParserState<'_>, text: &str, kind: TargetKind) -> usize {
    let labeled = kind == TargetKind::Labeled;
    let replay = state
        .attribute_replay
        .as_ref()
        .filter(|_| state.inline_ctx.rules.contains(InlineRules::ATTRIBUTE_TEXT));
    let passes = replay.map_or(&*state.attribute_passthroughs, |entry| {
        entry.passthroughs.as_slice()
    });
    if passes.is_empty()
        || kind != TargetKind::Id
            && state
                .inline_ctx
                .substitutions
                .precedes(Substitution::Macros, Substitution::Attributes)
    {
        return text.len();
    }
    for (range, index) in inline_preprocessor::passthrough_markers(text) {
        #[cfg(test)]
        super::tests::TARGET_MARKERS.with(|n| n.set(n.get() + 1));
        let Some(pass) = passes.get(index) else {
            continue;
        };
        let Some(value) = pass.text.as_deref() else {
            continue;
        };
        let parts = &pass.attribute_fragments;
        // A literal passthrough can protect a space in a filename.
        if replay.is_none() && parts.is_empty() {
            continue;
        }
        if kind == TargetKind::Media {
            // A second label cannot turn a rejected first label into part of a filename.
            let path = value.split_once('[').map_or(value, |(path, _)| path);
            if range.start == 0
                && (value.starts_with('[') || value.starts_with(char::is_whitespace))
                || path.ends_with(char::is_whitespace)
                    && (range.end == text.len() || path.len() < value.len())
            {
                return range.start;
            }
        }
        if !unformatted_target(state, value, parts, kind)
            || kind == TargetKind::Xref && range.start == 0 && !xref_filename(value, range.start)
        {
            return range.start;
        }
        if kind == TargetKind::Media
            || matches!(kind, TargetKind::Id | TargetKind::Xref)
                && value.contains([' ', '\t'])
                && xref_filename(value, range.start)
        {
            continue;
        }
        if value.bytes().any(|byte| byte.is_ascii_whitespace())
            || replay.is_some()
                && !parts.is_empty()
                && (value.contains('[') || !labeled && !plain_id_part(value))
        {
            return range.start;
        }
    }
    text.len()
}

// A protected reference occupies one marker in the prepared input. A space
// or a label inside its value ends the escaped URL before the authored suffix.
pub(super) fn escaped_url_value_end(state: &ParserState<'_>, path: &str) -> Option<usize> {
    inline_preprocessor::passthrough_markers(path).find_map(|(range, index)| {
        let pass = state.attribute_passthroughs.get(index)?;
        let text = pass.text.as_deref()?;
        if pass.attribute_fragments.is_empty() || !text.contains(['[', ' ', '\t', '\n']) {
            return None;
        }
        // Brackets used by a formatted span are part of the target.
        if range.end < path.len()
            && inline_preprocessor::formatted_target_bracket(state, text, &pass.attribute_fragments)
        {
            return Some(path.len());
        }
        // Parse a space and any text after it with the following word so
        // a closing span can prevent a false email link. Keep a directly
        // adjacent label in the escape to preserve its angle brackets.
        if range.start != 0
            && range.end < path.len()
            && text.starts_with(char::is_whitespace)
            && state
                .inline_ctx
                .substitutions
                .precedes(Substitution::Attributes, Substitution::Macros)
        {
            return Some(range.start);
        }
        Some(range.end)
    })
}

// An escape suppresses the image pass. Later macros and quotes still
// see the expanded path, including any text before their own brackets.
pub(super) fn escaped_media_resume(
    state: &ParserState<'_>,
    start: usize,
    open: usize,
) -> Option<usize> {
    let (_, path) = state.input[start..open].split_once(':')?;
    let at = open - path.len();
    (expanded_target(state, at, open) && !plain_escaped_label(path)).then_some(at)
}

// Lookahead runs before the reference has emitted its final inline node.
// A formatted span can end immediately before a labeled URL.
pub(super) fn url_after_formatted_reference(state: &ParserState<'_>, position: usize) -> bool {
    state
        .inline_ctx
        .substitutions
        .precedes(Substitution::Attributes, Substitution::Macros)
        && attribute_before(state, position).is_some_and(|(_, value, part)| {
            !part.range.is_empty()
                && part.range.end == value.len()
                && target_edges(&part.profile, Some(state), Some(&value[part.range.clone()]))
                    .is_some_and(|(_, _, suffix)| suffix == 0)
        })
}

fn cached_target_marker(state: &ParserState<'_>, start: usize, end: usize) -> Option<usize> {
    let (from, marker) = state.labels.target_profile.get()?;
    (from <= start && start <= marker && marker < end).then_some(marker)
}

// An empty declaration before a formatted path contributes no filename
// bytes. Before attribute expansion the reference is still visible.
fn escaped_target_start(state: &ParserState<'_>, mut start: usize, end: usize) -> usize {
    if state
        .inline_ctx
        .substitutions
        .precedes(Substitution::Attributes, Substitution::Macros)
    {
        while let Some((digits, width)) =
            inline_preprocessor::passthrough_marker(&state.input[start..end])
            && let Some(pass) = digits
                .parse::<usize>()
                .ok()
                .and_then(|i| state.attribute_passthroughs.get(i))
            && !pass.attribute_fragments.is_empty()
            && pass.text.as_deref() == Some("")
        {
            start += width;
        }
    }
    start
}

// Every suffix starts before the same opening bracket. An invalid
// reference also rules out all later starts through that reference.
pub(super) fn valid_media_target(state: &ParserState<'_>, start: usize, open: usize) -> bool {
    let cache = &state.labels.media_target;
    if let Some((from, marker)) = cache.get()
        && (from..=marker).contains(&start)
    {
        if marker != open {
            return false;
        }
        // Only the first reference can have gained a new constraint.
        // Include one following character so an internal space stays internal.
        let input = &state.input[start..open];
        return inline_preprocessor::passthrough_marker(input).is_none_or(|(_, len)| {
            let end = len + input[len..].chars().next().map_or(0, char::len_utf8);
            link_target_len(state, &input[..end], TargetKind::Media) == end
        });
    }
    let raw = &state.input[start..open];
    let len = link_target_len(state, raw, TargetKind::Media);
    cache.set(Some((start, start + len)));
    len == raw.len()
}

pub(super) fn escaped_attribute_target(
    state: &ParserState<'_>,
    start: usize,
    end: usize,
    kind: TargetKind,
) -> bool {
    let start = escaped_target_start(state, start, end);
    let target = &state.input[start..end];
    if target.is_empty()
        || target.starts_with([':', ' '])
        || kind == TargetKind::Labeled && target.contains(' ')
    {
        return false;
    }
    // Reject an invalid first reference immediately. Then check the last
    // one before walking the rest of a path shared by several prefixes.
    let offset = cached_target_marker(state, start, end).unwrap_or(start) - start;
    let first = inline_preprocessor::passthrough_marker(target).map_or(0, |(_, width)| width);
    let offset = offset.max(first);
    let rest = inline_preprocessor::passthrough_markers(&target[offset..])
        .rev()
        .map(|(range, index)| (offset + range.start..offset + range.end, index));
    let mut found = false;
    for (range, index) in inline_preprocessor::passthrough_markers(&target[..first]).chain(rest) {
        #[cfg(test)]
        super::tests::TARGET_MARKERS.with(|n| n.set(n.get() + 1));
        let Some(pass) = state
            .attribute_passthroughs
            .get(index)
            .filter(|pass| !pass.attribute_fragments.is_empty())
        else {
            continue;
        };
        let Some(value) = pass.text.as_deref() else {
            continue;
        };
        if kind == TargetKind::Media
            && state
                .inline_ctx
                .substitutions
                .precedes(Substitution::Macros, Substitution::Attributes)
        {
            // At the macro step the unexpanded reference is one filename component.
            return true;
        }
        // Brackets used by a formatted span are part of the target.
        // A media path can start with the span. An xref needs a plain
        // first character and a named link cannot span its attributes.
        let path = match value.split_once('[') {
            Some((path, _))
                if inline_preprocessor::formatted_target_bracket(
                    state,
                    value,
                    &pass.attribute_fragments,
                ) =>
            {
                match kind {
                    TargetKind::Media => value,
                    TargetKind::Xref => path,
                    TargetKind::Plain | TargetKind::Labeled | TargetKind::Id => return false,
                }
            }
            Some((path, label))
                if range.end == target.len()
                    && (kind != TargetKind::Plain || label.contains(']')) =>
            {
                path
            }
            Some(_) => return false,
            None if kind == TargetKind::Plain && range.start == 0 => {
                // A bare URL needs some plain text before a formatted span.
                if let Some(first) = pass.attribute_fragments.first()
                    && first.range.start == 0
                    && target_edges(
                        &first.profile,
                        Some(state),
                        Some(&value[first.range.clone()]),
                    )
                    .is_some_and(|(_, prefix, _)| prefix == 0)
                {
                    return false;
                }
                value
            }
            None => value,
        };
        if range.start == 0
            && (path.is_empty() && !(kind == TargetKind::Labeled && value.starts_with('['))
                || path.starts_with(':')
                || path.starts_with(char::is_whitespace)
                || kind == TargetKind::Xref
                    && (!xref_filename(path, 0)
                        || !escaped_xref_start(state, value, &pass.attribute_fragments)))
            || kind == TargetKind::Labeled && path.contains(char::is_whitespace)
            || range.end == target.len() && path.ends_with(char::is_whitespace)
        {
            return false;
        }
        found = true;
    }
    found
}

// Only the first character has to be plain to escape an xref. A later
// formatted span can belong to the path or its embedded label.
fn escaped_xref_start(
    state: &ParserState<'_>,
    value: &str,
    parts: &[AttributeInlineFragment],
) -> bool {
    let Some(part) = parts.first().filter(|part| part.range.start == 0) else {
        return true;
    };
    let text = &value[part.range.clone()];
    let Some((stages, prefix, _)) = target_edges(
        &part.profile,
        Some(state),
        text.contains('[').then_some(text),
    ) else {
        return true;
    };
    if prefix != usize::MAX {
        return prefix > 0;
    }
    (!stages.contains(&Substitution::Quotes)
        || !text.starts_with(['_', '#'])
        || plain_quote_text(text, state))
        && (!stages.contains(&Substitution::Macros)
            || plain_macro_target(state, text, stages, TargetKind::Xref))
}

// An xref may contain a filename with spaces. Check its first character
// as for a literal target and leave formatted spans outside the filename.
fn xref_filename(value: &str, start: usize) -> bool {
    !value.contains(['[', '\r', '\n'])
        && (start != 0
            || value.starts_with(|c: char| {
                !c.is_ascii() || c.is_ascii_alphanumeric() || "_-./\\:#{}".contains(c)
            }))
}

fn unformatted_target(
    state: &ParserState<'_>,
    value: &str,
    parts: &[AttributeInlineFragment],
    kind: TargetKind,
) -> bool {
    parts.iter().all(|part| {
        let AttributeProfile::Inline {
            substitutions,
            source,
        } = &part.profile
        else {
            return true;
        };
        let text = &value[part.range.clone()];
        if let Some(source) = source {
            return plain_attribute_target(
                state,
                text,
                source,
                substitutions,
                kind == TargetKind::Id,
            );
        }
        (!substitutions.contains(&Substitution::Quotes) || plain_quote_text(text, state))
            && (kind != TargetKind::Id || !has_replacement(text, substitutions))
            && (!substitutions.contains(&Substitution::Macros)
                || plain_macro_target(state, text, substitutions, kind))
    })
}

// Check the fragment's own macro stage. A bare URL or address can
// supply a destination, but a shorthand ID cannot contain a link.
fn plain_macro_target(
    state: &ParserState<'_>,
    text: &str,
    substitutions: &[Substitution],
    kind: TargetKind,
) -> bool {
    if !text.contains(['[', '<', '(', '"', '@', ':']) {
        return true;
    }
    let mut child = ParserState::isolated_inline(
        text,
        state.arena,
        state.options.clone(),
        state.document_attributes.clone(),
        Substitution::Macros,
    );
    let plan = SubstitutionPlan::from_substitutions(substitutions);
    child
        .inline_ctx
        .rules
        .set(InlineRules::AUTOLINKS, kind == TargetKind::Id);
    child.inline_ctx.rules.set(
        InlineRules::LITERAL_ANGLES,
        state.options.compatibility_mode == CompatibilityMode::Asciidoctor
            && !plan.precedes(Substitution::SpecialChars, Substitution::Macros),
    );
    inline_parser::plain_macro_target(text, &mut child).is_ok()
}

fn plain_id_part(value: &str) -> bool {
    value.split('_').all(|part| {
        !part.is_empty()
            && part
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '-' | '.' | ':'))
    })
}

// An explicit xref can name a URI. The shorthand needs a valid ID
// or reference text and the escaped angle delimiters for a formatted ID.
pub(super) fn shorthand_target(state: &ParserState<'_>, target: &str, start: usize) -> bool {
    if !plain_target(state, target) {
        return false;
    }
    let marker = target.starts_with('\u{fffd}');
    if !state.inline_ctx.rules.contains(InlineRules::ATTRIBUTE_TEXT)
        && !state
            .inline_ctx
            .substitutions
            .precedes(Substitution::SpecialChars, Substitution::Macros)
        && (target.contains('\u{fffd}') || resolved_formatting(state, start, target.len()))
    {
        return false;
    }
    let id = if marker {
        bracket_target(state, target)
    } else {
        Cow::Borrowed(target)
    };
    id.starts_with(|c: char| c.is_alphanumeric() || matches!(c, '_' | '#' | '/' | '.' | ':' | '{'))
}

pub(super) fn plain_target(state: &ParserState<'_>, text: &str) -> bool {
    if state
        .inline_ctx
        .substitutions
        .precedes(Substitution::Macros, Substitution::Attributes)
        && text.contains('\u{fffd}')
        && !state.attribute_passthroughs.is_empty()
    {
        return false;
    }
    link_target_len(state, text, TargetKind::Id) == text.len()
}

// A bare URL stops at an unmatched closing parenthesis, but a labeled
// target can continue. Its first reference can come after that boundary.
pub(super) fn expanded_escaped_url(state: &ParserState<'_>, start: usize, end: usize) -> bool {
    if expanded_target(state, start, end) {
        return true;
    }
    let rest = &state.input[end..];
    rest.starts_with(')')
        && rest
            .find(['[', ']', '\\', ' ', '\t', '\n'])
            .is_some_and(|stop| {
                rest.as_bytes().get(stop) == Some(&b'[') && expanded_target(state, end, end + stop)
            })
}

// A target assembled from several attributes can have invalid host
// syntax. Let the text rule consume it if URL construction would fail.
pub(super) fn valid_expanded_url(
    state: &ParserState<'_>,
    target: &str,
    start: usize,
    end: usize,
) -> bool {
    #[cfg(test)]
    super::tests::URL_TARGET_BYTES.with(|n| n.set(n.get() + target.len()));
    // A later expansion can also remove the host. It leaves only an
    // offset, so the final URL still needs validation.
    let expanded = expanded_target(state, start, end) || removed_attribute(state, start, end + 1);
    !expanded || Source::from_str_borrowed(target).is_ok()
}

pub(super) fn expanded_target(state: &ParserState<'_>, start: usize, end: usize) -> bool {
    let ranges = &state.attribute_value_ranges;
    let index = ranges.partition_point(|range| range.start < end);
    state.inline_ctx.rules.contains(InlineRules::ATTRIBUTE_TEXT)
        || state
            .inline_ctx
            .substitutions
            .precedes(Substitution::Attributes, Substitution::Macros)
            && removed_attribute(state, start, end + 1)
        || !state.attribute_passthroughs.is_empty()
            && (cached_target_marker(state, start, end).is_some()
                || state.input[start..end].contains('\u{fffd}'))
        || ranges
            .get(..index)
            .and_then(<[_]>::last)
            .is_some_and(|range| range.end > start)
}

// A complete explicit recipient can use an intranet domain. Spaces
// belong only in the quoted local part of an address.
pub(super) fn mailto_placeholder(state: &ParserState<'_>, marker: &str) -> bool {
    if state
        .inline_ctx
        .substitutions
        .precedes(Substitution::Macros, Substitution::Attributes)
    {
        return true;
    }
    let Some(pass) = inline_preprocessor::passthrough_markers(marker)
        .next()
        .and_then(|(_, index)| state.attribute_passthroughs.get(index))
        .filter(|pass| !pass.attribute_fragments.is_empty())
    else {
        return true;
    };
    let Some(value) = pass.text.as_deref() else {
        return true;
    };
    let unquoted = value
        .strip_prefix('"')
        .and_then(|rest| rest.split_once("\"@"))
        .map_or(value, |(_, domain)| domain);
    !unquoted.contains(char::is_whitespace)
        && unformatted_target(state, value, &pass.attribute_fragments, TargetKind::Labeled)
}

// Dots supplied after replacements are literal punctuation at the macro step.
pub(super) fn replaced_ellipsis(state: &ParserState<'_>, start: usize, text: &str) -> bool {
    state
        .inline_ctx
        .substitutions
        .precedes(Substitution::Replacements, Substitution::Macros)
        && text
            .match_indices("...")
            .any(|(i, _)| structural_token_allowed(state, Substitution::Replacements, start + i, 3))
}

// Only an ampersand escaped exactly once can join words in a mailbox.
fn has_mail_separator(state: &ParserState<'_>, start: usize, end: usize) -> bool {
    let text = &state.input[start..end];
    replaced_ellipsis(state, start, text)
        || text.match_indices('&').any(|(index, _)| {
            let pos = start + index;
            if byte_came_from_attribute(state, pos) {
                state.inactive_link_delimiters.binary_search(&pos).is_ok()
            } else {
                !state
                    .inline_ctx
                    .substitutions
                    .precedes(Substitution::SpecialChars, Substitution::Macros)
            }
        })
}

// An automatic link can start after punctuation, including at the end of
// an escaped macro. Never drop a prefix from inside one formatted name.
pub(super) fn automatic_email_end(
    state: &ParserState<'_>,
    start: usize,
    end: usize,
    following_macro: Option<usize>,
) -> Option<usize> {
    let end = if let Some(position) = following_macro {
        let address = state.input[start..position].trim_end_matches(['.', '-']);
        // The only dot in team@local.image:logo[Hi] separates the
        // macro from the name. The remaining name has no domain suffix.
        if !address.rsplit_once('@')?.1.contains('.') {
            return None;
        }
        start + address.len()
    } else {
        end
    };
    let end = recipient_end(state, start, end)?;
    let plan = state.inline_ctx.substitutions;
    // An underscore prevents a domain boundary unless quotes have run.
    // Leave the opening marker available to the following quote pass.
    if state.input[end..].starts_with('_')
        && !plan.precedes(Substitution::Quotes, Substitution::Macros)
        && !(plan.precedes(Substitution::Macros, Substitution::Attributes)
            && (byte_came_from_attribute(state, end)
                || state.empty_attribute_offsets.binary_search(&end).is_ok()))
    {
        return None;
    }
    Some(end)
}

fn recipient_end(state: &ParserState<'_>, start: usize, end: usize) -> Option<usize> {
    let address = &state.input[start..end];
    let expanded = expanded_target(state, start, end);
    // When macros run first, the reference still ends in '}'. The
    // punctuation after it separates the reference from the recipient.
    let separate = !expanded
        && (start == 0
            || state.input[..start].ends_with(char::is_whitespace)
            || matches!(state.last_url_boundary, Some(InlineUrlBoundary::Text(pos, Some(previous)))
                if pos == start && is_name_word_char(previous)
                    && !state.inline_ctx.substitutions.precedes(Substitution::Macros, Substitution::Attributes)));
    let name = address.trim_start_matches(['+', '%', '-', '.']);
    if !separate
        && name.len() < address.len()
        && (state.last_autolink_end == Some(start)
            || attribute_value_end(state, start).is_none_or(|stop| stop <= end - name.len()))
    {
        return None;
    }
    if !address.starts_with('"') && has_mail_separator(state, start, end) {
        return None;
    }

    // The domain scan can also take a separator and the next name, as in
    // a@docs.org-b@docs.org. Keep the last complete alphabetic suffix.
    let (_, domain) = address.rsplit_once('@')?;
    let domain_start = end - domain.len();
    // For overlapping addresses the automatic email pass looks for
    // a two- to five-letter suffix before the next @.
    let overlap = state.input[end..]
        .trim_start_matches(inline_preprocessor::local_part_char)
        .starts_with('@');
    let result = domain.rmatch_indices('.').find_map(|(dot, _)| {
        let suffix = domain[dot + 1..].split(['.', '-']).next()?;
        let stop = domain_start + dot + 1 + suffix.len();
        (suffix.len() >= 2
            && (!overlap || suffix.len() <= 5)
            && suffix.bytes().all(|b| b.is_ascii_alphabetic())
            && !(expanded
                && suffix.eq_ignore_ascii_case("xn")
                && state.input[stop..].starts_with("--")))
        .then_some(stop)
    });
    // Keep an expanded domain intact unless a new reference or the
    // next recipient accounts for the remaining text.
    result.filter(|&stop| {
        let ranges = &state.attribute_value_ranges;
        !expanded
            || stop == end
            || ranges
                .get(ranges.partition_point(|range| range.start < stop))
                .is_some_and(|range| range.start < end)
            || removed_attribute(state, stop, end)
            || overlap
    })
}

// Any suffix of the same target reaches the same label. Remember a
// failed search so repeated mailto: prefixes cannot rescan the line.
pub(super) fn late_mail_label(
    state: &ParserState<'_>,
    start: usize,
    open: usize,
    has_value: bool,
) -> bool {
    #[cfg(test)]
    super::tests::MAIL_PATH_BYTES.with(|n| n.set(n.get() + open - start));
    if has_value
        && state.input.as_bytes().get(open) == Some(&b'[')
        && macro_token_allowed(state, open, 1)
        && label_close(state, open + 1, Substitution::Macros).is_some()
    {
        return true;
    }
    state.labels.failed_mailto.set(Some((start, open)));
    false
}

// Automatic email links run after named links. In an escaped target the
// closing brace of a later reference can precede a separate address.
pub(super) fn mail_after_reference(
    state: &ParserState<'_>,
    start: usize,
    end: usize,
) -> Option<usize> {
    if !state
        .inline_ctx
        .substitutions
        .precedes(Substitution::Macros, Substitution::Attributes)
    {
        return None;
    }
    let sources = &state.late_attribute_sources;
    let next = sources.partition_point(|(range, _)| range.start < end);
    let (range, _) = sources.get(..next)?.last()?;
    (range.start >= start && state.input.get(range.end..end)?.contains('@')).then_some(range.end)
}

// Resume at the first possible recipient in an unfinished path. The
// email grammar decides whether punctuation such as / or ~ allows a link.
pub(super) fn path_mailbox(state: &ParserState<'_>, start: usize, end: usize) -> Option<usize> {
    let path = &state.input[start..end];
    let pos = path.match_indices('@').find_map(|(at, _)| {
        let before = &path[..at];
        let first = before
            .trim_end_matches(inline_preprocessor::local_part_char)
            .len();
        let name = before[first..].trim_start_matches(['.', '+', '%', '-']);
        (!name.is_empty()).then_some(start + at - name.len())
    })?;
    expanded_target(state, start, end).then_some(pos)
}

// A bare address cannot end inside a word. An underscore in a prepared
// value can also open an italic span, which is already separate text.
pub(super) fn continues_mailbox(state: &ParserState<'_>, end: usize) -> bool {
    let after = &state.input[end..];
    if !after.starts_with('\u{fffd}') {
        // The domain already consumed ASCII letters and digits, except
        // for the start of a complete macro.
        return after.starts_with(|c: char| c == '_' || !c.is_ascii() && c.is_alphanumeric());
    }
    let Some(pass) = inline_preprocessor::passthrough_marker(after)
        .and_then(|(digits, _)| {
            state
                .attribute_passthroughs
                .get(digits.parse::<usize>().ok()?)
        })
        .filter(|pass| !pass.attribute_fragments.is_empty())
    else {
        return false;
    };
    let text = pass.text.as_deref().unwrap_or_default();
    text.starts_with(|c: char| !c.is_ascii() && c.is_alphanumeric())
        || text.starts_with('_')
            && !pass.attribute_fragments.first().is_some_and(|part| {
                part.range.start == 0
                    && target_edges(&part.profile, Some(state), Some(&text[part.range.clone()]))
                        .is_some_and(|(_, prefix, _)| prefix == 0)
            })
}

// A file path or a local part outside the ASCII mailbox grammar must
// not create an email link to a suffix of the intended address.
pub(super) fn mailbox_boundary(
    state: &ParserState<'_>,
    start: usize,
    end: usize,
    bracketed: bool,
    continues: bool,
) -> bool {
    // A mailto macro whose brackets arrive too late cannot be retried
    // as a bare recipient inside its own target.
    if !bracketed
        && let Some(prefix) = state.input[..start].strip_suffix("mailto:")
        && macro_token_allowed(state, prefix.len(), "mailto:".len())
        && !(state
            .inline_ctx
            .substitutions
            .precedes(Substitution::Macros, Substitution::Attributes)
            && state.empty_attribute_offsets.binary_search(&start).is_ok())
    {
        return false;
    }
    // When macros run first, an italic closing underscore is still
    // adjacent to the domain. A nested parse must see that same edge.
    if !bracketed && end == state.input.len() && state.pending_quote == Some(b'_') {
        return false;
    }
    let blocked = &state.inactive_link_delimiters;
    // A separator before the opening angle is outside the recipient.
    let local_start = start + usize::from(bracketed);
    let first = blocked.partition_point(|offset| *offset < local_start);
    if blocked.get(first).is_some_and(|offset| *offset < end) {
        return false;
    }
    if bracketed {
        return true;
    }
    // Only earlier attribute substitutions can extend the local part.
    // In José.Silva, either side of the dot can be a reference.
    let attributes_first = state
        .inline_ctx
        .substitutions
        .precedes(Substitution::Attributes, Substitution::Macros);
    // At the macro step a later reference starts with '{', even if its
    // value is empty or starts with a word character.
    if continues
        && (attributes_first
            || state
                .late_attribute_sources
                .binary_search_by_key(&end, |(range, _)| range.start)
                .is_err())
    {
        return false;
    }
    let before = state.input[..start].trim_end_matches(['.', '-', '&', '+', '%']);
    // An inline passthrough shares the marker syntax with an attribute
    // but cannot supply the preceding part of a mailbox.
    let attribute = if attributes_first && !state.attribute_passthroughs.is_empty() {
        attribute_before(state, before.len())
    } else {
        None
    };
    let prefix_start = if attributes_first {
        before.trim_end_matches(is_name_word_char).len()
    } else {
        start
    };
    let expanded = attribute.is_some() || expanded_target(state, prefix_start, end);
    let separators = &state.input[before.len()..start];
    // A closing italic underscore before the separator is not part of a name.
    if !separators.is_empty()
        && state.last_autolink_end != Some(before.len())
        && state.last_italic.is_none_or(|(end, _)| end != before.len())
    {
        // A later reference still separates the two words at the macro stage.
        let follows_word = before.ends_with(is_name_word_char)
            && (attributes_first || !attribute_in_token(state, before.len() - 1, start + 1));
        let follows_name = attribute.is_some_and(|(_, value, part)| {
            value
                .trim_end_matches(['.', '-', '+', '%'])
                .ends_with(is_name_word_char)
                && !ends_in_italic(state, value, part)
        });
        if (follows_name || follows_word)
            && (expanded || !separators.starts_with('&'))
            && !has_mail_separator(state, before.len(), start)
        {
            return false;
        }
    }
    if !expanded {
        // A path separator can stand between an expanded target and a
        // literal address. At the macro step a later reference ends in '}'.
        return !state.input[..start].ends_with(['/', ':'])
            || !attributes_first && attribute_in_token(state, start - 1, start + 1);
    }
    let previous = match state.move_url_boundary(start, start) {
        InlineUrlBoundary::Formatted(_) | InlineUrlBoundary::UrlMacro(_) => return false,
        InlineUrlBoundary::Text(_, previous) => previous,
        InlineUrlBoundary::Protected(_) | InlineUrlBoundary::EncodedLessThan(_) => None,
    };
    let address = &state.input[start..end];
    !address.starts_with(['+', '%', '-', '.'])
        && !previous.is_some_and(|c| is_name_word_char(c) || matches!(c, ':' | '/' | '\\' | '>'))
        && !before
            .strip_suffix('\'')
            .is_some_and(|text| text.ends_with(is_name_word_char))
}

// At the quote stage a later reference still ends in '}', and
// an escaped special character ends in ';'. Both prevent the first
// underscore of a mailbox from starting constrained emphasis.
pub(super) fn constrained_mailbox_opening(state: &ParserState<'_>, start: usize) -> bool {
    let plan = state.inline_ctx.substitutions;
    if plan.precedes(Substitution::Quotes, Substitution::Attributes) {
        let sources = &state.late_attribute_sources;
        let first = sources.partition_point(|(range, _)| range.start < start);
        if state.empty_attribute_offsets.binary_search(&start).is_ok()
            || sources
                .split_at(first)
                .0
                .last()
                .is_some_and(|(span, _)| span.end == start)
        {
            return false;
        }
    }
    // An underscore that stayed literal in a prepared name is a
    // word character, even at the edge of its reference.
    if state.input[..start].ends_with('_')
        && state
            .resolved_references_in(start - 1..start)
            .any(|range| range.kind == ResolvedKind::QuoteMarker)
    {
        return false;
    }
    if state
        .literal_mailbox_underscores
        .binary_search(&start)
        .is_ok()
    {
        return false;
    }
    !plan.precedes(Substitution::SpecialChars, Substitution::Quotes)
        || !state.input[..start].ends_with(['<', '>', '&'])
        || byte_came_from_attribute(state, start - 1)
}

// In a list of addresses that start with underscores, avoid trying to
// parse the rest of the paragraph at each address without a closer.
pub(super) fn possible_italic_end(state: &ParserState<'_>, start: usize) -> bool {
    let limit = state.italic_limit.get_or_init(|| {
        state
            .input
            .rmatch_indices('_')
            .find_map(|(i, _)| {
                let before = &state.input[..i];
                let after = &state.input[i + 1..];
                (before.ends_with('_')
                    || (!after.starts_with(char::is_alphanumeric)
                        || quote_followed_by_attribute(state, i + 1))
                        && (!before.ends_with(char::is_whitespace)
                            || byte_came_from_attribute(state, i.saturating_sub(1))))
                .then_some(i)
            })
            .unwrap_or(0)
    });
    start < *limit
}

// A marker inside a URL can also invalidate it. For example, a value
// starting with # before @ can leave the restored URL without a host.
pub(super) fn checked_source<'a>(
    state: &ParserState<'a>,
    input: &str,
    source: Source<'a>,
) -> Result<Source<'a>, &'static str> {
    let passes = &state.attribute_passthroughs;
    if !passes.is_empty() && input.contains('\u{fffd}') {
        let expanded = restore_placeholders(input, passes);
        if state
            .inline_ctx
            .substitutions
            .precedes(Substitution::Attributes, Substitution::Macros)
            && inline_preprocessor::passthrough_markers(input).any(|(range, index)| {
                passes
                    .get(index)
                    .is_some_and(|pass| !pass.attribute_fragments.is_empty())
                    && (range.start == 0
                        && (expanded.starts_with(':') || expanded.starts_with(char::is_whitespace))
                        || range.end == input.len() && expanded.ends_with(char::is_whitespace))
            })
        {
            return Err("invalid expanded target boundary");
        }
        Source::from_str_borrowed(&expanded).map_err(|_| "invalid expanded target")?;
    }
    Ok(source)
}

// A declaration can supply just the scheme, host, or mailbox. Classify
// the complete target after resolving its parts, without parsing a label
// or allocating another set of passthrough indices.
pub(super) fn declared_target<'a>(
    state: &ParserState<'a>,
    raw: &'a str,
) -> Result<&'a str, &'static str> {
    let entry = state.attribute_replay.as_ref().ok_or("literal target")?;
    let expanded = state.expand_inline_scalar(raw);
    if inline_preprocessor::passthrough_markers(raw)
        .next()
        .is_some()
    {
        return Ok(state.intern_str(&replace_passthrough_placeholders(&expanded, entry)));
    }
    if matches!(expanded, Cow::Borrowed(_)) {
        return Err("target without a reference");
    }
    Ok(state.intern_cow(expanded))
}

// A space can be part of a URL path, but the scheme must already be
// complete before that space, even if an attribute supplied the colon.
pub(super) fn possible_url_prefix(state: &ParserState<'_>, head: &str, tail: &str) -> bool {
    if state.attribute_replay.is_some() {
        return true;
    }
    let passes = &state.attribute_passthroughs;
    let mut expanded = restore_placeholders(head, passes);
    if Source::is_data_uri(&expanded) || expanded.starts_with("mailto:") {
        return true;
    }
    let Some((_, host)) = expanded.split_once("://") else {
        return false;
    };
    let end = ['/', '#', '?'];
    // A space can precede the host in user information. Resolve only
    // through the authority before checking a potentially long path.
    if !host.trim_start_matches(['/', '\\']).contains(end) {
        let mut cursor = 0;
        for (range, index) in inline_preprocessor::passthrough_markers(tail) {
            let Some(text) = passes.get(index).and_then(|pass| pass.text.as_deref()) else {
                continue;
            };
            let part = &tail[cursor..range.start];
            expanded.push_str(part);
            expanded.push_str(text);
            cursor = range.end;
            if part.contains(end) || text.contains(end) {
                return matches!(Source::from_str_borrowed(&expanded), Ok(Source::Url(_)));
            }
        }
        expanded.push_str(&tail[cursor..]);
    }
    matches!(Source::from_str_borrowed(&expanded), Ok(Source::Url(_)))
}

pub(super) fn expanded_url<'a>(
    state: &ParserState<'a>,
    raw: &'a str,
) -> Result<Source<'a>, &'static str> {
    let target = if state.attribute_replay.is_some() {
        declared_target(state, raw)?
    } else {
        state.intern_str(&restore_placeholders(raw, &state.attribute_passthroughs))
    };
    if let Ok(url @ Source::Url(_)) = Source::from_str_borrowed(target) {
        Ok(url)
    } else {
        Err("expected an expanded URL")
    }
}

pub(super) fn bracket_target<'a>(state: &ParserState<'_>, id: &'a str) -> Cow<'a, str> {
    if let Some(entry) = &state.attribute_replay {
        let value = state.expand_inline_scalar(id);
        if inline_preprocessor::passthrough_markers(&value)
            .next()
            .is_some()
        {
            return Cow::Owned(replace_passthrough_placeholders(&value, entry));
        }
        value
    } else {
        let value = state.document_attributes.substitute_attributes(id);
        if !state.attribute_passthroughs.is_empty()
            && inline_preprocessor::passthrough_markers(&value).any(|(_, index)| {
                state
                    .attribute_passthroughs
                    .get(index)
                    .is_some_and(|p| !p.attribute_fragments.is_empty())
            })
        {
            return Cow::Owned(restore_placeholders(&value, &state.attribute_passthroughs));
        }
        value
    }
}

pub(super) fn macro_path<'a>(
    state: &ParserState<'a>,
    path: &'a str,
    start: usize,
    error: &'static str,
) -> Result<Cow<'a, str>, &'static str> {
    if state.attribute_replay.is_some() {
        return Ok(state.expand_inline_scalar(path));
    }
    let inline_state =
        InlinePreprocessorParserState::new_all_enabled(path, state.source_view(), state.arena);
    inline_state.set_initial_position(start);
    let processed = inline_preprocessor::inline_preprocessing::run(
        path,
        &state.document_attributes,
        &inline_state,
    )
    .map_err(|_| error)?;
    for warning in inline_state.drain_warnings() {
        state.add_inline_preprocessor_warning(warning);
    }
    Ok(processed.text)
}

/// Retain the original path when preprocessing has no possible work.
/// Escapes, placeholders and substitutions still go through URL restoration.
pub(super) fn url_path<'a>(
    state: &mut ParserState<'a>,
    path: &'a str,
    error: &'static str,
) -> Result<Cow<'a, str>, &'static str> {
    // Resolve the host before URL validation. A marker is not a valid
    // domain name and would reject every link in the same inline stage.
    if state.attribute_replay.is_some() && path.contains(['{', '\u{fffd}']) {
        return Ok(bracket_target(state, path));
    }
    if !state.attribute_passthroughs.is_empty() && path.contains('\u{fffd}') {
        let restored = restore_placeholders(path, &state.attribute_passthroughs);
        return Ok(Cow::Owned(
            strip_url_backslash_escapes(&restored).into_owned(),
        ));
    }
    if inline_preprocessor::unchanged(path) {
        return Ok(Cow::Borrowed(path));
    }
    let inline_state = InlinePreprocessorParserState::new(
        path,
        state.source_view(),
        state.arena,
        matches!(state.scope, ParserScope::Document),
        true,
    );
    let processed = inline_preprocessor::inline_preprocessing::run(
        path,
        &state.document_attributes,
        &inline_state,
    )
    .map_err(|_| {
        tracing::error!("{error}");
        error
    })?;
    for warning in inline_state.drain_warnings() {
        state.add_inline_preprocessor_warning(warning);
    }
    Ok(Cow::Owned(restore_url_path(processed)))
}

pub(super) fn url_target<'a>(original: &'a str, scheme: &str, path: &str) -> Cow<'a, str> {
    if original.get(scheme.len() + 3..) == Some(path) {
        Cow::Borrowed(original)
    } else {
        Cow::Owned(format!("{scheme}://{path}"))
    }
}

/// The label and controls in `xref:target[...]`.
pub(super) struct XrefMacroText<'s> {
    /// The link text, empty for an automatic reference.
    pub(super) text: Cow<'s, str>,
    /// Where `text` starts within the brackets.
    pub(super) offset: usize,
    /// Maps unescaped label positions back to the original label.
    pub(super) source_map: SourceMap,
    /// A `xrefstyle=` for this reference alone, overriding the document's.
    pub(super) xrefstyle: Option<String>,
    attributes: Vec<ScannedAttribute>,
}

/// Read `xref:target[...]`'s brackets the way Asciidoctor does.
///
/// Brackets holding an `=` are an attribute list: the first positional
/// attribute is the link text, `xrefstyle=` overrides the document's style
/// for this reference, so `xref:fig[xrefstyle=short]` prints `Figure 1`, and
/// named controls are retained. Any other brackets, and all brackets in
/// compat mode, are the link text as written, commas included.
///
/// Named attributes do not supply display text, so
/// `xref:fig[id=x]` still has automatic text, as in Asciidoctor.
pub(super) fn xref_macro_text(raw: &str, compat_mode: bool) -> XrefMacroText<'_> {
    if compat_mode || !raw.contains('=') {
        return XrefMacroText {
            text: Cow::Borrowed(raw),
            offset: 0,
            source_map: SourceMap::default(),
            xrefstyle: None,
            attributes: Vec::new(),
        };
    }
    let mut parsed = XrefMacroText {
        text: Cow::Borrowed(""),
        offset: 0,
        source_map: SourceMap::default(),
        xrefstyle: None,
        attributes: Vec::new(),
    };
    for (index, attribute) in crate::grammar::attributes::scan_attribute_list(raw, &[])
        .into_iter()
        .enumerate()
    {
        match attribute.name.as_deref() {
            Some("xrefstyle") => parsed.xrefstyle = Some(attribute.value),
            // A repeated attribute takes its last value, as in Asciidoctor.
            Some(_) => parsed.attributes.push(attribute),
            // Positional attributes are numbered by their place in the list,
            // so text after a named attribute is not the link text:
            // `xref:fig[xrefstyle=short,Words]` is still automatic.
            None if index == 0 => {
                let slice = raw
                    .get(attribute.value_start..attribute.value_end)
                    .unwrap_or_default();
                // A quoted value with escaped quotes reads differently from
                // the source slice; only then does the text need its own copy.
                parsed.text = if slice == attribute.value {
                    Cow::Borrowed(slice)
                } else {
                    if let Some(quote @ ('\'' | '"')) = raw
                        .get(..attribute.value_start)
                        .and_then(|prefix| prefix.chars().next_back())
                    {
                        for (offset, _) in slice.match_indices(&format!("\\{quote}")) {
                            parsed.source_map.add_replacement(
                                offset,
                                offset + 2,
                                1,
                                ProcessedKind::Escape,
                            );
                        }
                    }
                    Cow::Owned(attribute.value)
                };
                parsed.offset = attribute.value_start;
            }
            None => {}
        }
    }
    parsed
}

impl XrefMacroText<'_> {
    pub(super) fn take_metadata<'a>(
        &mut self,
        state: &ParserState<'a>,
        offset: usize,
    ) -> (InlineMetadata<'a>, MacroAttributes<'a>) {
        let mut metadata = InlineMetadata::default();
        let mut attributes = MacroAttributes::default();
        for attribute in std::mem::take(&mut self.attributes) {
            let Some(name) = attribute.name else {
                continue;
            };
            let name = match name.as_str() {
                "roles" => Cow::Borrowed("role"),
                "opts" => Cow::Borrowed("options"),
                _ => Cow::Owned(name),
            };
            insert_named_metadata(
                state,
                &mut metadata,
                &mut attributes,
                name,
                attribute.value,
                offset + attribute.value_start..offset + attribute.value_end,
            );
        }
        (metadata, attributes)
    }
}

#[derive(Debug)]
pub(super) struct LinkContent<'a> {
    pub(super) raw: &'a str,
    pub(super) protected: Vec<Range<usize>>,
}

impl LinkContent<'_> {
    // Keep nested macro delimiters protected when late attributes change offsets.
    fn registered_protected_ranges(&self, restored: &[RestoredRange]) -> Cow<'_, [Range<usize>]> {
        if restored.is_empty() {
            Cow::Borrowed(self.protected.as_slice())
        } else {
            let reversed: Vec<_> = restored
                .iter()
                .map(|(a, b)| (b.clone(), a.clone()))
                .collect();
            Cow::Owned(
                self.protected
                    .iter()
                    .map(|range| {
                        restored_label_offset(range.start, &reversed, false)
                            ..restored_label_offset(range.end, &reversed, false)
                    })
                    .collect(),
            )
        }
    }
}

#[derive(Default)]
pub(super) struct ProcessedLinkContent<'a> {
    pub(super) text: Vec<InlineNode<'a>>,
    pub(super) tooltip: Option<Content<'a>>,
    pub(super) metadata: InlineMetadata<'a>,
    pub(super) macro_attributes: MacroAttributes<'a>,
    pub(super) subject: Option<&'a str>,
    pub(super) body: Option<&'a str>,
}

impl<'a> ProcessedLinkContent<'a> {
    fn parse_label(
        &mut self,
        state: &mut ParserState<'a>,
        metadata: &BlockParsingMetadata<'_>,
        start: usize,
        mut text: &'a str,
        quote: AttributeQuote,
    ) -> Result<(), crate::Error> {
        if let Some(label) = text.strip_suffix('^')
            && !resolved_formatting(state, start + label.len(), 1)
        {
            text = label;
            self.macro_attributes
                .attributes
                .insert_if_absent("window".into(), "_blank".into());
        }
        if !text.is_empty() {
            self.text = parse_bracket_label(state, metadata, text, start, quote, None)?;
        }
        Ok(())
    }
}

pub(super) fn process_link_content<'a>(
    state: &mut ParserState<'a>,
    metadata: &BlockParsingMetadata<'_>,
    start: usize,
    content: &LinkContent<'a>,
    mailto: bool,
) -> Result<ProcessedLinkContent<'a>, crate::Error> {
    // URI arguments freeze when macros run; later attributes may still change
    // the visible label, but must not introduce query values or separators.
    let (raw, restored) = if mailto {
        registration_source(
            state,
            IndexTermSegment {
                text: content.raw,
                start,
            },
        )
    } else {
        (content.raw, Vec::new())
    };
    let protected = content.registered_protected_ranges(&restored);
    let mut text = content.raw;
    let mut offset = 0;
    let mut quote = AttributeQuote::Unquoted;
    let mut result = ProcessedLinkContent::default();
    let mut tooltip = None;
    // Mailto uses commas to introduce subject/body slots. Other links use '=';
    // without that trigger (or in compat mode), quotes and commas are label text.
    if !state
        .options
        .compatibility_mode
        .legacy_controls_enabled(&state.document_attributes)
        && raw.contains(if mailto { ',' } else { '=' })
    {
        text = "";
        for (index, attribute) in crate::grammar::attributes::scan_attribute_list(raw, &protected)
            .into_iter()
            .enumerate()
        {
            let attribute_quote = raw[..attribute.value_start]
                .chars()
                .next_back()
                .filter(|character| matches!(character, '\'' | '"'));
            if let Some(name) = attribute.name {
                if name == "title" {
                    let from = restored_label_offset(attribute.value_start, &restored, false);
                    let to = restored_label_offset(attribute.value_end, &restored, false);
                    tooltip = Some((from, to, attribute.quote));
                    continue;
                }
                let name = match name.as_str() {
                    "roles" => Cow::Borrowed("role"),
                    "opts" => Cow::Borrowed("options"),
                    _ => Cow::Owned(name),
                };
                // Named presentation attributes still see late substitutions.
                let value = if restored.is_empty() {
                    attribute.value
                } else {
                    let start = restored_label_offset(attribute.value_start, &restored, false);
                    let end = restored_label_offset(attribute.value_end, &restored, false);
                    let value = &content.raw[start..end];
                    attribute_quote.map_or_else(
                        || value.to_string(),
                        |quote| crate::grammar::attributes::unescape_attribute_quote(value, quote),
                    )
                };
                let from = start + restored_label_offset(attribute.value_start, &restored, false);
                let to = start + restored_label_offset(attribute.value_end, &restored, false);
                insert_named_metadata(
                    state,
                    &mut result.metadata,
                    &mut result.macro_attributes,
                    name,
                    value,
                    from..to,
                );
            } else if index == 0 {
                quote = attribute.quote;
                offset = restored_label_offset(attribute.value_start, &restored, false);
                let end = restored_label_offset(attribute.value_end, &restored, false);
                text = &content.raw[offset..end];
            } else if mailto && matches!(index, 1 | 2) {
                let value = state.intern_str(&attribute.value.replace("\\]", "]"));
                if index == 1 {
                    result.subject = Some(value);
                } else {
                    result.body = Some(value);
                }
            }
        }
    }
    result.parse_label(state, metadata, start + offset, text, quote)?;
    if let Some((from, to, quote)) = tooltip {
        result.tooltip = Some(super::attributes::parse_content(
            state,
            &content.raw[from..to],
            start + from,
            quote,
        )?);
    }
    Ok(result)
}
