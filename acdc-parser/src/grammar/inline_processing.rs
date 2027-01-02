use std::{borrow::Cow, ops::Range, rc::Rc};

use crate::{
    Error, InlineNode, InlinePreprocessorParserState, Location, PassthroughKind, Plain, Position,
    ProcessedContent, SourceLocation,
    blocks::table::decode_cell_escapes,
    grammar::{
        inline_preprocessor::{ProcessedKind, SourceMap, passthrough_markers},
        utf8_utils::RoundDirection,
    },
    inline_preprocessing,
    model::{BibliographyLabel, Substitution, substitution::SubstitutionPlan},
};

use super::{
    ParserState,
    attributes::ResolvedContentAttribute,
    helpers::BlockParsingMetadata,
    inlines::{inline_parser, parse_nested_inlines},
    location_mapping::prepared_escaping,
    state::{
        InlineContext, InlineRules, InlineUrlBoundary, ParserScope, ResolvedKind, ResolvedReference,
    },
};

mod prepared;
mod scan;
pub(super) use prepared::PreparedInlines;

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests;

pub(super) fn process_attribute_inlines<'a>(
    state: &mut ParserState<'a>,
    source: &ResolvedContentAttribute<'a>,
) -> Result<Vec<InlineNode<'a>>, Error> {
    let substitutions = SubstitutionPlan::for_attribute(state.options.compatibility_mode);
    process_attribute_inlines_with_substitutions(
        state,
        source,
        substitutions,
        InlineRules::default() | InlineRules::ISOLATED_TEXT,
    )
}

pub(super) fn process_attribute_inlines_with_substitutions<'a>(
    state: &ParserState<'a>,
    source: &ResolvedContentAttribute<'a>,
    substitutions: SubstitutionPlan,
    rules: InlineRules,
) -> Result<Vec<InlineNode<'a>>, Error> {
    let metadata = BlockParsingMetadata {
        substitutions,
        ..BlockParsingMetadata::default()
    };
    process_mapped_inlines(
        state,
        source.text,
        &source.source_map,
        &metadata,
        &source.attributes,
        rules,
    )
}

pub(super) fn process_mapped_inlines<'a>(
    state: &ParserState<'a>,
    text: &'a str,
    source_map: &SourceMap,
    metadata: &BlockParsingMetadata<'a>,
    attributes: &Rc<crate::DocumentAttributes<'a>>,
    rules: InlineRules,
) -> Result<Vec<InlineNode<'a>>, Error> {
    let mut child = ParserState::for_inline_parsing(
        text,
        state,
        InlineContext {
            rules,
            ..InlineContext::default()
        },
    );
    child.document_attributes = Rc::clone(attributes);
    child.warnings = Rc::default();
    child.warnings_start = 0;
    let parsed = process_inlines(&mut child, metadata, 0, text.len(), 0, text);
    for mut warning in std::mem::take(&mut *child.warnings.borrow_mut()).into_vec() {
        if let Some(location) = &mut warning.location {
            *location = mapped_source_location(state, text, source_map, &location.location)?;
        }
        state.add_warning(warning);
    }
    let mut nodes = match parsed {
        Ok(parsed) => parsed,
        Err(mut error) => {
            if let Error(crate::error::Detail::PegParse(location, cause)) = &mut error {
                **location = mapped_source_location(state, text, source_map, &location.location)?;
                crate::error::align_peg_position(cause, location);
            }
            return Err(error);
        }
    };
    for node in &mut nodes {
        super::location_walk::try_walk_inline_locations_mut(
            node,
            &mut |location| -> Result<(), Error> {
                let start = source_map.map_position(location.absolute_start)?;
                let end = source_map.map_end_position(location.absolute_end)?;
                *location = state.create_location(start, end);
                Ok(())
            },
        )?;
    }
    for node in &mut nodes {
        super::location_walk::walk_inline_nodes_mut(node, &mut |node| {
            if let InlineNode::Footnote(note) = node {
                state.finalize_footnote(note);
            }
        });
    }
    Ok(nodes)
}

fn mapped_source_location(
    state: &ParserState<'_>,
    text: &str,
    source_map: &SourceMap,
    location: &Location,
) -> Result<SourceLocation, Error> {
    let start = source_map.map_position(position_offset(text, &location.start))?;
    let end = source_map.map_end_position(position_offset(text, &location.end))?;
    Ok(state.create_error_source_location(state.create_location(start, end)))
}

fn position_offset(input: &str, position: &Position) -> usize {
    let line = usize::try_from(position.line.saturating_sub(1)).unwrap_or(usize::MAX);
    let column = usize::try_from(position.column.saturating_sub(1)).unwrap_or(usize::MAX);
    let mut offset = 0;
    for (index, text) in input.split_inclusive('\n').enumerate() {
        if index == line {
            return offset
                + text
                    .char_indices()
                    .nth(column)
                    .map_or(text.len(), |(offset, _)| offset);
        }
        offset += text.len();
    }
    offset
}

/// Adjust PEG parser error positions to account for substring parsing
///
/// When PEG parses a substring of the document, it reports positions relative to that substring.
/// This function converts those positions to the correct positions in the original document.
fn adjust_peg_error_position(
    err: peg::error::ParseError<peg::str::LineCol>,
    doc_start_offset: usize,
    state: &ParserState,
) -> Error {
    let absolute_offset = doc_start_offset + err.location.offset;

    Error::peg_parse(
        state.create_error_source_location(state.create_location(absolute_offset, absolute_offset)),
        err,
    )
}

