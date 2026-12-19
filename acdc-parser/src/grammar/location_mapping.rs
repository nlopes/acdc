use std::{borrow::Cow, mem::take};

use crate::{
    Anchor, AttributeValue, CompatibilityMode, Error, IndexTermKind, IndexTermRelationship,
    InlineNode, Location, PassthroughKind, Plain, ProcessedContent, Source, Substitution,
    model::substitution::{SubstitutionPlan, character_reference_end},
};

use super::{
    ParserState,
    character_references::{restore, whole},
    marked_text::map_marked_text_locations,
    passthrough_processing::replace_passthrough_placeholders,
    utf8_utils::RoundDirection,
};

/// Clamp a Location's byte offsets to valid bounds within the input string
/// and ensure they fall on UTF-8 character boundaries.
///
/// This only operates on `absolute_start/end` - the canonical byte offsets.
/// `Position` fields (line/column) are not modified.
fn clamp_location_bounds(location: &mut Location, state: &ParserState<'_>) {
    let input_len = state.source_len();

    // Clamp to input bounds
    location.absolute_start = location.absolute_start.min(input_len);
    location.absolute_end = location.absolute_end.min(input_len);

    // Ensure start is on a valid UTF-8 boundary (round backward)
    location.absolute_start = state.source_snap(location.absolute_start, RoundDirection::Backward);

    // Ensure end is on a valid UTF-8 boundary (round forward)
    location.absolute_end = state.source_snap(location.absolute_end, RoundDirection::Forward);

    // Ensure start <= end
    if location.absolute_start > location.absolute_end {
        location.absolute_end = location.absolute_start;
    }
}

/// Recursively clamp all locations in an `InlineNode` to valid bounds.
pub(super) fn clamp_inline_node_locations(node: &mut InlineNode, state: &ParserState<'_>) {
    super::location_walk::walk_inline_locations_mut(node, &mut |loc| {
        clamp_location_bounds(loc, state);
    });
}

/// Source text and substitutions for inline locations relative to one base.
pub(super) struct LocationMappingContext<'a, 'b> {
    pub(in crate::grammar) state: &'a ParserState<'b>,
    pub(in crate::grammar) processed: &'a ProcessedContent<'b>,
    pub(in crate::grammar) base_location: &'a Location,
}

impl<'a> LocationMappingContext<'_, 'a> {
    fn restore_passthrough_text(&self, text: &str) -> Option<&'a str> {
        contains_passthrough_placeholders(text, self.processed).then(|| {
            self.state
                .intern_str(&replace_passthrough_placeholders(text, self.processed))
        })
    }

    fn map_extension(&self, call: &mut crate::extensions::RetainedInline<'a>) -> Result<(), Error> {
        let location = self.map_location(&call.literal.location)?;
        let args = std::sync::Arc::make_mut(&mut call.args);
        args.file = self
            .state
            .create_error_source_location(location.clone())
            .file;
        if let Some(entry) = self
            .state
            .options
            .extensions
            .as_ref()
            .and_then(|r| r.inline_registration(&args.name).map(|(_, entry)| entry))
            && let Some(source) = self.state.source_tail(location.absolute_start)
            && let Some((target, body, len)) = super::inlines::extensions::arguments(entry, source)
        {
            args.target = target;
            args.body = body;
            call.literal.content = std::borrow::Cow::Borrowed(&source[..len]);
        }
        call.literal.location = location;
        Ok(())
    }

    fn map_symbol_location(&self, loc: &Location) -> Result<Location, Error> {
        let mapped = self.map_location(loc)?;
        let start = self
            .processed
            .source_map
            .map_token_position(self.base_location.absolute_start + loc.absolute_start)?;
        let start = self.state.source_snap(start, RoundDirection::Backward);
        Ok(self.state.create_location(start, mapped.absolute_end))
    }

    /// Map an inclusive preprocessed span to source coordinates, preserving
    /// the end bias of substitutions.
    pub(super) fn map_location(&self, loc: &Location) -> Result<Location, Error> {
        let Self {
            state,
            processed,
            base_location,
        } = *self;
        tracing::trace!(
            start = loc.absolute_start,
            end = loc.absolute_end,
            "mapping inline location"
        );

        // Convert processed-relative absolute offsets into document-absolute offsets
        let processed_abs_start = base_location.absolute_start + loc.absolute_start;
        let processed_abs_end = base_location.absolute_start + loc.absolute_end;

        // Map those through the preprocessor source map back to original source
        let mut mapped_abs_start = processed.source_map.map_position(processed_abs_start)?;
        let mut mapped_abs_end = processed.source_map.map_end_position(processed_abs_end)?;

        // Clamp to input bounds - preprocessor expansion can produce positions beyond input length
        let input_len = state.source_len();
        mapped_abs_start = mapped_abs_start.min(input_len);
        mapped_abs_end = mapped_abs_end.min(input_len);

        // Ensure mapped positions are on valid UTF-8 boundaries
        mapped_abs_start = state.source_snap(mapped_abs_start, RoundDirection::Backward);
        mapped_abs_end = state.source_snap(mapped_abs_end, RoundDirection::Forward);

        // Compute human positions from the document's line map
        let start_pos = state.source_position(mapped_abs_start);
        let end_pos = state.source_position(mapped_abs_end);

        Ok(Location {
            absolute_start: mapped_abs_start,
            absolute_end: mapped_abs_end,
            start: start_pos,
            end: end_pos,
        })
    }
}

