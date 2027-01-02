mod typography;

use bumpalo::Bump;
use std::{
    collections::BTreeMap, fmt::Write as _, iter::Peekable, mem::take, ops::Range, rc::Rc,
    sync::Arc,
};

use crate::{
    CharacterReference, CharacterReferenceKind, CompatibilityMode, DocumentAttributeValue,
    IndexTerm, InlineNode, InlinePassthrough, LineBreak, Location, ParseInlineResult,
    PassthroughKind, Plain, ProcessedContent, Raw, Substitution, SubstitutionSpec, Symbol,
    SymbolKind, Warning,
    document_attribute::is_reference_name,
    model::{
        AttributeInlineFragment, AttributeInlineSource, AttributeProfile, sub_text,
        substitution::{
            SubstitutionPlan, character_reference_end, resolve_passthrough_substitutions,
        },
    },
    parsed::OwnedInput,
};

use super::{
    ParserState,
    character_references::{body as character_reference_body, restore, whole},
    inline_preprocessor::{
        SourceMap, TargetPrefix, literal_mailbox_part, owns_autolink, passthrough_markers,
        path_before_mailbox,
    },
    inlines::{
        inline_parser, parse_nested_inlines,
        typography::{Edges, has_candidate, has_replacement},
    },
    location_mapping::{clamp_inline_node_locations, map_inline_locations},
    state::{InlineContext, InlineRules, ResolvedKind, ResolvedReference},
    utf8_utils::{RoundDirection, snap_to_boundary, step_char},
};

const QUOTES_THEN_MACROS: &[Substitution] = &[Substitution::Quotes, Substitution::Macros];

// Later formatting and macros can span already-resolved text.
enum TextFragment<'a> {
    Raw(Raw<'a>),
    Resolved {
        text: Raw<'a>,
        nodes: Vec<InlineNode<'a>>,
    },
    Symbol {
        text: Raw<'a>,
        kind: SymbolKind,
    },
}

impl<'a> TextFragment<'a> {
    fn as_raw(&self) -> &Raw<'a> {
        match self {
            Self::Raw(raw) | Self::Resolved { text: raw, .. } | Self::Symbol { text: raw, .. } => {
                raw
            }
        }
    }

    fn into_nodes(self) -> Vec<InlineNode<'a>> {
        match self {
            Self::Raw(raw) => vec![InlineNode::raw(raw)],
            Self::Resolved { nodes, .. } => nodes,
            Self::Symbol { text, kind } => vec![InlineNode::Symbol(Symbol {
                kind,
                location: text.location,
            })],
        }
    }
}

/// Expand an attribute at its grammar position, before later macros register.
/// Locations stay relative to the placeholder until the normal source map runs.
pub(super) fn process_attribute_placeholder<'a>(
    index: usize,
    start: usize,
    end: usize,
    state: &ParserState<'a>,
) -> Vec<InlineNode<'a>> {
    let Some(mut pass) = state.attribute_passthroughs.get(index).cloned() else {
        return Vec::new();
    };
    pass.location = state.create_location(start, end);
    let text = pass
        .text
        .as_ref()
        .map_or("", |text| state.intern_text(text));
    if let Some(entry) = &state.attribute_replay
        && state.inline_ctx.rules.contains(InlineRules::ATTRIBUTE_TEXT)
    {
        let mut child = ParserState::for_inline_parsing(text, state, state.inline_ctx);
        child.attribute_replay = None;
        child.attribute_passthroughs = Rc::default();
        return process_passthrough(text, &pass, &child, entry.attribute_substitutions);
    }
    process_passthrough(text, &pass, state, state.inline_ctx.substitutions)
}

/// Apply an inline passthrough's substitutions in source order.
fn process_passthrough<'a>(
    content: &'a str,
    passthrough: &InlinePassthrough<'a>,
    state: &ParserState<'a>,
    attribute_substitutions: SubstitutionPlan,
) -> Vec<InlineNode<'a>> {
    let mut nodes =
        process_passthrough_stages(content, passthrough, state, attribute_substitutions);
    // A frozen reference can supply a bracket escape. A label consumes
    // it only if the reference had already expanded at the macro stage.
    if !passthrough.attribute_fragments.is_empty()
        && state.inline_ctx.rules.contains(InlineRules::BRACKET_LABEL)
        && !attribute_substitutions.precedes(Substitution::Macros, Substitution::Attributes)
        && content.contains(r"\]")
    {
        for node in &mut nodes {
            super::location_walk::walk_inline_nodes_mut(node, &mut |node| {
                let text = if let InlineNode::Plain(plain) = node {
                    &mut plain.content
                } else if let InlineNode::Raw(raw) = node {
                    &mut raw.content
                } else {
                    return;
                };
                if text.contains(r"\]") {
                    *text = text.replace(r"\]", "]").into();
                }
            });
        }
    }
    let location = passthrough_content_location(passthrough, content, state);
    let mut nodes = finish_passthrough(nodes, &location, &passthrough.substitutions, state);
    if passthrough
        .attribute_fragments
        .first()
        .is_some_and(|part| part.after_reference)
    {
        let text = match nodes.first_mut() {
            Some(InlineNode::Plain(plain)) => &mut plain.content,
            Some(InlineNode::Raw(raw)) => &mut raw.content,
            _ => return nodes,
        };
        if text.as_ref() == ";" {
            nodes.remove(0);
        } else if text.starts_with(';') {
            *text = sub_text(text, 1..);
        }
    }
    nodes
}

pub(super) fn process_block_passthrough<'a>(
    raw: Raw<'a>,
    spec: Option<&SubstitutionSpec>,
    state: &ParserState<'a>,
) -> Vec<InlineNode<'a>> {
    let substitutions = spec.map_or_else(Vec::new, |spec| spec.resolve(&[]));
    if substitutions.is_empty() {
        return vec![InlineNode::raw(raw)];
    }
    let location = raw.location.clone();
    let nodes = process_raw_substitutions(raw, &substitutions, state);
    let mut nodes = finish_passthrough(nodes, &location, &substitutions, state);
    for node in &mut nodes {
        super::location_walk::walk_inline_nodes_mut(node, &mut |node| {
            if let InlineNode::Footnote(note) = node {
                state.finalize_footnote(note);
            }
        });
    }
    nodes
}

fn finish_passthrough<'a>(
    nodes: Vec<InlineNode<'a>>,
    location: &Location,
    substitutions: &[Substitution],
    state: &ParserState<'a>,
) -> Vec<InlineNode<'a>> {
    let late_attributes = SubstitutionPlan::from_substitutions(substitutions)
        .precedes(Substitution::Replacements, Substitution::Attributes);
    let edges = Edges {
        start: !late_attributes
            || nodes
                .first()
                .is_some_and(|node| node.location().absolute_start == location.absolute_start),
        end: !late_attributes
            || nodes
                .last()
                .is_some_and(|node| node.location().absolute_end == location.absolute_end),
    };
    finish_raw_nodes(nodes, state, edges, late_attributes)
}

pub(super) fn prepare_index_catalogs<'a>(nodes: &mut [InlineNode<'a>], state: &ParserState<'a>) {
    for node in nodes {
        super::location_walk::walk_inline_nodes_mut(node, &mut |node| {
            if let InlineNode::IndexTerm(term) = node {
                prepare_index_catalog(term, state);
            }
        });
    }
}

pub(super) fn prepare_index_catalog<'a>(term: &mut IndexTerm<'a>, state: &ParserState<'a>) {
    let Some(plan) = term.catalog_substitutions.take() else {
        return;
    };
    if term.catalog.is_none() && !index_catalog_needs_resolution(term, plan) {
        return;
    }
    let mut catalog = term
        .catalog
        .take()
        .unwrap_or_else(|| Box::new(term.clone()));
    catalog.catalog_substitutions = None;
    let mut substitutions = vec![Substitution::SpecialChars];
    if plan.precedes(Substitution::Replacements, Substitution::Macros) {
        substitutions.push(Substitution::Replacements);
    }
    catalog.for_each_label_mut(|nodes| {
        for node in &mut *nodes {
            crate::grammar::location_walk::walk_inline_nodes_mut(node, &mut |node| {
                if let InlineNode::Plain(plain) = node {
                    *node = InlineNode::raw(Raw {
                        metadata: None,
                        content: std::mem::take(&mut plain.content),
                        location: plain.location.clone(),
                        subs: if plain.escaped {
                            vec![Substitution::SpecialChars]
                        } else {
                            substitutions.clone()
                        },
                    });
                }
            });
        }
        *nodes = resolve_registered_text(take(nodes), state);
    });
    if catalog.kind != term.kind || catalog.relationship != term.relationship {
        term.catalog = Some(catalog);
    }
}

fn index_catalog_needs_resolution(term: &IndexTerm<'_>, plan: SubstitutionPlan) -> bool {
    let ordinary = plan.precedes(Substitution::Replacements, Substitution::Macros);
    let needs = |nodes: &[InlineNode<'_>]| {
        nodes
            .iter()
            .any(|node| index_label_needs_resolution(node.into(), ordinary))
    };
    std::iter::once(term.term())
        .chain(term.secondary())
        .chain(term.tertiary())
        .any(needs)
        || match &term.relationship {
            Some(crate::IndexTermRelationship::See { target }) => needs(target.inlines()),
            Some(crate::IndexTermRelationship::SeeAlso { targets }) => {
                targets.iter().any(|target| needs(target.inlines()))
            }
            None => false,
        }
}

fn index_label_needs_resolution(node: crate::ast::InlineRef<'_>, ordinary: bool) -> bool {
    if let crate::ast::InlineKind::Plain(text) = node.kind() {
        ordinary && !text.is_escaped() && has_candidate(text.text())
    } else if let crate::ast::InlineKind::Raw(raw) = node.kind() {
        raw.substitutions()
            .any(|substitution| substitution == Substitution::Replacements)
    } else {
        node.content_fields().any(|field| {
            field
                .content()
                .inlines()
                .any(|child| index_label_needs_resolution(child, ordinary))
        })
    }
}

pub(super) fn resolve_registered_text<'a>(
    nodes: Vec<InlineNode<'a>>,
    state: &ParserState<'a>,
) -> Vec<InlineNode<'a>> {
    let mut nodes = finish_raw_nodes(
        nodes,
        state,
        Edges {
            start: true,
            end: true,
        },
        false,
    );
    for node in &mut nodes {
        super::location_walk::walk_inline_nodes_mut(node, &mut |node| {
            if let InlineNode::Raw(raw) = node {
                raw.subs
                    .retain(|substitution| *substitution != Substitution::Replacements);
            }
        });
    }
    nodes
}

fn finish_raw_nodes<'a>(
    nodes: Vec<InlineNode<'a>>,
    state: &ParserState<'a>,
    edges: Edges,
    late_attributes: bool,
) -> Vec<InlineNode<'a>> {
    if state.inline_ctx.rules.contains(InlineRules::INDEX_CATALOG) {
        return nodes;
    }
    let mut result = Vec::with_capacity(nodes.len());
    let count = nodes.len();
    let mut nodes = nodes.into_iter().enumerate().peekable();
    while let Some((index, mut node)) = nodes.next() {
        if let InlineNode::Raw(raw) = node {
            let mut last = index;
            if matches!(nodes.peek(), Some((_, InlineNode::Raw(_)))) {
                let mut fragments = vec![*raw];
                while matches!(nodes.peek(), Some((_, InlineNode::Raw(_)))) {
                    if let Some((next, InlineNode::Raw(raw))) = nodes.next() {
                        last = next;
                        fragments.push(*raw);
                    }
                }
                let edges = Edges {
                    start: edges.start && index == 0,
                    end: edges.end && last + 1 == count,
                };
                result.extend(typography::resolve_fragments(
                    fragments,
                    state,
                    edges,
                    late_attributes,
                ));
            } else {
                let edges = Edges {
                    start: edges.start && index == 0,
                    end: edges.end && index + 1 == count,
                };
                result.extend(super::inlines::typography::resolve_raw(raw, state, edges));
            }
        } else {
            if let InlineNode::IndexTerm(index) = &mut node {
                let original = index.catalog.is_none().then(|| Box::new((**index).clone()));
                index.for_each_label_mut(|nodes| {
                    *nodes =
                        finish_raw_nodes(take(nodes), state, Edges::default(), late_attributes);
                });
                if let Some(original) = original
                    && (index.kind != original.kind || index.relationship != original.relationship)
                {
                    index.catalog = Some(original);
                }
            } else if !matches!(node, InlineNode::Footnote(_)) {
                for_each_inline_children(&mut node, &mut |nodes| {
                    *nodes =
                        finish_raw_nodes(take(nodes), state, Edges::default(), late_attributes);
                });
            }
            result.push(node);
        }
    }
    result
}

// Explicit character escaping can run either side of replacements. Keep
// their order without reinterpreting a value's quotes or macro syntax.
fn attribute_text_stages(plan: SubstitutionPlan) -> &'static [Substitution] {
    if !plan.precedes(Substitution::Attributes, Substitution::SpecialChars) {
        &[]
    } else if plan.precedes(Substitution::SpecialChars, Substitution::Replacements) {
        &[Substitution::SpecialChars, Substitution::Replacements]
    } else if plan.precedes(Substitution::Attributes, Substitution::Replacements) {
        &[Substitution::Replacements, Substitution::SpecialChars]
    } else {
        &[Substitution::SpecialChars]
    }
}

// A document value inserted by a declaration such as pass:a,q[{word}]
// still has its own escaping. Restore references without repeating
// the declaration's quotes, macros or other replacements.
fn profile_text_stages(
    outer: SubstitutionPlan,
    source: Option<&AttributeInlineSource>,
) -> &'static [Substitution] {
    let text = attribute_text_stages(outer);
    if text.is_empty()
        && outer.precedes(Substitution::Attributes, Substitution::Replacements)
        && source.is_some_and(|s| !s.references.is_empty())
    {
        &[Substitution::Replacements]
    } else {
        text
    }
}

