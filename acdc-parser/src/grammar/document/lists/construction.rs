//! Advance ordinary list principals and attachments at committed boundaries.

use crate::{
    Block, Error, ListItem,
    grammar::{ParserState, helpers::BlockParsingMetadata},
};

use super::super::{
    RecognitionError,
    coordinator::{BlockCursor, Execution},
    document_parser,
    input::{BlockInput, ReadRequest},
    metadata::order_block_prefix_events,
};
use super::{
    ListEntry, ListItemHead, ListKind, ListPhase, ListStepKind, OrdinaryListKind,
    OrdinaryListLayout, build_ordinary_list,
};

impl BlockCursor {
    pub(in crate::grammar::document) fn construct_list_into<'a>(
        &mut self,
        input: &mut impl BlockInput<'a>,
        state: &mut ParserState<'a>,
        entry: &ListEntry<'a>,
        parent_metadata: &BlockParsingMetadata<'a>,
        output: &mut Vec<Block<'a>>,
        accepted: &mut Execution<
            '_,
            impl FnMut(&mut Block<'a>, &mut ParserState<'a>, &mut Vec<Block<'a>>) -> Result<bool, Error>,
        >,
    ) -> Result<Result<(), Error>, RecognitionError> {
        let metadata = entry.metadata.as_deref().unwrap_or(parent_metadata);
        let start = entry.start + self.base_offset;
        let _depth = match accepted.enter_block(state, start) {
            Ok(depth) => depth,
            Err(error) => return Ok(Err(error)),
        };
        self.offset = entry.body_offset;
        if matches!(entry.kind, ListKind::Callout) {
            return self
                .construct_callout_list(input, state, start, metadata, accepted)
                .map(|result| result.map(|block| output.push(block)));
        }
        if matches!(entry.kind, ListKind::Description) {
            return self
                .construct_description_list(input, state, start, metadata, accepted)
                .map(|result| result.map(|block| output.push(block)));
        }
        let source = match input.prepare(self, state, ReadRequest::ListHead(entry.kind)) {
            Ok(source) => source,
            Err(error) => return Ok(Err(error)),
        };
        let (head, parent_scope, end) = document_parser::first_ordinary_list_item(
            source,
            state,
            self.offset,
            self.base_offset,
            entry.kind,
            metadata,
        )?;
        self.offset = end;
        let result = self.construct_ordinary_list(
            input,
            state,
            (entry.kind, start, head),
            metadata,
            output,
            accepted,
        );
        state.list_item_scope = parent_scope;
        result
    }