/// Expand a collapsed location to its original attribute reference span.
pub(super) fn extend_attribute_location_if_needed(
    state: &ParserState<'_>,
    processed: &ProcessedContent<'_>,
    mut location: Location,
) -> Location {
    // Check if location is collapsed and we have attribute replacements to consider
    if location.absolute_start == location.absolute_end
        && !processed.source_map.replacements.is_empty()
    {
        // Find the attribute replacement that contains this collapsed location
        if let Some(attr_replacement) = processed.source_map.replacements.iter().find(|rep| {
            rep.kind.is_attribute()
                && location.absolute_start >= rep.absolute_start
                && location.absolute_start < rep.absolute_end
        }) {
            tracing::trace!(
                start = attr_replacement.absolute_start,
                end = attr_replacement.absolute_end,
                "extending collapsed location to full attribute span",
            );

            // Extend location to cover the full original attribute
            let start_pos = state.source_position(attr_replacement.absolute_start);
            let end_pos = state.source_position(attr_replacement.absolute_end);
            location = Location {
                absolute_start: attr_replacement.absolute_start,
                absolute_end: attr_replacement.absolute_end,
                start: start_pos,
                end: end_pos,
            };
        }
    }
    location
}

/// Map formatted text's inner nodes back to source coordinates, expanding
/// passthrough placeholders and extending attribute-substituted spans.
pub(super) fn map_inner_content_locations<'a>(
    content: Vec<InlineNode<'a>>,
    ctx: &LocationMappingContext<'_, 'a>,
) -> Result<Vec<InlineNode<'a>>, Error> {
    let mapped = map_nodes(content, |node| {
        match node {
            InlineNode::Extension(call) => {
                ctx.map_extension(call)?;
            }
            InlineNode::Plain(plain) => {
                let expanded = map_plain_text_inline_locations(plain, ctx)?;
                if expanded.is_none() {
                    plain.location = extend_attribute_location_if_needed(
                        ctx.state,
                        ctx.processed,
                        plain.location.clone(),
                    );
                }
                return Ok(expanded);
            }
            marked_text @ InlineNode::Formatted(_) => map_marked_text_locations(marked_text, ctx)?,
            inline_macro @ (InlineNode::Autolink(_)
            | InlineNode::Button(_)
            | InlineNode::CrossReference(_)
            | InlineNode::Footnote(_)
            | InlineNode::Icon(_)
            | InlineNode::Image(_)
            | InlineNode::IndexTerm(_)
            | InlineNode::KeyboardShortcut(_)
            | InlineNode::Link(_)
            | InlineNode::Mailto(_)
            | InlineNode::MenuPath(_)
            | InlineNode::Passthrough(_)
            | InlineNode::Stem(_)
            | InlineNode::UrlMacro(_)) => map_inline_macro(inline_macro, ctx)?,
            InlineNode::Anchor(anchor) => map_anchor_locations(anchor, ctx)?,
            InlineNode::CharacterReference(reference) => {
                reference.location = ctx.map_symbol_location(&reference.location)?;
            }
            InlineNode::Symbol(symbol) => {
                symbol.location = ctx.map_symbol_location(&symbol.location)?;
            }
            InlineNode::Raw(raw) => {
                raw.location = ctx.map_location(&raw.location)?;
                if let Some(id) = raw
                    .metadata
                    .as_mut()
                    .and_then(|metadata| metadata.id.as_mut())
                {
                    id.location = ctx.map_location(&id.location)?;
                }
            }
            // Invisible nodes and resolved escapes still use the enclosing text's local coordinates.
            InlineNode::Verbatim(_)
            | InlineNode::StandaloneCurvedApostrophe(_)
            | InlineNode::LineBreak(_)
            | InlineNode::Callout(_) => {
                *node.location_mut() = ctx.map_location(node.location())?;
            }
        }
        Ok(None)
    })?;
    Ok(resolve_profile_context(mapped, ctx, false))
}

/// Keep the original buffer unless a node expands into a replacement sequence.
fn map_nodes<'a>(
    mut content: Vec<InlineNode<'a>>,
    mut map_node: impl FnMut(&mut InlineNode<'a>) -> Result<Option<Vec<InlineNode<'a>>>, Error>,
) -> Result<Vec<InlineNode<'a>>, Error> {
    let mut expansion = None;
    for (index, node) in content.iter_mut().enumerate() {
        if let Some(nodes) = map_node(node)? {
            expansion = Some((index, nodes));
            break;
        }
    }
    let Some((index, nodes)) = expansion else {
        return Ok(content);
    };

    // After the first expansion, append into a new buffer so later expansions
    // do not repeatedly shift the remaining nodes.
    let mut mapped = Vec::with_capacity(content.len() - 1 + nodes.len());
    let mut remaining = content.into_iter();
    mapped.extend(remaining.by_ref().take(index));
    let _ = remaining.next();
    mapped.extend(nodes);
    for mut node in remaining {
        if let Some(nodes) = map_node(&mut node)? {
            mapped.extend(nodes);
        } else {
            mapped.push(node);
        }
    }
    Ok(mapped)
}

fn contains_passthrough_placeholders(content: &str, processed: &ProcessedContent<'_>) -> bool {
    !processed.passthroughs.is_empty()
        && content.contains("���")
        && processed.passthroughs.iter().enumerate().any(|(index, _)| {
            let placeholder = format!("���{index}���");
            content.contains(&placeholder)
        })
}

/// Map parsed inline locations to source coordinates and expand passthrough placeholders.
#[tracing::instrument(level = "trace", skip_all, fields(node_count = content.len(), start = location.absolute_start, end = location.absolute_end))]
pub(super) fn map_inline_locations<'a>(
    state: &ParserState<'a>,
    processed: &ProcessedContent<'a>,
    content: Vec<InlineNode<'a>>,
    location: &Location,
) -> Result<Vec<InlineNode<'a>>, Error> {
    map_locations(state, processed, content, location, false)
}