fn process_intrinsic_attribute<'a>(
    raw: Raw<'a>,
    plan: SubstitutionPlan,
    state: &ParserState<'a>,
) -> Vec<InlineNode<'a>> {
    let remaining = attribute_text_stages(plan);
    if remaining.is_empty() {
        return vec![
            whole(
                state.intern_text(&raw.content),
                state.options.compatibility_mode,
                raw.location.clone(),
            )
            .map_or_else(|| InlineNode::raw(raw), InlineNode::CharacterReference),
        ];
    }
    // Replacement attributes keep formatting and macro syntax literal.
    resolve_registered_text(process_raw_substitutions(raw, remaining, state), state)
}

// A caller value or {amp} can occur inside an arrow, a URL or a label.
// Only the escaping changes at these boundaries. Later substitutions see
// all the text between two explicit profiles in one pass.
fn process_attribute_text<'a>(
    raw: &Raw<'a>,
    range: Range<usize>,
    scalars: &[AttributeInlineFragment],
    remaining: &[Substitution],
    state: &ParserState<'a>,
) -> Vec<InlineNode<'a>> {
    let mut nodes = Vec::new();
    let mut scalars = scalars.iter().peekable();
    let mut start = range.start;
    let mut escaping = None;
    for (offset, ch) in raw.content[range.clone()].match_indices(['&', '<', '>']) {
        let pos = range.start + offset;
        while scalars.next_if(|part| part.range.end <= pos).is_some() {}
        let count = if let Some(part) = scalars.peek()
            && part.range.start <= pos
            && let AttributeProfile::Text(count) = part.profile
        {
            count
        } else {
            1
        };
        if let Some(previous) = escaping.replace(count)
            && previous != count
        {
            // A leading escape or an arrow operator belongs with its reference.
            let end =
                if matches!(ch, "&" | ">") && raw.content[start..pos].ends_with(['\\', '-', '=']) {
                    pos - 1
                } else {
                    pos
                };
            push_raw_segment(
                &mut nodes,
                raw,
                start,
                end,
                vec![Substitution::SpecialChars; previous],
                state,
            );
            start = end;
        }
    }
    push_raw_segment(
        &mut nodes,
        raw,
        start,
        range.end,
        vec![Substitution::SpecialChars; escaping.unwrap_or_default()],
        state,
    );
    process_inline_stages(nodes, remaining, state, InlineRules::ATTRIBUTE_TEXT)
}

// An explicit passthrough can supply just the start of a reference. Join
// the suffix after its own substitutions, before the enclosing escape pass.
fn reference_boundary(content: &str, text: &str, end: usize, mode: CompatibilityMode) -> usize {
    let Some(amp) = text.rfind('&') else {
        return end;
    };
    let Some(start) = end.checked_sub(text.len() - amp) else {
        return end;
    };
    if content.get(start..end) != Some(&text[amp..]) {
        return end;
    }
    let mut tail = &content[start + 1..];
    let mut boundary = end;
    while let Some((_, length)) = character_reference_body(tail, mode) {
        let next = content.len() - tail.len() + length;
        // An underscore can start an XML name in Draft. Do not consume
        // a prepared emphasis span as the suffix of such a name.
        if next > boundary && content[boundary..next].contains('_') {
            break;
        }
        boundary = boundary.max(next);
        let Some(rest) = tail.strip_prefix("amp;") else {
            break;
        };
        tail = rest;
    }
    boundary
}

// A formatted value has already applied its own replacement rules. A
// later escaping stage can change character references, but it must not
// reinterpret literal text such as (C) inside a quotes-only value.
fn escape_attribute_nodes<'a>(
    mut nodes: Vec<InlineNode<'a>>,
    mut stages: &[Substitution],
    state: &ParserState<'a>,
) -> Vec<InlineNode<'a>> {
    while let Some((stage, following)) = stages.split_first() {
        nodes = apply_inline_stage(
            nodes,
            SubstitutionStage {
                active: std::slice::from_ref(stage),
                following,
                rules: InlineRules::empty(),
                references_only: true,
            },
            state,
            Edges::default(),
        );
        stages = following;
    }
    nodes
}

fn process_passthrough_stages<'a>(
    content: &'a str,
    passthrough: &InlinePassthrough<'a>,
    state: &ParserState<'a>,
    attribute_substitutions: SubstitutionPlan,
) -> Vec<InlineNode<'a>> {
    let raw = Raw {
        metadata: None,
        content: content.into(),
        location: passthrough_content_location(passthrough, content, state),
        subs: Vec::new(),
    };
    if passthrough.kind == PassthroughKind::AttributeRef
        && passthrough.substitutions.is_empty()
        && passthrough.attribute_fragments.is_empty()
    {
        return process_intrinsic_attribute(raw, attribute_substitutions, state);
    }
    if !passthrough.attribute_fragments.is_empty() {
        return process_profiled_value(content, &raw, passthrough, state, attribute_substitutions);
    }
    let substitutions = resolve_passthrough_substitutions(&passthrough.substitutions);
    if state.attribute_replay.is_some() && passthrough.kind == PassthroughKind::Macro {
        // This body occupies a marker in the enclosing declaration. Its
        // offsets are local even when it has no frozen references.
        return process_attribute_fragment(raw, &substitutions, None, state);
    }
    process_passthrough_body(raw, passthrough.kind, &substitutions, state)
}

// Whitespace between prepared fragments needs no structural parsing.
fn has_mixed_text(content: &str, fragments: &[AttributeInlineFragment]) -> bool {
    let mut previous = None;
    for fragment in fragments {
        if matches!(fragment.profile, AttributeProfile::Inline { .. }) {
            if !content[previous.unwrap_or(0)..fragment.range.start]
                .trim()
                .is_empty()
            {
                return true;
            }
            previous = Some(fragment.range.end);
        }
    }
    previous.is_some_and(|end| !content[end..].trim().is_empty())
}

fn attribute_pass(
    text: &str,
    fragments: Box<[AttributeInlineFragment]>,
    range: Range<usize>,
) -> InlinePassthrough<'_> {
    InlinePassthrough {
        attribute_fragments: fragments,
        text: Some(text.into()),
        substitutions: Vec::new(),
        location: Location {
            absolute_start: range.start,
            absolute_end: range.end,
            ..Location::default()
        },
        kind: PassthroughKind::AttributeRef,
    }
}

// Expose plain text to the surrounding grammar. A lone underscore, hash
// or tilde can belong to a target. Let the quote grammar decide when
// several markers could instead form a span.
fn visible_attribute_text<'a>(
    text: &'a str,
    before: &str,
    after: &str,
    profile: &AttributeProfile,
    url: bool,
    state: &ParserState<'a>,
) -> bool {
    let Some(substitutions) = target_substitutions(text, profile, Some(state)) else {
        return false;
    };
    if text.bytes().all(|b| b.is_ascii_alphanumeric())
        || literal_mailbox_part(text, before, after, substitutions)
    {
        return true;
    }
    // The value can end a line even when its alias continues on the same line.
    if text.ends_with(" +") && substitutions.contains(&Substitution::PostReplacements)
        || text.contains(['[', ']', '{', '}', '\\', '<', '\n', '\r', '\u{fffd}'])
        || !url
            && owns_autolink(
                text,
                before,
                after,
                substitutions.contains(&Substitution::Macros),
            )
        || text.contains("((")
        || text.contains(">>")
        || !url && text.contains('&') && (text.contains(';') || text.ends_with('&'))
        || has_candidate(text)
    {
        return false;
    }
    // A named path protects punctuation that the file grammar would
    // otherwise reject. A path suffix cannot start a bare mailbox.
    if before.starts_with("link:") || before.starts_with("image:") || before.starts_with("icon:") {
        return false;
    }
    if path_before_mailbox(text, after) {
        return false;
    }
    if !text.is_ascii() && url {
        return false;
    }
    plain_quote_text(text, state)
}

pub(super) fn plain_quote_text(text: &str, state: &ParserState<'_>) -> bool {
    if text.bytes().filter(|&b| quote_marker(b)).nth(1).is_none() {
        return true;
    }
    let (nodes, warnings) =
        parse_text_for_quotes_in(state.arena, text, state.options.nesting_limits);
    warnings.is_empty()
        && matches!(nodes.as_slice(), [InlineNode::Plain(plain)] if plain.content == text)
}

struct MixedAttribute<'a> {
    processed: ProcessedContent<'a>,
    scalars: Vec<AttributeInlineFragment>,
    literal_markers: Vec<ResolvedReference>,
}

// A marker already parsed as text cannot pair with one in another
// expansion when the outer quote stage runs.
fn protect_quote_markers(value: &str, offset: usize, markers: &mut Vec<ResolvedReference>) {
    for (i, _) in value.bytes().enumerate().filter(|&(_, b)| quote_marker(b)) {
        let start = offset + i;
        markers.push(ResolvedReference {
            start,
            end: start + 1,
            kind: ResolvedKind::QuoteMarker,
        });
    }
}

fn push_attribute_marker<'a>(
    text: &mut String,
    passes: &mut Vec<InlinePassthrough<'a>>,
    literals: &BTreeMap<usize, &'a str>,
    value: &'a str,
    part: AttributeInlineFragment,
) -> Option<()> {
    while let Some(literal) = literals.get(&passes.len()) {
        passes.push(attribute_pass(literal, Box::default(), 0..0));
    }
    let offset = text.len();
    write!(text, "���{}���", passes.len()).ok()?;
    passes.push(attribute_pass(value, Box::new([part]), offset..text.len()));
    Some(())
}

fn prepare_mixed_attribute<'a>(
    content: &'a str,
    fragments: &[AttributeInlineFragment],
    state: &ParserState<'a>,
    plan: SubstitutionPlan,
) -> Option<MixedAttribute<'a>> {
    let mode = state.options.compatibility_mode;
    let quotes = plan.precedes(Substitution::Attributes, Substitution::Quotes);
    let mut literal_markers = Vec::new();
    let references = plan.precedes(Substitution::Attributes, Substitution::Replacements);
    let escape_references = references && !attribute_text_stages(plan).is_empty();
    let mut words = content
        .match_indices(|c: char| c.is_whitespace() || c == '[')
        .peekable();
    let mut word_start = 0;
    let target_prefix = TargetPrefix::default();
    // Reserve only indices actually present in the input. A literal marker
    // must keep its spelling even if the same index would be assigned below.
    let literals: BTreeMap<_, _> = passthrough_markers(content)
        .map(|(range, index)| (index, &content[range]))
        .collect();
    let mut text = String::with_capacity(content.len());
    let mut prepared = Vec::new();
    let mut passes = Vec::new();
    let mut cursor = 0;
    for fragment in fragments {
        let start = fragment.range.start.max(cursor);
        let end = fragment.range.end;
        if start >= end {
            continue;
        }
        let value = &content[start..end];
        let visible = match &fragment.profile {
            AttributeProfile::Text(_) => true,
            AttributeProfile::Inline { substitutions, .. } if !substitutions.is_empty() => {
                while let Some((pos, space)) = words.next_if(|(pos, _)| *pos < start) {
                    word_start = pos + space.len();
                }
                let before = content[word_start..start]
                    .strip_prefix(['(', '<', '"'])
                    .unwrap_or(&content[word_start..start]);
                let recipient = TargetPrefix::is_recipient(before, content[end..].chars());
                !target_prefix.protects(&content[..start], value, recipient)
                    && visible_attribute_text(
                        value,
                        before,
                        &content[end..],
                        &fragment.profile,
                        target_prefix.in_url(),
                        state,
                    )
            }
            AttributeProfile::Inline { .. } => false,
        };
        if visible {
            let offset = text.len() + (start - cursor);
            if quotes && matches!(fragment.profile, AttributeProfile::Inline { .. }) {
                protect_quote_markers(value, offset, &mut literal_markers);
            }
            if value.contains(['&', '<', '>']) {
                exposed_text(
                    content,
                    fragment,
                    Some(state),
                    &(start..end),
                    offset,
                    |range, count| {
                        prepared.push(AttributeInlineFragment::text(range, count));
                    },
                );
            }
            continue;
        }

        // A character reference belongs to the piece with its ampersand.
        // Consume its suffix only once, even if it crosses several values.
        let start = if references {
            reference_boundary(content, &content[cursor..start], start, mode)
        } else {
            start
        };
        text.push_str(&content[cursor..start]);
        cursor = start;
        if start >= end {
            continue;
        }
        let mut part = fragment.clone();
        part.retain_slice(&(start..end), 0, &state.document_attributes);
        cursor = if escape_references {
            reference_boundary(content, &content[start..end], end, mode)
        } else {
            end
        };
        if start == 0 && cursor == content.len() {
            return None;
        }
        let value = &content[start..cursor];
        push_attribute_marker(&mut text, &mut passes, &literals, value, part)?;
    }
    text.push_str(&content[cursor..]);
    let mut processed =
        ProcessedContent::new(state.intern_str(&text).into(), passes, SourceMap::default());
    processed.attribute_substitutions = plan;
    Some(MixedAttribute {
        processed,
        scalars: prepared,
        literal_markers,
    })
}

