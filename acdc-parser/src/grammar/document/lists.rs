//! List item locations and description-list nesting.

mod callout;
mod construction;
mod description;

use crate::{
    Block, BlockMetadata, CalloutList, CalloutListItem, CalloutMarker, Content, DescriptionList,
    DescriptionListDefinition, DescriptionListItem, DescriptionListTerm, Error, InlineNode,
    ListItem, ListItemCheckedStatus, Location, OrderedList, Plain, TitleSlot, UnorderedList,
    Warning, WarningKind,
    grammar::{ParserState, block_attribute_style, helpers::BlockParsingMetadata},
    model::ListLevel,
    preprocessor::is_line_comment,
};
use std::{borrow::Cow, cell::RefCell, collections::VecDeque, mem, ops::Range};

use super::{
    coordinator::BlockStepKind, document_parser, metadata::order_block_prefix_events,
    paragraph::paragraph_style, source::SourceLine,
};

#[derive(Clone, Copy)]
pub(super) enum ListKind<'a> {
    Unordered(OrdinaryListKind<'a>),
    Ordered(OrdinaryListKind<'a>),
    Callout,
    Description,
}

#[derive(Clone, Copy)]
pub(super) struct OrdinaryListKind<'a> {
    pub(super) parent_other: Option<&'a str>,
    pub(super) parent_same: Option<&'a str>,
    pub(super) allow_continuation: bool,
    pub(super) has_own_metadata: bool,
}

pub(super) struct ListEntry<'a> {
    pub(super) start: usize,
    pub(super) body_offset: usize,
    // Most implicit ordinary children inherit their parent's metadata. Keep
    // that request small; other contexts retain their own metadata separately.
    pub(super) metadata: Option<Box<BlockParsingMetadata<'a>>>,
    pub(super) kind: ListKind<'a>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ListPhase {
    AfterPrincipal,
    Attachments,
    AfterChild,
    Sibling,
}

pub(super) fn is_list(block: &Block<'_>) -> bool {
    matches!(
        block,
        Block::UnorderedList(_)
            | Block::OrderedList(_)
            | Block::CalloutList(_)
            | Block::DescriptionList(_)
    )
}

pub(super) enum ListStepKind<'a> {
    List(ListEntry<'a>),
    // Keep the common principal/sibling steps small. Only an attached block
    // needs storage for the much larger general construction request.
    Block(Box<Result<super::coordinator::BlockStepKind<'a>, Error>>),
    Continue(Option<ListItemHead<'a>>),
}

impl<'a> ListStepKind<'a> {
    pub(super) fn block(result: Result<super::coordinator::BlockStepKind<'a>, Error>) -> Self {
        match result {
            Ok(super::coordinator::BlockStepKind::List(entry)) => Self::List(entry),
            result @ (Ok(_) | Err(_)) => Self::Block(Box::new(result)),
        }
    }
}

pub(super) struct ListStep<'a> {
    pub(super) kind: ListStepKind<'a>,
    pub(super) end: usize,
}

pub(super) struct DescriptionStep<'a> {
    pub(super) child: Option<Result<super::coordinator::BlockStepKind<'a>, Error>>,
    pub(super) end: usize,
    pub(super) continuing: bool,
    pub(super) warn_on_error: bool,
}

#[derive(Clone, Copy)]
pub(super) struct OrdinaryListLayout {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) offset: usize,
    pub(super) ordered: bool,
    pub(super) has_own_metadata: bool,
}

// PEG repeats borrow their captures. Collect each committed item directly,
// retaining the first error just as the ordered result collection does.
#[derive(Default)]
pub(super) struct ListItems<'a> {
    items: Vec<ListItem<'a>>,
    end: usize,
    error: Option<Error>,
}