pub(super) fn map_paragraph_locations<'a>(
    state: &ParserState<'a>,
    processed: &ProcessedContent<'a>,
    content: Vec<InlineNode<'a>>,
    location: &Location,
) -> Result<Vec<InlineNode<'a>>, Error> {
    map_locations(
        state,
        processed,
        content,
        location,
        state.scope == super::state::ParserScope::Document,
    )
}

fn map_locations<'a>(
    state: &ParserState<'a>,
    processed: &ProcessedContent<'a>,
    content: Vec<InlineNode<'a>>,
    location: &Location,
    paragraph: bool,
) -> Result<Vec<InlineNode<'a>>, Error> {
    let ctx = LocationMappingContext {
        state,
        processed,
        base_location: location,
    };

    let mapped = map_nodes(content, |inline| {
        match inline {
            InlineNode::Extension(call) => {
                ctx.map_extension(call)?;
            }
            InlineNode::Plain(plain) => {
                return map_plain_text_inline_locations(plain, &ctx);
            }
            marked_text @ InlineNode::Formatted(_) => map_marked_text_locations(marked_text, &ctx)?,
            InlineNode::StandaloneCurvedApostrophe(standalone) => {
                standalone.location = ctx.map_location(&standalone.location)?;
            }
            InlineNode::CharacterReference(reference) => {
                reference.location = ctx.map_symbol_location(&reference.location)?;
            }
            InlineNode::Symbol(symbol) => {
                symbol.location = ctx.map_symbol_location(&symbol.location)?;
            }
            inline_macro @ (InlineNode::Autolink(_)
            | InlineNode::Button(_)
            | InlineNode::CrossReference(_)
            | InlineNode::Footnote(_)
            | InlineNode::Icon(_)
            | InlineNode::Image(_)
            | InlineNode::IndexTerm(_)
            | InlineNode::KeyboardShortcut(_)
            | InlineNode::Link(_)
            | InlineNode::Mailto(_)
            | InlineNode::MenuPath(_)
            | InlineNode::Passthrough(_)
            | InlineNode::Stem(_)
            | InlineNode::UrlMacro(_)) => map_inline_macro(inline_macro, &ctx)?,
            InlineNode::LineBreak(lb) => lb.location = ctx.map_location(&lb.location)?,
            InlineNode::Raw(raw) => {
                if contains_passthrough_placeholders(&raw.content, processed) {
                    let mut plain = Plain {
                        content: raw.content.clone(),
                        location: raw.location.clone(),
                        escaped: false,
                    };
                    let expanded = map_plain_text_inline_locations(&mut plain, &ctx)?;
                    return Ok(expanded.map(|mut nodes| {
                        for node in &mut nodes {
                            if let InlineNode::Plain(plain) = node {
                                *node = InlineNode::raw(crate::Raw {
                                    metadata: None,
                                    content: plain.content.clone(),
                                    location: plain.location.clone(),
                                    subs: raw.subs.clone(),
                                });
                            }
                        }
                        nodes
                    }));
                }
                raw.location = ctx.map_location(&raw.location)?;
                if let Some(id) = raw
                    .metadata
                    .as_mut()
                    .and_then(|metadata| metadata.id.as_mut())
                {
                    id.location = ctx.map_location(&id.location)?;
                }
            }
            InlineNode::Verbatim(verbatim) => {
                verbatim.location = ctx.map_location(&verbatim.location)?;
            }
            InlineNode::Anchor(anchor) => map_anchor_locations(anchor, &ctx)?,
            InlineNode::Callout(callout) => {
                callout.location = ctx.map_location(&callout.location)?;
            }
        }
        Ok(None)
    })?;
    Ok(resolve_profile_context(mapped, &ctx, paragraph))
}

fn resolve_profile_context<'a>(
    nodes: Vec<InlineNode<'a>>,
    ctx: &LocationMappingContext<'_, 'a>,
    paragraph: bool,
) -> Vec<InlineNode<'a>> {
    let empty_profile = ctx
        .processed
        .passthroughs
        .iter()
        .any(|pass| pass.text.as_deref().is_some_and(str::is_empty));
    if !super::inlines::typography::needs_profile_context(&nodes, empty_profile) {
        return nodes;
    }
    let mut inline_ctx = ctx.state.inline_ctx;
    inline_ctx.substitutions = ctx.processed.attribute_substitutions;
    let mut state = ParserState::for_inline_parsing(ctx.state.input, ctx.state, inline_ctx);
    // The nodes already carry document offsets, so keep the parent's window
    // origin instead of the inline-local coordinates.
    state.set_source_view(ctx.state.source_view());
    state
        .attribute_value_ranges
        .clone_from(&ctx.state.attribute_value_ranges);
    state.attribute_value_ranges.extend(
        ctx.processed
            .source_map
            .replacements
            .iter()
            .filter(|replacement| {
                replacement.kind.is_attribute()
                    || ctx.processed.passthroughs.iter().any(|pass| {
                        pass.kind == PassthroughKind::AttributeRef
                            && pass.location.absolute_start == replacement.absolute_start
                            && pass.location.absolute_end == replacement.absolute_end
                    })
            })
            .map(|replacement| replacement.absolute_start..replacement.absolute_end),
    );
    state
        .attribute_value_ranges
        .sort_unstable_by_key(|range| range.start);
    super::inlines::typography::resolve_plain(nodes, &state, paragraph && empty_profile)
}