// Ordinary text can wrap a prepared fragment in a link, a span, or a
// footnote. Keep the fragment opaque until the grammar reaches its slot.
fn process_mixed_attribute<'a>(
    start: usize,
    content: &'a str,
    fragments: &[AttributeInlineFragment],
    state: &ParserState<'a>,
    plan: SubstitutionPlan,
) -> Option<Vec<InlineNode<'a>>> {
    let remaining = plan.after(Substitution::Attributes);
    if !remaining.iter().any(|stage| {
        matches!(
            stage,
            Substitution::Macros | Substitution::Quotes | Substitution::Replacements
        )
    }) {
        return None;
    }
    let MixedAttribute {
        processed,
        scalars,
        literal_markers,
    } = prepare_mixed_attribute(content, fragments, state, plan)?;
    let text = state.intern_text(&processed.text);
    let mut child = ParserState::for_inline_parsing(text, state, state.inline_ctx);
    child.last_url_boundary = Some(state.move_url_boundary(start, 0));
    child.resolved_reference_ranges = literal_markers;
    let location = child.create_block_location(0, text.len(), 0);
    let processed = Rc::new(processed);
    child.attribute_replay = Some(Rc::clone(&processed));
    // All nested spans in the macro stage share the same marker table.
    child.attribute_passthroughs = processed.passthroughs.clone().into();
    let raw = Raw {
        metadata: None,
        content: text.into(),
        location: location.clone(),
        subs: Vec::new(),
    };
    let parsed = process_attribute_text(&raw, 0..text.len(), &scalars, &remaining, &child);
    child.attribute_replay = None;
    child.attribute_passthroughs = Rc::default();
    let nodes = map_inline_locations(&child, &processed, parsed, &location).ok()?;
    // A word outside the reference can complete an apostrophe or dash.
    Some(finish_replacement_stage(
        nodes,
        &child,
        Edges {
            start: true,
            end: true,
        },
    ))
}

fn process_profiled_value<'a>(
    content: &'a str,
    raw: &Raw<'a>,
    passthrough: &InlinePassthrough<'a>,
    state: &ParserState<'a>,
    attribute_substitutions: SubstitutionPlan,
) -> Vec<InlineNode<'a>> {
    let attribute = passthrough.kind == PassthroughKind::AttributeRef;
    let fragments = &passthrough.attribute_fragments;
    let mut nodes = if attribute
        && has_mixed_text(content, fragments)
        && let Some(mixed) = process_mixed_attribute(
            passthrough.location.absolute_start,
            content,
            fragments,
            state,
            attribute_substitutions,
        ) {
        mixed
    } else {
        process_profiled_parts(content, raw, passthrough, state, attribute_substitutions)
    };
    if attribute
        && attribute_substitutions
            .precedes(Substitution::Attributes, Substitution::PostReplacements)
        && content.contains(HARD_CONTINUATION)
    {
        resolve_attribute_continuations(&mut nodes, state);
    }
    // These characters replace one source reference, irrespective of the
    // retained text's length or the number of parsing profiles it contains.
    for node in &mut nodes {
        super::location_walk::walk_inline_locations_mut(node, &mut |location| {
            location.clone_from(&raw.location);
        });
    }
    nodes
}

fn process_profiled_parts<'a>(
    content: &'a str,
    raw: &Raw<'a>,
    passthrough: &InlinePassthrough<'a>,
    state: &ParserState<'a>,
    attribute_substitutions: SubstitutionPlan,
) -> Vec<InlineNode<'a>> {
    let mut nodes = Vec::new();
    let remaining = attribute_substitutions.after(Substitution::Attributes);
    let attribute = passthrough.kind == PassthroughKind::AttributeRef;
    let mode = state.options.compatibility_mode;
    let restore_references = attribute && remaining.contains(&Substitution::Replacements);
    let mut cursor = 0;
    let mut fragments = &*passthrough.attribute_fragments;
    loop {
        let count = fragments
            .iter()
            .take_while(|part| attribute && matches!(part.profile, AttributeProfile::Text(_)))
            .count();
        let (scalars, rest) = fragments.split_at(count);
        let mut end = rest.first().map_or(content.len(), |next| next.range.start);
        if cursor < end {
            if restore_references {
                end = reference_boundary(content, &content[cursor..end], end, mode);
            }
            if attribute {
                nodes.extend(process_attribute_text(
                    raw,
                    cursor..end,
                    scalars,
                    &remaining,
                    state,
                ));
            } else {
                nodes.extend(process_raw_substitutions(
                    Raw {
                        content: content[cursor..end].into(),
                        ..raw.clone()
                    },
                    &remaining,
                    state,
                ));
            }
            cursor = end;
        }
        let Some((fragment, following)) = rest.split_first() else {
            break;
        };
        fragments = following;
        // A reference can extend across several declarations. Keep
        // the rest of the last one, including its frozen references.
        let mut tail;
        let fragment = if cursor > fragment.range.start {
            if cursor >= fragment.range.end {
                continue;
            }
            tail = fragment.clone();
            tail.retain_slice(&(cursor..content.len()), cursor, &state.document_attributes);
            &tail
        } else {
            fragment
        };
        cursor = fragment.range.end;
        let text = &content[fragment.range.clone()];
        let part = Raw {
            content: text.into(),
            ..raw.clone()
        };
        let AttributeProfile::Inline {
            substitutions: stages,
            source,
        } = &fragment.profile
        else {
            nodes.push(InlineNode::raw(part));
            continue;
        };
        let text_stages = profile_text_stages(attribute_substitutions, source.as_deref());
        // A raw declaration can supply a character reference to the outer
        // replacement stage. Its own markup and inline pass:[] stay literal.
        if stages.is_empty()
            && restore_references
            && text_stages.is_empty()
            && let Some(references) = restore_raw_character_references(&part, &[], state)
        {
            nodes.extend(references);
            continue;
        }
        let mut inserted = process_attribute_fragment(part, stages, source.as_ref(), state);
        // An explicit escaping stage after attributes also applies to
        // prepared text next to formatting. Keep the formatting structured.
        if attribute && !text_stages.is_empty() && text.contains(['&', '<', '>']) {
            if stages.contains(&Substitution::Replacements) {
                inserted = finish_replacement_stage(inserted, state, Edges::default());
            }
            if restore_references && let Some(InlineNode::Raw(last)) = inserted.last_mut() {
                let end = reference_boundary(content, &last.content, cursor, mode);
                if cursor < end {
                    last.content.to_mut().push_str(&content[cursor..end]);
                    cursor = end;
                }
            }
            inserted = escape_attribute_nodes(inserted, text_stages, state);
        }
        nodes.extend(inserted);
    }
    nodes
}

const HARD_CONTINUATION: &str = " + \\\n";

// A formatted entry can omit post-replacements. At the reference, consume
// only its surviving continuations without reinterpreting the inserted text.
fn resolve_attribute_continuations<'a>(nodes: &mut Vec<InlineNode<'a>>, state: &ParserState<'a>) {
    let mut result = Vec::with_capacity(nodes.len());
    for mut node in take(nodes) {
        let InlineNode::Raw(raw) = node else {
            for_each_inline_children(&mut node, &mut |children| {
                resolve_attribute_continuations(children, state);
            });
            result.push(node);
            continue;
        };
        if !raw.content.contains(HARD_CONTINUATION) {
            result.push(InlineNode::Raw(raw));
            continue;
        }
        let mut cursor = 0;
        for (start, marker) in raw.content.match_indices(HARD_CONTINUATION) {
            push_raw_segment(&mut result, &raw, cursor, start, raw.subs.clone(), state);
            result.push(InlineNode::LineBreak(LineBreak {
                location: raw.location.clone(),
            }));
            cursor = start + marker.len();
        }
        push_raw_segment(
            &mut result,
            &raw,
            cursor,
            raw.content.len(),
            raw.subs.clone(),
            state,
        );
    }
    *nodes = result;
}

fn process_passthrough_body<'a>(
    raw: Raw<'a>,
    kind: PassthroughKind,
    substitutions: &[Substitution],
    state: &ParserState<'a>,
) -> Vec<InlineNode<'a>> {
    if kind != PassthroughKind::Macro || !raw.content.contains(r"\]") {
        return process_raw_substitutions(raw, substitutions, state);
    }
    let content = state.intern_text(&raw.content);

    // Remove bracket escapes before substitutions. Keep source fragments so
    // subsequent parsing can map nodes across each removed backslash.
    let mut fragments = Vec::new();
    let mut cursor = 0;
    for (start, _) in content.match_indices(r"\]") {
        push_raw_segment(&mut fragments, &raw, cursor, start, Vec::new(), state);
        fragments.push(InlineNode::raw(Raw {
            metadata: None,
            content: (&content[start + 1..start + 2]).into(),
            location: raw_segment_location(&raw, start, start + 2, state),
            subs: Vec::new(),
        }));
        cursor = start + 2;
    }
    push_raw_segment(
        &mut fragments,
        &raw,
        cursor,
        content.len(),
        Vec::new(),
        state,
    );
    process_inline_stages(fragments, substitutions, state, InlineRules::empty())
}

// An explicit declaration can insert text after its quotes or macros
// have already run. Check the rendered result before letting the
// text join an outer URL or address. Do not run these stages again.
pub(super) fn target_substitutions<'a>(
    text: &str,
    profile: &'a AttributeProfile,
    state: Option<&ParserState<'_>>,
) -> Option<&'a [Substitution]> {
    let AttributeProfile::Inline {
        substitutions,
        source,
    } = profile
    else {
        return None;
    };
    if substitutions.is_empty() {
        return None;
    }
    if let Some(source) = source {
        return plain_attribute_target(state?, text, source, substitutions, true).then_some(&[]);
    }
    Some(substitutions)
}

// A nested value can run quotes or macros before or after a reference.
// Test its saved declaration in isolation so rejected targets do not
// register footnotes, anchors, or warnings in the surrounding document.
pub(super) fn plain_attribute_target(
    state: &ParserState<'_>,
    text: &str,
    source: &Arc<AttributeInlineSource>,
    substitutions: &[Substitution],
    id: bool,
) -> bool {
    if text.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return true;
    }
    probe_attribute(state, source, substitutions, &Bump::new())
        .iter()
        .all(|node| {
            matches!(node, InlineNode::Plain(_) | InlineNode::CharacterReference(_))
                || matches!(node, InlineNode::Raw(raw) if !id || !has_replacement(&raw.content, &raw.subs))
                || !id && matches!(node, InlineNode::Autolink(_) | InlineNode::Symbol(_) | InlineNode::StandaloneCurvedApostrophe(_))
        })
}

fn probe_attribute<'a>(
    state: &'a ParserState<'_>,
    source: &'a Arc<AttributeInlineSource>,
    substitutions: &[Substitution],
    arena: &'a Bump,
) -> Vec<InlineNode<'a>> {
    probe_fragment(state, &source.text, Some(source), substitutions, arena)
}

fn probe_fragment<'a>(
    state: &'a ParserState<'_>,
    text: &'a str,
    source: Option<&Arc<AttributeInlineSource>>,
    substitutions: &[Substitution],
    arena: &'a Bump,
) -> Vec<InlineNode<'a>> {
    let mut probe = ParserState::isolated_inline(
        text,
        arena,
        state.options.clone(),
        state.document_attributes.clone(),
        Substitution::Macros,
    );
    probe.inline_depth = state.inline_depth;
    let raw = Raw {
        metadata: None,
        content: text.into(),
        location: probe.create_block_location(0, text.len(), 0),
        subs: Vec::new(),
    };
    process_attribute_fragment(raw, substitutions, source, &probe)
}

fn text_piece<'a>(node: &'a InlineNode<'_>) -> Option<(&'a str, usize)> {
    if let InlineNode::Plain(plain) = node {
        Some((&plain.content, 1))
    } else if let InlineNode::Raw(raw) = node {
        Some((&raw.content, special_char_count(raw)))
    } else {
        None
    }
}

// The last plain bytes can finish a link or character reference even
// when the declaration contains a formatted span before them.
fn plain_suffix<'n, 'a>(nodes: &'n [InlineNode<'a>]) -> (&'n [InlineNode<'a>], usize) {
    let mut length = 0;
    for (index, node) in nodes.iter().enumerate().rev() {
        let Some((text, _)) = text_piece(node) else {
            if matches!(node, InlineNode::CharacterReference(reference)
                if reference.kind() == CharacterReferenceKind::Named("amp"))
            {
                return (nodes.split_at(index).1, length + "&amp;".len());
            }
            return (nodes.split_at(index + 1).1, length);
        };
        length += text.len();
    }
    (nodes, length)
}

// A formatted span in the middle must not hide a plain word at either
// end. A saved declaration has already run its own quotes and macros.
pub(super) fn link_word_edges<'a>(
    profile: &'a AttributeProfile,
    state: Option<&ParserState<'_>>,
) -> Option<(&'a [Substitution], usize, usize)> {
    target_edges(profile, state, None)
}

pub(super) fn plain_close(value: &str, range: Range<usize>) -> Option<usize> {
    value[range.clone()].match_indices(']').find_map(|(i, _)| {
        let end = range.start + i;
        (!value[..end].ends_with('\\')).then_some(end)
    })
}

// A role or nested macro can consume the first bracket pair in
// a label. Only a closing bracket left in plain text ends the label.
pub(super) fn first_label_close(
    value: &str,
    start: usize,
    parts: &[AttributeInlineFragment],
    parser: Option<&ParserState<'_>>,
) -> Option<usize> {
    let mut close = plain_close(value, start..value.len())?;
    let Some(state) = parser else {
        return Some(close);
    };
    for part in parts {
        if part.range.start > close {
            break;
        }
        let begin = part.range.start.max(start);
        if part.range.end <= close || !value[begin..close].contains('[') {
            continue;
        }
        let AttributeProfile::Inline {
            substitutions,
            source,
        } = &part.profile
        else {
            break;
        };
        let text = &value[begin..part.range.end];
        let source = source.as_ref().filter(|_| begin == part.range.start);
        let declaration = source.map_or(text, |s| s.text.as_ref());
        let arena = Bump::new();
        let nodes = probe_fragment(state, declaration, source, substitutions, &arena);
        for node in &nodes {
            if let Some((piece, _)) = text_piece(node)
                && let Some(end) = plain_close(piece, 0..piece.len())
            {
                // Stored declarations can use a reference whose byte length
                // differs from its value at this occurrence.
                let offset = if text == declaration {
                    node.location().absolute_start
                } else {
                    text.find(piece)?
                };
                if text.as_bytes().get(offset + end) == Some(&b']') {
                    return Some(begin + offset + end);
                }
            }
        }
        close = plain_close(value, part.range.end..value.len())?;
    }
    Some(close)
}

