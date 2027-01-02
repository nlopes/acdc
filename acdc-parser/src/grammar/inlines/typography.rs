mod character_references;
mod encoded_arrows;
mod neighbors;
mod split;
#[cfg(test)]
mod tests;

use std::{mem::take, ops::Range};

use crate::{
    IndexTermKind, InlineNode, Location, Plain, Raw, Substitution, Symbol, SymbolKind,
    grammar::{ParserState, state::InlineRules, utf8_utils::RoundDirection},
    model::substitution::SubstitutionPlan,
};

use super::recognition::structural_token_allowed;

pub(in crate::grammar) fn needs_profile_context(
    nodes: &[InlineNode<'_>],
    empty_profile: bool,
) -> bool {
    (empty_profile || contains_raw(nodes)) && nodes.iter().any(neighbors::needs_word_context)
}

fn contains_raw(nodes: &[InlineNode<'_>]) -> bool {
    nodes.iter().any(|node| {
        if let InlineNode::Raw(_) = node {
            return true;
        }
        if let InlineNode::IndexTerm(term) = node {
            return matches!(&term.kind, IndexTermKind::Flow(nodes) if contains_raw(nodes.inlines()));
        }
        false
    })
}

pub(in crate::grammar) fn resolve_plain<'a>(
    nodes: Vec<InlineNode<'a>>,
    state: &ParserState<'a>,
    paragraph: bool,
) -> Vec<InlineNode<'a>> {
    let nodes = resolve_plain_with_context(nodes, state, paragraph, WordContext::default());
    character_references::resolve(split::resolve(nodes, state, paragraph), state)
}

fn resolve_plain_with_context<'a>(
    nodes: Vec<InlineNode<'a>>,
    state: &ParserState<'a>,
    paragraph: bool,
    context: WordContext,
) -> Vec<InlineNode<'a>> {
    let ordinary = state
        .inline_ctx
        .substitutions
        .enabled(Substitution::Replacements);
    if state.inline_ctx.rules.contains(InlineRules::INDEX_CATALOG)
        || !nodes
            .iter()
            .any(|node| neighbors::needs_resolution(node, ordinary))
    {
        return nodes;
    }
    let words = neighbors::contexts(&nodes, state, context);
    let mut result = Vec::with_capacity(nodes.len());
    for (index, mut node) in nodes.into_iter().enumerate() {
        let words = words
            .as_ref()
            .and_then(|words| words.get(index))
            .copied()
            .unwrap_or_default();
        if let InlineNode::IndexTerm(term) = &mut node
            && matches!(&term.kind, IndexTermKind::Flow(nodes) if nodes.inlines().iter().any(|node| neighbors::needs_resolution(node, ordinary)))
        {
            let original = term.catalog.is_none().then(|| Box::new((**term).clone()));
            if let IndexTermKind::Flow(nodes) = &mut term.kind {
                *nodes =
                    (resolve_plain_with_context(take(nodes.inlines_mut()), state, false, words))
                        .into();
            }
            if let Some(original) = original
                && term.kind != original.kind
            {
                term.catalog = Some(original);
            }
            result.push(node);
            continue;
        }
        if let InlineNode::Raw(raw) = node {
            if raw.subs.contains(&Substitution::Replacements)
                && (words.before.is_some() || words.after.is_some())
            {
                result.extend(resolve_raw_with_context(
                    raw,
                    state,
                    Edges::default(),
                    words,
                ));
            } else {
                result.push(InlineNode::Raw(raw));
            }
            continue;
        }
        let InlineNode::Plain(text) = node else {
            result.push(node);
            continue;
        };
        if text.escaped || !ordinary {
            result.push(InlineNode::Plain(text));
            continue;
        }
        let start = source_start(&text.content, &text.location, state);
        let edges = Edges {
            start: paragraph && start == Some(0) && !late_boundary(state, 0),
            end: paragraph
                && start.is_some_and(|start| start + text.content.len() == state.source_len())
                && !late_boundary(state, state.source_len()),
        };
        let edits = replacements(&text.content, edges, words, |range, kind| {
            arrow_allowed(
                &text.content,
                range.clone(),
                kind,
                state.inline_ctx.substitutions,
            ) && start.is_none_or(|start| {
                structural_token_allowed(
                    state,
                    Substitution::Replacements,
                    start + range.start,
                    range.len(),
                )
            })
        });
        if edits.is_empty() {
            result.push(InlineNode::Plain(text));
        } else {
            append_resolved(
                &mut result,
                state.intern_text(&text.content),
                &text.location,
                start,
                edits,
                None,
                state,
            );
        }
    }
    result
}

