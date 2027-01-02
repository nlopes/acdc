//! Document header boundary and source span.

use crate::{
    Anchor, BlockMetadata, CompatibilityMode, Content, Error, Header, Location, TitleSlot,
    grammar::{ParserState, helpers::BlockParsingMetadata, inline_processing::process_inlines},
    model::calculate_leveloffset_at,
};

use super::{
    metadata::{AttributeOrAnchorLine, HeadingMetadata, preview_heading, push_metadata_anchor},
    sections::split_document_anchor,
};

pub(super) struct DocumentTitle<'a> {
    pub(super) title: TitleSlot<'a>,
    pub(super) subtitle: Option<Content<'a>>,
    pub(super) anchor: Option<Anchor<'a>>,
}

// Only a level-zero heading can introduce a byline. Draft include offsets
// apply to body sections, while document entries apply to the title too.
pub(super) fn at_document_level<'a>(
    state: &mut ParserState<'a>,
    start: usize,
    metadata: &[HeadingMetadata<'a>],
) -> bool {
    if state.options.compatibility_mode == CompatibilityMode::Asciidoctor {
        return calculate_leveloffset_at(&state.leveloffset_ranges, state.document_offset(start))
            == 0
            && (metadata.is_empty()
                || !preview_heading(state, metadata, true).style.starts_body());
    }
    let heading = preview_heading(state, metadata, true);
    heading.offset == 0 && !heading.style.starts_body()
}

/// Split off the anchor first so a colon in its label cannot start a subtitle.
pub(super) fn parse_document_title<'a>(
    state: &mut ParserState<'a>,
    start: usize,
    raw: &'a str,
) -> Result<DocumentTitle<'a>, Error> {
    let (text, anchor) = split_document_anchor(state, raw, start);
    let metadata = BlockParsingMetadata::new(state.options.compatibility_mode);
    let (title, subtitle) = text
        .rsplit_once(": ")
        .map(|(title, subtitle)| (title.trim_end(), subtitle.trim()))
        .filter(|(_, subtitle)| !subtitle.is_empty())
        .map_or((text, None), |(title, subtitle)| (title, Some(subtitle)));
    let title = TitleSlot::new(process_inlines(
        state,
        &metadata,
        start,
        start + title.len(),
        0,
        title,
    )?);
    let subtitle = subtitle
        .map(|subtitle| {
            let end = start + text.trim_end().len();
            process_inlines(state, &metadata, end - subtitle.len(), end, 0, subtitle)
                .map(Content::new)
        })
        .transpose()?;
    Ok(DocumentTitle {
        title,
        subtitle,
        anchor,
    })
}

/// The result of parsing the lines at the start of a document.
///
/// `header` is present only when the document has a title. A document
/// without a title can still start with attribute entries and comments;
/// `untitled_location` records their span.
#[derive(Debug)]
pub(in crate::grammar::document) struct ParsedHeader<'input> {
    pub(in crate::grammar::document) header: Option<Header<'input>>,
    pub(in crate::grammar::document) untitled_location: Option<Location>,
}

/// The inclusive span of the header lines from `start` up to the exclusive
/// `end` offset, which ends the last header line.
pub(super) fn header_span(state: &ParserState<'_>, start: usize, end: usize) -> Location {
    let mut location = state.create_location(start, end);
    location.absolute_end = state.source_step(
        location.absolute_end,
        crate::grammar::utf8_utils::RoundDirection::Backward,
    );
    location.end.column = location.end.column.saturating_sub(1);
    location
}

/// Merge the anchors and attribute lists above the document title.
/// The last ID and style win; roles, options and named attributes accumulate.
pub(super) fn merge_header_metadata<'input>(
    state: &ParserState<'input>,
    lines: impl IntoIterator<Item = AttributeOrAnchorLine<'input>>,
) -> Result<BlockMetadata<'input>, Error> {
    let mut metadata = BlockMetadata::default();
    for line in lines {
        match line {
            AttributeOrAnchorLine::Anchor(anchor) => {
                push_metadata_anchor(state, &mut metadata, anchor)?;
            }
            AttributeOrAnchorLine::Attributes(attributes) => {
                let attr_metadata = attributes.metadata.into_fields();
                if attr_metadata.id.is_some() {
                    metadata.id = attr_metadata.id;
                }
                if attr_metadata.style.is_some() {
                    metadata.style = attr_metadata.style;
                }
                metadata.roles.append(attr_metadata.roles);
                metadata.options.append(attr_metadata.options);
                for (name, value) in attr_metadata.attributes.iter() {
                    metadata.attributes.set(name.clone(), value.clone());
                }
                metadata.positional_attributes = attr_metadata.positional_attributes;
                if attr_metadata.reftext_source.is_some() {
                    metadata.reftext_source = attr_metadata.reftext_source;
                }
            }
        }
    }
    Ok(metadata)
}