// When the value supplies a possible label, its own quotes or macros
// may already have consumed the opening bracket as part of a span or anchor.
pub(super) fn target_edges<'a>(
    profile: &'a AttributeProfile,
    state: Option<&ParserState<'_>>,
    candidate: Option<&str>,
) -> Option<(&'a [Substitution], usize, usize)> {
    let AttributeProfile::Inline {
        substitutions,
        source,
    } = profile
    else {
        return None;
    };
    if substitutions.is_empty() {
        return None;
    }
    let Some(text) = source.as_ref().map(|s| s.text.as_ref()).or(candidate) else {
        return Some((substitutions, usize::MAX, usize::MAX));
    };
    let arena = Bump::new();
    let nodes = probe_fragment(state?, text, source.as_ref(), substitutions, &arena);
    let prefix = nodes
        .iter()
        .map_while(text_piece)
        .map(|(s, _)| s.len())
        .sum();
    let (_, suffix) = plain_suffix(&nodes);
    Some((
        if source.is_some() { &[] } else { substitutions },
        prefix,
        suffix,
    ))
}

// A reference already resolved by the declaration still occupies its
// original bytes. Continue through it to recover the escaping after it.
fn exposed_piece<'a>(
    node: &'a InlineNode<'_>,
    text: &'a str,
    mode: CompatibilityMode,
) -> Option<(&'a str, usize)> {
    if let InlineNode::CharacterReference(reference) = node {
        let (kind, length) = character_reference_body(text.strip_prefix('&')?, mode)?;
        return (kind == reference.kind()).then(|| (&text[..=length], 0));
    }
    text_piece(node)
}

// A plain word exposed to a link or span can mix literal bytes with
// references that have already undergone different escaping stages.
pub(super) fn exposed_text(
    value: &str,
    part: &AttributeInlineFragment,
    state: Option<&ParserState<'_>>,
    keep: &Range<usize>,
    offset: usize,
    mut emit: impl FnMut(Range<usize>, usize),
) {
    let start = part.range.start.max(keep.start);
    let end = part.range.end.min(keep.end);
    if start >= end {
        return;
    }
    let mut copy = |from: usize, to: usize, count| {
        let left = from.max(start);
        let right = to.min(end);
        if left < right {
            emit(
                offset + (left - keep.start)..offset + (right - keep.start),
                count,
            );
        }
    };
    let mut cursor = part.range.start;
    let count = match &part.profile {
        AttributeProfile::Text(count) => *count,
        AttributeProfile::Inline {
            substitutions,
            source,
        } => {
            if let (Some(source), Some(state)) = (source, state)
                && value[start..end].contains(['&', '<', '>'])
            {
                let arena = Bump::new();
                let nodes = probe_attribute(state, source, substitutions, &arena);
                let mut pieces = nodes.as_slice();
                if start > cursor {
                    let (suffix, length) = plain_suffix(pieces);
                    if (part.range.end - start..=part.range.len()).contains(&length)
                        && value.is_char_boundary(part.range.end - length)
                    {
                        cursor = part.range.end - length;
                        pieces = suffix;
                    }
                }
                for node in pieces {
                    let rest = &value[cursor..part.range.end];
                    let Some((text, count)) =
                        exposed_piece(node, rest, state.options.compatibility_mode)
                    else {
                        break;
                    };
                    if !rest.starts_with(text) {
                        break;
                    }
                    copy(cursor, cursor + text.len(), count);
                    cursor += text.len();
                    if cursor >= end {
                        return;
                    }
                }
            } else if source.is_none()
                && value[start..end].contains("&amp;")
                && SubstitutionPlan::from_substitutions(substitutions)
                    .precedes(Substitution::SpecialChars, Substitution::Replacements)
            {
                // The declaration already restored each unescaped &amp;.
                // A later reference can start at that same ampersand.
                for (index, reference) in value[start..end].match_indices("&amp;") {
                    let position = start + index;
                    if value[part.range.start..position].ends_with('\\') {
                        continue;
                    }
                    copy(cursor, position, 1);
                    cursor = position + reference.len();
                    copy(position, cursor, 0);
                }
            }
            usize::from(substitutions.contains(&Substitution::SpecialChars))
        }
    };
    copy(cursor, end, count);
}

fn process_attribute_fragment<'a>(
    raw: Raw<'a>,
    substitutions: &[Substitution],
    source: Option<&Arc<AttributeInlineSource>>,
    state: &ParserState<'a>,
) -> Vec<InlineNode<'a>> {
    let macros = substitutions.contains(&Substitution::Macros);
    if source.is_none() && !macros {
        return process_raw_substitutions(raw, substitutions, state);
    }
    let text = source.map_or_else(
        || state.intern_text(&raw.content),
        |source| state.intern_str(&source.text),
    );
    let mut child = ParserState::for_inline_parsing(text, state, state.inline_ctx);
    if let Some(source) = source {
        child.attribute_source = Some(Arc::clone(source));
    }
    let location = child.create_block_location(0, text.len(), 0);
    // The declaration owns the marker indices, including across nested
    // formatting. A fresh scan here would assign the same indices again.
    if macros {
        child.attribute_replay = Some(Rc::new(ProcessedContent::new(
            text.into(),
            source.map_or_else(Vec::new, |source| source.passthroughs.to_vec()),
            SourceMap::default(),
        )));
        child.attribute_passthroughs = Rc::default();
    }
    // The declaration already removed the bracket escapes of nested macros.
    let nodes = process_raw_substitutions(
        Raw {
            metadata: None,
            content: text.into(),
            location: location.clone(),
            subs: Vec::new(),
        },
        substitutions,
        &child,
    );
    if macros
        && let Some(processed) = &child.attribute_replay
        && !processed.passthroughs.is_empty()
    {
        return map_inline_locations(&child, processed, nodes, &location)
            .unwrap_or_else(|_| vec![InlineNode::raw(raw)]);
    }
    nodes
}

fn passthrough_content_location(
    passthrough: &InlinePassthrough<'_>,
    content: &str,
    state: &ParserState<'_>,
) -> Location {
    // Preprocessor ranges are half-open; published node locations are inclusive.
    let delimiter_len = match passthrough.kind {
        PassthroughKind::Macro | PassthroughKind::Single => 1,
        PassthroughKind::Double => 2,
        PassthroughKind::Triple => 3,
        PassthroughKind::AttributeRef => {
            return state.create_block_location(
                passthrough.location.absolute_start,
                passthrough.location.absolute_end,
                0,
            );
        }
    };
    let total_len = passthrough.location.absolute_end - passthrough.location.absolute_start;
    let prefix_len = total_len.saturating_sub(content.len() + delimiter_len);
    let absolute_start = passthrough.location.absolute_start + prefix_len;
    state.create_block_location(absolute_start, absolute_start + content.len(), 0)
}

fn process_raw_substitutions<'a>(
    raw: Raw<'a>,
    substitutions: &[Substitution],
    state: &ParserState<'a>,
) -> Vec<InlineNode<'a>> {
    process_inline_stages(
        vec![InlineNode::raw(raw)],
        substitutions,
        state,
        InlineRules::empty(),
    )
}

fn apply_raw_substitution<'a>(
    mut raw: Box<Raw<'a>>,
    substitution: Substitution,
    step: SubstitutionStage<'_>,
    state: &ParserState<'a>,
) -> Vec<InlineNode<'a>> {
    match substitution {
        Substitution::SpecialChars => {
            if raw.subs.last() != Some(&Substitution::SpecialChars)
                || raw.content.contains(['&', '<', '>'])
            {
                raw.subs.push(substitution);
            }
            vec![InlineNode::Raw(raw)]
        }
        Substitution::Replacements => {
            if !step.references_only && !raw.subs.contains(&Substitution::Replacements) {
                raw.subs.push(substitution);
            }
            if let Some(fragments) = restore_raw_character_references(&raw, step.following, state) {
                return fragments;
            }
            vec![InlineNode::Raw(raw)]
        }
        Substitution::Attributes => expand_raw_attributes(&raw, state),
        Substitution::Quotes | Substitution::Macros | Substitution::PostReplacements => {
            parse_raw_stage(
                *raw,
                SubstitutionPlan::only(substitution),
                state,
                InlineRules::empty(),
            )
        }
        // Passthroughs do not interpret callout markers. Group variants were
        // expanded before processing started.
        Substitution::Callouts | Substitution::Normal | Substitution::Verbatim => {
            vec![InlineNode::Raw(raw)]
        }
    }
}

fn is_encoded_arrow(text: &str, start: usize, end: usize) -> bool {
    match &text[start..end] {
        "&gt;" => start > 0 && matches!(text.as_bytes().get(start - 1), Some(b'-' | b'=')),
        "&lt;" => {
            matches!(text.as_bytes().get(end), Some(b'-' | b'='))
                || text[end..].starts_with("\\-&gt;")
                || text[end..].starts_with("\\=&gt;")
        }
        _ => false,
    }
}

fn restore_raw_character_references<'a>(
    raw: &Raw<'a>,
    following: &[Substitution],
    state: &ParserState<'a>,
) -> Option<Vec<InlineNode<'a>>> {
    let escaping = special_char_count(raw);
    if !raw.content.contains('&') && (escaping < 2 || !raw.content.contains(['<', '>'])) {
        return None;
    }
    let mut fragments = Vec::new();
    let mut cursor = 0;
    let subs = raw.subs.clone();
    for (amp, character) in raw
        .content
        .char_indices()
        .filter(|(_, c)| matches!(c, '&' | '<' | '>'))
    {
        if amp < cursor {
            continue;
        }
        let reference_end = (character == '&')
            .then(|| character_reference_end(&raw.content[amp..]))
            .flatten()
            .filter(|&len| {
                state.attribute_replay.is_none()
                    || passthrough_markers(&raw.content[amp..amp + len])
                        .next()
                        .is_none()
            });
        if reference_end.is_none() && escaping > 1 {
            push_raw_segment(&mut fragments, raw, cursor, amp, subs.clone(), state);
            push_raw_segment(
                &mut fragments,
                raw,
                amp,
                amp + 1,
                vec![Substitution::SpecialChars; escaping - 1],
                state,
            );
            cursor = amp + 1;
            continue;
        }
        let Some(length) = reference_end else {
            continue;
        };
        let end = amp + length;
        // Keep encoded arrow tokens together for deferred replacements. A prior
        // escape stage instead protects the authored reference from that rule.
        if is_encoded_arrow(&raw.content, amp, end) && escaping == 0 {
            continue;
        }
        let mut start = if amp > cursor && raw.content.as_bytes().get(amp - 1) == Some(&b'\\') {
            amp - 1
        } else {
            amp
        };
        let escaped = raw.content[start..end].starts_with('\\');
        let (prepared, escaping) = restore(
            &raw.content[start..end],
            escaping,
            state.options.compatibility_mode,
        );
        let mut prepared = prepared.into_owned();
        if prepared.starts_with('\\') {
            start = amp;
            prepared.remove(0);
        }

        let location = raw_segment_location(raw, start, end, state);
        if !escaped
            && escaping == 0
            && !following.contains(&Substitution::SpecialChars)
            && let Some(reference) = whole(
                state.intern_str(&prepared),
                state.options.compatibility_mode,
                location.clone(),
            )
        {
            push_raw_segment(&mut fragments, raw, cursor, start, subs.clone(), state);
            fragments.push(InlineNode::CharacterReference(reference));
            cursor = end;
            continue;
        }
        // Retain an escaping stage for literal references, but remove it from
        // restored ones so every converter sees the same active character.
        let (prepared, escaping) = super::character_references::literal(&prepared, escaping);
        let reference_subs = vec![Substitution::SpecialChars; escaping];
        push_raw_segment(&mut fragments, raw, cursor, start, subs.clone(), state);
        fragments.push(InlineNode::raw(Raw {
            metadata: None,
            content: state.intern_str(&prepared).into(),
            location,
            subs: reference_subs,
        }));
        cursor = end;
    }
    if fragments.is_empty() {
        return None;
    }
    push_raw_segment(&mut fragments, raw, cursor, raw.content.len(), subs, state);
    Some(fragments)
}

#[derive(Clone, Copy)]
struct SubstitutionStage<'a> {
    active: &'a [Substitution],
    following: &'a [Substitution],
    rules: InlineRules,
    references_only: bool,
}

fn process_inline_stages<'a>(
    mut nodes: Vec<InlineNode<'a>>,
    mut substitutions: &[Substitution],
    state: &ParserState<'a>,
    mut rules: InlineRules,
) -> Vec<InlineNode<'a>> {
    // Asciidoctor recognizes shorthand xrefs after special-character
    // substitution. Only this profile can enable it, even when a neighboring
    // reference already contains escaped text.
    let edges = Edges {
        start: true,
        end: true,
    };
    rules.set(
        InlineRules::LITERAL_ANGLES,
        state.options.compatibility_mode == CompatibilityMode::Asciidoctor
            && !rules.contains(InlineRules::ATTRIBUTE_TEXT),
    );
    while let Some((first, remaining)) = substitutions.split_first() {
        let (active, following) =
            if let [Substitution::Quotes, Substitution::Macros, remaining @ ..] = substitutions {
                (QUOTES_THEN_MACROS, remaining)
            } else {
                (std::slice::from_ref(first), remaining)
            };
        if *first == Substitution::SpecialChars {
            rules.remove(InlineRules::LITERAL_ANGLES);
        }
        // Parsing earlier spans can expose a footnote before preceding raw
        // text, or in a scalar that will be discarded. Register the surviving
        // notes in order before a later stage can copy an index label.
        let defer_notes = *first == Substitution::Macros
            && state.attribute_replay.is_some()
            && nodes
                .iter()
                .any(|node| matches!(node, InlineNode::Formatted(_)));
        rules.set(InlineRules::DEFER_FOOTNOTES, defer_notes);
        rules.set(
            InlineRules::LATE_SCALAR_ATTRIBUTES,
            state.attribute_source.is_some()
                && matches!(first, Substitution::Quotes | Substitution::Macros)
                && following.contains(&Substitution::Attributes),
        );
        nodes = apply_inline_stage(
            nodes,
            SubstitutionStage {
                active,
                following,
                rules,
                references_only: false,
            },
            state,
            edges,
        );
        if defer_notes {
            register_stage_footnotes(&mut nodes, state);
        }
        substitutions = following;
    }
    nodes
}

