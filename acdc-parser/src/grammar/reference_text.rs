//! Reference-label interpretation and temporary inputs used by natural lookup.

use std::{borrow::Cow, collections::HashMap, rc::Rc, sync::Arc};

use super::{
    ParserState,
    attributes::{AttributeQuote, ResolvedContentAttribute, expand_attribute_list},
    inline_preprocessor::{ProcessedKind, SourceMap, passthrough_markers},
    inline_processing::process_attribute_inlines_with_substitutions,
    source::SourceView,
    state::InlineRules,
};
use crate::{
    CompatibilityMode, Content, Error, FormatKind, InlineNode, InlinePassthrough, PassthroughKind,
    Raw, Substitution,
    model::{NaturalLookup, substitution::SubstitutionPlan},
};

/// Authored labels retain their exact lookup. Formatted labels also match the
/// same inline structure written with different quote delimiters.
#[derive(Default)]
pub(super) struct NaturalTargets<'a> {
    source: HashMap<&'a str, &'a str>,
    quoted: HashMap<Vec<QuotePart<'a>>, &'a str>,
}

#[derive(Hash, Eq, PartialEq)]
enum QuotePart<'a> {
    Text(Cow<'a, str>),
    Open(char, Option<Cow<'a, str>>, Option<Cow<'a, str>>),
    Close,
}

/// The delimiter of a formatting span whose quotes are interchangeable.
fn quote_marker(kind: FormatKind) -> Option<char> {
    match kind {
        FormatKind::Bold => Some('*'),
        FormatKind::Italic => Some('_'),
        FormatKind::Monospace => Some('`'),
        FormatKind::Highlight => Some('#'),
        FormatKind::Subscript
        | FormatKind::Superscript
        | FormatKind::SingleQuoted
        | FormatKind::DoubleQuoted => None,
    }
}

/// Keep the boundaries and attributes of formatting spans. Preserve the spelling
/// of other inline constructs so a macro or replacement beside a span can still
/// match without applying the document's substitutions a second time.
fn quote_parts<'a>(source: &'a str, nodes: &[InlineNode<'a>]) -> Option<Vec<QuotePart<'a>>> {
    fn append<'a>(
        source: &'a str,
        nodes: &[InlineNode<'a>],
        parts: &mut Vec<QuotePart<'a>>,
    ) -> Option<()> {
        for node in nodes {
            // Only paired quote delimiters are interchangeable.
            let quoted = if let InlineNode::Formatted(span) = node {
                quote_marker(span.kind).map(|marker| (marker, span))
            } else {
                None
            };
            let Some((marker, span)) = quoted else {
                let text = if let InlineNode::Plain(plain) = node {
                    plain.content.clone()
                } else {
                    let span = node.location();
                    let end = super::utf8_utils::step_char(
                        source,
                        span.absolute_end,
                        super::utf8_utils::RoundDirection::Forward,
                    );
                    Cow::Borrowed(source.get(span.absolute_start..end)?)
                };
                if let Some(QuotePart::Text(previous)) = parts.last_mut() {
                    previous.to_mut().push_str(&text);
                } else {
                    parts.push(QuotePart::Text(text));
                }
                continue;
            };
            parts.push(QuotePart::Open(
                marker,
                span.role().cloned(),
                span.id().map(|id| id.id.clone()),
            ));
            append(source, span.content.inlines(), parts)?;
            parts.push(QuotePart::Close);
        }
        Some(())
    }
    if !nodes.iter().any(
        |node| matches!(node, InlineNode::Formatted(span) if quote_marker(span.kind).is_some()),
    ) {
        return None;
    }
    let mut parts = Vec::new();
    append(source, nodes, &mut parts)?;
    Some(parts)
}

impl<'a> NaturalTargets<'a> {
    pub(super) fn register(
        &mut self,
        input: &'a str,
        source: &'a str,
        content: &[InlineNode<'a>],
        id: &'a str,
    ) {
        self.source.entry(source).or_insert(id);
        if let Some(parts) = quote_parts(input, content) {
            self.quoted.entry(parts).or_insert(id);
        }
    }

    /// The document's reftext is finalized after the body but precedes all body targets.
    pub(super) fn register_document(
        &mut self,
        input: &'a str,
        source: &'a str,
        label: Option<&Content<'a>>,
        id: &'a str,
    ) {
        self.source.insert(source, id);
        if let Some(parts) = label.and_then(|label| quote_parts(input, label.inlines())) {
            self.quoted.insert(parts, id);
        }
    }

    pub(super) fn resolve(
        &self,
        state: &ParserState<'a>,
        text: &'a str,
        lookup: NaturalLookup,
    ) -> Option<&'a str> {
        if lookup == NaturalLookup::WithQuotes
            && !self.quoted.is_empty()
            && text.contains(['*', '_', '`', '#'])
        {
            let (nodes, _) = super::passthrough_processing::parse_text_for_quotes_in(
                state.arena,
                text,
                state.options.nesting_limits,
            );
            if let Some(parts) = quote_parts(text, &nodes)
                // Hash delimiters disappear during quote substitution. A hash left
                // in the text still separates an interdocument fragment.
                && !parts.iter().any(|part| matches!(part, QuotePart::Text(value) if value.contains('#')))
                && let Some(id) = self.quoted.get(&parts)
            {
                return Some(id);
            }
        }
        if text.contains('#') {
            return None;
        }
        self.source.get(text).copied()
    }
}

#[derive(Debug)]
pub(super) struct ReferenceTextContext<'a> {
    pub(super) source: SourceView<'a>,
    pub(super) passthroughs: Rc<[InlinePassthrough<'a>]>,
}

#[derive(Clone, Debug)]
pub(super) struct ReferenceTextSource<'a> {
    value: ResolvedContentAttribute<'a>,
    substitutions: Option<SubstitutionPlan>,
    content: Option<Arc<Content<'a>>>,
    unknown_location: bool,
}