/// Helper for error recovery when parsing from a substring
///
/// Records a content-recovery warning at the original source position.
pub(super) fn adjust_and_log_parse_error(
    err: &peg::error::ParseError<peg::str::LineCol>,
    doc_start_offset: usize,
    state: &ParserState,
    context: &str,
) {
    state.add_warning(parse_error_warning(err, doc_start_offset, state, context));
    tracing::error!(
        doc_start_offset,
        "inline parse error; see returned diagnostics"
    );
}

pub(super) fn parse_error_warning(
    err: &peg::error::ParseError<peg::str::LineCol>,
    doc_start_offset: usize,
    state: &ParserState,
    context: &str,
) -> crate::Warning {
    let adjusted_error = adjust_peg_error_position(err.clone(), doc_start_offset, state);
    crate::Warning::new(
        crate::WarningKind::ContentRecovery {
            message: format!("{context}: {}", crate::error_message(&adjusted_error)).into(),
        },
        adjusted_error.location().cloned(),
    )
}

#[tracing::instrument(skip_all, fields(content_start = content_start, end = end, offset = offset))]
fn preprocess_inline_content<'a>(
    state: &mut ParserState<'a>,
    content_start: usize,
    end: usize,
    offset: usize,
    content: &'a str,
    substitutions: SubstitutionPlan,
) -> Result<(Location, ProcessedContent<'a>), Error> {
    // First, ensure the end position is on a valid UTF-8 boundary
    let adjusted_end = state.source_snap(end + offset, RoundDirection::Forward);

    // We adjust the start and end positions to account for the content start offset
    let content_end_offset = if adjusted_end == 0 {
        0
    } else {
        state.source_step(adjusted_end, RoundDirection::Backward)
    };
    let location = state.create_location(content_start + offset, content_end_offset);

    // Avoid the preprocessing pass for ordinary text and literal formulas.
    let needs_preprocessing = memchr::memchr2(b'{', b'+', content.as_bytes()).is_some()
        || (substitutions.enabled(Substitution::Macros)
            && content.contains(':')
            && (content.contains("pass:")
                || super::inline_preprocessor::has_stem_substitution_list(content)));

    if !needs_preprocessing || state.attribute_replay.is_some() {
        // Nested spans in attribute values share the original scan. A second
        // scan would change the meaning of escapes and renumber markers.
        return Ok((
            location,
            ProcessedContent::new(Cow::Borrowed(content), Vec::new(), SourceMap::default()),
        ));
    }

    let mut inline_state = InlinePreprocessorParserState::with_substitutions(
        content,
        state.source_view(),
        state.arena,
        substitutions,
    );
    inline_state.parser = Some(state);
    inline_state.set_initial_position(content_start + offset);
    inline_state
        .attribute_value_ranges
        .clone_from(&state.attribute_value_ranges);
    tracing::debug!(
        input_len = content.len(),
        offset,
        content_start,
        ?end,
        "before inline preprocessing run"
    );

    let processed = inline_preprocessing::run(content, &state.document_attributes, &inline_state)
        .map_err(crate::error::Detail::ParseGrammar)?;
    // Drain warnings collected during inline preprocessing and add them to the main
    // parser state for post-parse emission. Dedup is handled by both layers:
    // InlinePreprocessorParserState deduplicates within a single preprocessing run,
    // and ParserState deduplicates across the entire parse. The inline preprocessor
    // attaches preprocessed-buffer locations (`file: None`); resolve each to its
    // originating file + source line as it enters the main state.
    for warning in inline_state.drain_warnings() {
        state.add_inline_preprocessor_warning(warning);
    }
    Ok((location, processed))
}

/// Extract the inline-parsable text from a `ProcessedContent` at `'a`.
/// `Cow::Borrowed` preserves the outer lifetime directly; `Cow::Owned` is
/// interned into the parser arena so downstream `InlineNode`s can carry `'a`.
fn processed_text_as_outer<'a>(
    processed: &ProcessedContent<'a>,
    state: &ParserState<'a>,
) -> &'a str {
    match &processed.text {
        Cow::Borrowed(s) => s,
        Cow::Owned(s) => state.intern_str(s),
    }
}

// A removed reference can still be the content of a nested span at
// the quote stage. Include the ones removed by the enclosing parse.
fn empty_attribute_offsets(
    processed: &ProcessedContent<'_>,
    parent: &ParserState<'_>,
    location: &Location,
) -> Vec<usize> {
    let offsets = processed
        .source_map
        .empty_attribute_offsets(location.absolute_start);
    inherit_offsets(offsets, &parent.empty_attribute_offsets, location)
}

fn visit_attribute_char(
    processed: &ProcessedContent<'_>,
    location: &Location,
    token: &[char],
    mut visit: impl FnMut(usize, usize),
) {
    for mut span in processed
        .source_map
        .attribute_values(location.absolute_start)
    {
        let Some(text) = processed.text.get(span.range.clone()) else {
            continue;
        };
        for (relative, _) in text.match_indices(token) {
            let escapes = prepared_escaping(&mut span.prepared, relative).unwrap_or(span.escaping);
            visit(span.range.start + relative, escapes);
        }
    }
}