fn register_stage_footnotes<'a>(nodes: &mut [InlineNode<'a>], state: &ParserState<'a>) {
    for node in nodes {
        for_each_inline_children(node, &mut |children| {
            register_stage_footnotes(children, state);
        });
        state.register_footnote(node);
    }
}

// An attribute expansion can put the ampersand and its semicolon
// in different text nodes. Move only the validated suffix into the
// node that supplies the escaping. Keep the rest of the text intact.
fn complete_raw_reference(
    raw: &mut Raw<'_>,
    following: &mut [InlineNode<'_>],
    state: &ParserState<'_>,
) -> usize {
    let Some((_, name)) = raw.content.rsplit_once('&') else {
        return 0;
    };
    if following.is_empty() || name.contains(';') {
        return 0;
    }
    let prefix = name.len();
    let mut body = name.to_owned();
    for (index, node) in following.iter_mut().enumerate() {
        let InlineNode::Raw(next) = node else {
            break;
        };
        for (offset, ch) in next.content.char_indices() {
            if ch == ';' {
                body.push(ch);
                if character_reference_body(&body, state.options.compatibility_mode).is_none() {
                    return 0;
                }
                raw.content.to_mut().push_str(&body[prefix..]);
                let end = offset + 1;
                if end == next.content.len() {
                    return index + 1;
                }
                next.location = raw_segment_location(next, end, next.content.len(), state);
                next.content = sub_text(&next.content, end..next.content.len());
                return index;
            }
            if ch != '#' && !CharacterReference::name_continue(ch) {
                return 0;
            }
            body.push(ch);
        }
    }
    0
}

// A previous replacements step can leave a typed &amp; before
// the rest of a name. Rejoin it only if the next step sees a full
// reference. An isolated ampersand keeps its original node.
fn complete_attribute_reference<'a>(
    node: &mut InlineNode<'a>,
    following: &mut [InlineNode<'a>],
    state: &ParserState<'a>,
) -> usize {
    if let InlineNode::Raw(raw) = node {
        return complete_raw_reference(raw, following, state);
    }
    let InlineNode::CharacterReference(reference) = node else {
        return 0;
    };
    if reference.kind() != CharacterReferenceKind::Named("amp") || following.is_empty() {
        return 0;
    }
    let mut raw = Raw {
        metadata: None,
        content: "&".into(),
        location: reference.location.clone(),
        subs: vec![Substitution::SpecialChars],
    };
    let consumed = complete_raw_reference(&mut raw, following, state);
    if raw.content.len() > 1 {
        *node = InlineNode::raw(raw);
    }
    consumed
}

fn reference_text<'a>(reference: &CharacterReference<'a>, state: &ParserState<'a>) -> Raw<'a> {
    Raw {
        metadata: None,
        content: state
            .intern_fmt(format_args!("{}", reference.kind()))
            .into(),
        location: reference.location.clone(),
        subs: Vec::new(),
    }
}

fn apply_inline_stage<'a>(
    nodes: Vec<InlineNode<'a>>,
    step: SubstitutionStage<'_>,
    state: &ParserState<'a>,
    edges: Edges,
) -> Vec<InlineNode<'a>> {
    let Some(&substitution) = step.active.first() else {
        return nodes;
    };
    if matches!(substitution, Substitution::PostReplacements) {
        return process_post_replacements(nodes, step, state);
    }
    if matches!(substitution, Substitution::Quotes | Substitution::Macros) {
        let plan = SubstitutionPlan::from_substitutions(step.active);
        // A separate quote stage can leave a formatted span between the
        // opening and closing brackets of a macro label.
        let retain_spans = substitution == Substitution::Macros
            && state.attribute_replay.is_some()
            && nodes.iter().any(|node| {
                matches!(node, InlineNode::Raw(raw)
                if raw.content.contains('[') || raw.content.contains("<<"))
            });
        let mut result = Vec::with_capacity(nodes.len());
        let mut fragments = Vec::new();
        let mut nodes = nodes.into_iter();
        while let Some(mut node) = nodes.next() {
            if let Some((text, count)) =
                resolved_fragment_text(&node, nodes.as_slice(), retain_spans, state)
            {
                let mut resolved = vec![node];
                resolved.extend(nodes.by_ref().take(count));
                push_resolved_fragments(&mut fragments, text, resolved, step, state);
                continue;
            }
            if let InlineNode::Raw(raw) = node {
                fragments.push(TextFragment::Raw(*raw));
                continue;
            }
            if let InlineNode::Symbol(symbol) = node {
                fragments.push(TextFragment::Symbol {
                    text: Raw {
                        metadata: None,
                        content: symbol.kind.text().into(),
                        location: symbol.location,
                        subs: Vec::new(),
                    },
                    kind: symbol.kind,
                });
                continue;
            }
            if let InlineNode::CharacterReference(reference) = node {
                fragments.push(TextFragment::Resolved {
                    text: reference_text(&reference, state),
                    nodes: vec![InlineNode::CharacterReference(reference)],
                });
                continue;
            }
            result.extend(parse_raw_fragments(
                take(&mut fragments),
                plan,
                state,
                step.rules,
            ));
            process_inline_children(&mut node, step, state);
            result.push(node);
        }
        result.extend(parse_raw_fragments(fragments, plan, state, step.rules));
        return result;
    }

    let mut result = Vec::with_capacity(nodes.len());
    let mut nodes = nodes.into_iter();
    while let Some(mut node) = nodes.next() {
        if substitution == Substitution::Replacements
            && (step.references_only || state.attribute_source.is_some())
        {
            let consumed = complete_attribute_reference(&mut node, nodes.as_mut_slice(), state);
            if consumed > 0 {
                let _ = nodes.nth(consumed - 1);
            }
        }
        if let InlineNode::Raw(raw) = node {
            result.extend(apply_raw_substitution(raw, substitution, step, state));
        } else if step.references_only
            && substitution == Substitution::SpecialChars
            && let InlineNode::CharacterReference(reference) = node
        {
            // The declaration already restored this reference. A later
            // specialchars step in the paragraph escapes its ampersand.
            let mut raw = reference_text(&reference, state);
            raw.subs.push(Substitution::SpecialChars);
            result.push(InlineNode::raw(raw));
        } else {
            process_inline_children(&mut node, step, state);
            result.push(node);
        }
    }
    // Apostrophes and dashes depend on the words on both sides of a marker.
    let awaiting_profiles =
        step.rules.contains(InlineRules::ATTRIBUTE_TEXT) && state.attribute_replay.is_some();
    if substitution == Substitution::Replacements
        && !step.references_only
        && !awaiting_profiles
        && !step.following.is_empty()
        && !state.inline_ctx.rules.contains(InlineRules::INDEX_CATALOG)
    {
        finish_replacement_stage(result, state, edges)
    } else {
        result
    }
}

fn push_resolved_fragments<'a>(
    fragments: &mut Vec<TextFragment<'a>>,
    text: Raw<'a>,
    mut nodes: Vec<InlineNode<'a>>,
    step: SubstitutionStage<'_>,
    state: &ParserState<'a>,
) {
    // An escape can leave several raw slices with the same location.
    // Their text already excludes the consumed escape.
    if nodes.iter().all(|node| matches!(node, InlineNode::Raw(_))) {
        for node in nodes {
            if let InlineNode::Raw(raw) = node {
                fragments.push(TextFragment::Raw(*raw));
            }
        }
    } else {
        for child in &mut nodes {
            process_inline_children(child, step, state);
        }
        fragments.push(TextFragment::Resolved { text, nodes });
    }
}

// A later stage can wrap a resolved attribute node in a span or a label.
// The scalar gives macros their target and quotes their whitespace boundaries.
// The resolved range keeps its own delimiters out of the enclosing syntax.
fn resolved_fragment_text<'a>(
    first: &InlineNode<'a>,
    rest: &[InlineNode<'a>],
    retain_spans: bool,
    state: &ParserState<'a>,
) -> Option<(Raw<'a>, usize)> {
    let location = first.location();
    if matches!(first, InlineNode::Raw(_))
        && rest.first().is_none_or(|node| node.location() != location)
    {
        return None;
    }
    let end = state.source_step(location.absolute_end, RoundDirection::Forward);
    let reference = state.source_slice(location.absolute_start..end)?;
    let (text, count) = if let Some(name) = reference
        .strip_prefix('{')
        .and_then(|s| s.strip_suffix('}'))
    {
        let value = state.inline_attribute(name)?;
        if value.inline_fragments().is_empty() {
            return None;
        }
        // Every node from one expansion shares the location of its reference.
        // Keep its scalar spelling once, even when it supplies several spans.
        let count = rest
            .iter()
            .take_while(|node| node.location() == location)
            .count();
        (state.intern_str(value.as_str()?), count)
    } else if retain_spans && matches!(first, InlineNode::Formatted(_)) {
        (reference, 0)
    } else {
        return None;
    };
    Some((
        Raw {
            metadata: None,
            content: text.into(),
            location: location.clone(),
            subs: Vec::new(),
        },
        count,
    ))
}

fn finish_replacement_stage<'a>(
    nodes: Vec<InlineNode<'a>>,
    state: &ParserState<'a>,
    edges: Edges,
) -> Vec<InlineNode<'a>> {
    let count = nodes.len();
    let mut nodes = nodes.into_iter().enumerate().peekable();
    let mut result = Vec::with_capacity(count);
    while let Some((first, node)) = nodes.next() {
        let InlineNode::Raw(raw) = node else {
            result.push(node);
            continue;
        };
        let mut last = first;
        let mut fragments = vec![*raw];
        while matches!(nodes.peek(), Some((_, InlineNode::Raw(_)))) {
            if let Some((index, InlineNode::Raw(raw))) = nodes.next() {
                last = index;
                fragments.push(*raw);
            }
        }
        result.extend(typography::finish_replacement_stage(
            fragments,
            state,
            Edges {
                start: edges.start && first == 0,
                end: edges.end && last + 1 == count,
            },
        ));
    }
    result
}

fn process_post_replacements<'a>(
    nodes: Vec<InlineNode<'a>>,
    step: SubstitutionStage<'_>,
    state: &ParserState<'a>,
) -> Vec<InlineNode<'a>> {
    let mut staged = Vec::with_capacity(nodes.len());
    let count = nodes.len();
    for (index, mut node) in nodes.into_iter().enumerate() {
        if let InlineNode::Raw(raw) = node {
            // A reference can end in the middle of a line. Its enclosing
            // block owns the final line break.
            let mut rules = step.rules;
            rules.set(
                InlineRules::EOI_HARD_BREAK,
                index + 1 == count && !step.rules.contains(InlineRules::ATTRIBUTE_TEXT),
            );
            // A preceding URL or formatting span can use the entire
            // prefix of a prepared value, leaving only its hard break.
            if rules.contains(InlineRules::EOI_HARD_BREAK) && raw.content == " +" {
                staged.push(InlineNode::LineBreak(LineBreak {
                    location: raw.location,
                }));
                continue;
            }
            staged.extend(parse_raw_stage(
                *raw,
                SubstitutionPlan::only(Substitution::PostReplacements),
                state,
                rules,
            ));
        } else {
            process_inline_children(&mut node, step, state);
            staged.push(node);
        }
    }
    replace_cross_boundary_hardbreaks(staged, state)
}

fn replace_cross_boundary_hardbreaks<'a>(
    nodes: Vec<InlineNode<'a>>,
    state: &ParserState<'a>,
) -> Vec<InlineNode<'a>> {
    let mut result = Vec::with_capacity(nodes.len());
    let mut pending = None;

    for node in nodes {
        let InlineNode::Raw(right) = node else {
            if let Some(left) = pending.take() {
                result.push(InlineNode::Raw(left));
            }
            result.push(node);
            continue;
        };

        let Some(left) = pending.take() else {
            pending = Some(right);
            continue;
        };

        if is_cross_boundary_hardbreak(&result, &left, &right) {
            let location = cross_boundary_hardbreak_location(&result, &left, state);
            remove_cross_boundary_hardbreak_marker(&mut result, left, state);
            result.push(InlineNode::LineBreak(LineBreak { location }));
            pending = raw_without_first_byte(right, state);
        } else {
            result.push(InlineNode::Raw(left));
            pending = Some(right);
        }
    }

    if let Some(raw) = pending {
        result.push(InlineNode::Raw(raw));
    }
    result
}

fn is_cross_boundary_hardbreak(result: &[InlineNode<'_>], left: &Raw<'_>, right: &Raw<'_>) -> bool {
    if !left.content.ends_with('+') || !right.content.starts_with('\n') {
        return false;
    }
    left.content
        .strip_suffix('+')
        .and_then(|prefix| prefix.chars().next_back())
        .or_else(|| match result.last() {
            Some(InlineNode::Raw(raw)) => raw.content.chars().next_back(),
            _ => None,
        })
        == Some(' ')
}

fn remove_cross_boundary_hardbreak_marker<'a>(
    result: &mut Vec<InlineNode<'a>>,
    left: Box<Raw<'a>>,
    state: &ParserState<'_>,
) {
    if left.content.len() > 1 {
        if let Some(prefix) = raw_without_suffix(left, 2, state) {
            result.push(InlineNode::Raw(prefix));
        }
        return;
    }

    let Some(InlineNode::Raw(previous)) = result.pop() else {
        return;
    };
    if let Some(prefix) = raw_without_suffix(previous, 1, state) {
        result.push(InlineNode::Raw(prefix));
    }
}