impl ReferenceTextSource<'_> {
    pub(super) fn map_lines(
        &mut self,
        lines: super::source::MappedLines<'_>,
        parent: &SourceView<'_>,
    ) {
        lines.map_attribute(&mut self.value);
        if let Some(content) = &mut self.content {
            for node in Arc::make_mut(content).inlines_mut() {
                super::location_walk::walk_inline_locations_mut(node, &mut |loc| {
                    lines.location(loc, parent);
                });
            }
        }
    }
}

fn capture<'a>(
    state: &ParserState<'a>,
    value: ResolvedContentAttribute<'a>,
    substitutions: Option<SubstitutionPlan>,
) -> usize {
    let mut sources = state.reference_text_sources.borrow_mut();
    let id = sources.len();
    sources.push(ReferenceTextSource {
        value,
        substitutions,
        content: None,
        unknown_location: false,
    });
    id
}

pub(super) fn capture_named<'a>(
    state: &ParserState<'a>,
    value: ResolvedContentAttribute<'a>,
) -> usize {
    if state.options.compatibility_mode == CompatibilityMode::Draft
        && value.quote != AttributeQuote::Single
    {
        capture(state, value, None)
    } else {
        capture_block(state, value)
    }
}

fn restricted_substitutions() -> SubstitutionPlan {
    SubstitutionPlan::from_substitutions(&[
        Substitution::SpecialChars,
        Substitution::Quotes,
        Substitution::Replacements,
    ])
}

pub(super) fn capture_block<'a>(
    state: &ParserState<'a>,
    value: ResolvedContentAttribute<'a>,
) -> usize {
    let substitutions = match state.options.compatibility_mode {
        CompatibilityMode::Asciidoctor => restricted_substitutions(),
        CompatibilityMode::Draft => SubstitutionPlan::default().without(Substitution::Attributes),
    };
    capture(state, value, Some(substitutions))
}

pub(super) fn capture_inline<'a>(
    state: &ParserState<'a>,
    text: &'a str,
    start: usize,
    expand: bool,
) -> usize {
    let source_end = start + text.len();
    let (text, map) = if expand {
        let expanded = expand_attribute_list(
            text,
            &state.document_attributes,
            state.options.compatibility_mode,
        );
        (state.intern_cow(expanded.text), expanded.source_map)
    } else {
        (text, SourceMap::default())
    };
    capture(
        state,
        restore_passthroughs(
            state,
            ResolvedContentAttribute {
                text,
                quote: AttributeQuote::Unquoted,
                source_map: map.with_origin(SourceMap::default(), start),
                source_range: start..source_end,
                attributes: Rc::clone(&state.document_attributes),
            },
        ),
        Some(restricted_substitutions()),
    )
}