fn map_anchor_locations<'a>(
    anchor: &mut Anchor<'a>,
    ctx: &LocationMappingContext<'_, 'a>,
) -> Result<(), Error> {
    let LocationMappingContext {
        state,
        processed,
        base_location: location,
    } = *ctx;
    anchor.location = ctx.map_location(&anchor.location)?;
    if let Some(label) = &mut anchor.bibliography_label {
        label.content = (map_inline_locations(
            state,
            processed,
            take(label.content.inlines_mut()),
            location,
        )?)
        .into();
        // Citation registration uses source lines before passthrough extraction.
        label.source = anchor
            .location
            .absolute_start
            .checked_sub(1)
            .and_then(|start| state.source_slice(start..anchor.location.absolute_end + 2))
            .and_then(|source| source.strip_prefix("[[["))
            .and_then(|source| source.split_once("]]]").map(|(label, _)| label))
            .and_then(|source| {
                source
                    .split_once(',')
                    .map(|(_, label)| super::inline_processing::trim_bibliography_label(label))
            })
            .filter(|source| !source.contains(['\n', '\r']));
    }
    if let Some(content) = &mut anchor.xreflabel {
        *content.inlines_mut() =
            map_inline_locations(state, processed, take(content.inlines_mut()), location)?;
    }
    Ok(())
}

fn restore_reference_label_passthroughs<'a>(
    label: &'a str,
    state: &ParserState<'a>,
    processed: &ProcessedContent<'a>,
) -> &'a str {
    let mut restored = None;
    for (index, passthrough) in processed.passthroughs.iter().enumerate() {
        let placeholder = format!("���{index}���");
        let current = restored.as_deref().unwrap_or(label);
        if !current.contains(&placeholder) {
            continue;
        }
        let replacement = match passthrough.kind {
            PassthroughKind::AttributeRef => passthrough.text.as_deref().unwrap_or_default(),
            PassthroughKind::Single
            | PassthroughKind::Double
            | PassthroughKind::Triple
            | PassthroughKind::Macro => state
                .input
                .get(passthrough.location.absolute_start..passthrough.location.absolute_end)
                .or(passthrough.text.as_deref())
                .unwrap_or_default(),
        };
        restored = Some(current.replace(&placeholder, replacement));
    }
    match restored {
        Some(restored) => state.intern_str(&restored),
        None => label,
    }
}

fn restore_inline_metadata<'a>(
    metadata: &mut crate::InlineMetadata<'a>,
    attributes: &mut crate::model::MacroAttributes<'a>,
    ctx: &LocationMappingContext<'_, 'a>,
) {
    let restore = |text: &str| ctx.restore_passthrough_text(text);
    if metadata
        .roles
        .iter()
        .any(|role| contains_passthrough_placeholders(role, ctx.processed))
    {
        metadata.roles = take(&mut metadata.roles)
            .into_iter()
            .flat_map(|role| {
                let role = ctx.state.intern_text(&role);
                crate::model::split_tokens(restore(role).unwrap_or(role))
            })
            .collect();
    }
    if attributes
        .options
        .iter()
        .any(|option| contains_passthrough_placeholders(option, ctx.processed))
    {
        attributes.options = take(&mut attributes.options)
            .into_iter()
            .flat_map(|option| {
                let option = ctx.state.intern_text(&option);
                restore(option).unwrap_or(option).split(',')
            })
            .map(str::trim)
            .filter(|option| !option.is_empty())
            .collect();
    }
    if let Some(id) = &mut metadata.id
        && let Some(restored) = restore(&id.id)
    {
        id.id = restored.into();
    }
}

fn restore_macro_attributes<'a>(
    inline_macro: &mut InlineNode<'a>,
    ctx: &LocationMappingContext<'_, 'a>,
) {
    if ctx.processed.passthroughs.is_empty() {
        return;
    }

    let restore = |text: &str| ctx.restore_passthrough_text(text);
    let attributes = match inline_macro {
        InlineNode::Link(link) => {
            restore_inline_metadata(&mut link.metadata, &mut link.macro_attributes, ctx);
            &mut link.macro_attributes.attributes
        }
        InlineNode::UrlMacro(url) => {
            restore_inline_metadata(&mut url.metadata, &mut url.macro_attributes, ctx);
            &mut url.macro_attributes.attributes
        }
        InlineNode::Mailto(mailto) => {
            restore_inline_metadata(&mut mailto.metadata, &mut mailto.macro_attributes, ctx);
            &mut mailto.macro_attributes.attributes
        }
        InlineNode::Icon(icon) => {
            restore_inline_metadata(&mut icon.metadata, &mut icon.macro_attributes, ctx);
            &mut icon.macro_attributes.attributes
        }
        InlineNode::CrossReference(xref) => {
            restore_inline_metadata(&mut xref.metadata, &mut xref.macro_attributes, ctx);
            &mut xref.macro_attributes.attributes
        }
        InlineNode::IndexTerm(term) => {
            restore_inline_metadata(&mut term.metadata, &mut term.macro_attributes, ctx);
            &mut term.macro_attributes.attributes
        }
        InlineNode::Image(image) => {
            restore_inline_metadata(&mut image.metadata, &mut image.macro_attributes, ctx);
            &mut image.macro_attributes.attributes
        }
        InlineNode::Anchor(_)
        | InlineNode::Formatted(_)
        | InlineNode::Callout(_)
        | InlineNode::CharacterReference(_)
        | InlineNode::Extension(_)
        | InlineNode::LineBreak(_)
        | InlineNode::Plain(_)
        | InlineNode::Raw(_)
        | InlineNode::StandaloneCurvedApostrophe(_)
        | InlineNode::Symbol(_)
        | InlineNode::Verbatim(_)
        | InlineNode::Footnote(_)
        | InlineNode::KeyboardShortcut(_)
        | InlineNode::Button(_)
        | InlineNode::MenuPath(_)
        | InlineNode::Autolink(_)
        | InlineNode::Passthrough(_)
        | InlineNode::Stem(_) => return,
    };

    // Restore after attribute parsing so protected commas and brackets stay in the value.
    for value in attributes.values_mut() {
        if let AttributeValue::String(text) = value
            && let Some(restored) = restore(text)
        {
            *text = Cow::Borrowed(restored);
        }
    }
}