fn raw_without_suffix<'a>(
    mut raw: Box<Raw<'a>>,
    suffix_len: usize,
    state: &ParserState<'_>,
) -> Option<Box<Raw<'a>>> {
    let end = raw.content.len().checked_sub(suffix_len)?;
    if end == 0 {
        return None;
    }
    raw.location = raw_segment_location(&raw, 0, end, state);
    raw.content = sub_text(&raw.content, ..end);
    Some(raw)
}

fn raw_without_first_byte<'a>(
    mut raw: Box<Raw<'a>>,
    state: &ParserState<'_>,
) -> Option<Box<Raw<'a>>> {
    if raw.content.len() <= 1 {
        return None;
    }
    raw.location = raw_segment_location(&raw, 1, raw.content.len(), state);
    raw.content = sub_text(&raw.content, 1..);
    Some(raw)
}

fn cross_boundary_hardbreak_location(
    preceding: &[InlineNode<'_>],
    left: &Raw<'_>,
    state: &ParserState<'_>,
) -> Location {
    let start = if left.content.len() > 1 {
        raw_segment_location(left, left.content.len() - 2, left.content.len(), state).absolute_start
    } else if let Some(InlineNode::Raw(previous)) = preceding.last() {
        raw_segment_location(
            previous,
            previous.content.len().saturating_sub(1),
            previous.content.len(),
            state,
        )
        .absolute_start
    } else {
        left.location.absolute_start
    };
    state.create_location(start, left.location.absolute_end)
}

fn process_inline_children<'a>(
    node: &mut InlineNode<'a>,
    step: SubstitutionStage<'_>,
    state: &ParserState<'a>,
) {
    macro_rules! process_content {
        ($value:expr) => {
            $value.content = apply_inline_stage(
                take($value.content.inlines_mut()),
                step,
                state,
                Edges::default(),
            )
            .into()
        };
    }

    node.for_each_content_attribute_mut(|nodes| {
        *nodes = apply_inline_stage(take(nodes), step, state, Edges::default());
    });
    match node {
        InlineNode::Formatted(value) => process_content!(value),
        InlineNode::IndexTerm(value) => {
            if value.catalog.is_none() {
                value.catalog = Some(Box::new((**value).clone()));
            }
            value.for_each_label_mut(|nodes| {
                *nodes = apply_inline_stage(take(nodes), step, state, Edges::default());
            });
        }
        InlineNode::UrlMacro(value) => {
            value.text = (apply_inline_stage(
                take(value.text.inlines_mut()),
                step,
                state,
                Edges::default(),
            ))
            .into();
        }
        InlineNode::Link(value) => {
            value.text = (apply_inline_stage(
                take(value.text.inlines_mut()),
                step,
                state,
                Edges::default(),
            ))
            .into();
        }
        InlineNode::Mailto(value) => {
            value.text = (apply_inline_stage(
                take(value.text.inlines_mut()),
                step,
                state,
                Edges::default(),
            ))
            .into();
        }
        InlineNode::CrossReference(value) => {
            value.text = (apply_inline_stage(
                take(value.text.inlines_mut()),
                step,
                state,
                Edges::default(),
            ))
            .into();
        }
        // Footnotes retain the body captured at the macro stage.
        InlineNode::Footnote(_)
        | InlineNode::Icon(_)
        | InlineNode::Image(_)
        | InlineNode::KeyboardShortcut(_)
        | InlineNode::Button(_)
        | InlineNode::MenuPath(_)
        | InlineNode::Autolink(_)
        | InlineNode::Passthrough(_)
        | InlineNode::Stem(_)
        | InlineNode::Extension(_)
        | InlineNode::Plain(_)
        | InlineNode::Raw(_)
        | InlineNode::Verbatim(_)
        | InlineNode::StandaloneCurvedApostrophe(_)
        | InlineNode::Symbol(_)
        | InlineNode::CharacterReference(_)
        | InlineNode::LineBreak(_)
        | InlineNode::Anchor(_)
        | InlineNode::Callout(_) => {}
    }
}

fn expand_raw_attributes<'a>(raw: &Raw<'a>, state: &ParserState<'a>) -> Vec<InlineNode<'a>> {
    let mut result = Vec::new();
    let mut cursor = 0;
    let mut copied_until = 0;
    // Driven by the finite set of braces; `cursor` only skips consumed ones.
    for (start, _) in raw.content.match_indices('{') {
        if start < cursor {
            continue;
        }
        let Some(relative_end) = raw.content[start + 1..].find('}') else {
            break;
        };
        let end = start + 1 + relative_end + 1;
        let name = &raw.content[start + 1..end - 1];
        if let Some((source_start, literal)) =
            escaped_raw_attribute_reference(raw, start, end, state)
        {
            push_raw_segment(
                &mut result,
                raw,
                copied_until,
                source_start,
                raw.subs.clone(),
                state,
            );
            result.push(literal);
            cursor = end;
            copied_until = end;
            continue;
        }
        if !is_reference_name(name) {
            continue;
        }

        let Some(resolved) = state.inline_attribute(name) else {
            cursor = end;
            continue;
        };
        push_raw_segment(
            &mut result,
            raw,
            copied_until,
            start,
            raw.subs.clone(),
            state,
        );
        let reference_location = raw_segment_location(raw, start, end, state);
        let mut value = String::new();
        let _ = resolved.write_text(&mut value);
        cursor = end;
        copied_until = end;
        if !resolved.inline_fragments().is_empty() {
            let passthrough = InlinePassthrough {
                attribute_fragments: resolved.inline_fragments().into(),
                text: Some(state.intern_str(&value).into()),
                substitutions: Vec::new(),
                // Passthrough input uses a half-open range, unlike inline nodes.
                location: state.create_location(
                    reference_location.absolute_start,
                    state.source_step(reference_location.absolute_end, RoundDirection::Forward),
                ),
                kind: PassthroughKind::AttributeRef,
            };
            let text = passthrough
                .text
                .as_ref()
                .map_or("", |text| state.intern_text(text));
            result.extend(process_passthrough(
                text,
                &passthrough,
                state,
                SubstitutionPlan::only(Substitution::Attributes),
            ));
            continue;
        }
        result.extend(expand_prepared_attribute(
            &value,
            resolved,
            reference_location,
            state,
        ));
    }
    push_raw_segment(
        &mut result,
        raw,
        copied_until,
        raw.content.len(),
        raw.subs.clone(),
        state,
    );
    result
}

fn expand_prepared_attribute<'a>(
    value: &str,
    resolved: &DocumentAttributeValue<'_>,
    location: crate::Location,
    state: &ParserState<'a>,
) -> Vec<InlineNode<'a>> {
    let mut result = Vec::new();
    let mut value_cursor = 0;
    // Prepared ranges have already undergone definition-time substitutions.
    // Only ordinary attribute text still needs its header escaping here.
    for fragment in resolved.text_fragments() {
        let range = &fragment.range;
        if value_cursor < range.start {
            result.push(InlineNode::raw(Raw {
                metadata: None,
                content: state.intern_str(&value[value_cursor..range.start]).into(),
                location: location.clone(),
                subs: vec![Substitution::SpecialChars],
            }));
        }
        result.push(InlineNode::raw(Raw {
            metadata: None,
            content: state.intern_str(&value[range.clone()]).into(),
            location: location.clone(),
            subs: vec![Substitution::SpecialChars; fragment.special_chars],
        }));
        value_cursor = range.end;
    }
    if value_cursor < value.len() {
        result.push(InlineNode::raw(Raw {
            metadata: None,
            content: state.intern_str(&value[value_cursor..]).into(),
            location,
            subs: vec![Substitution::SpecialChars],
        }));
    }
    result
}

fn escaped_raw_attribute_reference<'a>(
    raw: &Raw<'a>,
    start: usize,
    end: usize,
    state: &ParserState<'a>,
) -> Option<(usize, InlineNode<'a>)> {
    let name = &raw.content[start + 1..end - 1];
    let escaped_start = raw.content[..start].ends_with('\\');
    if !escaped_start && !name.ends_with('\\') {
        return None;
    }
    let name = name.strip_suffix('\\').unwrap_or(name);
    if !is_reference_name(name) {
        return None;
    }
    let source_start = start - usize::from(escaped_start);
    let literal = format!("{{{name}}}");
    Some((
        source_start,
        InlineNode::raw(Raw {
            metadata: None,
            content: state.intern_str(&literal).into(),
            location: raw_segment_location(raw, source_start, end, state),
            subs: raw.subs.clone(),
        }),
    ))
}

fn push_raw_segment<'a>(
    result: &mut Vec<InlineNode<'a>>,
    raw: &Raw<'a>,
    start: usize,
    end: usize,
    subs: Vec<Substitution>,
    state: &ParserState<'_>,
) {
    if start < end {
        result.push(InlineNode::raw(Raw {
            metadata: None,
            content: sub_text(&raw.content, start..end),
            location: raw_segment_location(raw, start, end, state),
            subs,
        }));
    }
}

fn raw_segment_location(
    raw: &Raw<'_>,
    start: usize,
    end: usize,
    state: &ParserState<'_>,
) -> Location {
    let Some(source_start) = raw_source_start(raw, state) else {
        // A generated fragment maps to the complete source reference that produced it.
        return raw.location.clone();
    };
    let start = if start == 0 {
        raw.location.absolute_start
    } else {
        source_start + start
    };
    state.create_block_location(start, source_start + end, 0)
}

fn raw_source_start(raw: &Raw<'_>, state: &ParserState<'_>) -> Option<usize> {
    let end = state.source_step(raw.location.absolute_end, RoundDirection::Forward);
    let original = state.source_slice(raw.location.absolute_start..end)?;
    let escapes = original.strip_suffix(&*raw.content)?;
    escapes
        .bytes()
        .all(|byte| byte == b'\\')
        .then_some(raw.location.absolute_start + escapes.len())
}

fn parse_raw_stage<'a>(
    raw: Raw<'a>,
    plan: SubstitutionPlan,
    state: &ParserState<'a>,
    mut rules: InlineRules,
) -> Vec<InlineNode<'a>> {
    if raw.content.is_empty() {
        return Vec::new();
    }

    let content = state.intern_text(&raw.content);
    let mut ranges = Vec::new();
    let mut raw_angle_ends = Vec::new();
    if rules.contains(InlineRules::ATTRIBUTE_TEXT) {
        if plan.enabled(Substitution::Macros) {
            collect_raw_angles(&raw, 0, &mut raw_angle_ends);
        }
        if state.options.compatibility_mode == CompatibilityMode::Asciidoctor {
            rules.set(InlineRules::LITERAL_ANGLES, special_char_count(&raw) != 1);
        }
        if content.contains("menu:") || content.contains('"') {
            protect_literal_delimiters(&raw, 0, &mut ranges);
        }
    }
    let Some((mut parsed, warnings)) =
        parse_raw_inlines(content, plan, state, ranges, raw_angle_ends, rules)
    else {
        return vec![InlineNode::raw(raw)];
    };
    for node in &mut parsed {
        convert_plain_to_raw_with_source(node, &raw.subs, Some(content));
        map_stage_locations(node, &raw, state);
    }
    for mut warning in warnings {
        if let Some(source) = &mut warning.location {
            let end = step_char(
                &raw.content,
                source.location.absolute_end,
                RoundDirection::Forward,
            );
            let location = raw_segment_location(&raw, source.location.absolute_start, end, state);
            *source = state.create_error_source_location(location);
        }
        state.add_warning(warning);
    }
    parsed
}

pub(super) fn special_char_count(raw: &Raw<'_>) -> usize {
    raw.subs
        .iter()
        .filter(|stage| **stage == Substitution::SpecialChars)
        .count()
}

fn collect_raw_angles(raw: &Raw<'_>, offset: usize, ends: &mut Vec<usize>) {
    if special_char_count(raw) == 0 {
        ends.extend(raw.content.match_indices('>').map(|(i, _)| offset + i + 1));
    }
}

// A shorthand cross-reference or a menu separator sees the escaped text.
// Keep the original bytes for output and mark only literal delimiters here.
fn protect_literal_delimiters(raw: &Raw<'_>, offset: usize, ranges: &mut Vec<ResolvedReference>) {
    let count = special_char_count(raw);
    for (pos, token) in raw.content.match_indices(['<', '>', '&']) {
        let literal = if token == "&" {
            count != 0 && raw.content[pos..].starts_with("&gt;")
        } else {
            count != 1
        };
        if literal {
            let start = offset + pos;
            ranges.push(ResolvedReference {
                start,
                end: start + 1,
                kind: ResolvedKind::Literal,
            });
        }
    }
}

