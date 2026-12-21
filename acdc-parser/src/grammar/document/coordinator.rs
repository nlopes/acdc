//! Ordered construction at accepted block boundaries.

use crate::{
    Block, Document, DocumentAttributes, Error, SourceLocation,
    extensions::{Invocation, MAX_STYLE_NESTING},
    grammar::{
        ParserState,
        helpers::{BlockParsingMetadata, PositionWithOffset},
    },
    model::{Delimited, SectionKind, SectionLevel},
};

use super::{
    RecognitionError,
    construction::{ConstructionMode, DelimitedConstruction, QuoteConstruction},
    delimited::{ContentParser, ContentRequest, parse_content},
    doctype::is_book_doctype,
    document_parser, finish,
    header::ParsedHeader,
    input::{BlockInput, ReadRequest, TextInput},
    lists::ListEntry,
    metadata::{assign_block_caption, order_block_prefix_events},
    sections::expected_child_level,
    table::{
        InitialAttributes,
        construction::{TableConstruction, TableContent},
    },
};

/// Handler failures and block nesting errors escape native content recovery.
/// Effects completed before failure are never retried or rolled back.
pub(super) struct Execution<'handler, F> {
    callback: &'handler mut F,
    failed: bool,
    /// Invocation locations of executed block processors, in execution order.
    block_callbacks: Vec<SourceLocation>,
    style_depth: usize,
}

impl<'handler, F> Execution<'handler, F> {
    pub(super) fn new(callback: &'handler mut F) -> Self {
        Self {
            callback,
            failed: false,
            block_callbacks: Vec::new(),
            style_depth: 0,
        }
    }
    #[inline]
    pub(super) fn run<'a>(
        &mut self,
        block: &mut Block<'a>,
        state: &mut ParserState<'a>,
        output: &mut Vec<Block<'a>>,
    ) -> Result<bool, Error>
    where
        F: FnMut(&mut Block<'a>, &mut ParserState<'a>, &mut Vec<Block<'a>>) -> Result<bool, Error>,
    {
        if let Block::Extension(extension) = block {
            self.block_callbacks
                .push(extension.invocation.location().clone());
        }
        let result = (self.callback)(block, state, output);
        self.failed |= result.is_err();
        result
    }

    pub(super) const fn block_callbacks(&self) -> usize {
        self.block_callbacks.len()
    }

    /// Native recovery may discard content only when no block processor ran
    /// in it. Otherwise their effects would outlive the discarded blocks, so
    /// return a fatal error at the first such invocation. `before` is the
    /// [`Self::block_callbacks`] count taken when the content started.
    pub(super) fn discarded_callback(&mut self, before: usize, context: &str) -> Option<Error> {
        let location = self.block_callbacks.get(before)?.clone();
        self.failed = true;
        Some(Error::extension(
            location,
            format!("{context}: recovery would discard content after its block processor executed"),
        ))
    }

    pub(super) fn enter_block<'a>(
        &mut self,
        state: &mut ParserState<'a>,
        offset: usize,
    ) -> Result<crate::grammar::state::BlockDepth<'a>, Error> {
        state
            .enter_block(offset)
            .inspect_err(|_| self.failed = true)
    }

    pub(super) fn failed(&self) -> bool {
        self.failed
    }
}

pub(super) struct DocumentPrefix<'a> {
    pub(super) start: PositionWithOffset,
    pub(super) header: ParsedHeader<'a>,
    pub(super) attributes: Option<DocumentAttributes<'a>>,
    pub(super) comments: Vec<Block<'a>>,
    pub(super) body_offset: usize,
}

pub(super) struct NestedPrefix<'a> {
    pub(super) blocks: Vec<Block<'a>>,
    pub(super) body_offset: usize,
}

pub(super) struct BlockStep<'a> {
    pub(super) kind: BlockStepKind<'a>,
    pub(super) end: usize,
}

