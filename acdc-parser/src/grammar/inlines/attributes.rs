//! Inline shorthand and macro attributes.

use std::{borrow::Cow, ops::Range};

use crate::{
    Anchor, BlockMetadata, Content, ElementId, Error, Formatted, InlineMetadata, InlineNode,
    Substitution,
    grammar::{
        ParserState,
        attributes::{AttributeQuote, ScannedAttribute, scan_attribute_list},
        helpers::{BlockParsingMetadata, parse_comma_separated_values},
        inline_parser,
        inline_preprocessor::{ProcessedKind, SourceMap, passthrough_markers},
    },
    model::{MacroAttributes, PositionalAttribute, substitution::SubstitutionPlan},
};

/// Attribute shorthand syntax for inline formatting attributes.
#[derive(Debug)]
pub(super) enum Shorthand<'input> {
    Id(ElementId<'input>),
    Role(Cow<'input, str>),
}

pub(super) type InlineAttributes<'a> = (Vec<&'a str>, Option<ElementId<'a>>);

// An attribute in the brackets can supply a complete shorthand, including
// the initial dot or hash. Decode it only after accepting the passthrough.
pub(super) fn passthrough_metadata<'a>(
    state: &ParserState<'a>,
    range: Range<usize>,
    attrs: InlineAttributes<'a>,
) -> Option<InlineAttributes<'a>> {
    let offset = range.start + state.inline_ctx.offset;
    let source = &state.input[range];
    let mut markers = passthrough_markers(source).peekable();
    if markers.peek().is_none() {
        return Some(attrs);
    }
    let mut expanded = String::with_capacity(source.len());
    let mut map = SourceMap::default();
    let mut cursor = 0;
    for (marker, index) in markers {
        let pass = state.attribute_passthroughs.get(index)?;
        let value = pass.text.as_deref()?;
        expanded.push_str(&source[cursor..marker.start]);
        expanded.push_str(value);
        map.add_replacement(
            marker.start,
            marker.end,
            value.len(),
            ProcessedKind::Attribute,
        );
        cursor = marker.end;
    }
    expanded.push_str(&source[cursor..]);
    let expanded = state.intern_str(&expanded);
    let mut parser = ParserState::isolated_inline(
        expanded,
        state.arena,
        state.options.clone(),
        state.document_attributes.clone(),
        Substitution::Quotes,
    );
    // Brackets in the value cannot close the list a second time.
    parser.attribute_value_ranges = map.attribute_value_ranges(0);
    parser.inline_ctx.substitutions =
        SubstitutionPlan::from_substitutions(&[Substitution::Quotes, Substitution::Attributes]);
    let (roles, mut id) = inline_parser::bracket_attributes(expanded, &mut parser).ok()?;
    if let Some(id) = &mut id {
        let start = map.map_token_position(id.location.absolute_start).ok()?;
        let end = map.map_end_position(id.location.absolute_end).ok()?;
        id.location = state.create_location(offset + start, offset + end);
    }
    Some((roles, id))
}

/// A single role is already backed by the document. Only joined roles need
/// arena storage, and only after the parser accepts the formatting delimiters.
pub(super) fn formatted_span<'a>(
    state: &ParserState<'a>,
    attrs: Option<InlineAttributes<'a>>,
    span: Formatted<'a>,
) -> InlineNode<'a> {
    let Some((roles, mut id)) = attrs else {
        return InlineNode::Formatted(span);
    };
    let role = match roles.as_slice() {
        [] => None,
        [role] => Some(*role),
        _ => Some(state.intern_join(roles, " ")),
    };
    if let Some(id) = &mut id
        && let Cow::Owned(expanded) = state.expand_inline_scalar(&id.id)
    {
        id.id = expanded.into();
    }
    InlineNode::Formatted(
        span.with_attributes(role.map(|text| state.expand_inline_scalar(text)), id),
    )
}

fn media_metadata<'input>(
    attributes: &[ScannedAttribute],
    state: &ParserState<'input>,
    start: usize,
) -> BlockMetadata<'input> {
    let mut metadata = BlockMetadata::default();
    for (slot, attribute) in attributes.iter().enumerate() {
        if attribute.is_ignored(state.options.compatibility_mode) {
            continue;
        }
        let value = &*state.expand_inline_scalar(&attribute.value);
        match attribute.canonical_name() {
            Some("id") => {
                metadata.id = Some(Box::new(Anchor {
                    id: state.intern_str(value).into(),
                    location: state.create_location(
                        start + attribute.value_start,
                        start + attribute.value_end,
                    ),
                    ..Anchor::default()
                }));
            }
            Some("role") => {
                metadata.roles = crate::model::split_tokens(value)
                    .map(|role| state.intern_str(role))
                    .collect();
            }
            Some("opts") => metadata
                .options
                .extend(parse_comma_separated_values(state, value)),
            Some("subs" | "alt" | "title") => {}
            Some(name) => metadata.attributes.set(
                state.intern_str(name).into(),
                state.intern_str(value).into(),
            ),
            None if slot == 0 => {
                if !value.is_empty() || attribute.quote != AttributeQuote::Unquoted {
                    metadata.style = Some(state.intern_str(value).into());
                }
            }
            None => {
                metadata
                    .positional_attributes
                    .resize(slot, PositionalAttribute::default());
                if let Some(positional) = metadata.positional_attributes.get_mut(slot - 1) {
                    positional.value = state.intern_str(value);
                }
            }
        }
    }
    metadata
}