fn parse_raw_inlines<'a>(
    content: &'a str,
    plan: SubstitutionPlan,
    state: &ParserState<'a>,
    resolved_reference_ranges: Vec<ResolvedReference>,
    raw_angle_ends: Vec<usize>,
    stage_rules: InlineRules,
) -> Option<(Vec<InlineNode<'a>>, Vec<Warning>)> {
    let mut rules = state.inline_ctx.rules;
    // Text inserted after the macro stage cannot carry an escape
    // for the enclosing label, even inside a new formatting span.
    if state
        .inline_ctx
        .substitutions
        .precedes(Substitution::Macros, Substitution::Attributes)
    {
        rules.remove(InlineRules::BRACKET_LABEL);
    }
    rules.remove(
        InlineRules::LITERAL_ANGLES
            | InlineRules::HARD_BREAKS
            | InlineRules::EOI_HARD_BREAK
            | InlineRules::LATE_SCALAR_ATTRIBUTES
            | InlineRules::ATTRIBUTE_TEXT,
    );
    rules.insert(stage_rules);
    // A link label disables bare links even inside an expanded value.
    let autolinks = !stage_rules.contains(InlineRules::ATTRIBUTE_TEXT)
        || state.inline_ctx.rules.contains(InlineRules::AUTOLINKS);
    rules.set(
        InlineRules::AUTOLINKS,
        autolinks && plan.enabled(Substitution::Macros),
    );
    let inline_ctx = InlineContext {
        offset: 0,
        substitutions: plan,
        rules,
    };
    let mut child = ParserState::for_inline_parsing(content, state, inline_ctx);
    if stage_rules.contains(InlineRules::ATTRIBUTE_TEXT) {
        child.attribute_value_ranges.push(0..content.len());
        child.raw_angle_ends = raw_angle_ends;
        if plan.enabled(Substitution::Macros) && child.attribute_replay.is_some() {
            if state.input.starts_with(content) {
                child.last_url_boundary = state.last_url_boundary;
            }
            child.inline_ctx.substitutions =
                SubstitutionPlan::from_substitutions(if plan.enabled(Substitution::Quotes) {
                    &[
                        Substitution::Attributes,
                        Substitution::Quotes,
                        Substitution::Macros,
                    ]
                } else {
                    &[Substitution::Attributes, Substitution::Macros]
                });
        } else {
            child.attribute_passthroughs = Rc::default();
        }
    }
    if !resolved_reference_ranges.is_empty() {
        if stage_rules.contains(InlineRules::ATTRIBUTE_TEXT)
            && !child.resolved_reference_ranges.is_empty()
        {
            child
                .resolved_reference_ranges
                .extend(resolved_reference_ranges);
            child
                .resolved_reference_ranges
                .sort_unstable_by_key(|r| r.start);
        } else {
            child.resolved_reference_ranges = resolved_reference_ranges;
        }
    }

    let parsed = if plan.enabled(Substitution::Quotes) && !plan.enabled(Substitution::Macros) {
        parse_nested_inlines(content, &mut child, inline_parser::quotes_only_inlines)
    } else {
        parse_nested_inlines(content, &mut child, inline_parser::inlines)
    };
    let warnings = child.take_inline_warnings();
    parsed.ok().map(|nodes| (nodes, warnings))
}

fn map_stage_locations(node: &mut InlineNode<'_>, raw: &Raw<'_>, state: &ParserState<'_>) {
    super::location_walk::walk_inline_locations_mut(node, &mut |location| {
        let end = step_char(&raw.content, location.absolute_end, RoundDirection::Forward);
        *location = raw_segment_location(raw, location.absolute_start, end, state);
    });
}

// Attribute expansion splits raw text to retain its escaping rules. A later
// structural stage must still recognize syntax across those fragment boundaries.
fn parse_raw_fragments<'a>(
    fragments: Vec<TextFragment<'a>>,
    plan: SubstitutionPlan,
    state: &ParserState<'a>,
    rules: InlineRules,
) -> Vec<InlineNode<'a>> {
    if fragments.len() <= 1 {
        return fragments
            .into_iter()
            .flat_map(|fragment| match fragment {
                TextFragment::Raw(raw) => parse_raw_stage(raw, plan, state, rules),
                resolved @ (TextFragment::Symbol { .. } | TextFragment::Resolved { .. }) => {
                    resolved.into_nodes()
                }
            })
            .collect();
    }
    let text: String = fragments
        .iter()
        .map(|fragment| &*fragment.as_raw().content)
        .collect();
    let text = state.intern_str(&text);
    let mut cursor = 0;
    let protect_delimiters = rules.contains(InlineRules::ATTRIBUTE_TEXT)
        && (text.contains("<<") || text.contains("menu:") || text.contains('"'));
    let mut resolved_reference_ranges = Vec::new();
    let mut raw_angle_ends = Vec::new();
    for fragment in &fragments {
        let start = cursor;
        cursor += fragment.as_raw().content.len();
        if let TextFragment::Resolved { nodes, .. } = fragment {
            resolved_reference_ranges.push(ResolvedReference {
                start,
                end: cursor,
                kind: if matches!(nodes.as_slice(), [InlineNode::CharacterReference(_)]) {
                    ResolvedKind::Literal
                } else {
                    ResolvedKind::Formatted
                },
            });
        } else {
            let raw = fragment.as_raw();
            if rules.contains(InlineRules::ATTRIBUTE_TEXT) && plan.enabled(Substitution::Macros) {
                collect_raw_angles(raw, start, &mut raw_angle_ends);
            }
            if protect_delimiters {
                protect_literal_delimiters(raw, start, &mut resolved_reference_ranges);
            }
            if rules.contains(InlineRules::ATTRIBUTE_TEXT)
                && plan.enabled(Substitution::Quotes)
                && !state.resolved_reference_ranges.is_empty()
                && let Some(base) = raw_source_start(raw, state)
            {
                let markers = state.resolved_references_in(base..base + raw.content.len());
                resolved_reference_ranges.extend(
                    markers
                        .filter(|r| r.kind == ResolvedKind::QuoteMarker && r.start >= base)
                        .map(|r| {
                            let start = start + (r.start - base);
                            ResolvedReference {
                                start,
                                end: start + 1,
                                ..*r
                            }
                        }),
                );
            }
        }
    }
    if protect_delimiters && !state.resolved_reference_ranges.is_empty() {
        resolved_reference_ranges.sort_unstable_by_key(|range| range.start);
    }
    let Some((nodes, warnings)) = parse_raw_inlines(
        text,
        plan,
        state,
        resolved_reference_ranges,
        raw_angle_ends,
        rules,
    ) else {
        return fragments
            .into_iter()
            .flat_map(TextFragment::into_nodes)
            .collect();
    };
    restore_fragment_nodes(nodes, warnings, &fragments, text, state)
}

fn restore_fragment_nodes<'a>(
    nodes: Vec<InlineNode<'a>>,
    warnings: Vec<Warning>,
    fragments: &[TextFragment<'a>],
    text: &'a str,
    state: &ParserState<'a>,
) -> Vec<InlineNode<'a>> {
    let mut offset = 0;
    let spans: Vec<_> = fragments
        .iter()
        .map(|fragment| {
            let raw = fragment.as_raw();
            let start = offset;
            offset += raw.content.len();
            (start..offset, raw)
        })
        .collect();
    let mut nodes = restore_fragment_substitutions(nodes, &spans, text, fragments);
    for node in &mut nodes {
        super::location_walk::walk_inline_locations_mut(node, &mut |location| {
            location.absolute_start =
                fragment_offset(location.absolute_start, &spans, false, state);
            location.absolute_end = fragment_offset(location.absolute_end, &spans, true, state);
            location.start = state.source_position(location.absolute_start);
            location.end = state.source_position(location.absolute_end);
        });
    }
    for mut warning in warnings {
        if let Some(source) = &mut warning.location {
            let start = fragment_offset(source.location.absolute_start, &spans, false, state);
            let end = fragment_offset(source.location.absolute_end, &spans, true, state);
            *source = state.create_error_source_location(state.create_location(start, end));
        }
        state.add_warning(warning);
    }
    nodes
}

fn fragment_offset(
    offset: usize,
    fragments: &[(Range<usize>, &Raw<'_>)],
    end: bool,
    state: &ParserState<'_>,
) -> usize {
    let index = fragments.partition_point(|(span, _)| span.end <= offset);
    let Some((span, raw)) = fragments.get(index).or_else(|| fragments.last()) else {
        return offset;
    };
    let relative = offset.saturating_sub(span.start).min(span.len());
    if let Some(start) = raw_source_start(raw, state) {
        if relative == 0 && !end {
            raw.location.absolute_start
        } else {
            start + relative
        }
    } else if end {
        raw.location.absolute_end
    } else {
        raw.location.absolute_start
    }
}

// A rejected link can split a resolved value at its first space. Rejoin
// adjacent plain slices only while they still match the combined input.
fn complete_reference<'a>(
    raw: &mut Plain<'a>,
    start: usize,
    reference_end: usize,
    text: &'a str,
    following: &mut Peekable<impl Iterator<Item = InlineNode<'a>>>,
) {
    let mut end = start + raw.content.len();
    if text.get(start..end) != Some(&raw.content) {
        return;
    }
    while end < reference_end
        && let Some(InlineNode::Plain(next)) = following.peek()
        && next.location.absolute_start == end
        && text.get(end..end + next.content.len()) == Some(&next.content)
    {
        end += next.content.len();
        raw.content = text[start..end].into();
        following.next();
    }
}

fn restore_fragment_substitutions<'a>(
    nodes: Vec<InlineNode<'a>>,
    fragments: &[(Range<usize>, &Raw<'a>)],
    text: &'a str,
    sources: &[TextFragment<'a>],
) -> Vec<InlineNode<'a>> {
    let mut result = Vec::with_capacity(nodes.len());
    let mut nodes = nodes.into_iter().peekable();
    while let Some(mut node) = nodes.next() {
        // A raw node already has its own substitutions, even when that
        // list is empty. Only plain text inherits the source fragment's list.
        if let InlineNode::Plain(raw) = &mut node {
            let original_start = raw.location.absolute_start;
            // Escaped macro text no longer contains its leading backslash.
            let start = text
                .get(
                    original_start
                        ..step_char(text, raw.location.absolute_end, RoundDirection::Forward),
                )
                .and_then(|source| source.find(&*raw.content))
                .map_or(original_start, |offset| original_start + offset);
            let mut end = start + raw.content.len();
            let first = fragments.partition_point(|(span, _)| span.end <= start);
            for (index, (span, fragment)) in fragments.iter().enumerate().skip(first) {
                if span.start >= end {
                    break;
                }
                if start <= span.start
                    && end < span.end
                    && matches!(sources.get(index), Some(TextFragment::Resolved { .. }))
                {
                    complete_reference(raw, start, span.end, text, &mut nodes);
                    end = start + raw.content.len();
                }
                let left = start.max(span.start);
                let right = end.min(span.end);
                if left < right {
                    if let Some(TextFragment::Resolved { nodes, .. }) = sources.get(index)
                        && left == span.start
                        && right == span.end
                    {
                        for mut node in nodes.iter().cloned() {
                            super::location_walk::walk_inline_locations_mut(
                                &mut node,
                                &mut |location| {
                                    location.absolute_start = span.start;
                                    location.absolute_end =
                                        step_char(text, span.end, RoundDirection::Backward);
                                },
                            );
                            result.push(node);
                        }
                    } else if let Some(TextFragment::Symbol { kind, .. }) = sources.get(index) {
                        result.push(InlineNode::Symbol(Symbol {
                            kind: *kind,
                            location: Location {
                                absolute_start: span.start,
                                absolute_end: step_char(text, span.end, RoundDirection::Backward),
                                ..raw.location.clone()
                            },
                        }));
                    } else {
                        // Recovery text such as an unresolved footnote can
                        // have a different byte layout. Round both sides of
                        // each shared cut in the same direction.
                        let cut = |offset| {
                            snap_to_boundary(&raw.content, offset - start, RoundDirection::Forward)
                        };
                        let range = cut(left)..cut(right);
                        if range.is_empty() {
                            continue;
                        }
                        result.push(InlineNode::raw(Raw {
                            metadata: None,
                            content: sub_text(&raw.content, range),
                            location: Location {
                                absolute_start: if left == start { original_start } else { left },
                                absolute_end: step_char(text, right, RoundDirection::Backward),
                                ..raw.location.clone()
                            },
                            subs: fragment.subs.clone(),
                        }));
                    }
                }
            }
            continue;
        }
        for_each_inline_children(&mut node, &mut |children| {
            *children = restore_fragment_substitutions(take(children), fragments, text, sources);
        });
        result.push(node);
    }
    result
}

pub(super) fn convert_plain_to_raw(node: &mut InlineNode<'_>, subs: &[Substitution]) {
    convert_plain_to_raw_with_source(node, subs, None);
}

fn convert_plain_to_raw_with_source(
    node: &mut InlineNode<'_>,
    subs: &[Substitution],
    source: Option<&str>,
) {
    if let InlineNode::Plain(plain) = node {
        if let Some(source) = source {
            let start = plain.location.absolute_start;
            let end = start + plain.content.len();
            if source.get(start..end) == Some(&plain.content) {
                plain.location.absolute_end = step_char(source, end, RoundDirection::Backward);
            }
        }
        *node = InlineNode::raw(Raw {
            metadata: None,
            content: std::mem::take(&mut plain.content),
            location: plain.location.clone(),
            subs: subs.to_vec(),
        });
        return;
    }
    for_each_inline_children(node, &mut |children| {
        for child in children {
            convert_plain_to_raw_with_source(child, subs, source);
        }
    });
}

fn for_each_inline_children<'a>(
    node: &mut InlineNode<'a>,
    visit: &mut impl FnMut(&mut Vec<InlineNode<'a>>),
) {
    node.for_each_content_attribute_mut(&mut *visit);
    match node {
        InlineNode::Formatted(value) => visit(value.content.inlines_mut()),
        InlineNode::Footnote(value) => {
            if let Some(content) = &mut value.content {
                visit(Arc::make_mut(content).inlines_mut());
            }
        }
        InlineNode::UrlMacro(value) => visit(value.text.inlines_mut()),
        InlineNode::Link(value) => visit(value.text.inlines_mut()),
        InlineNode::Mailto(value) => visit(value.text.inlines_mut()),
        InlineNode::CrossReference(value) => visit(value.text.inlines_mut()),
        InlineNode::IndexTerm(value) => {
            value.for_each_label_mut(&mut *visit);
            if let Some(catalog) = &mut value.catalog {
                catalog.for_each_label_mut(&mut *visit);
            }
        }
        InlineNode::Icon(_)
        | InlineNode::Image(_)
        | InlineNode::KeyboardShortcut(_)
        | InlineNode::Button(_)
        | InlineNode::MenuPath(_)
        | InlineNode::Autolink(_)
        | InlineNode::Passthrough(_)
        | InlineNode::Stem(_)
        | InlineNode::Extension(_)
        | InlineNode::Plain(_)
        | InlineNode::Raw(_)
        | InlineNode::Verbatim(_)
        | InlineNode::StandaloneCurvedApostrophe(_)
        | InlineNode::Symbol(_)
        | InlineNode::CharacterReference(_)
        | InlineNode::LineBreak(_)
        | InlineNode::Anchor(_)
        | InlineNode::Callout(_) => {}
    }
}

/// Parse text for inline formatting markup (bold, italic, monospace, etc.).
///
/// Read the parsed nodes with `content().inlines()`. At the nesting limit,
/// the parser preserves the remaining text and adds a warning to the result.
///
/// # Supported Patterns
///
/// - `*bold*` and `**bold**` (constrained/unconstrained)
/// - `_italic_` and `__italic__`
/// - `` `monospace` `` and ``` ``monospace`` ```
/// - `^superscript^` and `~subscript~`
/// - `#highlight#` and `##highlight##`
/// - `` "`curved quotes`" `` and `` '`curved apostrophe`' ``
///
/// # Example
///
/// ```
/// use acdc_parser::parse_inline_formatting;
///
/// let parsed = parse_inline_formatting("This has *bold* text.");
/// assert_eq!(parsed.content().inlines().count(), 3); // "This has ", Bold("bold"), " text."
/// ```
pub fn parse_inline_formatting(content: &str) -> ParseInlineResult {
    parse_inline_formatting_with_limits(content, crate::NestingLimits::default())
}

/// Parse inline formatting with a caller-supplied inline depth limit.
/// This formatting-only entry point uses the `inline` field of [`crate::NestingLimits`].
pub fn parse_inline_formatting_with_limits(
    content: &str,
    limits: crate::NestingLimits,
) -> ParseInlineResult {
    let owner = OwnedInput::new(content.into());
    ParseInlineResult::from_infallible(owner, |owner, arena| {
        parse_text_for_quotes_in(arena, &owner.source, limits)
    })
}

fn quote_marker(b: u8) -> bool {
    matches!(b, b'*' | b'_' | b'`' | b'#' | b'^' | b'~' | b'"' | b'\'')
}

/// Arena-parameterized variant for internal callers that already have an
/// arena threaded through `ParserState`. Avoids the per-call `Bump`
/// allocation that the public entry point does.
pub(super) fn parse_text_for_quotes_in<'a>(
    arena: &'a Bump,
    content: &'a str,
    limits: crate::NestingLimits,
) -> (Vec<InlineNode<'a>>, Vec<Warning>) {
    if content.is_empty() {
        return (Vec::new(), Vec::new());
    }

    // Fast path: if content has no formatting markers, return as plain text
    // without creating a ParserState or invoking the PEG parser.
    // Covers ~87% of calls in typical documents.
    let plain_text = || {
        vec![InlineNode::Plain(Plain {
            content: content.into(),
            location: Location::default(),
            escaped: false,
        })]
    };
    if !content.bytes().any(quote_marker) {
        return (plain_text(), Vec::new());
    }

    let mut state = ParserState::new_quotes_only(content, arena, limits);
    let nodes = parse_nested_inlines(content, &mut state, inline_parser::quotes_only_inlines)
        .unwrap_or_else(|_| {
            tracing::warn!(
                input_len = content.len(),
                "quotes-only PEG parse failed, falling back to plain text"
            );
            plain_text()
        });
    (nodes, state.take_inline_warnings())
}

/// Locate a text fragment using byte offsets and the document's line map.
fn plain_text_at<'a>(
    text: &'a str,
    base_location: &Location,
    offset: usize,
    state: &ParserState<'_>,
) -> InlineNode<'a> {
    let start = base_location.absolute_start + offset;
    InlineNode::Plain(Plain {
        content: text.into(),
        location: state.create_block_location(start, start + text.len(), 0),
        escaped: false,
    })
}