// When a second escape is still active, the ampersand in R&amp;D
// cannot join an address and &amp;lt; cannot start a bracketed URI.
fn inactive_link_delimiters(
    processed: &ProcessedContent<'_>,
    parent: &ParserState<'_>,
    location: &Location,
    plan: SubstitutionPlan,
) -> Vec<usize> {
    let mut offsets = Vec::new();
    if plan.precedes(Substitution::Attributes, Substitution::SpecialChars)
        && plan.precedes(Substitution::SpecialChars, Substitution::Macros)
        && !(plan.precedes(Substitution::SpecialChars, Substitution::Replacements)
            && plan.precedes(Substitution::Replacements, Substitution::Macros))
        && processed.text.contains(['@', '<'])
    {
        visit_attribute_char(processed, location, &['&', '<'], |position, escapes| {
            if escapes > 0 {
                offsets.push(position);
            }
        });
    } else if plan.precedes(Substitution::Attributes, Substitution::Macros)
        && !(plan.precedes(Substitution::Attributes, Substitution::SpecialChars)
            && plan.precedes(Substitution::SpecialChars, Substitution::Macros))
        && processed.text.contains('@')
        && processed.text.contains('&')
    {
        // A raw ampersand can separate two words. Only an escaped
        // ampersand can join them in an automatic email address.
        visit_attribute_char(processed, location, &['&'], |position, escapes| {
            if escapes == 0 {
                offsets.push(position);
            }
        });
    }
    // Intrinsics stay opaque through the macro stage. In
    // R{amp}{dept}@example.org the text after {amp} is not a recipient.
    if !processed.passthroughs.is_empty()
        && plan.precedes(Substitution::Attributes, Substitution::Macros)
        && processed.text.contains('@')
    {
        for (range, index) in passthrough_markers(&processed.text) {
            let prefix = &processed.text[..range.start];
            if (prefix.ends_with(char::is_alphanumeric)
                || prefix.ends_with(['_', '-'])
                || prefix.ends_with("���"))
                && processed.passthroughs.get(index).is_some_and(|pass| {
                    matches!(pass.kind, PassthroughKind::AttributeRef)
                        && matches!(pass.text.as_deref(), Some("&" | "+" | "++"))
                })
            {
                offsets.push(range.end);
            }
        }
    }
    inherit_offsets(offsets, &parent.inactive_link_delimiters, location)
}

// A document value may already end in an escaped character when it
// expands. Raw values and intrinsics need a later specialchars step.
fn literal_mailbox_underscores(
    processed: &ProcessedContent<'_>,
    parent: &ParserState<'_>,
    location: &Location,
    plan: SubstitutionPlan,
) -> Vec<usize> {
    let mut offsets = Vec::new();
    if plan.precedes(Substitution::Attributes, Substitution::Quotes)
        && plan.precedes(Substitution::Quotes, Substitution::Macros)
        && processed.text.contains('@')
        && processed.text.contains('_')
    {
        let escaped = plan.precedes(Substitution::Attributes, Substitution::SpecialChars)
            && plan.precedes(Substitution::SpecialChars, Substitution::Quotes);
        let underscore = |pos| processed.text.as_bytes().get(pos) == Some(&b'_');
        visit_attribute_char(processed, location, &['<', '>', '&'], |pos, escapes| {
            if (escaped || escapes > 0) && underscore(pos + 1) {
                offsets.push(pos + 1);
            }
        });
        if escaped && !processed.passthroughs.is_empty() {
            for (range, index) in passthrough_markers(&processed.text) {
                if underscore(range.end)
                    && processed.passthroughs.get(index).is_some_and(|pass| {
                        matches!(pass.kind, PassthroughKind::AttributeRef)
                            && pass.attribute_fragments.is_empty()
                            && matches!(pass.text.as_deref(), Some("<" | ">" | "&"))
                    })
                {
                    offsets.push(range.end);
                }
            }
        }
    }
    inherit_offsets(offsets, &parent.literal_mailbox_underscores, location)
}

// An earlier specialchars step cannot escape markup introduced by
// attributes. A raw closing angle can already belong to an HTML link.
fn raw_angle_ends(
    processed: &ProcessedContent<'_>,
    parent: &ParserState<'_>,
    location: &Location,
    plan: SubstitutionPlan,
) -> Vec<usize> {
    let mut ends = Vec::new();
    if plan.precedes(Substitution::Attributes, Substitution::Macros)
        && !(plan.precedes(Substitution::Attributes, Substitution::SpecialChars)
            && plan.precedes(Substitution::SpecialChars, Substitution::Macros))
    {
        if processed.text.contains('>') {
            visit_attribute_char(processed, location, &['>'], |position, escapes| {
                if escapes == 0 {
                    ends.push(position + 1);
                }
            });
        }
        // Intrinsics such as {gt} remain placeholders until source mapping.
        if !processed.passthroughs.is_empty() {
            for (range, index) in passthrough_markers(&processed.text) {
                if processed.passthroughs.get(index).is_some_and(|pass| {
                    matches!(pass.kind, PassthroughKind::AttributeRef)
                        && pass.attribute_fragments.is_empty()
                        && pass.text.as_deref().is_some_and(|text| text.ends_with('>'))
                }) {
                    ends.push(range.end);
                }
            }
        }
    }
    inherit_offsets(ends, &parent.raw_angle_ends, location)
}