fn restore_macro_passthroughs<'a>(
    inline_macro: &mut InlineNode<'a>,
    ctx: &LocationMappingContext<'_, 'a>,
) -> Result<(), Error> {
    if ctx.processed.passthroughs.is_empty() {
        return Ok(());
    }
    restore_macro_attributes(inline_macro, ctx);

    if let InlineNode::Mailto(mailto) = inline_macro {
        for value in [&mut mailto.subject, &mut mailto.body] {
            if let Some(text) = value
                && let Some(restored) = ctx.restore_passthrough_text(text)
            {
                *value = Some(restored.into());
            }
        }
    }

    let target = match inline_macro {
        InlineNode::Link(link) => Some(&mut link.target),
        InlineNode::UrlMacro(url) => Some(&mut url.target),
        InlineNode::Mailto(mailto) => Some(&mut mailto.target),
        InlineNode::Autolink(autolink) => Some(&mut autolink.url),
        InlineNode::Icon(icon) => Some(&mut icon.target),
        InlineNode::Image(image) => Some(&mut image.source),
        InlineNode::Anchor(_)
        | InlineNode::Formatted(_)
        | InlineNode::Callout(_)
        | InlineNode::CharacterReference(_)
        | InlineNode::Extension(_)
        | InlineNode::LineBreak(_)
        | InlineNode::Plain(_)
        | InlineNode::Raw(_)
        | InlineNode::StandaloneCurvedApostrophe(_)
        | InlineNode::Symbol(_)
        | InlineNode::Verbatim(_)
        | InlineNode::Footnote(_)
        | InlineNode::KeyboardShortcut(_)
        | InlineNode::Button(_)
        | InlineNode::MenuPath(_)
        | InlineNode::CrossReference(_)
        | InlineNode::Passthrough(_)
        | InlineNode::Stem(_)
        | InlineNode::IndexTerm(_) => None,
    };
    if let Some(target) = target
        && let Some(restored) = ctx.restore_passthrough_text(&target.to_string())
    {
        *target = Source::from_str_borrowed(restored)?;
    }

    let text = match inline_macro {
        InlineNode::Footnote(footnote) => {
            footnote.definition_source = footnote
                .definition_source
                .map(|body| restore_reference_label_passthroughs(body, ctx.state, ctx.processed));
            None
        }
        InlineNode::Stem(stem) => Some(&mut stem.content),
        InlineNode::Anchor(_)
        | InlineNode::Formatted(_)
        | InlineNode::Callout(_)
        | InlineNode::CharacterReference(_)
        | InlineNode::Extension(_)
        | InlineNode::LineBreak(_)
        | InlineNode::Plain(_)
        | InlineNode::Raw(_)
        | InlineNode::StandaloneCurvedApostrophe(_)
        | InlineNode::Symbol(_)
        | InlineNode::Verbatim(_)
        | InlineNode::Icon(_)
        | InlineNode::Button(_)
        | InlineNode::MenuPath(_)
        | InlineNode::Image(_)
        | InlineNode::KeyboardShortcut(_)
        | InlineNode::UrlMacro(_)
        | InlineNode::Link(_)
        | InlineNode::Mailto(_)
        | InlineNode::Autolink(_)
        | InlineNode::CrossReference(_)
        | InlineNode::Passthrough(_)
        | InlineNode::IndexTerm(_) => None,
    };
    if let Some(text) = text
        && let Some(restored) = ctx.restore_passthrough_text(text)
    {
        *text = restored.into();
    }
    Ok(())
}

fn map_inline_macro<'a>(
    inline_macro: &mut InlineNode<'a>,
    ctx: &LocationMappingContext<'_, 'a>,
) -> Result<(), Error> {
    restore_macro_passthroughs(inline_macro, ctx)?;
    inline_macro.try_for_each_content_attribute_mut(|nodes| -> Result<(), Error> {
        *nodes = map_inline_locations(ctx.state, ctx.processed, take(nodes), ctx.base_location)?;
        Ok(())
    })?;
    let LocationMappingContext {
        state,
        processed,
        base_location: location,
    } = *ctx;
    match inline_macro {
        InlineNode::Footnote(footnote) => {
            footnote.location = ctx.map_location(&footnote.location)?;
            if let Some(content) = &mut footnote.content {
                let content = std::sync::Arc::make_mut(content);
                *content = (map_inline_locations(
                    state,
                    processed,
                    take(content.inlines_mut()),
                    location,
                )?)
                .into();
            }
            state.finalize_footnote(footnote);
        }
        InlineNode::UrlMacro(url) => {
            url.location = ctx.map_location(&url.location)?;
            if let Some(id) = &mut url.metadata.id {
                id.location = ctx.map_location(&id.location)?;
            }
            url.text =
                (map_inline_locations(state, processed, take(url.text.inlines_mut()), location)?)
                    .into();
        }
        InlineNode::Mailto(mailto) => {
            mailto.location = ctx.map_location(&mailto.location)?;
            if let Some(id) = &mut mailto.metadata.id {
                id.location = ctx.map_location(&id.location)?;
            }
            mailto.text = (map_inline_locations(
                state,
                processed,
                take(mailto.text.inlines_mut()),
                location,
            )?)
            .into();
        }
        InlineNode::Link(link) => {
            link.location = ctx.map_location(&link.location)?;
            if let Some(id) = &mut link.metadata.id {
                id.location = ctx.map_location(&id.location)?;
            }
            link.text =
                (map_inline_locations(state, processed, take(link.text.inlines_mut()), location)?)
                    .into();
        }
        InlineNode::Icon(icon) => {
            icon.location = ctx.map_location(&icon.location)?;
            if let Some(id) = &mut icon.metadata.id {
                id.location = ctx.map_location(&id.location)?;
            }
        }
        InlineNode::Button(button) => {
            button.location = ctx.map_location(&button.location)?;
        }
        InlineNode::Image(image) => {
            image.location = ctx.map_location(&image.location)?;
            if let Some(id) = &mut image.metadata.id {
                id.location = ctx.map_location(&id.location)?;
            }
        }
        InlineNode::MenuPath(menu) => menu.location = ctx.map_location(&menu.location)?,
        InlineNode::KeyboardShortcut(keyboard) => {
            keyboard.location = ctx.map_location(&keyboard.location)?;
        }
        InlineNode::CrossReference(xref) => map_cross_reference_locations(xref, ctx)?,
        InlineNode::Autolink(autolink) => {
            autolink.location = ctx.map_location(&autolink.location)?;
        }
        InlineNode::Stem(stem) => stem.location = ctx.map_location(&stem.location)?,
        InlineNode::Passthrough(pass) => pass.location = ctx.map_location(&pass.location)?,
        InlineNode::IndexTerm(index_term) => {
            map_index_term_locations(state, processed, index_term, location)?;
        }
        InlineNode::Anchor(_)
        | InlineNode::Formatted(_)
        | InlineNode::Callout(_)
        | InlineNode::CharacterReference(_)
        | InlineNode::Extension(_)
        | InlineNode::LineBreak(_)
        | InlineNode::Plain(_)
        | InlineNode::Raw(_)
        | InlineNode::StandaloneCurvedApostrophe(_)
        | InlineNode::Symbol(_)
        | InlineNode::Verbatim(_) => {}
    }
    Ok(())
}

