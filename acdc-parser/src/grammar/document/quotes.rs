//! Shared builders for shorthand and Markdown blockquotes.

use std::rc::Rc;

use crate::{
    Block, Content, Error,
    grammar::{
        ParserState,
        helpers::BlockParsingMetadata,
        inline_processing::process_inlines,
        location_walk::walk_block_locations_mut,
        source::{QuoteLine, QuoteLines, QuoteOrigin, SourceView},
    },
    model::{Delimited, Quote},
};

use super::delimited::{ContentKind, ContentParser, ContentRequest, GrammarContent, parse_content};

pub(super) struct QuoteAttribution<'a> {
    pub(super) author: &'a str,
    pub(super) author_start: usize,
    pub(super) citation: Option<(&'a str, usize)>,
}

impl<'a> QuoteAttribution<'a> {
    pub(super) fn from_line(source: &'a str, start: usize) -> Self {
        let separator = ", ";
        let author_start = start + source.len() - source.trim_start().len();
        let (author, citation) =
            source
                .split_once(separator)
                .map_or((source.trim(), None), |(author, tail)| {
                    let citation_start = start + author.len() + separator.len() + tail.len()
                        - tail.trim_start().len();
                    (author.trim(), Some((tail.trim(), citation_start)))
                });
        Self {
            author,
            author_start,
            citation,
        }
    }
}

pub(super) enum QuoteSource<'a> {
    Shorthand {
        content: &'a str,
        content_start: usize,
    },
    Markdown(Vec<(usize, &'a str)>),
}

pub(super) struct QuoteParams<'a> {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) offset: usize,
    pub(super) source: QuoteSource<'a>,
    pub(super) attribution: Option<QuoteAttribution<'a>>,
}

impl<'a> QuoteParams<'a> {
    pub(super) fn markdown(
        start: usize,
        end: usize,
        offset: usize,
        mut lines: Vec<(usize, &'a str)>,
    ) -> Self {
        let attribution = lines.last().and_then(|&(pos, line)| {
            let credit = line.strip_prefix("-- ")?;
            Some(QuoteAttribution::from_line(credit, pos + "-- ".len()))
        });
        if attribution.is_some() {
            lines.pop();
        }
        // Blank separators are outside the body, but the open delimiter
        // needs its terminating newline to interrupt the preceding paragraph.
        while let [.., (_, previous), (_, last)] = lines.as_slice()
            && last.trim().is_empty()
            && *previous != "--"
        {
            lines.pop();
        }
        Self {
            start,
            end,
            offset,
            source: QuoteSource::Markdown(lines),
            attribution,
        }
    }
}

pub(super) fn build_quote<'a>(
    state: &mut ParserState<'a>,
    metadata: &BlockParsingMetadata<'a>,
    params: &QuoteParams<'a>,
) -> Result<Block<'a>, Error> {
    build_quote_with_parser(state, metadata, params, &mut GrammarContent)
}

pub(super) fn build_quote_with_parser<'a>(
    state: &mut ParserState<'a>,
    block_metadata: &BlockParsingMetadata<'a>,
    params: &QuoteParams<'a>,
    parser: &mut impl ContentParser<'a>,
) -> Result<Block<'a>, Error> {
    let mut metadata = block_metadata.metadata.clone();
    metadata.style = Some("quote".into());
    if let Some(attribution) = &params.attribution {
        let author = process_inlines(
            state,
            block_metadata,
            attribution.author_start,
            attribution.author_start + attribution.author.len(),
            params.offset,
            attribution.author,
        )?;
        metadata.attribution = Some(Content::new(author));
        if let Some((citation, start)) = attribution.citation {
            let citation = process_inlines(
                state,
                block_metadata,
                start,
                start + citation.len(),
                params.offset,
                citation,
            )?;
            metadata.citetitle = Some(Content::new(citation));
        }
    }
    let (content, content_offset, kind, delimiter, skip_empty, error_context) = match &params.source
    {
        QuoteSource::Shorthand {
            content,
            content_start,
        } => (
            *content,
            content_start + params.offset,
            ContentKind::Blocks,
            "\"",
            false,
            "Error parsing content as blocks in quoted paragraph",
        ),
        QuoteSource::Markdown(lines) => {
            let content = match lines.as_slice() {
                [(_, text)] => *text,
                _ => state.intern_join(lines.iter().map(|(_, text)| text), "\n"),
            };
            let mut offset = 0;
            let positions = state
                .arena
                .alloc_slice_fill_iter(lines.iter().map(|(start, text)| {
                    let line = QuoteLine {
                        body: offset,
                        source: start + params.offset,
                    };
                    offset += text.len() + 1;
                    line
                }));
            (
                content,
                0,
                ContentKind::Markdown(QuoteLines(positions)),
                ">",
                true,
                "Error parsing content as blocks in markdown blockquote",
            )
        }
    };
    let blocks = if skip_empty && content.trim().is_empty() {
        Vec::new()
    } else {
        let request = ContentRequest {
            source: content,
            offset: content_offset,
            parent_section_level: block_metadata.parent_section_level,
            context: state.block_context,
            kind,
            error_context,
        };
        parse_content(state, request, parser)?
    };
    Ok(Block::DelimitedQuote(Quote(Box::new(Delimited {
        source_text: None,
        metadata,
        delimiter: delimiter.into(),
        body: blocks,
        title: block_metadata.title.clone(),
        location: state.create_block_location(params.start, params.end, params.offset),
        open_delimiter_location: None,
        close_delimiter_location: None,
    }))))
}

pub(super) fn parse_markdown_content<'a>(
    state: &mut ParserState<'a>,
    request: ContentRequest<'a>,
    lines: QuoteLines<'a>,
    parser: &mut impl ContentParser<'a>,
) -> Result<Vec<Block<'a>>, Error> {
    let origin = Rc::new(QuoteOrigin {
        lines,
        source: state.source_view(),
        parent: state.quote_origin.take(),
    });
    let toc_start = state.toc_entries.len();
    let footnotes_start = state.footnote_tracker.borrow().footnotes.len();
    let attributes_start = state.attribute_sources.borrow().len();
    let references_start = state.reference_text_sources.borrow().len();
    // List nesting is keyed by offsets within one input. The quote body starts at zero.
    let outer_ordinary = state.ordinary_list_scope.take();
    let outer_description = state.description_list_scope.take();
    let outer_callout = state.callout_list_offset.take();
    state.set_source_view(SourceView::local(request.source));
    state.quote_origin = Some(Rc::clone(&origin));
    let mut result = parser.parse(state, request);
    state.set_source_view(origin.source.clone());
    state.quote_origin.clone_from(&origin.parent);
    state.ordinary_list_scope = outer_ordinary;
    state.description_list_scope = outer_description;
    state.callout_list_offset = outer_callout;
    if let Ok(blocks) = &mut result {
        walk_block_locations_mut(
            blocks,
            state.toc_entries.get_mut(toc_start..).unwrap_or_default(),
            state
                .footnote_tracker
                .borrow_mut()
                .footnotes
                .get_mut(footnotes_start..)
                .unwrap_or_default(),
            &mut |loc| {
                lines.location(loc, &origin.source);
            },
        );
    }
    for value in state
        .attribute_sources
        .borrow_mut()
        .iter_mut()
        .skip(attributes_start)
    {
        lines.map_attribute(value);
    }
    for reference in state
        .reference_text_sources
        .borrow_mut()
        .iter_mut()
        .skip(references_start)
    {
        reference.map_quote(lines, &origin.source);
    }
    result
}