fn inherit_offsets(
    mut offsets: Vec<usize>,
    inherited: &[usize],
    location: &Location,
) -> Vec<usize> {
    let start = location.absolute_start;
    let first = inherited.partition_point(|offset| *offset < start);
    offsets.extend(
        inherited
            .iter()
            .skip(first)
            .take_while(|offset| **offset <= location.absolute_end + 1)
            .map(|offset| offset - start),
    );
    offsets.sort_unstable();
    offsets.dedup();
    offsets
}

fn attribute_value_ranges(
    processed: &ProcessedContent<'_>,
    parent: &ParserState<'_>,
    location: &Location,
) -> Vec<Range<usize>> {
    let mut ranges = processed
        .source_map
        .attribute_value_ranges(location.absolute_start);
    // Each formatted span sees only the references in its own slice.
    let inherited = &parent.attribute_value_ranges;
    let first = inherited.partition_point(|range| range.end <= location.absolute_start);
    ranges.extend(
        inherited
            .iter()
            .skip(first)
            .take_while(|range| range.start <= location.absolute_end)
            .filter_map(|range| {
                let start = range.start.max(location.absolute_start);
                let end = range.end.min(location.absolute_end.saturating_add(1));
                (start < end)
                    .then(|| start - location.absolute_start..end - location.absolute_start)
            }),
    );
    ranges.sort_unstable_by_key(|range| range.start);
    ranges
}

fn resolved_reference_ranges(
    processed: &ProcessedContent<'_>,
    parent: &ParserState<'_>,
    location: &Location,
) -> Vec<ResolvedReference> {
    let mut ranges = Vec::new();
    let mut replacements = processed.source_map.replacements.iter().peekable();
    let mut original = location.absolute_start;
    let mut projected = 0;
    let end = location.absolute_end.saturating_add(1);
    for range in parent
        .resolved_references_in(location.absolute_start..end)
        .filter(|range| range.start >= location.absolute_start && range.end <= end)
    {
        while let Some(replacement) = replacements.peek() {
            if replacement.absolute_end > range.start {
                break;
            }
            if replacement.absolute_start >= original {
                projected += replacement.absolute_start - original + replacement.byte_len;
                original = replacement.absolute_end;
            }
            replacements.next();
        }
        if replacements
            .peek()
            .is_some_and(|replacement| replacement.absolute_start < range.end)
        {
            continue;
        }
        ranges.push(ResolvedReference {
            start: projected + range.start - original,
            end: projected + range.end - original,
            ..*range
        });
    }
    let inherited = ranges.len();
    for span in processed
        .source_map
        .attribute_values(location.absolute_start)
        .filter(|span| span.profiled)
    {
        ranges.extend(span.prepared.iter().map(|part| ResolvedReference {
            start: span.range.start + part.range.start,
            end: span.range.start + part.range.end,
            kind: ResolvedKind::QuoteMarker,
        }));
    }
    if inherited > 0 && ranges.len() > inherited {
        ranges.sort_unstable_by_key(|range| range.start);
    }
    ranges
}

fn inline_context(
    state: &ParserState<'_>,
    block_metadata: &BlockParsingMetadata<'_>,
    autolinks: bool,
) -> InlineContext {
    let mut rules = state.inline_ctx.rules;
    rules.remove(InlineRules::ISOLATED_TEXT);
    // Formatting nested in a link label inherits the label's restriction.
    if !autolinks {
        rules.remove(InlineRules::AUTOLINKS);
    }
    rules.set(
        InlineRules::PRESERVE_BLANK_LINES,
        block_metadata.metadata.style.as_deref() == Some("verse")
            || rules.contains(InlineRules::PRESERVE_BLANK_LINES),
    );
    rules.set(
        InlineRules::HARD_BREAKS,
        block_metadata.hardbreaks || rules.contains(InlineRules::HARD_BREAKS),
    );
    rules.set(
        InlineRules::EOI_HARD_BREAK,
        state.scope == ParserScope::Document,
    );
    InlineContext {
        offset: 0,
        substitutions: block_metadata.substitutions,
        rules,
    }
}

#[tracing::instrument(skip_all, fields(input_len = text.len(), autolinks = autolinks, verbatim = target == InlineTarget::Verbatim))]
fn parse_processed_inlines<'a>(
    processed: &ProcessedContent<'a>,
    text: &'a str,
    state: &mut ParserState<'a>,
    block_metadata: &BlockParsingMetadata,
    location: &Location,
    autolinks: bool,
    target: InlineTarget,
) -> Result<Vec<InlineNode<'a>>, Error> {
    // Short formatting bodies and plain paragraphs need neither a nested parser
    // state nor semantic finishing when no inline syntax can occur. Locations
    // remain relative here; the caller still applies the original source map.
    if target != InlineTarget::Verbatim
        && processed.passthroughs.is_empty()
        && plain_text(text)
        && !state
            .options
            .extensions
            .as_ref()
            .is_some_and(|r| r.custom_inlines().any(|(_, m)| text.contains(&m.prefix)))
    {
        return Ok(vec![InlineNode::Plain(Plain {
            content: text.into(),
            escaped: false,
            location: Location {
                absolute_start: 0,
                absolute_end: text.len() - 1,
                start: Position::new(1, 1),
                end: Position::from_line_col(1, text.len()),
            },
        })]);
    }
    parse_inline_syntax(
        processed,
        text,
        state,
        block_metadata,
        location,
        autolinks,
        target,
    )
}