pub(in crate::grammar) fn resolve_raw<'a>(
    raw: Box<Raw<'a>>,
    state: &ParserState<'a>,
    edges: Edges,
) -> Vec<InlineNode<'a>> {
    character_references::resolve(
        resolve_raw_with_context(raw, state, edges, WordContext::default()),
        state,
    )
}

fn resolve_raw_with_context<'a>(
    raw: Box<Raw<'a>>,
    state: &ParserState<'a>,
    edges: Edges,
    words: WordContext,
) -> Vec<InlineNode<'a>> {
    if !raw.subs.contains(&Substitution::Replacements) {
        return vec![InlineNode::Raw(raw)];
    }
    let plan = SubstitutionPlan::from_substitutions(&raw.subs);
    let edits = replacements(&raw.content, edges, words, |range, kind| {
        (!is_arrow(kind)
            || raw
                .subs
                .iter()
                .filter(|stage| **stage == Substitution::SpecialChars)
                .count()
                < 2)
            && arrow_allowed(&raw.content, range, kind, plan)
    });
    if edits.is_empty() {
        return vec![InlineNode::Raw(raw)];
    }
    let mut result = Vec::new();
    let start = source_start(&raw.content, &raw.location, state);
    append_resolved(
        &mut result,
        state.intern_text(&raw.content),
        &raw.location,
        start,
        edits,
        Some(&raw.subs),
        state,
    );
    result
}

/// Return byte lengths of edges that still need outside word context.
pub(in crate::grammar) fn pending_word_edges(text: &str) -> (usize, usize) {
    let prefix_text = text.strip_prefix('\\').unwrap_or(text);
    let prefix_escape = text.len() - prefix_text.len();
    let prefix = if prefix_text
        .strip_prefix('\'')
        .is_some_and(|tail| tail.is_empty() || tail.chars().next().is_some_and(char::is_alphabetic))
    {
        prefix_escape + 1
    } else if text
        .strip_prefix("--")
        .is_some_and(|tail| tail.chars().next().is_some_and(is_word))
    {
        2
    } else {
        0
    };
    let suffix = if let Some(head) = text.strip_suffix('\'') {
        let word = head.strip_suffix('\\').unwrap_or(head);
        if word.is_empty() || word.chars().next_back().is_some_and(char::is_alphanumeric) {
            head.len() - word.len() + 1
        } else {
            0
        }
    } else if text
        .strip_suffix("--")
        .is_some_and(|head| head.chars().next_back().is_some_and(is_word))
    {
        2
    } else {
        0
    };
    (prefix, suffix.min(text.len() - prefix))
}

pub(in crate::grammar) fn has_candidate(text: &str) -> bool {
    text.bytes().enumerate().any(|(index, byte)| match byte {
        b'(' => ["(C)", "(R)", "(TM)"]
            .iter()
            .any(|token| text[index..].starts_with(token)),
        b'.' => text[index..].starts_with("..."),
        b'-' => ["--", "->", "-&gt;"]
            .iter()
            .any(|token| text[index..].starts_with(token)),
        b'=' => text[index..].starts_with("=>") || text[index..].starts_with("=&gt;"),
        b'<' => text[index..].starts_with("<-") || text[index..].starts_with("<="),
        b'\'' => true,
        b'&' => ["&lt;-", "&lt;=", r"&lt;\-&gt;", r"&lt;\=&gt;"]
            .iter()
            .any(|token| text[index..].starts_with(token)),
        _ => false,
    })
}