/// Parse a selected content value without losing its authored escape positions.
pub(super) fn parse_content<'a>(
    state: &mut ParserState<'a>,
    source: &'a str,
    start: usize,
    quote: AttributeQuote,
) -> Result<Content<'a>, Error> {
    let metadata = BlockParsingMetadata {
        substitutions: state.inline_ctx.substitutions,
        ..BlockParsingMetadata::default()
    };
    let parsed = if source.contains("\\]") {
        let mut mapping = SourceMap::default();
        for (position, _) in source.match_indices("\\]") {
            mapping.add_replacement(position, position + 2, 1, ProcessedKind::Escape);
        }
        let text = state.intern_str(&source.replace("\\]", "]"));
        super::text::parse_bracket_label(state, &metadata, text, start, quote, Some(&mapping))
    } else {
        super::text::parse_bracket_label(state, &metadata, source, start, quote, None)
    };
    parsed.map(Content::new)
}

pub(super) struct MediaContent<'a> {
    pub(super) metadata: BlockMetadata<'a>,
    pub(super) alt: Option<Content<'a>>,
    pub(super) tooltip: Option<Content<'a>>,
}

pub(super) fn process_media_content<'a>(
    state: &mut ParserState<'a>,
    content: &super::links::LinkContent<'a>,
    start: usize,
    icon: bool,
) -> Result<MediaContent<'a>, Error> {
    let attributes = scan_attribute_list(content.raw, &content.protected);
    let mut metadata = media_metadata(&attributes, state, start);
    let mut alt = None;
    let mut tooltip = None;
    for (slot, attribute) in attributes.iter().enumerate() {
        if attribute.is_ignored(state.options.compatibility_mode) {
            continue;
        }
        match attribute.name.as_deref() {
            Some("alt") => alt = Some(attribute),
            Some("title") => tooltip = Some(attribute),
            None if slot == 0
                && !icon
                && (!attribute.value.is_empty() || attribute.quote != AttributeQuote::Unquoted) =>
            {
                alt = alt.or(Some(attribute));
            }
            _ => {}
        }
    }
    let mut parse = |attribute: &crate::grammar::attributes::ScannedAttribute| {
        parse_content(
            state,
            &content.raw[attribute.value_start..attribute.value_end],
            start + attribute.value_start,
            attribute.quote,
        )
    };
    let tooltip_first = matches!((alt, tooltip), (Some(alt), Some(tooltip)) if tooltip.value_start < alt.value_start);
    let (alt, tooltip) = if tooltip_first {
        let tooltip = tooltip.map(&mut parse).transpose()?;
        (alt.map(parse).transpose()?, tooltip)
    } else {
        let alt = alt.map(&mut parse).transpose()?;
        (alt, tooltip.map(parse).transpose()?)
    };
    if let Some(id) = &mut metadata.id {
        // Attribute scanning uses an exclusive end; locations use an inclusive end.
        id.location = state.create_location(
            id.location.absolute_start,
            id.location
                .absolute_end
                .saturating_sub(1)
                .max(id.location.absolute_start),
        );
    }
    if icon {
        if let Some(size) = metadata.style.take() {
            metadata
                .attributes
                .insert_if_absent("size".into(), crate::AttributeValue::String(size));
        }
    } else {
        metadata.style = None;
        for name in ["width", "height"] {
            if let Some(value) = metadata
                .take_next_positional_attribute()
                .filter(|value| !value.value.is_empty())
            {
                metadata
                    .attributes
                    .insert_if_absent(name.into(), value.value.into());
            }
        }
    }
    metadata.move_positional_attributes_to_attributes();
    Ok(MediaContent {
        metadata,
        alt,
        tooltip,
    })
}

pub(super) fn insert_named_metadata<'a>(
    state: &ParserState<'a>,
    metadata: &mut InlineMetadata<'a>,
    attributes: &mut MacroAttributes<'a>,
    name: Cow<'a, str>,
    mut value: String,
    range: Range<usize>,
) {
    if let Cow::Owned(expanded) = state.expand_inline_scalar(&value) {
        value = expanded;
    }
    match name.as_ref() {
        "id" => {
            metadata.id = Some(Box::new(ElementId::new(
                state.intern_str(&value),
                state.create_location(range.start, range.end.saturating_sub(1).max(range.start)),
            )));
        }
        "role" => {
            metadata.roles = crate::model::split_tokens(&value)
                .map(|role| state.intern_str(role))
                .collect();
        }
        "options" => {
            attributes.options =
                crate::grammar::helpers::parse_comma_separated_values(state, &value).into();
        }
        _ => attributes.attributes.set(name, value.into()),
    }
}