fn map_cross_reference_locations<'a>(
    xref: &mut crate::CrossReference<'a>,
    ctx: &LocationMappingContext<'_, 'a>,
) -> Result<(), Error> {
    let LocationMappingContext {
        state,
        processed,
        base_location: location,
    } = *ctx;
    xref.location = ctx.map_location(&xref.location)?;
    if let Some(id) = &mut xref.metadata.id {
        id.location = ctx.map_location(&id.location)?;
    }
    xref.text =
        map_inline_locations(state, processed, take(xref.text.inlines_mut()), location)?.into();
    if !processed.passthroughs.is_empty() {
        let restored = replace_passthrough_placeholders(&xref.target, processed);
        if restored != xref.target {
            xref.target = state.intern_str(&restored).into();
            xref.target_is_local = xref.source_syntax.target_is_local(&xref.target);
            xref.resolve_natural_target = crate::model::NaturalLookup::Disabled;
        }
    }
    Ok(())
}

fn map_index_term_locations<'a>(
    state: &ParserState<'a>,
    processed: &ProcessedContent<'a>,
    index_term: &mut crate::IndexTerm<'a>,
    location: &Location,
) -> Result<(), Error> {
    let ctx = LocationMappingContext {
        state,
        processed,
        base_location: location,
    };
    index_term.location = ctx.map_location(&index_term.location)?;
    if let Some(id) = &mut index_term.metadata.id {
        id.location = ctx.map_location(&id.location)?;
    }
    match &mut index_term.kind {
        IndexTermKind::Flow(term) => {
            *term = (map_inline_locations(state, processed, take(term.inlines_mut()), location)?)
                .into();
        }
        IndexTermKind::Concealed {
            term,
            secondary,
            tertiary,
        } => {
            *term = (map_inline_locations(state, processed, take(term.inlines_mut()), location)?)
                .into();
            if let Some(secondary) = secondary {
                *secondary = (map_inline_locations(
                    state,
                    processed,
                    take(secondary.inlines_mut()),
                    location,
                )?)
                .into();
            }
            if let Some(tertiary) = tertiary {
                *tertiary = (map_inline_locations(
                    state,
                    processed,
                    take(tertiary.inlines_mut()),
                    location,
                )?)
                .into();
            }
        }
    }
    if let Some(relationship) = &mut index_term.relationship {
        match relationship {
            IndexTermRelationship::See { target } => {
                *target =
                    (map_inline_locations(state, processed, take(target.inlines_mut()), location)?)
                        .into();
            }
            IndexTermRelationship::SeeAlso { targets } => {
                for target in targets {
                    *target = (map_inline_locations(
                        state,
                        processed,
                        take(target.inlines_mut()),
                        location,
                    )?)
                    .into();
                }
            }
        }
    }
    if let Some(catalog) = &mut index_term.catalog {
        map_index_term_locations(state, processed, catalog, location)?;
    }
    Ok(())
}

fn raw_tag_end(text: &str) -> Option<usize> {
    if let Some(comment) = text.strip_prefix("<!--") {
        return comment.find("-->").map(|end| end + 7);
    }
    if let Some(cdata) = text.strip_prefix("<![CDATA[") {
        return cdata.find("]]>").map(|end| end + 12);
    }
    let mut quote = None;
    for (offset, byte) in text.bytes().enumerate().skip(1) {
        if quote == Some(byte) {
            quote = None;
        } else if quote.is_none() {
            if matches!(byte, b'\'' | b'"') {
                quote = Some(byte);
            } else if byte == b'>' {
                return Some(offset + 1);
            }
        }
    }
    None
}