pub(super) enum BlockStepKind<'a> {
    Block(Block<'a>),
    Delimited(DelimitedConstruction<'a>),
    Table(TableConstruction<'a>),
    Quote(QuoteConstruction<'a>),
    List(ListEntry<'a>),
    End(Vec<Block<'a>>),
}

impl<'a> BlockStep<'a> {
    pub(super) fn end(trailing: Vec<Block<'a>>, end: usize) -> Self {
        Self {
            kind: BlockStepKind::End(trailing),
            end,
        }
    }
}

impl<'a> BlockStepKind<'a> {
    #[inline]
    pub(super) fn into_ready(self, state: &ParserState<'a>) -> Result<Block<'a>, Error> {
        if let Self::Block(block) = self {
            Ok(block)
        } else {
            Err(Error::syntax(
                state.create_error_source_location(state.create_location(0, 0)),
                "recursive block dispatch returned unfinished content".into(),
            ))
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct BlockParent {
    pub(super) level: Option<SectionLevel>,
    pub(super) kind: Option<SectionKind>,
}

pub(super) struct BlockCursor {
    pub(super) offset: usize,
    pub(super) base_offset: usize,
    parent: BlockParent,
    mode: ConstructionMode,
}

impl BlockCursor {
    pub(super) fn new(offset: usize, mode: ConstructionMode) -> Self {
        Self {
            offset,
            base_offset: 0,
            parent: BlockParent::default(),
            mode,
        }
    }

    /// Ordered child cursor with the section boundary supplied by its builder.
    pub(super) fn content(offset: usize, base_offset: usize, level: Option<SectionLevel>) -> Self {
        Self {
            offset,
            base_offset,
            parent: BlockParent { level, kind: None },
            mode: ConstructionMode::Ordered,
        }
    }

    #[cfg(test)]
    pub(super) fn advance<'a>(
        &mut self,
        input: &'a str,
        state: &mut ParserState<'a>,
    ) -> Result<Result<BlockStep<'a>, Error>, RecognitionError> {
        let mut step = BlockStep::end(Vec::new(), self.offset);
        Ok(self.advance_into(input, state, &mut step)?.map(|()| step))
    }

    #[inline]
    fn advance_into<'a>(
        &mut self,
        input: &'a str,
        state: &mut ParserState<'a>,
        step: &mut BlockStep<'a>,
    ) -> Result<Result<(), Error>, RecognitionError> {
        let result = document_parser::next_block(
            input,
            state,
            self.offset,
            self.base_offset,
            self.parent,
            self.mode,
            step,
        )?;
        if result.is_ok() {
            self.offset = step.end;
        }
        Ok(result)
    }

    pub(super) fn section(&self, section: &crate::Section<'_>, state: &ParserState<'_>) -> Self {
        Self {
            offset: self.offset,
            base_offset: self.base_offset,
            parent: BlockParent {
                level: Some(expected_child_level(
                    section.level,
                    section.kind,
                    is_book_doctype(&state.document_attributes),
                )),
                kind: Some(section.kind),
            },
            mode: self.mode,
        }
    }

    /// Ordered construction enters each section after its heading recognition
    /// has returned. The recursive mode retains the ordinary parsing fast path.
    pub(super) fn collect<'a>(
        &mut self,
        input: &mut impl BlockInput<'a>,
        state: &mut ParserState<'a>,
        blocks: &mut Vec<Block<'a>>,
        accepted: &mut Execution<
            '_,
            impl FnMut(&mut Block<'a>, &mut ParserState<'a>, &mut Vec<Block<'a>>) -> Result<bool, Error>,
        >,
    ) -> Result<Result<usize, Error>, RecognitionError> {
        loop {
            let source = match input.prepare(self, state, ReadRequest::Block) {
                Ok(source) => source,
                Err(error) => return Ok(Err(error)),
            };
            if input.at_boundary(source, self, state) {
                *blocks = order_block_prefix_events(std::mem::take(blocks));
                return Ok(Ok(self.base_offset + self.offset));
            }
            let mut step = BlockStep::end(Vec::new(), self.offset);
            if let Err(error) = self.advance_into(source, state, &mut step)? {
                return Ok(Err(error));
            }
            let kind = match step.kind {
                BlockStepKind::End(trailing) => {
                    blocks.extend(trailing);
                    *blocks = order_block_prefix_events(std::mem::take(blocks));
                    return Ok(Ok(self.base_offset + step.end));
                }
                BlockStepKind::Block(mut block) if !matches!(block, Block::Section(_)) => {
                    let _depth = match accepted.enter_block(state, block.location().absolute_start)
                    {
                        Ok(depth) => depth,
                        Err(error) => return Ok(Err(error)),
                    };
                    match accepted.run(&mut block, state, blocks) {
                        Ok(true) => blocks.push(block),
                        Ok(false) => {}
                        Err(error) => return Ok(Err(error)),
                    }
                    continue;
                }
                kind @ (BlockStepKind::Block(_)
                | BlockStepKind::Delimited(_)
                | BlockStepKind::Table(_)
                | BlockStepKind::List(_)
                | BlockStepKind::Quote(_)) => kind,
            };
            if let Err(error) = self.construct_into(input, state, kind, blocks, accepted)? {
                return Ok(Err(error));
            }
        }
    }

    pub(super) fn construct_into<'a>(
        &mut self,
        input: &mut impl BlockInput<'a>,
        state: &mut ParserState<'a>,
        kind: BlockStepKind<'a>,
        output: &mut Vec<Block<'a>>,
        accepted: &mut Execution<
            '_,
            impl FnMut(&mut Block<'a>, &mut ParserState<'a>, &mut Vec<Block<'a>>) -> Result<bool, Error>,
        >,
    ) -> Result<Result<(), Error>, RecognitionError> {
        let start = match &kind {
            BlockStepKind::List(entry) => {
                let metadata = BlockParsingMetadata::new(state.options.compatibility_mode);
                return self.construct_list_into(input, state, entry, &metadata, output, accepted);
            }
            BlockStepKind::Block(block) => block.location().absolute_start,
            BlockStepKind::Delimited(block) => block.params.start + block.params.offset,
            BlockStepKind::Table(block) => block.params.start + block.params.offset,
            BlockStepKind::Quote(block) => block.params.start + block.params.offset,
            BlockStepKind::End(_) => self.base_offset + self.offset,
        };
        let _depth = match accepted.enter_block(state, start) {
            Ok(depth) => depth,
            Err(error) => return Ok(Err(error)),
        };
        let kind = match (input.source_input(), kind) {
            (Some(source), BlockStepKind::Table(construction)) if source.streaming_table() => {
                return Ok(self.construct_streamed_table(
                    source,
                    state,
                    construction,
                    output,
                    accepted,
                ));
            }
            (Some(source), BlockStepKind::Delimited(construction))
                if source.streaming_compound() =>
            {
                return Ok(self.construct_streamed_compound(
                    source,
                    state,
                    construction,
                    output,
                    accepted,
                ));
            }
            (_, kind) => kind,
        };
        let needs_caption = matches!(
            &kind,
            BlockStepKind::Delimited(_) | BlockStepKind::Table(_) | BlockStepKind::Quote(_)
        );
        let StartedBlock {
            mut block,
            request,
            table_content,
        } = match start_block(kind, state) {
            Ok(started) => started,
            Err(error) => return Ok(Err(error)),
        };
        // Extension output resolves its own caption at the invocation.
        let style = matches!(block, Block::Extension(_));
        let needs_caption = needs_caption && !style;
        let child = if let Block::Section(section) = &block
            && self.mode == ConstructionMode::Ordered
        {
            Some(self.section(section, state))
        } else {
            None
        };
        match accepted.run(&mut block, state, output) {
            Ok(true) => {}
            Ok(false) => return Ok(Ok(())),
            Err(error) => return Ok(Err(error)),
        }
        if let (Block::Section(section), Some(mut child)) = (&mut block, child) {
            let end = match child.collect(input, state, &mut section.content, accepted)? {
                Ok(end) => end,
                Err(error) => return Ok(Err(error)),
            };
            self.offset = child.offset;
            self.base_offset = child.base_offset;
            section.location = state.create_block_location(
                section.location.absolute_start,
                state.visible_end(end),
                0,
            );
            state.finish_section_warnings(section.heading_location.absolute_start);
        }
        if let Some(request) = request {
            let result = if style {
                construct_style_content(&mut block, state, request, accepted)
            } else {
                construct_requested_content(&mut block, state, request, accepted)
            };
            if let Err(error) = result {
                return Ok(Err(error));
            }
        }
        if needs_caption {
            if let Some(content) = table_content
                && let Err(error) =
                    content.finish(&mut block, state, &mut CursorContent { accepted })
            {
                return Ok(Err(error));
            }
            assign_block_caption(state, &mut block);
        }
        output.push(block);
        Ok(Ok(()))
    }
}

struct StartedBlock<'a> {
    block: Block<'a>,
    request: Option<ContentRequest<'a>>,
    table_content: Option<TableContent<'a>>,
}

fn start_block<'a>(
    kind: BlockStepKind<'a>,
    state: &mut ParserState<'a>,
) -> Result<StartedBlock<'a>, Error> {
    let mut table_content = None;
    let (block, request) = match kind {
        BlockStepKind::Block(block) => (block, None),
        BlockStepKind::Delimited(construction) => construction.start(state)?,
        BlockStepKind::Quote(construction) => construction.start(state)?,
        BlockStepKind::Table(construction) => {
            let (block, content) = construction.start(state)?;
            table_content = Some(content);
            (block, None)
        }
        BlockStepKind::List(_) | BlockStepKind::End(_) => {
            return Err(Error::syntax(
                state.create_error_source_location(state.create_location(0, 0)),
                "block construction received an unfinished boundary".into(),
            ));
        }
    };
    Ok(StartedBlock {
        block,
        request,
        table_content,
    })
}

fn construct_style_content<'a, F>(
    block: &mut Block<'a>,
    state: &mut ParserState<'a>,
    request: ContentRequest<'a>,
    accepted: &mut Execution<'_, F>,
) -> Result<(), Error>
where
    F: FnMut(&mut Block<'a>, &mut ParserState<'a>, &mut Vec<Block<'a>>) -> Result<bool, Error>,
{
    let Block::Extension(extension) = block else {
        return Ok(());
    };
    let Invocation::Style {
        parse_children: true,
        location,
        ..
    } = &extension.invocation
    else {
        return Ok(());
    };
    if accepted.style_depth >= MAX_STYLE_NESTING {
        accepted.failed = true;
        return Err(Error::extension(
            location.clone(),
            format!("block style child parsing exceeds the nesting limit of {MAX_STYLE_NESTING}"),
        ));
    }
    let mut parent = Delimited::new(Vec::new(), "--", extension.location.clone());
    parent.title = std::mem::take(&mut extension.title);
    parent.metadata = std::mem::take(&mut extension.metadata);
    parent.source_text = Some(request.source);
    *block = Block::DelimitedOpen(crate::Open(parent));

    accepted.style_depth += 1;
    let result = construct_requested_content(block, state, request, accepted);
    accepted.style_depth -= 1;
    result
}

fn construct_requested_content<'a, F>(
    block: &mut Block<'a>,
    state: &mut ParserState<'a>,
    request: ContentRequest<'a>,
    accepted: &mut Execution<'_, F>,
) -> Result<(), Error>
where
    F: FnMut(&mut Block<'a>, &mut ParserState<'a>, &mut Vec<Block<'a>>) -> Result<bool, Error>,
{
    let content = parse_content(state, request, &mut CursorContent { accepted })?;
    let Some(body) = crate::extensions::compound_body_mut(block) else {
        return Err(Error::syntax(
            state.create_error_source_location(block.location().clone()),
            "compound builder returned no child content slot".into(),
        ));
    };
    *body = content;
    Ok(())
}

pub(super) struct CursorContent<'h, 'callback, F> {
    pub(super) accepted: &'h mut Execution<'callback, F>,
}

impl<'a, F> ContentParser<'a> for CursorContent<'_, '_, F>
where
    F: FnMut(&mut Block<'a>, &mut ParserState<'a>, &mut Vec<Block<'a>>) -> Result<bool, Error>,
{
    fn parse(
        &mut self,
        state: &mut ParserState<'a>,
        request: ContentRequest<'a>,
    ) -> Result<Vec<Block<'a>>, Error> {
        let mut cursor = BlockCursor::content(0, request.offset, request.parent_section_level);
        let mut blocks = Vec::new();
        let toc_start = state.toc_entries.len();
        let callbacks = self.accepted.block_callbacks();
        let result = cursor
            .collect(
                &mut TextInput(request.source),
                state,
                &mut blocks,
                self.accepted,
            )
            .and_then(|result| match result {
                Ok(end) => {
                    document_parser::block_sequence_end(request.source, state, end - request.offset)
                        .map(|()| Ok(blocks))
                }
                Err(error) => Ok(Err(error)),
            });
        match result {
            Ok(result) => result,
            Err(error) => {
                if let Some(error) = self
                    .accepted
                    .discarded_callback(callbacks, request.error_context)
                {
                    return Err(error);
                }
                // Recovery discards this child tree. Retain no provisional TOC
                // entries for headings that cannot survive in the document.
                state.toc_entries.truncate(toc_start);
                request.warn_recovery(&error, state);
                Ok(Vec::new())
            }
        }
    }

    fn nested_document(
        &mut self,
        state: &mut ParserState<'a>,
        source: &'a str,
        offset: usize,
        initial_attributes: &mut InitialAttributes<'a>,
    ) -> Result<Result<Vec<Block<'a>>, Error>, RecognitionError> {
        let prefix = match document_parser::nested_document_prefix(
            source,
            state,
            offset,
            initial_attributes,
        )? {
            Ok(prefix) => prefix,
            Err(error) => return Ok(Err(error)),
        };
        let mut cursor = BlockCursor {
            offset: prefix.body_offset,
            base_offset: offset,
            parent: BlockParent::default(),
            mode: ConstructionMode::Ordered,
        };
        let mut blocks = prefix.blocks;
        let end = match cursor.collect(&mut TextInput(source), state, &mut blocks, self.accepted)? {
            Ok(end) => end,
            Err(error) => return Ok(Err(error)),
        };
        document_parser::block_sequence_end(source, state, end - offset)?;
        Ok(Ok(blocks))
    }
}

#[cfg(test)]
pub(crate) fn document<'a>(
    input: &'a str,
    state: &mut ParserState<'a>,
) -> Result<Result<Document<'a>, Error>, RecognitionError> {
    document_with_storage(input, state, None)
}