/// Process passthrough placeholders in content, returning expanded `InlineNode`s.
///
/// This function handles the multi-pass parsing needed for passthroughs with quote substitutions.
/// It splits the content around placeholders and processes each passthrough according to its
/// substitution settings.
pub(super) fn process_passthrough_placeholders<'a>(
    content: &'a str,
    processed: &ProcessedContent<'a>,
    state: &ParserState<'a>,
    base_location: &Location,
) -> Vec<InlineNode<'a>> {
    // A formatted child can contain just one marker from a large entry.
    // Read the indices in this slice, including gaps left by dropped lines.
    let mut result = Vec::new();
    let mut cursor = 0;
    let mut source_offset = 0;
    for (range, index) in passthrough_markers(content) {
        let Some(passthrough) = processed.passthroughs.get(index) else {
            continue;
        };
        if range.start < cursor {
            continue;
        }
        if cursor < range.start {
            result.push(plain_text_at(
                &content[cursor..range.start],
                base_location,
                source_offset,
                state,
            ));
        }
        if let Some(text) = &passthrough.text {
            result.extend(process_passthrough(
                state.intern_text(text),
                passthrough,
                state,
                processed.attribute_substitutions,
            ));
        }
        cursor = range.end;
        source_offset = passthrough
            .location
            .absolute_end
            .saturating_sub(base_location.absolute_start);
    }
    if cursor < content.len() {
        result.push(plain_text_at(
            &content[cursor..],
            base_location,
            source_offset,
            state,
        ));
    }

    // Clamp all locations to valid bounds within the input string
    for node in &mut result {
        clamp_inline_node_locations(node, state);
    }

    // Merge adjacent plain text nodes
    merge_adjacent_plain_text_nodes(state, result)
}

/// Merge plain text only when its source ranges are contiguous.
/// Arena-interns the concatenated content so the merged node keeps lifetime `'a`.
fn merge_adjacent_plain_text_nodes<'a>(
    state: &ParserState<'a>,
    nodes: Vec<InlineNode<'a>>,
) -> Vec<InlineNode<'a>> {
    // Worst case: no merges possible, so the output matches the input length.
    let mut result: Vec<InlineNode<'a>> = Vec::with_capacity(nodes.len());

    for node in nodes {
        match (result.last_mut(), node) {
            (Some(InlineNode::Plain(last_plain)), InlineNode::Plain(current_plain))
                if last_plain.escaped == current_plain.escaped
                    && state
                        .source_step(last_plain.location.absolute_end, RoundDirection::Forward)
                        == current_plain.location.absolute_start =>
            {
                // Merge current plain text with the last one
                last_plain.content = (state.intern_fmt(format_args!(
                    "{}{}",
                    last_plain.content, current_plain.content
                )))
                .into();
                // Extend the location to cover both nodes
                last_plain.location.absolute_end = current_plain.location.absolute_end;
                last_plain.location.end = current_plain.location.end;
            }
            (_, node) => {
                // Not adjacent plain text nodes, add as separate node
                result.push(node);
            }
        }
    }

    result
}

pub(crate) fn replace_passthrough_placeholders(
    content: &str,
    processed: &ProcessedContent,
) -> String {
    restore_placeholders(content, &processed.passthroughs)
}

pub(super) fn restore_placeholders(content: &str, passes: &[InlinePassthrough<'_>]) -> String {
    let mut result = String::with_capacity(content.len());
    let mut cursor = 0;
    // Filtering can leave gaps in the indices. Only scan the input, so
    // marker-like text in a replacement stays literal.
    for (range, index) in passthrough_markers(content) {
        if range.start >= cursor
            && let Some(pass) = passes.get(index)
            && let Some(text) = &pass.text
        {
            result.push_str(&content[cursor..range.start]);
            result.push_str(text);
            cursor = range.end;
        }
    }
    result.push_str(&content[cursor..]);
    result
}

#[cfg(test)]
#[allow(clippy::indexing_slicing)] // Tests verify length before indexing
mod tests {
    use super::*;

    // === Divergence Prevention Tests ===
    //
    // These tests verify that parse_inline_formatting produces the same structural
    // output as the main PEG parser for common inline formatting patterns.
    // If these tests fail after grammar changes, update parse_inline_formatting.

    #[test]
    fn test_constrained_bold_pattern() {
        let parsed = parse_inline_formatting("This is *bold* text.");
        let nodes = parsed.inlines();
        assert_eq!(nodes.len(), 3);
        assert!(matches!(nodes[0], InlineNode::Plain(_)));
        assert!(
            matches!(&nodes[1], InlineNode::Formatted(b) if b.kind == crate::FormatKind::Bold && matches!(b.content.inlines().first(), Some(InlineNode::Plain(p)) if p.content == "bold"))
        );
        assert!(matches!(nodes[2], InlineNode::Plain(_)));
    }

    #[test]
    fn test_unconstrained_bold_pattern() {
        let parsed = parse_inline_formatting("This**bold**word");
        let nodes = parsed.inlines();
        assert_eq!(nodes.len(), 3);
        assert!(
            matches!(&nodes[1], InlineNode::Formatted(b) if b.kind == crate::FormatKind::Bold && matches!(b.content.inlines().first(), Some(InlineNode::Plain(p)) if p.content == "bold"))
        );
    }

    #[test]
    fn test_constrained_italic_pattern() {
        let parsed = parse_inline_formatting("This is _italic_ text.");
        let nodes = parsed.inlines();
        assert_eq!(nodes.len(), 3);
        assert!(
            matches!(&nodes[1], InlineNode::Formatted(i) if i.kind == crate::FormatKind::Italic && matches!(i.content.inlines().first(), Some(InlineNode::Plain(p)) if p.content == "italic"))
        );
    }

    #[test]
    fn test_unconstrained_italic_pattern() {
        let parsed = parse_inline_formatting("This__italic__word");
        let nodes = parsed.inlines();
        assert_eq!(nodes.len(), 3);
        assert!(
            matches!(&nodes[1], InlineNode::Formatted(i) if i.kind == crate::FormatKind::Italic && matches!(i.content.inlines().first(), Some(InlineNode::Plain(p)) if p.content == "italic"))
        );
    }

    #[test]
    fn test_constrained_monospace_pattern() {
        let parsed = parse_inline_formatting("Use `code` here.");
        let nodes = parsed.inlines();
        assert_eq!(nodes.len(), 3);
        assert!(
            matches!(&nodes[1], InlineNode::Formatted(m) if m.kind == crate::FormatKind::Monospace && matches!(m.content.inlines().first(), Some(InlineNode::Plain(p)) if p.content == "code"))
        );
    }

    #[test]
    fn test_superscript_pattern() {
        let parsed = parse_inline_formatting("E=mc^2^");
        let nodes = parsed.inlines();
        assert_eq!(nodes.len(), 2);
        assert!(
            matches!(&nodes[1], InlineNode::Formatted(s) if s.kind == crate::FormatKind::Superscript && matches!(s.content.inlines().first(), Some(InlineNode::Plain(p)) if p.content == "2"))
        );
    }

    #[test]
    fn test_subscript_pattern() {
        let parsed = parse_inline_formatting("H~2~O");
        let nodes = parsed.inlines();
        assert_eq!(nodes.len(), 3);
        assert!(
            matches!(&nodes[1], InlineNode::Formatted(s) if s.kind == crate::FormatKind::Subscript && matches!(s.content.inlines().first(), Some(InlineNode::Plain(p)) if p.content == "2"))
        );
    }

    #[test]
    fn test_highlight_pattern() {
        let parsed = parse_inline_formatting("This is #highlighted# text.");
        let nodes = parsed.inlines();
        assert_eq!(nodes.len(), 3);
        assert!(
            matches!(&nodes[1], InlineNode::Formatted(h) if h.kind == crate::FormatKind::Highlight && matches!(h.content.inlines().first(), Some(InlineNode::Plain(p)) if p.content == "highlighted"))
        );
    }

    #[test]
    fn test_escaped_superscript_not_parsed() {
        // Backslash-escaped markers should not be parsed as formatting
        let parsed = parse_inline_formatting(r"E=mc\^2^");
        let nodes = parsed.inlines();
        // Should remain as plain text (escape prevents parsing)
        assert!(
            nodes.iter().all(|n| matches!(n, InlineNode::Plain(_))),
            "Escaped superscript should not be parsed"
        );
    }

    #[test]
    fn test_escaped_subscript_not_parsed() {
        let parsed = parse_inline_formatting(r"H\~2~O");
        let nodes = parsed.inlines();
        assert!(
            nodes.iter().all(|n| matches!(n, InlineNode::Plain(_))),
            "Escaped subscript should not be parsed"
        );
    }

    #[test]
    fn test_multiple_formats_in_sequence() {
        let parsed = parse_inline_formatting("*bold* and _italic_ and `code`");
        let nodes = parsed.inlines();
        assert!(nodes.iter().any(
            |n| matches!(n, InlineNode::Formatted(span) if span.kind() == crate::FormatKind::Bold)
        ));
        assert!(nodes.iter().any(
            |n| matches!(n, InlineNode::Formatted(span) if span.kind() == crate::FormatKind::Italic)
        ));
        assert!(nodes.iter().any(|n| matches!(n, InlineNode::Formatted(span) if span.kind() == crate::FormatKind::Monospace)));
    }

    #[test]
    fn test_plain_text_only() {
        let parsed = parse_inline_formatting("Just plain text here.");
        let nodes = parsed.inlines();
        assert_eq!(nodes.len(), 1);
        assert!(matches!(nodes[0], InlineNode::Plain(_)));
    }

    #[test]
    fn test_empty_input() {
        let parsed = parse_inline_formatting("");
        let nodes = parsed.inlines();
        assert_eq!(nodes, []);
    }
}