pub(super) fn line_tokens(
    state: &ParserState<'_>,
    text: &str,
) -> Option<Vec<crate::storage::Token>> {
    if plain_text(text) {
        return Some(Vec::new());
    }
    let metadata = BlockParsingMetadata::new(state.options.compatibility_mode);
    scan::allowed(state, &metadata).then(|| scan::tokens(text, false))?
}

#[expect(
    clippy::indexing_slicing,
    reason = "all byte values fit in the 256-entry classification table"
)]
pub(super) fn plain_text(text: &str) -> bool {
    const SIMPLE: [bool; 256] = {
        let mut bytes = [false; 256];
        let mut byte = 0u8;
        while byte < 128 {
            bytes[byte as usize] =
                byte.is_ascii_alphanumeric() || matches!(byte, b' ' | b',' | b';' | b'!' | b'?');
            byte += 1;
        }
        bytes
    };
    let bytes = text.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        if !SIMPLE[usize::from(b)] {
            match b {
                b'-' if bytes.get(i + 1) != Some(&b'-') => {}
                b'.' if !bytes[i..].starts_with(b"...") => {}
                _ => return false,
            }
        }
    }
    !text.is_empty()
}

// Keep a plain escaped label in its original source span. The attribute
// pass splits out prepared values without merging the final bracket with
// text after the macro.
pub(super) fn plain_escaped_label(text: &str) -> bool {
    text.split("\\]").all(|part| {
        let mut start = 0;
        for (range, _) in passthrough_markers(part) {
            if !part
                .get(start..range.start)
                .is_some_and(scan::replacement_text)
            {
                return false;
            }
            start = range.end;
        }
        scan::replacement_text(&part[start..])
    })
}

/// Use the same PEG nodes on text that cannot contain substitutions,
/// escapes, macros, index terms, typographic replacements or line breaks.
/// Anything else goes through normal preprocessing and finalization.
pub(super) fn short_inlines<'a>(
    state: &ParserState<'a>,
    metadata: &BlockParsingMetadata<'_>,
    text: &'a str,
) -> Option<Vec<crate::storage::Token>> {
    if plain_text(text) {
        return Some(Vec::new());
    }
    if scan::allowed(state, metadata)
        && let Some(tokens) = scan::tokens(
            text,
            !metadata.hardbreaks
                && !state.hardbreaks
                && !state.inline_ctx.rules.contains(InlineRules::HARD_BREAKS),
        )
    {
        return Some(tokens);
    }
    // A nonempty string in this alphabet that failed plain_text already
    // has a formatting marker. Reject other bytes in a single forward scan.
    if text.is_empty()
        || state.options.nesting_limits.inline <= state.inline_depth
        || !text.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(
                    b,
                    b' ' | b',' | b';' | b'!' | b'?' | b'*' | b'_' | b'`' | b'#'
                )
        })
    {
        return None;
    }
    let ctx = inline_context(state, metadata, true);
    let mut child = ParserState::for_inline_parsing(text, state, ctx);
    child.inline_depth += 1;
    let mut tokens = Vec::new();
    let result = inline_parser::short_inlines(text, &mut child, &mut tokens);
    // Speculation is local. Recovery, unsupported shapes and diagnostics
    // must all go through the ordinary path exactly once.
    let warnings = child.take_inline_warnings();
    (result.is_ok() && warnings.is_empty()).then_some(tokens)
}