impl<'a> ListItems<'a> {
    pub(super) fn first(
        first: Result<(ListItem<'a>, usize), Error>,
        direct: Option<&crate::storage::Direct<'a>>,
    ) -> RefCell<Self> {
        let mut batch = Self::default();
        batch.push(first, direct);
        RefCell::new(batch)
    }

    pub(super) fn push(
        &mut self,
        result: Result<(ListItem<'a>, usize), Error>,
        direct: Option<&crate::storage::Direct<'a>>,
    ) {
        if self.error.is_some() {
            return;
        }
        match result {
            Err(error) => self.error = Some(error),
            Ok((item, end)) => {
                self.end = end;
                if self.items.is_empty()
                    && let Some(builder) = direct
                    && builder.list_item(&item)
                {
                    return;
                }
                // Nested lists commonly contain just one or two large items.
                if self.items.is_empty() {
                    self.items = Vec::with_capacity(2);
                }
                self.items.push(item);
            }
        }
    }

    pub(super) fn finish(self) -> Result<(Vec<ListItem<'a>>, usize), Error> {
        if let Some(error) = self.error {
            return Err(error);
        }
        Ok((self.items, self.end))
    }
}

pub(super) fn build_ordinary_list<'a>(
    state: &ParserState<'a>,
    metadata: &BlockParsingMetadata<'a>,
    layout: OrdinaryListLayout,
    items: Vec<ListItem<'a>>,
) -> Block<'a> {
    let marker = items
        .first()
        .map_or(Cow::Borrowed(""), |item| item.marker.clone());
    let title = if layout.has_own_metadata {
        metadata.title.clone()
    } else {
        TitleSlot::default()
    };
    let metadata = if layout.has_own_metadata {
        metadata.metadata.clone()
    } else {
        BlockMetadata::default()
    };
    let location = state.create_location(layout.start + layout.offset, layout.end + layout.offset);
    if layout.ordered {
        Block::OrderedList(OrderedList {
            title,
            metadata,
            items,
            marker,
            location,
        })
    } else {
        Block::UnorderedList(UnorderedList {
            title,
            metadata,
            items,
            marker,
            location,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub(in crate::grammar) struct CalloutListScope {
    pub(super) offset: usize,
    pub(super) nested: bool,
}

impl CalloutListScope {
    pub(super) fn at(state: &ParserState<'_>, offset: usize) -> Option<Self> {
        state
            .callout_list_scope
            .filter(|scope| scope.offset == state.list_scope_offset(offset))
    }
}

pub(super) type CalloutItem<'a> = (CalloutListItem<'a>, String, usize);

// A child callout list has its own continuation state and consumes the
// references collected before it. Its listings cannot supply the parent.
pub(super) struct CalloutContext<'a> {
    parent: Option<CalloutListScope>,
    item: Option<ListItemScope<'a>>,
    markers: Vec<CalloutMarker>,
}

impl<'a> CalloutContext<'a> {
    pub(super) fn enter(state: &mut ParserState<'a>, offset: usize, start: usize) -> Self {
        let scope = CalloutListScope {
            offset: state.list_scope_offset(offset),
            nested: CalloutListScope::at(state, offset).is_some(),
        };
        Self {
            parent: state.callout_list_scope.replace(scope),
            item: ListItemScope::enter(state, offset, start, ListMarker::Callout),
            markers: mem::take(&mut state.pending_callouts),
        }
    }

    pub(super) fn leave(self, state: &mut ParserState<'a>) -> Vec<CalloutMarker> {
        state.callout_list_scope = self.parent;
        state.list_item_scope = self.item;
        state.pending_callouts.clear();
        if let Some(ListBoundary::IndentedCallout(next)) = state.list_boundary {
            state.list_boundary = Some(ListBoundary::IndentedChild(next));
        }
        self.markers
    }
}

pub(super) fn build_callout_list<'a>(
    state: &ParserState<'a>,
    block_metadata: &BlockParsingMetadata<'a>,
    location: Location,
    content: Vec<CalloutItem<'a>>,
    callouts: &[CalloutMarker],
) -> Block<'a> {
    let mut auto_number = 0;
    let mut items: Vec<CalloutListItem> = Vec::with_capacity(content.len());

    for (expected_number, (mut item, marker, _end)) in (1..).zip(content) {
        let actual_number = if marker == "<.>" {
            auto_number += 1;
            auto_number.to_string()
        } else {
            marker
                .trim_start_matches('<')
                .trim_end_matches('>')
                .to_string()
        };
        if actual_number != expected_number.to_string() {
            state.add_generic_warning_at(
                format!("callout list item index: expected {expected_number}, got {actual_number}"),
                item.location.clone(),
            );
        }
        // List labels use their ordinal even when the source marker is
        // invalid or mixes explicit and automatic numbering.
        item.callout.number = expected_number;

        // Check if the EXPECTED callout exists in the verbatim block
        // (This warns when sequence is broken and the expected number is missing)
        let callout_exists = callouts.iter().any(|c| c.number == expected_number);
        if !callout_exists {
            state.add_generic_warning_at(
                format!("no callout found for <{expected_number}>"),
                item.location.clone(),
            );
        }
        items.push(item);
    }

    Block::CalloutList(CalloutList {
        title: block_metadata.title.clone(),
        metadata: block_metadata.metadata.clone(),
        items,
        location,
    })
}

pub(super) struct CalloutItemHead<'a> {
    pub(super) principal: Result<Vec<InlineNode<'a>>, Error>,
    pub(super) marker: &'a str,
    pub(super) start: usize,
    pub(super) end: usize,
}