fn attribute_fragment_content(
    text: &str,
    plan: SubstitutionPlan,
    mode: CompatibilityMode,
    mut escaping: usize,
) -> (Cow<'_, str>, Vec<Substitution>) {
    let mut content = Cow::Borrowed(text);
    for stage in plan.after(Substitution::Attributes) {
        match stage {
            Substitution::SpecialChars => escaping += 1,
            Substitution::Replacements
                if text.strip_prefix('\\').unwrap_or(text).starts_with('&') =>
            {
                let (restored, remaining) = restore(&content, escaping, mode);
                if let Cow::Owned(restored) = restored {
                    content = Cow::Owned(restored);
                } else if content.starts_with('\\') && !restored.starts_with('\\') {
                    content = Cow::Owned(restored.into_owned());
                }
                escaping = remaining;
            }
            Substitution::Replacements if escaping > 1 => escaping -= 1,
            Substitution::Attributes
            | Substitution::Replacements
            | Substitution::Macros
            | Substitution::PostReplacements
            | Substitution::Normal
            | Substitution::Verbatim
            | Substitution::Quotes
            | Substitution::Callouts => {}
        }
    }
    (content, vec![Substitution::SpecialChars; escaping])
}

fn attribute_fragment<'a>(
    text: &str,
    escaping: usize,
    location: Location,
    ctx: &LocationMappingContext<'_, 'a>,
) -> InlineNode<'a> {
    let (content, mut subs) = attribute_fragment_content(
        text,
        ctx.processed.attribute_substitutions,
        ctx.state.options.compatibility_mode,
        escaping,
    );
    let content = ctx.state.intern_str(&content);
    let restored = subs.is_empty()
        && ctx
            .processed
            .attribute_substitutions
            .precedes(Substitution::Attributes, Substitution::Replacements);
    let reference = if restored {
        whole(
            content,
            ctx.state.options.compatibility_mode,
            location.clone(),
        )
    } else {
        None
    };
    reference.map_or_else(
        || {
            let (content, escaping) = super::character_references::literal(content, subs.len());
            subs.resize(escaping, Substitution::SpecialChars);
            InlineNode::raw(crate::Raw {
                metadata: None,
                content: ctx.state.intern_str(&content).into(),
                location,
                subs,
            })
        },
        InlineNode::CharacterReference,
    )
}

fn attribute_character_end(text: &str, offset: usize, raw: bool) -> Option<usize> {
    let tail = &text[offset..];
    let length = if tail.starts_with('<') && raw {
        raw_tag_end(tail)
    } else if tail.starts_with('&') {
        character_reference_end(tail)
    } else {
        None
    };
    length.map(|length| offset + length)
}

fn attribute_fragments<'a>(
    plain: &Plain<'a>,
    ctx: &LocationMappingContext<'_, 'a>,
) -> Result<Option<Vec<InlineNode<'a>>>, Error> {
    if !plain.content.contains(['&', '<', '>']) {
        return Ok(None);
    }
    let attribute_ranges = ctx
        .processed
        .source_map
        .attribute_value_ranges(ctx.base_location.absolute_start);
    let document_ranges = ctx
        .processed
        .source_map
        .document_attribute_ranges(ctx.base_location.absolute_start);
    let prepared_ranges = ctx
        .processed
        .source_map
        .prepared_attribute_ranges(ctx.base_location.absolute_start);
    if attribute_ranges.is_empty() {
        return Ok(None);
    }
    let mut fragments = Vec::new();
    let mut cursor = 0;
    // Split only characters that would otherwise be escaped. Parsing has already
    // recognized later macros and quotes, including syntax spanning the attribute.
    for (offset, character) in plain.content.char_indices() {
        if offset < cursor
            || !matches!(character, '<' | '>' | '&')
            || !attribute_ranges
                .iter()
                .any(|range| range.contains(&(plain.location.absolute_start + offset)))
        {
            continue;
        }
        // Keep raw tags and character references intact. Highlighting can then
        // preserve tags, and non-HTML converters can decode character references.
        let prepared = prepared_ranges.iter().find(|fragment| {
            fragment
                .range
                .contains(&(plain.location.absolute_start + offset))
        });
        let raw = prepared.is_some_and(|fragment| fragment.special_chars == 0);
        let raw_end = attribute_character_end(&plain.content, offset, raw).filter(|end| {
            attribute_ranges.iter().any(|range| {
                range.contains(&(plain.location.absolute_start + offset))
                    && plain.location.absolute_start + end <= range.end
            })
        });
        let end = raw_end.unwrap_or(offset + 1);
        let offset = if character == '&'
            && offset > cursor
            && plain.content.as_bytes().get(offset - 1) == Some(&b'\\')
            && ctx
                .processed
                .attribute_substitutions
                .precedes(Substitution::Attributes, Substitution::Replacements)
        {
            offset - 1
        } else {
            offset
        };
        if cursor < offset {
            let mut fragment = plain.clone();
            fragment.content = crate::model::sub_text(&plain.content, cursor..offset);
            fragment.location.absolute_start += cursor;
            fragment.location.absolute_end = plain.location.absolute_start + offset - 1;
            let expanded = map_plain_text_inline_locations(&mut fragment, ctx)?;
            fragments.extend(expanded.unwrap_or_else(|| vec![InlineNode::Plain(fragment)]));
        }
        let position = ctx.base_location.absolute_start + plain.location.absolute_start + offset;
        // Each generated character belongs to the complete source reference.
        // Do not apply the single-character delimiter adjustment to it.
        let location = ctx.state.create_location(
            ctx.processed.source_map.map_position(position)?,
            ctx.processed
                .source_map
                .map_end_position(position + end - offset - 1)?,
        );
        fragments.push(attribute_fragment(
            &plain.content[offset..end],
            prepared.map_or_else(
                || {
                    usize::from(
                        document_ranges
                            .iter()
                            .any(|range| range.contains(&(plain.location.absolute_start + offset))),
                    )
                },
                |fragment| fragment.special_chars,
            ),
            location,
            ctx,
        ));
        cursor = end;
    }
    if !fragments.is_empty() {
        if cursor < plain.content.len() {
            let mut fragment = plain.clone();
            fragment.content = crate::model::sub_text(&plain.content, cursor..);
            fragment.location.absolute_start += cursor;
            let expanded = map_plain_text_inline_locations(&mut fragment, ctx)?;
            fragments.extend(expanded.unwrap_or_else(|| vec![InlineNode::Plain(fragment)]));
        }
        return Ok(Some(fragments));
    }
    Ok(None)
}

