//! Paragraph boundaries and style interpretation.

use std::str::FromStr;

use crate::{
    Admonition, AdmonitionVariant, Block, BlockMetadata, Comment, CommentKind, CompatibilityMode,
    Error, InlineNode, Location, Paragraph, Raw,
    grammar::{
        ParserState,
        document::{
            callouts::resolve_verbatim_callouts,
            verbatim::{get_literal_paragraph, resolve_verbatim_inlines, verbatim_substitutions},
        },
        helpers::BlockParsingMetadata,
        inline_preprocessor::{ProcessedKind, SourceMap},
        inline_processing::{process_inlines, process_mapped_inlines},
        passthrough_processing::process_block_passthrough,
    },
    model::Substitution,
};

/// Scan mid-line text up to a line boundary or possible anchor.
/// The grammar checks the line start against the outer source and its offset.
pub(super) fn paragraph_text_end(input: &str, start: usize) -> usize {
    let Some(tail) = input.as_bytes().get(start..) else {
        return start;
    };
    memchr::memchr2(b'\n', b'[', tail).map_or(input.len(), |offset| start + offset)
}

/// An isolated line of words cannot be a heading, macro, list or metadata.
/// Leave ordered lists and description terms to the grammar.
pub(super) fn plain_line<'a>(
    input: &'a str,
    state: &ParserState<'_>,
) -> Option<(&'a str, Vec<crate::storage::Token>)> {
    if !input.as_bytes().first()?.is_ascii_alphanumeric() {
        return None;
    }
    let line = match input.split_once('\n') {
        Some((line, "")) => line,
        Some((line, rest)) if rest.starts_with('\n') => line,
        Some(_) => return None,
        None => input,
    };
    if line.len() == 1 {
        return Some((line, Vec::new()));
    }
    // A numeric prefix followed by periods may introduce an ordered list.
    if line.as_bytes().first()?.is_ascii_digit()
        && line
            .trim_start_matches(|c: char| c.is_ascii_digit())
            .starts_with('.')
    {
        return None;
    }
    if memchr::memchr3(b';', b':', b'[', line.as_bytes()).is_some() {
        return None;
    }
    let tokens = crate::grammar::inline_processing::line_tokens(state, line)?;
    Some((line, tokens))
}

fn indented_style(mode: CompatibilityMode, style: Option<&str>) -> Option<&str> {
    match style {
        Some("paragraph") if mode == CompatibilityMode::Draft => Some("normal"),
        Some(
            "normal" | "source" | "listing" | "literal" | "verse" | "quote" | "sidebar" | "example"
            | "abstract" | "partintro" | "pass" | "comment" | "NOTE" | "TIP" | "IMPORTANT"
            | "CAUTION" | "WARNING",
        ) => style,
        _ => None,
    }
}

fn process_normal_indented<'a>(
    state: &ParserState<'a>,
    metadata: &BlockParsingMetadata<'a>,
    content: &'a str,
    absolute_start: usize,
) -> Result<Vec<InlineNode<'a>>, Error> {
    let indent = common_indent(content);
    let mut text = String::with_capacity(content.len());
    let mut map = SourceMap::default();
    let mut start = 0;
    for line in content.split_inclusive('\n') {
        let removed = line
            .bytes()
            .take(indent)
            .take_while(|byte| *byte == b' ' || *byte == b'\t')
            .count();
        if removed != 0 {
            map.add_replacement(start, start + removed, 0, ProcessedKind::Indentation);
        }
        text.push_str(line.get(removed..).unwrap_or_default());
        start += line.len();
    }
    let map = map.with_origin(SourceMap::default(), absolute_start);
    process_mapped_inlines(
        state,
        state.intern_str(&text),
        &map,
        metadata,
        &state.document_attributes,
        crate::grammar::state::InlineRules::default(),
    )
}

pub(super) fn common_indent(content: &str) -> usize {
    content
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            line.bytes()
                .take_while(|byte| *byte == b' ' || *byte == b'\t')
                .count()
        })
        .min()
        .unwrap_or(0)
}

#[derive(Clone, Copy)]
pub(super) struct ParagraphParams<'a> {
    pub(super) start: usize,
    pub(super) content_start: usize,
    pub(super) end: usize,
    pub(super) offset: usize,
    pub(super) content: &'a str,
    pub(super) admonition: Option<(&'a str, usize, usize)>,
}

/// A paragraph whose style names an admonition, such as `[NOTE]`.
fn style_admonition<'a>(
    metadata: &'a BlockMetadata<'_>,
    start: usize,
) -> Option<(&'a str, usize, usize)> {
    metadata
        .style
        .as_deref()
        .filter(|style| matches!(*style, "NOTE" | "TIP" | "IMPORTANT" | "CAUTION" | "WARNING"))
        .map(|style| (style, start, start))
}

pub(super) fn short_paragraph<'a>(
    state: &ParserState<'a>,
    block_metadata: &BlockParsingMetadata<'a>,
    builder: &crate::storage::Direct<'a>,
    params: &ParagraphParams<'a>,
) -> Option<Paragraph<'a>> {
    if params.start != params.content_start
        || params.offset != 0
        || params.admonition.is_some()
        || !block_metadata.metadata.is_default()
        || block_metadata.title.is_present()
        || params.content.starts_with([' ', '\t'])
    {
        return None;
    }
    let tokens =
        crate::grammar::inline_processing::short_inlines(state, block_metadata, params.content)?;
    let mut paragraph = Paragraph::new(
        Vec::new(),
        state.create_block_location(params.start, params.end, 0),
    );
    paragraph.source_text = Some(params.content);
    builder.short(&paragraph, tokens).then_some(paragraph)
}