impl<'a> CalloutItemHead<'a> {
    pub(super) fn finish(
        self,
        state: &ParserState<'a>,
        blocks: Result<Vec<Block<'a>>, Error>,
        parsed_end: usize,
        offset: usize,
    ) -> Result<CalloutItem<'a>, Error> {
        let mut principal = self.principal?.into();
        let blocks = blocks?;
        let marker_start = self.start + offset;
        let location = state.create_location(marker_start, marker_start + self.marker.len() - 1);
        let callout = if self.marker == "<.>" {
            CalloutMarker::auto(0, location)
        } else {
            CalloutMarker::explicit(0, location)
        };
        let end = if blocks.is_empty() {
            self.end
        } else {
            parsed_end.saturating_sub(1)
        };
        Ok((
            CalloutListItem {
                callout,
                blocks: finish_attachments(state, marker_start, &mut principal, blocks),
                principal,
                location: state.create_location(self.start + offset, end + offset),
            },
            self.marker.to_string(),
            end,
        ))
    }
}

pub(super) type DescriptionPrincipal<'a> = (Vec<InlineNode<'a>>, Vec<InlineNode<'a>>);

pub(super) struct DescriptionTermSource<'a> {
    pub(super) raw: &'a str,
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) delimiter_start: usize,
    pub(super) delimiter_end: usize,
    pub(super) delimiter: &'a str,
}

pub(super) struct DescriptionItemSource<'a> {
    pub(super) term: DescriptionTermSource<'a>,
    pub(super) principal_content: &'a str,
    pub(super) principal_start: usize,
}

pub(super) struct DescriptionItemHead<'a> {
    pub(super) source: DescriptionItemSource<'a>,
    pub(super) principal: Result<DescriptionPrincipal<'a>, Error>,
}

pub(super) fn warn_discarded_attachment(state: &ParserState<'_>, error: &Error) {
    state.add_warning(Warning::new(
        WarningKind::ContentRecovery {
            message: format!(
                "discarded attached content: {}",
                crate::error_message(&error)
            )
            .into(),
        },
        error.location().cloned(),
    ));
}

impl<'a> DescriptionItemHead<'a> {
    pub(super) fn finish(
        self,
        state: &ParserState<'a>,
        attached: Vec<Result<Vec<Block<'a>>, Error>>,
        offset: usize,
    ) -> Result<DescriptionListItem<'a>, Error> {
        let principal = self.principal?;
        let mut blocks = Vec::with_capacity(attached.len());
        for content in attached {
            match content {
                Ok(content) => blocks.extend(content),
                Err(error) => warn_discarded_attachment(state, &error),
            }
        }
        Ok(self.source.build(state, principal, blocks, offset))
    }
}

impl<'a> DescriptionItemSource<'a> {
    pub(super) fn build(
        self,
        state: &ParserState<'a>,
        principal: DescriptionPrincipal<'a>,
        description: Vec<Block<'a>>,
        offset: usize,
    ) -> DescriptionListItem<'a> {
        let Self {
            term:
                DescriptionTermSource {
                    start: term_start,
                    delimiter_start: delim_start,
                    delimiter_end: delim_end,
                    delimiter,
                    ..
                },
            principal_content,
            principal_start,
        } = self;
        let (term, principal_text) = principal;
        let principal_end = principal_start + principal_content.trim_end().len();
        let actual_end = description.last().map_or_else(
            || {
                state
                    .create_block_location(term_start, principal_end.max(delim_end), offset)
                    .absolute_end
                    - offset
            },
            |block| block.location().absolute_end - offset,
        );

        let delimiter_location = state.create_block_location(delim_start, delim_end, offset);
        let term = DescriptionListTerm {
            anchors: Vec::new(),
            content: term.into(),
            delimiter: delimiter.into(),
            delimiter_location: Some(delimiter_location),
            location: state.create_block_location(term_start, delim_end, offset),
        };
        let principal = (!principal_content.trim().is_empty()).then_some(principal_text);
        let blocks = order_block_prefix_events(description);
        let definition = if principal.is_some() || !blocks.is_empty() {
            let location = if principal.is_some() {
                let start = principal_start + principal_content.len()
                    - principal_content.trim_start().len();
                state.create_location(start + offset, actual_end + offset)
            } else {
                let mut location = blocks
                    .first()
                    .map_or_else(Location::default, |block| block.location().clone());
                if let Some(last) = blocks.last() {
                    location.absolute_end = last.location().absolute_end;
                    location.end = last.location().end.clone();
                }
                location
            };
            Some(DescriptionListDefinition {
                principal: principal.map(Into::into),
                blocks,
                location,
            })
        } else {
            None
        };
        let mut location = state.create_location(term_start + offset, actual_end + offset);
        if definition.is_none() {
            location.absolute_end = term.location.absolute_end;
            location.end = term.location.end.clone();
        }
        DescriptionListItem {
            terms: vec![term],
            definition,
            location,
        }
    }
}

pub(super) fn build_description_list<'a>(
    metadata: &BlockParsingMetadata<'a>,
    location: Location,
    items: Vec<DescriptionListItem<'a>>,
) -> Block<'a> {
    Block::DescriptionList(DescriptionList {
        title: metadata.title.clone(),
        metadata: metadata.metadata.clone(),
        items: build_description_list_topology(items),
        location,
    })
}