pub(super) fn capture_document_attribute<'a>(
    state: &ParserState<'a>,
    location: &crate::Location,
    attributes: Rc<crate::DocumentAttributes<'a>>,
) -> usize {
    let text = state.intern_str(state.document_attributes.text("reftext").unwrap_or(""));
    let Some(last) = state
        .source_tail(location.absolute_end)
        .and_then(|tail| tail.chars().next())
    else {
        return capture_unknown(state, text);
    };
    let end = location.absolute_end + last.len_utf8();
    let Some(declaration) = state.source_slice(location.absolute_start..end) else {
        return capture_unknown(state, text);
    };
    let Some((_, value)) = declaration
        .strip_prefix(':')
        .and_then(|line| line.split_once(':'))
    else {
        return capture_unknown(state, text);
    };
    let authored = value.trim_start_matches([' ', '\t']);
    let start = location.absolute_start + declaration.len() - authored.len();
    let expanded = expand_attribute_list(authored, &attributes, state.options.compatibility_mode);
    let mut map = expanded.source_map;
    if expanded.text != text {
        // Normalized values still refer to the complete authored value.
        map = SourceMap::default();
        map.add_replacement(0, authored.len(), text.len(), ProcessedKind::Attribute);
    }
    capture(
        state,
        ResolvedContentAttribute {
            text,
            quote: AttributeQuote::Unquoted,
            source_map: map.with_origin(SourceMap::default(), start),
            source_range: start..start + authored.len(),
            attributes,
        },
        Some(restricted_substitutions()),
    )
}

pub(super) fn capture_unknown<'a>(state: &ParserState<'a>, text: &'a str) -> usize {
    let id = capture_inline(state, text, 0, false);
    if let Some(source) = state.reference_text_sources.borrow_mut().get_mut(id) {
        source.unknown_location = true;
    }
    id
}

pub(super) fn text<'a>(state: &ParserState<'a>, id: Option<usize>) -> Option<&'a str> {
    id.and_then(|id| {
        state
            .reference_text_sources
            .borrow()
            .get(id)
            .map(|source| source.value.text)
    })
}

fn missing_source(state: &ParserState<'_>) -> Error {
    Error::syntax(
        state.create_error_source_location(state.create_location(0, 0)),
        "missing reference-label parsing input".into(),
    )
}

fn source<'a>(state: &ParserState<'a>, id: usize) -> Result<ReferenceTextSource<'a>, Error> {
    state
        .reference_text_sources
        .borrow()
        .get(id)
        .cloned()
        .ok_or_else(|| missing_source(state))
}

pub(super) fn resolve<'a>(state: &ParserState<'a>, id: usize) -> Result<Content<'a>, Error> {
    Ok((*resolve_shared(state, id)?).clone())
}

pub(super) fn resolve_shared<'a>(
    state: &ParserState<'a>,
    id: usize,
) -> Result<Arc<Content<'a>>, Error> {
    let source = source(state, id)?;
    if let Some(content) = source.content {
        return Ok(content);
    }
    let value = &source.value;
    let nodes = if value.text.is_empty() {
        Vec::new()
    } else if let Some(substitutions) = source.substitutions {
        process_attribute_inlines_with_substitutions(
            state,
            value,
            substitutions,
            InlineRules::default(),
        )?
    } else {
        vec![InlineNode::raw(Raw {
            metadata: None,
            content: value.text.into(),
            location: state.create_location(
                value.source_map.map_position(0)?,
                value.source_map.map_end_position(value.text.len() - 1)?,
            ),
            subs: vec![Substitution::SpecialChars],
        })]
    };
    let mut content = Content::new(nodes);
    if source.unknown_location {
        for node in content.inlines_mut() {
            super::location_walk::walk_inline_locations_mut(node, &mut |location| {
                *location = crate::Location::default();
            });
        }
    }
    let content = Arc::new(content);
    state
        .reference_text_sources
        .borrow_mut()
        .get_mut(id)
        .ok_or_else(|| missing_source(state))?
        .content = Some(content.clone());
    Ok(content)
}

pub(super) fn capture_macro<'a>(state: &ParserState<'a>, text: &'a str, start: usize) -> usize {
    let mut map = SourceMap::default();
    for (offset, _) in text.match_indices("\\]") {
        map.add_replacement(offset, offset + 2, 1, ProcessedKind::Escape);
    }
    let decoded = state.intern_str(&text.replace("\\]", "]"));
    capture(
        state,
        restore_passthroughs(
            state,
            ResolvedContentAttribute {
                text: decoded,
                quote: AttributeQuote::Unquoted,
                source_map: map.with_origin(SourceMap::default(), start),
                source_range: start..start + text.len(),
                attributes: Rc::clone(&state.document_attributes),
            },
        ),
        Some(restricted_substitutions()),
    )
}

fn restore_passthroughs<'a>(
    state: &ParserState<'a>,
    mut value: ResolvedContentAttribute<'a>,
) -> ResolvedContentAttribute<'a> {
    let Some(context) = &state.reference_text_context else {
        return value;
    };
    let mut map = SourceMap::default();
    if let Some(text) = restore_label_markers(
        value.text,
        &context.source,
        &context.passthroughs,
        Some(&mut map),
    ) {
        value.text = state.intern_str(&text);
        value.source_map = map.with_origin(value.source_map, 0);
    }
    value
}