#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
pub(in crate::grammar) struct Replacement {
    pub(crate) range: Range<usize>,
    pub(crate) value: ReplacementValue,
}

#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
pub(in crate::grammar) enum ReplacementValue {
    Remove,
    Symbol(SymbolKind),
    Literal(Range<usize>),
    EncodedLiteral {
        range: Range<usize>,
        decoded: &'static str,
    },
}

#[derive(Clone, Copy, Default)]
pub(in crate::grammar) struct Edges {
    pub(crate) start: bool,
    pub(crate) end: bool,
}

#[derive(Clone, Copy, Default)]
pub(in crate::grammar) struct WordContext {
    before: Option<(char, bool)>,
    after: Option<(char, bool)>,
}

fn late_boundary(state: &ParserState<'_>, position: usize) -> bool {
    state
        .inline_ctx
        .substitutions
        .precedes(Substitution::Replacements, Substitution::Attributes)
        && state
            .late_attribute_sources
            .iter()
            .any(|(range, _)| range.start == position && range.end == position)
}

fn replacement_start(byte: u8) -> bool {
    matches!(byte, b'(' | b'.' | b'-' | b'=' | b'<' | b'\'' | b'&')
}

// In an ID the delimiters are outside the value. Punctuation such as
// the dashes in "cli/--help" can be a candidate without forming a symbol.
pub(in crate::grammar) fn has_replacement(text: &str, substitutions: &[Substitution]) -> bool {
    let plan = SubstitutionPlan::from_substitutions(substitutions);
    plan.enabled(Substitution::Replacements)
        && text.bytes().enumerate().any(|(start, byte)| {
            replacement_start(byte)
                && replacement_at(text, start, Edges::default(), WordContext::default())
                    .is_some_and(|(range, kind)| arrow_allowed(text, range, kind, plan))
        })
}

pub(crate) fn replacements(
    text: &str,
    edges: Edges,
    words: WordContext,
    allowed: impl Fn(Range<usize>, SymbolKind) -> bool,
) -> Vec<Replacement> {
    let mut edits = Vec::new();
    let mut cursor = 0;
    // Every iteration consumes a byte, so the loop is bounded by the text.
    let mut scan = text.bytes().enumerate();
    while let Some((start, byte)) = scan.next() {
        if !replacement_start(byte) {
            continue;
        }
        // Every candidate is ASCII, so both it and an immediately preceding
        // escape are UTF-8 boundaries. An escape counts only when it was not
        // consumed by the previous edit.
        let mut escaped = start > cursor && text.as_bytes().get(start - 1) == Some(&b'\\');
        cursor = start - usize::from(escaped);
        // A rejected candidate leaves `cursor` before the next one; it is not
        // a backslash, so it cannot escape what follows.
        let Some((mut range, kind)) = replacement_at(text, start, edges, words) else {
            continue;
        };
        if escaped
            && !allowed(
                cursor..if is_arrow(kind) { range.end } else { start + 1 },
                kind,
            )
        {
            // Retry the rejected escape unescaped, as required by
            // substitution provenance.
            escaped = false;
            cursor = start;
        }
        let end = range.end;
        if edits
            .last()
            .is_some_and(|previous: &Replacement| previous.range.end > range.start)
        {
            continue;
        }
        if escaped {
            range.start = cursor;
        }
        let mut context = range.clone();
        let mut word_context_allowed = true;
        if matches!(
            kind,
            SymbolKind::CurvedApostrophe | SymbolKind::WordBoundedEmDash
        ) {
            word_context_allowed = (range.start != 0
                || words.before.is_none_or(|(_, allowed)| allowed))
                && (range.end != text.len() || words.after.is_none_or(|(_, allowed)| allowed));
            context.start -= text[..range.start]
                .chars()
                .next_back()
                .map_or(0, char::len_utf8);
            context.end += text[range.end..].chars().next().map_or(0, char::len_utf8);
        }
        let value = if !word_context_allowed || !allowed(context, kind) {
            ReplacementValue::Literal(range.clone())
        } else if escaped {
            ReplacementValue::Literal(start..end)
        } else {
            ReplacementValue::Symbol(kind)
        };
        encoded_arrows::append_edits(text, range, value, &mut edits, &allowed);
        cursor = edits.last().map_or(end, |edit| edit.range.end);
        // Skip the bytes the edit consumed, up to `cursor`.
        if let Some(rest) = cursor.checked_sub(start + 2) {
            scan.nth(rest);
        }
    }
    edits
}