/// An accepted principal, before its nested and attached blocks are built.
pub(super) struct ListItemHead<'a> {
    pub(super) principal: Result<Vec<InlineNode<'a>>, Error>,
    pub(super) marker: &'a str,
    pub(super) checked: Option<ListItemCheckedStatus>,
    pub(super) start: usize,
    pub(super) end: usize,
}

impl<'a> ListItemHead<'a> {
    pub(super) fn finish_attached(
        self,
        state: &ParserState<'a>,
        nested: Option<Result<Block<'a>, Error>>,
        continuations: Vec<Result<Block<'a>, Error>>,
        parsed_end: usize,
        offset: usize,
    ) -> Result<(ListItem<'a>, usize), Error> {
        let mut blocks = Vec::with_capacity(usize::from(nested.is_some()) + continuations.len());
        blocks.extend(nested.into_iter().chain(continuations).flatten());
        self.finish(state, blocks, parsed_end, offset)
    }

    pub(super) fn finish(
        self,
        state: &ParserState<'a>,
        blocks: Vec<Block<'a>>,
        parsed_end: usize,
        offset: usize,
    ) -> Result<(ListItem<'a>, usize), Error> {
        let level =
            ListLevel::try_from(ListItem::parse_depth_from_marker(self.marker).unwrap_or(1))
                .map_err(crate::error::Detail::TryFromIntError)?;
        let mut principal = self.principal?.into();
        let end = if blocks.is_empty() {
            self.end
        } else {
            parsed_end.saturating_sub(1)
        };
        Ok((
            ListItem {
                blocks: finish_attachments(state, self.start + offset, &mut principal, blocks),
                principal,
                level,
                marker: self.marker.into(),
                checked: self.checked,
                location: state.create_location(self.start + offset, end + offset),
            },
            end,
        ))
    }
}

pub(super) fn finish_item_blocks<'a>(
    state: &ParserState<'a>,
    location: &mut Location,
    end: usize,
    principal: &mut Content<'a>,
    blocks: Vec<Block<'a>>,
) -> Vec<Block<'a>> {
    if blocks.is_empty() {
        return blocks;
    }
    *location = state.create_location(location.absolute_start, end);
    finish_attachments(state, location.absolute_start, principal, blocks)
}

// Comments stay in the tree for tooling. When adjacent metadata starts a
// comment, the first visible paragraph can still fold into the principal.
fn finish_attachments<'a>(
    state: &ParserState<'a>,
    start: usize,
    principal: &mut Content<'a>,
    blocks: Vec<Block<'a>>,
) -> Vec<Block<'a>> {
    let mut blocks = order_block_prefix_events(blocks);
    let comments = blocks
        .iter()
        .take_while(|block| matches!(block, Block::Comment(_) | Block::DelimitedComment(_)))
        .count();
    if comments != 0
        && let Some(Block::Paragraph(paragraph)) = blocks.get(comments)
        && !paragraph_style(
            state.options.compatibility_mode,
            paragraph.metadata.style.as_deref(),
        )
        && let Some(first) = blocks.first()
        && state.source_byte(first.location().absolute_start) == Some(b'[')
        && let Some(prefix) = state.source_slice(start..first.location().absolute_start)
        && prefix.lines().skip(1).all(is_line_comment)
        && let Some(newline) = prefix.find('\n')
        && let Block::Paragraph(visible) = blocks.remove(comments)
    {
        let newline = start + newline;
        if !principal.is_empty() {
            principal.push(InlineNode::Plain(Plain::new(
                "\n",
                state.create_location(newline, newline),
            )));
        }
        principal
            .inlines_mut()
            .extend(visible.content.into_inlines());
    }
    blocks
}