    fn construct_ordinary_list<'a>(
        &mut self,
        input: &mut impl BlockInput<'a>,
        state: &mut ParserState<'a>,
        frame: (ListKind<'a>, usize, ListItemHead<'a>),
        metadata: &BlockParsingMetadata<'a>,
        output: &mut Vec<Block<'a>>,
        accepted: &mut Execution<
            '_,
            impl FnMut(&mut Block<'a>, &mut ParserState<'a>, &mut Vec<Block<'a>>) -> Result<bool, Error>,
        >,
    ) -> Result<Result<(), Error>, RecognitionError> {
        let (list_kind, start, head) = frame;
        let Some((ordered, kind)) = ordinary_parts(list_kind) else {
            return Ok(Err(list_error(
                state,
                start,
                "ordinary list construction received a different list kind",
            )));
        };
        let base_marker = head.marker;
        let (mut item, end) = match head.finish(state, Vec::new(), self.offset, self.base_offset) {
            Ok(item) => item,
            Err(error) => return Ok(Err(error)),
        };
        let mut block = build_ordinary_list(
            state,
            metadata,
            OrdinaryListLayout {
                start,
                end: end + self.base_offset,
                offset: 0,
                ordered,
                has_own_metadata: kind.has_own_metadata,
            },
            vec![item],
        );
        if let Err(error) = accepted.run(&mut block, state, output) {
            return Ok(Err(error));
        }
        let mut items = Vec::new();
        item = match take_first_item(&mut block, state, start, &mut items) {
            Ok(item) => item,
            Err(error) => return Ok(Err(error)),
        };
        loop {
            let marker = state.intern_text(&item.marker);
            item.blocks = match self.collect_list_children(
                input,
                state,
                metadata,
                (list_kind, base_marker, marker),
                accepted,
            )? {
                Ok(blocks) => blocks,
                Err(error) => return Ok(Err(error)),
            };
            let source = match input.prepare(self, state, ReadRequest::ListEnd) {
                Ok(source) => source,
                Err(error) => return Ok(Err(error)),
            };
            self.offset = document_parser::list_item_end(
                source,
                state,
                self.offset,
                self.base_offset,
                kind.allow_continuation,
            )?;
            if !item.blocks.is_empty() {
                item.location = state.create_location(
                    item.location.absolute_start,
                    self.base_offset + self.offset.saturating_sub(1),
                );
                item.blocks = order_block_prefix_events(item.blocks);
            }
            let source = match input.prepare(
                self,
                state,
                ReadRequest::ListNext(list_kind, base_marker, ListPhase::Sibling),
            ) {
                Ok(source) => source,
                Err(error) => return Ok(Err(error)),
            };
            let last_end = item.location.absolute_end;
            items.push(item);
            let step = document_parser::list_next(
                source,
                state,
                self.offset,
                self.base_offset,
                list_kind,
                base_marker,
                base_marker,
                metadata,
                ListPhase::Sibling,
            )?;
            self.offset = step.end;
            if let ListStepKind::Continue(Some(head)) = step.kind {
                item = match head.finish(state, Vec::new(), self.offset, self.base_offset) {
                    Ok((item, _)) => item,
                    Err(error) => return Ok(Err(error)),
                };
            } else {
                *block.location_mut() = state.create_location(start, last_end);
                if let Some(slot) = crate::extensions::ordinary_list_items_mut(&mut block) {
                    *slot = items;
                }
                output.push(block);
                return Ok(Ok(()));
            }
        }
    }
    pub(super) fn collect_list_children<'a>(
        &mut self,
        input: &mut impl BlockInput<'a>,
        state: &mut ParserState<'a>,
        metadata: &BlockParsingMetadata<'a>,
        context: (ListKind<'a>, &'a str, &'a str),
        accepted: &mut Execution<
            '_,
            impl FnMut(&mut Block<'a>, &mut ParserState<'a>, &mut Vec<Block<'a>>) -> Result<bool, Error>,
        >,
    ) -> Result<Result<Vec<Block<'a>>, Error>, RecognitionError> {
        let (kind, base_marker, marker) = context;
        let mut blocks = Vec::new();
        let mut phase = ListPhase::AfterPrincipal;
        loop {
            let source =
                match input.prepare(self, state, ReadRequest::ListNext(kind, marker, phase)) {
                    Ok(source) => source,
                    Err(error) => return Ok(Err(error)),
                };
            if input.at_boundary(source, self, state) {
                break;
            }
            let step = document_parser::list_next(
                source,
                state,
                self.offset,
                self.base_offset,
                kind,
                base_marker,
                marker,
                metadata,
                phase,
            )?;
            self.offset = step.end;
            let callbacks = accepted.block_callbacks();
            let child = match step.kind {
                ListStepKind::List(entry) => {
                    phase = ListPhase::AfterChild;
                    self.construct_list_into(input, state, &entry, metadata, &mut blocks, accepted)?
                }
                ListStepKind::Block(child) => {
                    phase = ListPhase::Attachments;
                    match *child {
                        Ok(kind) => {
                            self.construct_into(input, state, kind, &mut blocks, accepted)?
                        }
                        Err(error) => Err(error),
                    }
                }
                ListStepKind::Continue(None) if phase == ListPhase::AfterPrincipal => {
                    phase = ListPhase::Attachments;
                    continue;
                }
                ListStepKind::Continue(None | Some(_)) => break,
            };
            match child {
                Ok(()) => {}
                Err(_)
                    if !accepted.failed()
                        && !input.failed()
                        && matches!(kind, ListKind::Unordered(_) | ListKind::Ordered(_)) =>
                {
                    if let Some(error) = accepted.discarded_callback(callbacks, "List attachment") {
                        return Ok(Err(error));
                    }
                }
                Err(error) => return Ok(Err(error)),
            }
        }
        Ok(Ok(blocks))
    }
}

fn list_error(state: &ParserState<'_>, offset: usize, message: &str) -> Error {
    Error::syntax(
        state.create_error_source_location(state.create_location(offset, offset)),
        message.into(),
    )
}

fn ordinary_parts(kind: ListKind<'_>) -> Option<(bool, OrdinaryListKind<'_>)> {
    match kind {
        ListKind::Unordered(kind) => Some((false, kind)),
        ListKind::Ordered(kind) => Some((true, kind)),
        ListKind::Callout | ListKind::Description => None,
    }
}

fn take_first_item<'a>(
    block: &mut Block<'a>,
    state: &ParserState<'a>,
    start: usize,
    items: &mut Vec<ListItem<'a>>,
) -> Result<ListItem<'a>, Error> {
    let slot = crate::extensions::ordinary_list_items_mut(block)
        .ok_or_else(|| list_error(state, start, "ordinary list builder returned no first item"))?;
    *items = std::mem::take(slot);
    items
        .pop()
        .ok_or_else(|| list_error(state, start, "ordinary list builder returned no first item"))
}