pub(crate) fn document_with_storage<'a>(
    input: &'a str,
    state: &mut ParserState<'a>,
    direct: Option<&crate::storage::Direct<'a>>,
) -> Result<Result<Document<'a>, Error>, RecognitionError> {
    // Ordinary parsing retains the recursive construction fast path.
    let prefix = match document_parser::document_prefix(input, state)? {
        Ok(prefix) => prefix,
        Err(error) => return Ok(Err(error)),
    };
    let mut blocks = prefix.comments;
    let body = if let Some(builder) = direct {
        builder.prefix(std::mem::take(&mut blocks));
        document_parser::document_body(input, state, prefix.body_offset, builder)
    } else {
        document_parser::remaining_blocks(input, state, prefix.body_offset)
    };
    if let Some(error) = state.block_nesting_error.take() {
        return Ok(Err(*error));
    }
    let end = match body? {
        Ok((body, end)) => {
            if blocks.is_empty() {
                blocks = body;
            } else {
                blocks.extend(body);
            }
            end
        }
        Err(error) => return Ok(Err(error)),
    };
    Ok(finish::finish(
        state,
        prefix.start,
        end,
        prefix.header,
        prefix.attributes,
        order_block_prefix_events(blocks),
        direct,
    ))
}

/// Internal accepted-block execution boundary for documents and containers.
/// Complete input uses the same ordered builders as the resumable source path.
pub(super) fn document_with_execution<'a>(
    input: &'a str,
    state: &mut ParserState<'a>,
    mode: ConstructionMode,
    accepted: &mut impl FnMut(
        &mut Block<'a>,
        &mut ParserState<'a>,
        &mut Vec<Block<'a>>,
    ) -> Result<bool, Error>,
) -> Result<Result<Document<'a>, Error>, RecognitionError> {
    let prefix = match document_parser::document_prefix(input, state)? {
        Ok(prefix) => prefix,
        Err(error) => return Ok(Err(error)),
    };
    let mut cursor = BlockCursor::new(prefix.body_offset, mode);
    let mut blocks = prefix.comments;
    let mut execution = Execution::new(accepted);
    let end = match cursor.collect(&mut TextInput(input), state, &mut blocks, &mut execution)? {
        Ok(end) => end,
        Err(error) => return Ok(Err(error)),
    };
    Ok(finish::finish(
        state,
        prefix.start,
        end,
        prefix.header,
        prefix.attributes,
        blocks,
        None,
    ))
}

#[cfg(test)]
pub(super) fn document_with<'a>(
    input: &'a str,
    state: &mut ParserState<'a>,
    mode: ConstructionMode,
    accepted: &mut impl FnMut(&Block<'a>, &mut ParserState<'a>) -> Result<(), Error>,
) -> Result<Result<Document<'a>, Error>, RecognitionError> {
    document_with_execution(input, state, mode, &mut |block, state, _| {
        accepted(block, state).map(|()| true)
    })
}