fn parse_inline_syntax<'a>(
    processed: &ProcessedContent<'a>,
    text: &'a str,
    state: &mut ParserState<'a>,
    block_metadata: &BlockParsingMetadata,
    location: &Location,
    autolinks: bool,
    target: InlineTarget,
) -> Result<Vec<InlineNode<'a>>, Error> {
    let verbatim = target == InlineTarget::Verbatim;
    let inline_ctx = inline_context(state, block_metadata, autolinks);
    let mut inline_peg_state = ParserState::for_inline_parsing(text, state, inline_ctx);
    if let InlineTarget::Formatted(delimiter) = target {
        // Formatting starts a new inline parse inside the same macro pass.
        inline_peg_state.escaped_labels = state.escaped_labels.relative_to(location.absolute_start);
        if inline_ctx
            .substitutions
            .precedes(Substitution::Quotes, Substitution::Macros)
        {
            inline_peg_state.last_url_boundary = Some(InlineUrlBoundary::Formatted(0));
        } else if inline_ctx
            .substitutions
            .precedes(Substitution::Macros, Substitution::Quotes)
        {
            // The opening quote marker still precedes the URL at the macro stage.
            inline_peg_state.pending_quote = delimiter;
        }
    }
    if !autolinks {
        // Link-label delimiters supply the boundaries, not the outer formatting mark.
        inline_peg_state.outer_constrained_delimiter = None;
    }
    if !processed.passthroughs.is_empty() {
        if text.contains("[[") || text.contains("anchor:") {
            inline_peg_state.reference_text_context =
                Some(Rc::new(super::reference_text::ReferenceTextContext {
                    source: state.source_view(),
                    passthroughs: processed.passthroughs.clone().into(),
                }));
        }
        inline_peg_state.attribute_passthroughs = if processed
            .passthroughs
            .iter()
            .any(|pass| !pass.attribute_fragments.is_empty())
            || (state.options.compatibility_mode == crate::CompatibilityMode::Asciidoctor
                && text.contains("]���"))
        {
            processed.passthroughs.clone().into()
        } else {
            Rc::default()
        };
    }
    inline_peg_state.empty_attribute_offsets = empty_attribute_offsets(processed, state, location);
    inline_peg_state.inactive_link_delimiters =
        inactive_link_delimiters(processed, state, location, inline_ctx.substitutions);
    inline_peg_state.literal_mailbox_underscores =
        literal_mailbox_underscores(processed, state, location, inline_ctx.substitutions);
    inline_peg_state.raw_angle_ends =
        raw_angle_ends(processed, state, location, inline_ctx.substitutions);
    inline_peg_state.attribute_value_ranges = attribute_value_ranges(processed, state, location);
    inline_peg_state.resolved_reference_ranges =
        resolved_reference_ranges(processed, state, location);
    inline_peg_state.late_attribute_sources =
        late_attribute_sources(processed, state, location, inline_ctx.substitutions);
    let simple = !verbatim
        && scan::allowed(state, block_metadata)
        && processed.passthroughs.is_empty()
        && processed.source_map.replacements.is_empty()
        && scan::replacement_text(text);
    let inlines = parse_nested_inlines(text, &mut inline_peg_state, |text, state| {
        parse_inline_nodes(state, text, verbatim, autolinks, simple)
    });

    let warnings = inline_peg_state.take_inline_warnings();
    let mut inlines = inlines
        .map_err(|error| adjust_peg_error_position(error, location.absolute_start, state))?;

    inlines = super::inlines::typography::resolve_plain(
        inlines,
        &inline_peg_state,
        state.scope == ParserScope::Document
            || state.inline_ctx.rules.contains(InlineRules::ISOLATED_TEXT),
    );
    super::passthrough_processing::prepare_index_catalogs(&mut inlines, &inline_peg_state);
    let labels = inlines
        .iter_mut()
        .try_for_each(|inline| -> Result<(), Error> {
            if let InlineNode::Anchor(anchor) = inline {
                anchor.bibliography_label =
                    parse_bibliography_label(&inline_peg_state, &anchor.location)?;
            }
            Ok(())
        });
    let warnings = warnings
        .into_iter()
        .chain(inline_peg_state.take_inline_warnings());
    let context = super::location_mapping::LocationMappingContext {
        state,
        processed,
        base_location: location,
    };
    for mut warning in warnings {
        if let Some(source) = &mut warning.location {
            *source = state.create_error_source_location(context.map_location(&source.location)?);
        }
        state.add_warning(warning);
    }
    labels?;
    Ok(inlines)
}

fn parse_inline_nodes<'a>(
    inline_peg_state: &mut ParserState<'a>,
    text: &'a str,
    verbatim: bool,
    autolinks: bool,
    simple: bool,
) -> Result<Vec<InlineNode<'a>>, peg::error::ParseError<peg::str::LineCol>> {
    if simple {
        return Ok(vec![InlineNode::Plain(Plain {
            content: text.into(),
            escaped: false,
            location: inline_peg_state.create_block_location(0, text.len(), 0),
        })]);
    }
    if inline_peg_state.retained_inline.is_some() {
        inline_peg_state.inline_candidates =
            super::inlines::extensions::candidates(inline_peg_state);
    }
    if inline_peg_state.inline_candidates.is_some() {
        inline_parser::extension_inlines(text, inline_peg_state, verbatim)
    } else if verbatim {
        inline_parser::verbatim_inlines(text, inline_peg_state)
    } else if !autolinks {
        inline_parser::inlines_no_autolinks(text, inline_peg_state)
    } else if inline_peg_state.quotes_only {
        inline_parser::quotes_only_inlines(text, inline_peg_state)
    } else {
        inline_parser::inlines(text, inline_peg_state)
    }
}

fn late_attribute_sources<'a>(
    processed: &ProcessedContent<'a>,
    state: &ParserState<'a>,
    location: &Location,
    plan: SubstitutionPlan,
) -> Vec<(Range<usize>, &'a str)> {
    if ![
        Substitution::Macros,
        Substitution::Quotes,
        Substitution::Replacements,
    ]
    .into_iter()
    .any(|stage| plan.precedes(stage, Substitution::Attributes))
    {
        return Vec::new();
    }
    let mut sources = Vec::new();
    let mut original = location.absolute_start;
    let mut expanded = 0;
    for replacement in &processed.source_map.replacements {
        if replacement.absolute_start < original {
            continue;
        }
        expanded += replacement.absolute_start - original;
        if replacement.kind.is_reference()
            && let Some(source) =
                state.source_slice(replacement.absolute_start..replacement.absolute_end)
        {
            sources.push((expanded..expanded + replacement.byte_len, source));
        }
        expanded += replacement.byte_len;
        original = replacement.absolute_end;
    }
    let inherited = &state.late_attribute_sources;
    let first = inherited.partition_point(|(range, _)| range.start < location.absolute_start);
    sources.extend(
        inherited
            .iter()
            .skip(first)
            .take_while(|(range, _)| range.start <= location.absolute_end + 1)
            .filter(|(range, _)| range.end <= location.absolute_end + 1)
            .map(|(range, source)| {
                (
                    range.start - location.absolute_start..range.end - location.absolute_start,
                    *source,
                )
            }),
    );
    sources.sort_unstable_by_key(|(range, _)| range.start);
    sources
}