// Only styles that change the paragraph context prevent the first adjacent
// paragraph from folding into the item. Looking ahead must not register IDs.
pub(super) fn list_paragraph_style(state: &ParserState<'_>, lines: &str) -> Option<String> {
    let mode = state.options.compatibility_mode;
    lines.lines().rev().find_map(|line| {
        let attr = line.strip_prefix('[')?.strip_suffix(']')?;
        block_attribute_style(attr, &state.document_attributes, mode)
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::grammar) enum ListBoundary {
    FirstLine(usize),
    Folded(usize),
    PendingAttachment(usize),
    Attached(usize),
    Verbatim(usize),
    Indented(usize),
    IndentedChild(usize),
    IndentedCallout(usize),
    Returned(usize),
    AfterBlank(usize),
}

impl ListBoundary {
    pub(super) fn indented_at(self, start: usize) -> bool {
        matches!(self, Self::Indented(next) | Self::IndentedChild(next) | Self::IndentedCallout(next) if next == start)
    }

    pub(super) fn returned(state: &ParserState<'_>, content: &str, next: usize) -> Option<Self> {
        if content.len() == 1 {
            return None;
        }
        let repeated = state
            .list_item_scope
            .is_some_and(|scope| scope.continuation == Continuation::Repeated);
        Some(
            if !repeated
                && content
                    .strip_prefix("+\n")
                    .is_some_and(|line| line.starts_with([' ', '\t']))
            {
                Self::Indented(next)
            } else {
                Self::Returned(next)
            },
        )
    }

    pub(super) fn after_attachment(
        block: &BlockStepKind<'_>,
        indented: bool,
        verbatim_style: bool,
        next: usize,
    ) -> Option<Self> {
        match block {
            BlockStepKind::List(_) => None,
            BlockStepKind::Block(child) if is_list(child) => None,
            // A standalone plus already accounts for the literal marker
            // in a run of continuations, just like a plus in the principal.
            BlockStepKind::Block(Block::Paragraph(p)) if p.source_text == Some("+") => {
                Some(Self::Folded(next))
            }
            BlockStepKind::Block(Block::Paragraph(_)) if verbatim_style => {
                Some(Self::Verbatim(next))
            }
            _ if indented => Some(Self::Indented(next)),
            BlockStepKind::Block(_)
            | BlockStepKind::Quote(_)
            | BlockStepKind::Delimited(_)
            | BlockStepKind::Table(_) => Some(Self::Attached(next)),
            BlockStepKind::End(_) => None,
        }
    }

    pub(super) fn folded(
        text: &str,
        gap: &Range<usize>,
        title_end: Option<usize>,
        next: usize,
    ) -> Self {
        let prefix = &text[gap.clone()];
        let active = prefix.lines().any(|line| line == "+") && !comment_after_plus(prefix);
        if active && title_end.is_some_and(|end| end >= text.len()) {
            return Self::PendingAttachment(next);
        }
        let body = if active {
            title_end.unwrap_or(gap.end)
        } else {
            gap.end
        };
        let indented =
            text[body..].starts_with([' ', '\t']) && (prefix.ends_with("\n\n") || active);
        if indented {
            Self::Indented(next)
        } else if text[gap.end..].starts_with("+\n") {
            Self::Attached(next)
        } else {
            Self::Folded(next)
        }
    }

    // Only the first line after an active plus or a blank starts an
    // indented run. Metadata inside the run does not end it.
    pub(super) fn indented(
        previous: Option<Self>,
        start: usize,
        prefix: &str,
        body: &str,
        after_comment: bool,
    ) -> bool {
        if !prefix.lines().any(|line| line == "+" || line.is_empty()) {
            match previous {
                Some(Self::FirstLine(next) | Self::Folded(next) | Self::Attached(next))
                    if next == start =>
                {
                    return false;
                }
                Some(boundary) if boundary.indented_at(start) => return true,
                _ => {}
            }
        }
        body.starts_with([' ', '\t'])
            && (prefix.ends_with("\n\n") || !after_comment && !comment_after_plus(prefix))
    }
}

fn comment_after_plus(prefix: &str) -> bool {
    prefix
        .lines()
        .rev()
        .take_while(|line| *line != "+")
        .any(is_line_comment)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum AttachmentStart {
    Adjacent,
    Marker,
    AllowChild,
    Returned,
    AfterComment,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Continuation {
    #[default]
    Direct,
    AfterChild,
    AfterCallout,
    Embedded,
    Repeated,
}

impl Continuation {
    pub(super) fn retains_plus(self) -> bool {
        !matches!(self, Self::Direct | Self::AfterCallout)
    }

    // Consecutive pluses leave one literal plus at the start of the
    // paragraph. Later metadata cannot attach a fence to the same item.
    pub(super) fn record_plus(state: &mut ParserState<'_>, offset: usize, text: &str) {
        if (text == "+" || text.starts_with("+\n"))
            && let Some(scope) = &mut state.list_item_scope
            && scope.offset == offset
        {
            scope.continuation = Self::Repeated;
        }
    }
}

// A marker can stay in an attached paragraph or quote and still return
// the following metadata to the outer item. Explicitly quoted lines do not.
pub(super) fn record_embedded_list<'a>(
    state: &mut ParserState<'a>,
    offset: usize,
    parent: Option<ListMarker<'_>>,
    lines: impl IntoIterator<Item = &'a str>,
) {
    if matches!(
        parent,
        Some(ListMarker::Ordered(_) | ListMarker::Unordered(_) | ListMarker::Callout)
    ) && lines
        .into_iter()
        .any(|line| document_parser::embedded_list_marker(line, state, offset).is_ok())
        && let Some(scope) = &mut state.list_item_scope
    {
        scope.continuation = Continuation::Embedded;
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(in crate::grammar) struct ListItemScope<'a> {
    pub(crate) offset: usize,
    pub(crate) unordered: Option<&'a str>,
    pub(crate) ordered: Option<&'a str>,
    /// The markers of every ordinary list open at this offset.
    pub(crate) open: OpenListMarkers,
    pub(super) continuation: Continuation,
    pub(super) callout: bool,
    // A streamed input window can end inside the first attached block.
    pub(super) earlier_continuation: Option<usize>,
    // A child can attach prose to its own items, but a repeated plus in
    // an ancestor still keeps separate blocks outside the whole list.
    pub(super) frozen_ancestor: bool,
    // An indented continuation can start a list with its parent's marker.
    // After a blank line that marker belongs to the enclosing list again.
    pub(super) repeated_marker: bool,
    pub(super) indented: Option<OpenListMarkers>,
}

impl<'a> ListItemScope<'a> {
    // Each enclosing list claims the last detached continuation left in
    // its item. Stop looking as soon as every ancestor has one.
    pub(super) fn has_later_continuations(
        lines: impl Iterator<Item = &'a str>,
        levels: usize,
        state: &mut ParserState<'a>,
        offset: usize,
    ) -> bool {
        let mut lines = lines.peekable();
        for _ in 0..levels {
            let mut pending = true;
            // The second adjacent plus supplies literal paragraph text.
            while lines.next_if_eq(&"+").is_some() {
                pending = false;
            }
            while let Some(line) = lines.next().filter(|line| !line.is_empty()) {
                match document_parser::continuation_probe(line, state, offset) {
                    Ok(SourceLine::Continuation) => pending = true,
                    Ok(SourceLine::Metadata) => {}
                    Ok(SourceLine::Delimited { delimiter, .. }) if pending => {
                        if !lines.any(|body| body == delimiter) {
                            return false;
                        }
                        pending = false;
                    }
                    Err(_) | Ok(SourceLine::Delimited { .. }) => return false,
                    Ok(_) => pending = false,
                }
            }
            if pending || lines.find(|line| !line.is_empty()) != Some("+") {
                return false;
            }
        }
        true
    }

    pub(super) fn ancestor_count(self, state: &ParserState<'_>, offset: usize) -> usize {
        let definitions = state
            .description_list_scope
            .filter(|scope| scope.offset == state.list_scope_offset(offset))
            .map_or(0, |scope| {
                scope
                    .markers
                    .iter()
                    .take_while(|marker| !marker.is_empty())
                    .count()
            });
        let lists = self
            .open
            .count(CalloutListScope::at(state, offset).is_some());
        (lists + definitions).saturating_sub(1)
    }

    pub(super) fn enter(
        state: &mut ParserState<'a>,
        offset: usize,
        start: usize,
        marker: ListMarker<'a>,
    ) -> Option<Self> {
        let scope_offset = state.list_scope_offset(offset);
        let mut parent = state.list_item_scope;
        if let Some(outer) = &mut parent
            && outer.offset == scope_offset
            && outer.continuation != Continuation::Repeated
        {
            // A callout releases the continuation to its parent without
            // leaving a literal plus on the next attachment.
            outer.continuation = if matches!(marker, ListMarker::Callout)
                && outer.continuation != Continuation::Embedded
            {
                Continuation::AfterCallout
            } else {
                Continuation::AfterChild
            };
        }
        let mut scope = parent
            .filter(|scope| scope.offset == scope_offset)
            .unwrap_or(Self {
                offset: scope_offset,
                ..Self::default()
            });
        scope.frozen_ancestor |= scope.continuation == Continuation::Repeated;
        scope.callout = matches!(marker, ListMarker::Callout);
        match state.list_boundary {
            Some(ListBoundary::Indented(next) | ListBoundary::IndentedCallout(next))
                if next == start + offset =>
            {
                scope.indented = Some(OpenListMarkers::default());
            }
            Some(ListBoundary::IndentedChild(next)) if next == start + offset => {}
            _ => scope.indented = None,
        }
        match marker {
            ListMarker::Unordered(value) => scope.unordered = Some(value),
            ListMarker::Ordered(value) => scope.ordered = Some(value),
            ListMarker::Description(_) | ListMarker::Callout => {}
        }
        scope.repeated_marker = scope.open.contains(marker);
        scope.open.insert(marker);
        if let Some(local) = &mut scope.indented {
            local.insert(marker);
        }
        state.list_item_scope = Some(scope);
        parent
    }

    pub(super) fn start_item(state: &mut ParserState<'_>, start: usize) {
        let Some(mut scope) = state.list_item_scope else {
            return;
        };
        scope.continuation = Continuation::Direct;
        // A blank line or a new continuation ends the run even when the
        // next item is a sibling of the last child.
        if scope.indented.is_some() {
            let adjacent = match state.list_boundary {
                Some(
                    ListBoundary::Indented(next)
                    | ListBoundary::IndentedChild(next)
                    | ListBoundary::IndentedCallout(next),
                ) => {
                    next == start
                        || next < start
                            && state.source_slice(next..start).is_some_and(|gap| {
                                gap.lines().all(|line| !line.is_empty() && line != "+")
                            })
                }
                _ => false,
            };
            if !adjacent {
                scope.indented = None;
            }
        }
        state.list_item_scope = Some(scope);
    }
}

/// A set of ordinary list markers. As in Asciidoctor, a list item continues
/// the open list whose marker it matches, and any other marker starts a
/// nested list.
#[derive(Clone, Copy, Debug, Default)]
pub(in crate::grammar) struct OpenListMarkers {
    /// Bit `n` is set for an open `*` marker of length `n`.
    asterisks: u64,
    hyphen: bool,
    /// Bit `n` is set for an open dotted ordered marker with `n` dots.
    dots: u64,
    numbered: bool,
}

impl OpenListMarkers {
    pub(super) fn nested(self, callout: bool) -> bool {
        self.count(callout) > 1
    }

    fn count(self, callout: bool) -> usize {
        self.asterisks.count_ones() as usize
            + self.dots.count_ones() as usize
            + usize::from(self.hyphen)
            + usize::from(self.numbered)
            + usize::from(callout)
    }

    pub(super) fn insert(&mut self, marker: ListMarker<'_>) {
        match marker {
            ListMarker::Unordered("-") => self.hyphen = true,
            ListMarker::Unordered(marker) => self.asterisks |= length_bit(marker.len()),
            ListMarker::Ordered(marker) if marker.starts_with('.') => {
                self.dots |= length_bit(marker.len());
            }
            ListMarker::Ordered(_) => self.numbered = true,
            ListMarker::Description(_) | ListMarker::Callout => {}
        }
    }

    pub(super) fn contains(self, marker: ListMarker<'_>) -> bool {
        match marker {
            ListMarker::Unordered("-") => self.hyphen,
            ListMarker::Unordered(marker) => self.asterisks & length_bit(marker.len()) != 0,
            ListMarker::Ordered(marker) if marker.starts_with('.') => {
                self.dots & length_bit(marker.len()) != 0
            }
            ListMarker::Ordered(_) => self.numbered,
            ListMarker::Description(_) | ListMarker::Callout => false,
        }
    }
}

/// The bit for a marker of `length` characters. Markers too long for the set
/// get no bit, so they never match an open list.
fn length_bit(length: usize) -> u64 {
    u32::try_from(length)
        .ok()
        .and_then(|length| 1_u64.checked_shl(length))
        .unwrap_or(0)
}

#[derive(Clone, Copy, Debug, Default)]
pub(in crate::grammar) struct DescriptionListScope<'a> {
    pub(crate) offset: usize,
    pub(super) in_indented_item: bool,
    pub(super) outermost: bool,
    pub(super) after_ordinary_child: bool,
    // Each of the four delimiter spellings can start one active level.
    markers: [&'a str; 4],
}

impl<'a> DescriptionListScope<'a> {
    pub(super) fn new(offset: usize, outermost: bool) -> Self {
        Self {
            offset,
            outermost,
            ..Self::default()
        }
    }

    pub(crate) fn select(&mut self, marker: &'a str) {
        self.after_ordinary_child = false;
        let mut remaining = self.markers.iter_mut();
        if let Some(current) = remaining.find(|old| old.is_empty() || **old == marker) {
            *current = marker;
            for child in remaining {
                *child = "";
            }
        }
    }

    pub(super) fn nested(self) -> bool {
        !self.markers[1].is_empty()
    }

    pub(super) fn root(mut self) -> Self {
        self.markers[1..].fill("");
        self
    }

    pub(crate) fn contains(self, marker: &str) -> bool {
        self.markers.contains(&marker)
    }
}

#[derive(Clone, Copy)]
pub(super) enum ListMarker<'a> {
    Unordered(&'a str),
    Ordered(&'a str),
    Description(&'a str),
    Callout,
}

impl ListMarker<'_> {
    /// Whether a description list item with this marker is a sibling or an
    /// ancestor of an item marked `next`.
    pub(super) fn is_sibling_or_ancestor(self, next: Self) -> bool {
        match (self, next) {
            (Self::Description(parent), Self::Description(candidate)) => {
                parent.starts_with(candidate)
            }
            _ => false,
        }
    }

    /// Whether two ordinary list items belong to the same list. Each `*` length,
    /// `-`, and dot count is its own marker; every numbered marker, such as
    /// `1.` or `10.`, matches every other numbered marker.
    pub(super) fn same_ordinary_list(self, other: Self) -> bool {
        let mut open = OpenListMarkers::default();
        open.insert(self);
        open.contains(other) && !matches!(self, Self::Description(_))
    }
}

/// Calculates the end position for a list item based on its principal text.
/// Returns `start` if empty, otherwise one less than `first_line_end`.
pub(super) const fn calculate_item_end(
    principal_text_is_empty: bool,
    start: usize,
    first_line_end: usize,
) -> usize {
    if principal_text_is_empty {
        start
    } else {
        first_line_end.saturating_sub(1)
    }
}

/// Find a description-list marker after at least one term character on this line.
/// A marker must be followed by a space, a newline, or end of input.
/// This scan avoids a PEG rule call at each byte.
#[inline]
pub(super) fn find_dlist_marker(bytes: &[u8], pos: usize) -> bool {
    let Some(tail) = bytes.get(pos..) else {
        return false;
    };
    for offset in memchr::memchr3_iter(b'\n', b':', b';', tail) {
        let i = pos + offset;
        let Some(&b) = bytes.get(i) else { return false };
        if b == b'\n' {
            return false;
        }
        if i > pos {
            let marker_len = if b == b':' {
                let colons = bytes
                    .iter()
                    .skip(i)
                    .take(4)
                    .take_while(|&&c| c == b':')
                    .count();
                if colons >= 2 { colons } else { 0 }
            } else if bytes.get(i + 1) == Some(&b';') {
                2
            } else {
                0
            };
            if marker_len > 0 {
                let after = bytes.get(i + marker_len).copied();
                if matches!(after, None | Some(b'\n' | b' ')) {
                    return true;
                }
            }
        }
    }
    false
}

fn item_delimiter<'input>(item: &DescriptionListItem<'input>) -> Cow<'input, str> {
    item.terms
        .first()
        .map_or(Cow::Borrowed(""), |term| term.delimiter.clone())
}

fn group_description_terms(
    mut items: Vec<DescriptionListItem<'_>>,
) -> Vec<DescriptionListItem<'_>> {
    // Until a definition appears, consecutive terms belong to one item.
    // Keep the first item in place, moving only the terms that join it.
    items.dedup_by(|next, previous| {
        if previous.definition.is_some() {
            return false;
        }
        previous.terms.append(&mut next.terms);
        previous.definition = next.definition.take();
        previous.location.absolute_end = next.location.absolute_end;
        previous.location.end.clone_from(&next.location.end);
        true
    });
    if items.capacity() - items.len() > items.len() / 2 {
        items.shrink_to_fit();
    }
    items
}

fn description_list_location(items: &[DescriptionListItem<'_>]) -> Location {
    let Some((first, rest)) = items.split_first() else {
        return Location::default();
    };
    let last = rest.last().unwrap_or(first);
    Location {
        absolute_start: first.location.absolute_start,
        absolute_end: last.location.absolute_end,
        start: first.location.start.clone(),
        end: last.location.end.clone(),
    }
}

fn nest_description_list_items<'input>(
    items: &mut VecDeque<DescriptionListItem<'input>>,
    delimiter: &Cow<'input, str>,
    ancestors: &mut Vec<Cow<'input, str>>,
) -> Vec<DescriptionListItem<'input>> {
    // A child level often consists of just one item.
    let mut nested = Vec::with_capacity(1);

    while items
        .front()
        .is_some_and(|item| item_delimiter(item) == *delimiter)
    {
        let Some(mut item) = items.pop_front() else {
            break;
        };

        if let Some(child_delimiter) = items.front().map(item_delimiter)
            && child_delimiter != *delimiter
            && !ancestors.contains(&child_delimiter)
        {
            // A new delimiter starts one child level; only an ancestor delimiter unwinds it.
            ancestors.push(delimiter.clone());
            let children = nest_description_list_items(items, &child_delimiter, ancestors);
            ancestors.pop();
            let location = description_list_location(&children);
            item.location.absolute_end = location.absolute_end;
            item.location.end = location.end.clone();
            let definition = item.definition.get_or_insert_with(|| {
                DescriptionListDefinition::new(Vec::new(), location.clone())
            });
            definition.location.absolute_end = location.absolute_end;
            definition.location.end = location.end.clone();
            if definition.blocks.is_empty() {
                definition.blocks.reserve_exact(1);
            }
            definition
                .blocks
                .push(Block::DescriptionList(DescriptionList {
                    title: TitleSlot::default(),
                    metadata: BlockMetadata::default(),
                    items: children,
                    location,
                }));
        }

        nested.push(item);
    }

    group_description_terms(nested)
}

pub(super) fn build_description_list_topology(
    items: Vec<DescriptionListItem<'_>>,
) -> Vec<DescriptionListItem<'_>> {
    if items.first().is_none_or(|first| {
        items
            .iter()
            .all(|item| item_delimiter(item) == item_delimiter(first))
    }) {
        return group_description_terms(items);
    }

    let mut items = VecDeque::from(items);
    let delimiter = items.front().map_or(Cow::Borrowed(""), item_delimiter);
    nest_description_list_items(&mut items, &delimiter, &mut Vec::new())
}