fn replacement_at(
    text: &str,
    start: usize,
    edges: Edges,
    words: WordContext,
) -> Option<(Range<usize>, SymbolKind)> {
    let suffix = &text[start..];
    if let Some(arrow) = encoded_arrows::at(suffix) {
        return Some((start..start + arrow.0, arrow.1));
    }
    for (token, kind) in [
        ("(C)", SymbolKind::Copyright),
        ("(R)", SymbolKind::RegisteredTrademark),
        ("(TM)", SymbolKind::Trademark),
        ("...", SymbolKind::Ellipsis),
    ] {
        if suffix.starts_with(token) {
            return Some((start..start + token.len(), kind));
        }
    }
    for (token, kind) in [
        ("=>", SymbolKind::RightDoubleArrow),
        ("->", SymbolKind::RightArrow),
        ("<=", SymbolKind::LeftDoubleArrow),
        ("<-", SymbolKind::LeftArrow),
    ] {
        if suffix.starts_with(token) && !(token.starts_with('<') && suffix[2..].starts_with('>')) {
            return Some((start..start + token.len(), kind));
        }
    }
    let previous = text[..start]
        .strip_suffix('\\')
        .unwrap_or(&text[..start])
        .chars()
        .next_back();
    if suffix.starts_with('\'')
        && previous
            .or(words.before.map(|(character, _)| character))
            .is_some_and(char::is_alphanumeric)
        && suffix[1..]
            .chars()
            .next()
            .or(words.after.map(|(character, _)| character))
            .is_some_and(char::is_alphabetic)
    {
        return Some((start..start + 1, SymbolKind::CurvedApostrophe));
    }
    if suffix.starts_with("--") && !suffix.starts_with("---") && previous != Some('-') {
        let next = suffix[2..].chars().next();
        if text[..start].ends_with('\\')
            || previous
                .or(words.before.map(|(character, _)| character))
                .is_some_and(is_word)
                && next
                    .or(words.after.map(|(character, _)| character))
                    .is_some_and(is_word)
        {
            return Some((start..start + 2, SymbolKind::WordBoundedEmDash));
        }
        if (previous.is_some_and(|character| matches!(character, ' ' | '\n'))
            || start == 0 && edges.start)
            && (next.is_some_and(|character| matches!(character, ' ' | '\n'))
                || start + 2 == text.len() && edges.end)
        {
            return Some((
                start.saturating_sub(1)..(start + 3).min(text.len()),
                SymbolKind::SpacedEmDash,
            ));
        }
    }
    None
}

pub(in crate::grammar) fn arrow_allowed(
    text: &str,
    range: Range<usize>,
    kind: SymbolKind,
    plan: SubstitutionPlan,
) -> bool {
    !is_arrow(kind)
        || text[range].contains('&')
            != plan.precedes(Substitution::SpecialChars, Substitution::Replacements)
}

pub(in crate::grammar) fn is_arrow(kind: SymbolKind) -> bool {
    matches!(
        kind,
        SymbolKind::RightArrow
            | SymbolKind::LeftArrow
            | SymbolKind::RightDoubleArrow
            | SymbolKind::LeftDoubleArrow
    )
}