pub(super) fn trim_bibliography_label(text: &str) -> &str {
    // Asciidoctor strips leading ASCII spaces but keeps one supplied character.
    let spaces = text.len() - text.trim_start_matches(' ').len();
    text.get(spaces.min(text.len().saturating_sub(1))..)
        .unwrap_or_default()
}

fn parse_bibliography_label<'a>(
    state: &ParserState<'a>,
    location: &Location,
) -> Result<Option<Box<BibliographyLabel<'a>>>, Error> {
    let Some(start) = location.absolute_start.checked_sub(1) else {
        return Ok(None);
    };
    let Some(anchor) = state.source_slice(start..location.absolute_end + 2) else {
        return Ok(None);
    };
    let Some(body) = anchor
        .strip_prefix("[[[")
        .and_then(|s| s.strip_suffix("]]]"))
    else {
        return Ok(None);
    };
    let Some((_, label)) = body.split_once(',') else {
        return Ok(None);
    };
    let label = trim_bibliography_label(label);
    let offset = start + anchor.len() - 3 - label.len();
    let mut inline_ctx = state.inline_ctx;
    inline_ctx.offset = 0;
    inline_ctx.rules.remove(InlineRules::EOI_HARD_BREAK);
    let mut child = ParserState::for_inline_parsing(label, state, inline_ctx);
    child.attribute_value_ranges = state
        .attribute_value_ranges
        .iter()
        .filter_map(|range| {
            let start = range.start.max(offset);
            let end = range.end.min(offset + label.len());
            (start < end).then_some(start.saturating_sub(offset)..end.saturating_sub(offset))
        })
        .collect();
    // Passthroughs and attributes were already processed with the list item.
    // Keep their placeholders and ranges until the enclosing location mapping.
    let parsed = if label.is_empty() {
        Ok(Vec::new())
    } else {
        parse_nested_inlines(label, &mut child, inline_parser::inlines)
    };
    for mut warning in child.take_inline_warnings() {
        if let Some(source) = &mut warning.location {
            let location = state.create_location(
                offset + source.location.absolute_start,
                offset + source.location.absolute_end,
            );
            *source = state.create_error_source_location(location);
        }
        state.add_warning(warning);
    }
    let content = parsed.map_err(|error| adjust_peg_error_position(error, offset, state))?;
    let mut content = super::inlines::typography::resolve_plain(content, &child, false);
    for inline in &mut content {
        super::location_walk::walk_inline_locations_mut(inline, &mut |location| {
            location.absolute_start += offset;
            location.absolute_end += offset;
        });
    }
    Ok(Some(Box::new(BibliographyLabel {
        source: Some(label),
        content: content.into(),
    })))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum InlineTarget {
    Content,
    Formatted(Option<u8>),
    Heading,
    Verbatim,
}

/// Only natural cross-reference lookup needs the restored heading text.
/// Other callers keep their authored source and the parsed nodes.
pub(super) fn heading_inlines<'a>(
    state: &mut ParserState<'a>,
    block_metadata: &BlockParsingMetadata,
    start: usize,
    end: usize,
    offset: usize,
    content: &'a str,
) -> Result<(Vec<InlineNode<'a>>, &'a str), Error> {
    process_inline_content(
        state,
        block_metadata,
        start,
        end,
        offset,
        content,
        InlineTarget::Heading,
    )
}

#[tracing::instrument(skip_all, fields(content_start = content_start, end = end, offset = offset))]
pub(crate) fn process_inlines<'a>(
    state: &mut ParserState<'a>,
    block_metadata: &BlockParsingMetadata,
    content_start: usize,
    end: usize,
    offset: usize,
    content: &'a str,
) -> Result<Vec<InlineNode<'a>>, Error> {
    process_inline_content(
        state,
        block_metadata,
        content_start,
        end,
        offset,
        content,
        InlineTarget::Content,
    )
    .map(|(nodes, _)| nodes)
}

pub(super) fn process_formatted_inlines<'a>(
    state: &mut ParserState<'a>,
    block_metadata: &BlockParsingMetadata,
    content_start: usize,
    end: usize,
    offset: usize,
    content: &'a str,
) -> Result<Vec<InlineNode<'a>>, Error> {
    process_inline_content(
        state,
        block_metadata,
        content_start,
        end,
        offset,
        content,
        InlineTarget::Formatted(state.input.as_bytes().get(end).copied()),
    )
    .map(|(nodes, _)| nodes)
}