// Reference labels and named footnotes keep the authored passthrough
// delimiters. Attribute references contribute their resolved text.
pub(super) fn restore_label_markers(
    text: &str,
    source: &SourceView<'_>,
    passes: &[InlinePassthrough<'_>],
    mut map: Option<&mut SourceMap>,
) -> Option<String> {
    let mut restored = String::new();
    let mut cursor = 0;
    for (range, index) in passthrough_markers(text) {
        let Some(pass) = passes.get(index) else {
            continue;
        };
        if range.start < cursor {
            continue;
        }
        let replacement = if pass.kind == PassthroughKind::AttributeRef {
            pass.text.as_deref().unwrap_or_default()
        } else {
            source
                .get(pass.location.absolute_start..pass.location.absolute_end)
                .or(pass.text.as_deref())
                .unwrap_or_default()
        };
        restored.push_str(&text[cursor..range.start]);
        restored.push_str(replacement);
        if let Some(map) = map.as_deref_mut() {
            map.add_replacement(
                range.start,
                range.end,
                replacement.len(),
                ProcessedKind::Attribute,
            );
        }
        cursor = range.end;
    }
    if cursor == 0 {
        return None;
    }
    restored.push_str(&text[cursor..]);
    Some(restored)
}

pub(super) fn resolve_tree<'a>(
    state: &mut ParserState<'a>,
    header: &mut Option<crate::Header<'a>>,
    blocks: &mut [crate::Block<'a>],
) -> Result<(), Error> {
    if state.reference_text_sources.borrow().is_empty() {
        return Ok(());
    }
    super::location_walk::walk_reference_texts_mut(header, blocks, &mut |content, source| {
        if content.is_none()
            && let Some(id) = *source
        {
            *content = Some(resolve(state, id)?);
        }
        Ok(())
    })
}

pub(crate) fn resolve_inline_tree<'a>(
    state: &mut ParserState<'a>,
    inlines: &mut [InlineNode<'a>],
) -> Result<(), Error> {
    super::location_walk::walk_inline_reference_texts_mut(inlines, &mut |content, source| {
        if let Some(id) = source.take()
            && content.is_none()
        {
            *content = Some(resolve(state, id)?);
        }
        Ok(())
    })
}

pub(crate) fn finish_document<'a>(
    state: &mut ParserState<'a>,
    document: &mut crate::Document<'a>,
) -> Result<(), Error> {
    if state.reference_text_sources.borrow().is_empty() {
        return Ok(());
    }
    super::location_walk::walk_document_reference_texts_mut(document, &mut |content, source| {
        if let Some(id) = source.take()
            && content.is_none()
        {
            *content = Some(resolve(state, id)?);
        }
        Ok(())
    })
}

pub(super) fn resolve_metadata<'a>(
    state: &mut ParserState<'a>,
    metadata: &mut crate::BlockMetadata<'a>,
) -> Result<(), Error> {
    let Some(metadata) = metadata.existing_mut() else {
        return Ok(());
    };
    let selected = metadata.reftext_source.or_else(|| {
        metadata
            .anchors
            .last()
            .and_then(|anchor| anchor.reftext_source)
    });
    for anchor in metadata
        .extra
        .iter_mut()
        .flat_map(|extra| &mut extra.anchors)
    {
        if anchor.reftext_source != selected {
            anchor.reftext_source = None;
            anchor.xreflabel = None;
        }
    }
    if let Some(id) = selected {
        let content = resolve(state, id)?;
        if metadata.reftext_source.is_some() {
            metadata.reftext = Some(content);
        } else if let Some(anchor) = metadata.anchors.last_mut() {
            anchor.xreflabel = Some(content);
        }
    }
    Ok(())
}

pub(super) fn refresh_block_anchor(state: &ParserState<'_>, id: usize) -> Result<usize, Error> {
    let source = source(state, id)?;
    let range = source.value.source_range;
    let authored = state.source_slice(range.clone()).ok_or_else(|| {
        Error::syntax(
            state.create_error_source_location(state.create_location(range.start, range.end)),
            "invalid block anchor reference-text range".into(),
        )
    })?;
    let (text, map) = super::attributes::resolve_block_anchor_reftext(
        authored,
        &state.document_attributes,
        state.options.compatibility_mode,
    )
    .ok_or_else(|| {
        Error::syntax(
            state.create_error_source_location(state.create_location(range.start, range.end)),
            "invalid block anchor reference text after attribute expansion".into(),
        )
    })?;
    Ok(capture_block(
        state,
        ResolvedContentAttribute {
            text: state.intern_cow(text),
            quote: AttributeQuote::Unquoted,
            source_map: map.with_origin(SourceMap::default(), range.start),
            source_range: range,
            attributes: Rc::clone(&state.document_attributes),
        },
    ))
}