fn is_word(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

fn source_start(text: &str, location: &Location, state: &ParserState<'_>) -> Option<usize> {
    let end = state.source_step(location.absolute_end, RoundDirection::Forward);
    let original = state.source_slice(location.absolute_start..end)?;
    let prefix = original.strip_suffix(text)?;
    prefix
        .bytes()
        .all(|byte| byte == b'\\')
        .then_some(location.absolute_start + prefix.len())
}

fn append_resolved<'a>(
    result: &mut Vec<InlineNode<'a>>,
    text: &'a str,
    location: &Location,
    source_start: Option<usize>,
    edits: Vec<Replacement>,
    raw_subs: Option<&[Substitution]>,
    state: &ParserState<'a>,
) {
    let locate = |range: Range<usize>| {
        source_start.map_or_else(
            || location.clone(),
            |start| {
                let first = if range.start == 0 {
                    location.absolute_start
                } else {
                    start + range.start
                };
                state.create_block_location(first, start + range.end, 0)
            },
        )
    };
    let plain = |range: Range<usize>| {
        if let Some(subs) = raw_subs {
            InlineNode::raw(Raw {
                metadata: None,
                content: std::borrow::Cow::Borrowed(&text[range.clone()]),
                location: locate(range),
                subs: subs.to_vec(),
            })
        } else {
            InlineNode::Plain(Plain {
                content: std::borrow::Cow::Borrowed(&text[range.clone()]),
                location: locate(range),
                escaped: false,
            })
        }
    };
    let mut cursor = 0;
    for edit in edits {
        if cursor < edit.range.start {
            result.push(plain(cursor..edit.range.start));
        }
        let node_location = locate(edit.range.clone());
        result.push(match edit.value {
            ReplacementValue::Remove => {
                cursor = edit.range.end;
                continue;
            }
            ReplacementValue::Symbol(kind) => InlineNode::Symbol(Symbol {
                kind,
                location: node_location,
            }),
            ReplacementValue::EncodedLiteral { range, decoded } => {
                let subs = raw_subs.unwrap_or(&[]);
                if subs.contains(&Substitution::SpecialChars)
                    || raw_subs.is_none()
                        && state
                            .inline_ctx
                            .substitutions
                            .enabled(Substitution::SpecialChars)
                {
                    InlineNode::raw(Raw {
                        metadata: None,
                        content: std::borrow::Cow::Borrowed(&text[range]),
                        location: node_location,
                        subs: vec![Substitution::SpecialChars],
                    })
                } else {
                    InlineNode::raw(Raw {
                        metadata: None,
                        content: decoded.into(),
                        location: node_location,
                        subs: vec![Substitution::SpecialChars],
                    })
                }
            }
            ReplacementValue::Literal(range) => {
                protected_literal(text, range, node_location, raw_subs, state)
            }
        });
        cursor = edit.range.end;
    }
    if cursor < text.len() {
        result.push(plain(cursor..text.len()));
    }
}

fn protected_literal<'a>(
    text: &'a str,
    range: Range<usize>,
    location: Location,
    raw_subs: Option<&[Substitution]>,
    state: &ParserState<'a>,
) -> InlineNode<'a> {
    let literal = &text[range];
    let content = if raw_subs.is_none()
        && state
            .inline_ctx
            .substitutions
            .precedes(Substitution::SpecialChars, Substitution::Replacements)
        && literal.contains('&')
    {
        state.intern_str(&literal.replace("&lt;", "<").replace("&gt;", ">"))
    } else {
        literal
    };
    InlineNode::raw(Raw {
        metadata: None,
        content: content.into(),
        location,
        subs: raw_subs.map_or_else(
            || {
                state
                    .inline_ctx
                    .substitutions
                    .enabled(Substitution::SpecialChars)
                    .then_some(Substitution::SpecialChars)
                    .into_iter()
                    .collect()
            },
            |subs| {
                subs.iter()
                    .filter(|substitution| **substitution != Substitution::Replacements)
                    .copied()
                    .collect()
            },
        ),
    })
}