pub(super) fn build_paragraph<'a>(
    state: &mut ParserState<'a>,
    block_metadata: &BlockParsingMetadata<'a>,
    params: ParagraphParams<'a>,
) -> Result<Block<'a>, Error> {
    let ParagraphParams {
        start,
        content_start,
        end,
        offset,
        content,
        admonition,
    } = params;
    let is_styled_verbatim = matches!(
        block_metadata.metadata.style.as_deref(),
        Some("source" | "listing" | "literal")
    );

    // A `[comment]`-styled paragraph is a comment that produces no
    // output; keep its raw text on the `Comment` for tooling.
    if block_metadata.metadata.style.as_deref() == Some("comment") {
        return Ok(comment_paragraph(
            content,
            state.create_block_location(start, end, offset),
            &block_metadata.metadata,
        ));
    }

    let authored_style = block_metadata
        .metadata
        .style
        .as_ref()
        .map(|style| state.intern_text(style));
    let selected_style = if content.starts_with([' ', '\t']) {
        let Some(style) = indented_style(state.options.compatibility_mode, authored_style) else {
            return get_literal_paragraph(
                state,
                content,
                start,
                content_start,
                end,
                offset,
                block_metadata,
            );
        };
        Some(style)
    } else {
        authored_style
    };

    let source_text = content;
    let content = if selected_style == Some("pass") {
        process_block_passthrough(
            Raw {
                metadata: None,
                content: content.into(),
                location: state.create_block_location(content_start, end, offset),
                subs: Vec::new(),
            },
            block_metadata.metadata.substitutions.as_ref(),
            state,
        )
    } else if content.starts_with([' ', '\t']) && selected_style == Some("normal") {
        process_normal_indented(state, block_metadata, content, content_start + offset)?
    } else if is_styled_verbatim {
        process_verbatim_paragraph(state, block_metadata, content, content_start, end, offset)?
    } else {
        process_inlines(state, block_metadata, content_start, end, offset, content)?
    };

    let title = block_metadata.title.clone();

    let admonition =
        admonition.or_else(|| style_admonition(&block_metadata.metadata, content_start));
    if let Some((variant, admonition_start, admonition_end)) = admonition {
        let Ok(parsed_variant) = AdmonitionVariant::from_str(variant) else {
            tracing::error!("invalid admonition variant");
            return Err(Error(crate::error::Detail::InvalidAdmonitionVariant(
                Box::new(state.create_error_source_location(
                    state.create_location(admonition_start + offset, admonition_end + offset - 1),
                )),
                variant.to_owned(),
            )));
        };
        tracing::debug!("found admonition block with variant");
        Ok(Block::Admonition(Admonition::from_paragraph(
            parsed_variant,
            Paragraph {
                source_text: Some(source_text),
                content: content.into(),
                metadata: block_metadata.metadata.clone(),
                title,
                location: state.create_block_location(content_start, end, offset),
            },
            state.create_block_location(start, end, offset),
        )))
    } else {
        let mut metadata = block_metadata.metadata.clone();
        metadata.move_positional_attributes_to_attributes();
        if let Some(style) = selected_style {
            metadata.style = Some(style.into());
        }

        tracing::debug!(node_count = content.len(), "found paragraph block");
        Ok(Block::Paragraph(Paragraph {
            source_text: Some(source_text),
            content: content.into(),
            metadata,
            title,
            location: state.create_block_location(start, end, offset),
        }))
    }
}

fn process_verbatim_paragraph<'a>(
    state: &mut ParserState<'a>,
    block_metadata: &BlockParsingMetadata<'a>,
    content: &'a str,
    content_start: usize,
    end: usize,
    offset: usize,
) -> Result<Vec<InlineNode<'a>>, Error> {
    let content_location = state.create_block_location(content_start, end, offset);
    let (verbatim_content, callouts) = resolve_verbatim_callouts(
        state,
        content,
        content_location,
        block_metadata.substitutions.enabled(Substitution::Callouts),
        !block_metadata
            .metadata
            .attributes
            .contains_key("line-comment"),
    );
    let content = if callouts.is_empty() {
        let verbatim_metadata = BlockParsingMetadata {
            substitutions: verbatim_substitutions(block_metadata),
            ..BlockParsingMetadata::default()
        };
        process_inlines(
            state,
            &verbatim_metadata,
            content_start,
            end,
            offset,
            content,
        )?
    } else {
        resolve_verbatim_inlines(state, block_metadata, verbatim_content)?
    };
    state.pending_callouts.extend(callouts);
    Ok(content)
}

fn comment_paragraph<'a>(
    content: &'a str,
    location: Location,
    metadata: &BlockMetadata<'a>,
) -> Block<'a> {
    Block::Comment(Comment {
        kind: CommentKind::Paragraph,
        content: content.into(),
        location,
        prefix_events: metadata.prefix_events.clone(),
    })
}