fn map_plain_text_inline_locations<'a>(
    plain: &mut Plain<'a>,
    ctx: &LocationMappingContext<'_, 'a>,
) -> Result<Option<Vec<InlineNode<'a>>>, Error> {
    if let Some(fragments) = attribute_fragments(plain, ctx)? {
        return Ok(Some(fragments));
    }
    plain.location = ctx.map_location(&plain.location)?;
    if contains_passthrough_placeholders(&plain.content, ctx.processed) {
        // Passthrough locations use the mapped document coordinates as their base.
        let mut nodes = super::passthrough_processing::process_passthrough_placeholders(
            ctx.state.intern_text(&plain.content),
            ctx.processed,
            ctx.state,
            &plain.location,
        );
        // Expanded nodes already have mapped locations and bypass map_inline_macro.
        for node in &mut nodes {
            super::location_walk::walk_inline_nodes_mut(node, &mut |node| {
                if let InlineNode::Footnote(note) = node {
                    ctx.state.finalize_footnote(note);
                }
            });
        }
        return Ok(Some(nodes));
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use crate::{Block, InlineNode, Options, editable::parse};

    #[test]
    fn inline_attribute_passthroughs_restore_image_metadata()
    -> Result<(), Box<dyn std::error::Error>> {
        let parsed = parse(
            include_str!("../../fixtures/tests/inline_attribute_passthroughs.adoc"),
            &Options::default(),
        )?;
        let image = parsed
            .document_storage()
            .blocks
            .editable_nodes()
            .iter()
            .filter_map(|block| {
                if let Block::Paragraph(paragraph) = block {
                    Some(&paragraph.content)
                } else {
                    None
                }
            })
            .flat_map(|content| content.inlines().iter())
            .find_map(|node| {
                if let InlineNode::Image(image) = node {
                    Some(image)
                } else {
                    None
                }
            })
            .ok_or("expected an inline image")?;

        assert_eq!(image.metadata.roles.as_slice(), ["hot", "cool"]);
        assert_eq!(image.macro_attributes.options.as_slice(), ["foo", "bar"]);
        assert_eq!(
            image.metadata.id.as_ref().map(|anchor| anchor.id.clone()),
            Some("image-id".into())
        );
        Ok(())
    }

    fn check_monotonic(input: &str) -> Result<(), String> {
        let parsed = parse(input, &Options::default()).map_err(|e| format!("parse failed: {e}"))?;
        let first_block = parsed
            .document_storage()
            .blocks
            .editable_nodes()
            .first()
            .ok_or("expected at least one block")?;
        let Block::Paragraph(para) = first_block else {
            return Err(format!("Expected paragraph, got {first_block:?}"));
        };

        assert!(para.content.len() >= 2, "Expected at least 2 inline nodes");

        let first = para
            .content
            .inlines()
            .first()
            .ok_or("missing first inline")?
            .location();
        let second = para
            .content
            .inlines()
            .get(1)
            .ok_or("missing second inline")?
            .location();
        assert!(
            second.absolute_start >= first.absolute_end,
            "Non-monotonic: first ends at {}, second starts at {}",
            first.absolute_end,
            second.absolute_start,
        );
        Ok(())
    }

    #[test]
    fn subscript_after_single_char_has_monotonic_positions() -> Result<(), String> {
        check_monotonic("?~sub~")
    }

    #[test]
    fn superscript_after_single_char_has_monotonic_positions() -> Result<(), String> {
        check_monotonic("?^sup^")
    }

    #[test]
    fn short_text_before_subscript_no_constrained_heuristic() -> Result<(), String> {
        check_monotonic("a~sub~")
    }

    #[test]
    fn longer_text_before_subscript_unaffected() -> Result<(), String> {
        check_monotonic("ab~sub~")
    }

    #[test]
    fn subscript_before_single_char_has_monotonic_positions() -> Result<(), String> {
        check_monotonic("~sub~?")
    }

    #[test]
    fn superscript_before_single_char_has_monotonic_positions() -> Result<(), String> {
        check_monotonic("^sup^?")
    }

    #[test]
    fn single_character_after_passthrough_keeps_its_source_range()
    -> Result<(), Box<dyn std::error::Error>> {
        for prefix in ["", "First paragraph.\n\n"] {
            for character in ["a", "é", "😀"] {
                let source = format!("{prefix}+0+\t \\#{character}");
                let parsed = parse(&source, &Options::default())?;
                let Some(Block::Paragraph(paragraph)) =
                    parsed.document_storage().blocks.editable_nodes().last()
                else {
                    return Err("expected a paragraph".into());
                };
                let Some(InlineNode::Plain(plain)) = paragraph.content.inlines().last() else {
                    return Err("expected trailing text".into());
                };
                assert_eq!(plain.content, character);
                let location = &plain.location;
                assert_eq!(location.absolute_start, source.len() - character.len());
                assert_eq!(location.absolute_end, location.absolute_start);
                assert_eq!(source.get(location.absolute_start..), Some(character));
                assert_eq!(location.start.line, if prefix.is_empty() { 1 } else { 3 });
                assert_eq!(location.start.column, 8);
                assert_eq!(location.end, location.start);
            }
        }
        Ok(())
    }
}