pub(super) fn process_verbatim_inlines<'a>(
    state: &mut ParserState<'a>,
    block_metadata: &BlockParsingMetadata,
    content_start: usize,
    content: &'a str,
) -> Result<Vec<InlineNode<'a>>, Error> {
    let (nodes, _) = process_inline_content(
        state,
        block_metadata,
        content_start,
        content_start + content.len(),
        0,
        content,
        InlineTarget::Verbatim,
    )?;
    Ok(nodes
        .into_iter()
        .map(|node| {
            let InlineNode::Plain(text) = node else {
                return node;
            };
            if text.escaped {
                InlineNode::raw(crate::Raw {
                    metadata: None,
                    content: text.content,
                    location: text.location,
                    subs: vec![Substitution::SpecialChars],
                })
            } else {
                InlineNode::Verbatim(crate::Verbatim {
                    content: text.content,
                    location: text.location,
                })
            }
        })
        .collect())
}

// Streamed AsciiDoc cells still have the table's escape characters.
// Drop each backslash before interpreting markup, retaining the position
// of the separator and every subsequent character in the original cell.
pub(super) fn decoded_cell_text<'a>(
    state: &ParserState<'a>,
    text: &'a str,
    start: usize,
) -> Option<(&'a str, SourceMap)> {
    let separator = state.raw_cell_separator?;
    let Cow::Owned(decoded) = decode_cell_escapes(text, separator) else {
        return None;
    };
    let mut map = SourceMap::default();
    for (pos, _) in text.match_indices('\\') {
        if text[pos + 1..].starts_with(separator) {
            map.add_replacement(start + pos, start + pos + 1, 0, ProcessedKind::Indentation);
        }
    }
    Some((state.intern_str(&decoded), map))
}

fn process_inline_content<'a>(
    state: &mut ParserState<'a>,
    block_metadata: &BlockParsingMetadata,
    content_start: usize,
    end: usize,
    offset: usize,
    content: &'a str,
    target: InlineTarget,
) -> Result<(Vec<InlineNode<'a>>, &'a str), Error> {
    let verbatim = target == InlineTarget::Verbatim;
    // The existing plain-text alphabet excludes every preprocessing trigger.
    // For an exact source slice the parent already has the final location.
    // Expanded, synthetic and extension content still takes the mapped path.
    if !verbatim
        && state.options.extensions.is_none()
        && end.checked_sub(content_start) == Some(content.len())
        && state
            .input
            .get(content_start + offset..end + offset)
            .is_some_and(|text| std::ptr::eq(text, content))
        && (state.scope != ParserScope::Document || !content.trim().is_empty())
    {
        if plain_text(content) {
            let node = InlineNode::Plain(Plain {
                content: content.into(),
                escaped: false,
                location: state.create_block_location(content_start, end, offset),
            });
            return Ok((vec![node], content));
        }
        if scan::allowed(state, block_metadata)
            && let Some(nodes) = scan::nodes(
                state,
                content,
                content_start + offset,
                !block_metadata.hardbreaks
                    && !state.hardbreaks
                    && !state.inline_ctx.rules.contains(InlineRules::HARD_BREAKS),
            )
        {
            return Ok((nodes, content));
        }
    }
    let decoded = decoded_cell_text(state, content, content_start + offset);
    let (location, mut processed) = preprocess_inline_content(
        state,
        content_start,
        end,
        offset,
        decoded.as_ref().map_or(content, |(text, _)| *text),
        block_metadata.substitutions,
    )?;
    if let Some((_, map)) = decoded {
        processed.source_map.append_origin(map);
    }
    let source = processed_text_as_outer(&processed, state);
    // Empty expansions have no nodes. Whitespace can be dropped for a block,
    // but remains content inside formatting, including spaces from attributes.
    if processed.text.is_empty()
        || (!verbatim && state.scope == ParserScope::Document && processed.text.trim().is_empty())
    {
        return Ok((Vec::new(), source));
    }
    let content = parse_processed_inlines(
        &processed,
        source,
        state,
        block_metadata,
        &location,
        true,
        target,
    )?;
    processed.attribute_substitutions = block_metadata.substitutions;
    let inlines =
        super::location_mapping::map_paragraph_locations(state, &processed, content, &location)?;
    let source = if target != InlineTarget::Heading || processed.passthroughs.is_empty() {
        source
    } else {
        let restored =
            super::passthrough_processing::replace_passthrough_placeholders(source, &processed);
        state.intern_str(&restored)
    };
    Ok((inlines, source))
}

/// Process inlines with autolinks suppressed.
///
/// Used inside URL macros, mailto macros, and cross-references where nested
/// autolinks would cause incorrect parsing.
#[tracing::instrument(skip_all, fields(content_start = content_start, end = end, offset = offset))]
pub(super) fn process_inlines_no_autolinks<'a>(
    state: &mut ParserState<'a>,
    block_metadata: &BlockParsingMetadata,
    content_start: usize,
    end: usize,
    offset: usize,
    content: &'a str,
) -> Result<Vec<InlineNode<'a>>, Error> {
    let (location, mut processed) = preprocess_inline_content(
        state,
        content_start,
        end,
        offset,
        content,
        block_metadata.substitutions,
    )?;
    if processed.text.is_empty() {
        return Ok(Vec::new());
    }
    let source = processed_text_as_outer(&processed, state);
    let content = parse_processed_inlines(
        &processed,
        source,
        state,
        block_metadata,
        &location,
        false,
        InlineTarget::Content,
    )?;
    processed.attribute_substitutions = block_metadata.substitutions;
    super::location_mapping::map_inline_locations(state, &processed, content, &location)
}
