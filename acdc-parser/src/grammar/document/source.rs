//! Cooperate with the reader between committed construction steps.

use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    ops::Range,
    rc::Rc,
};

use crate::{
    Block, CompatibilityMode, Document, DocumentAttributeAssignment, DocumentAttributes, Error,
    document_attribute::{AttributeDeclaration, RawAttributeValue},
    grammar::{
        LineMap, ParserState, setext,
        source::{SourceIndex, SourceView},
    },
    preprocessor::{PreprocessorResult, SourceReader},
};

use super::{
    construction::ConstructionMode,
    coordinator::{BlockCursor, Execution, document_with_execution},
    delimited::DelimitedKind,
    document_parser,
    input::{BlockInput, ReadRequest},
    lists::{ListItemScope, ListKind, ListMarker, ListPhase, OrdinaryListKind},
    paragraph::ParagraphEnd,
};

pub(crate) type Assignments<'a> = Vec<(Cow<'a, str>, DocumentAttributeAssignment<'a>)>;
#[derive(Default)]
struct SourceUpdates<'a> {
    assignments: RefCell<Assignments<'static>>,
    nested_parent: RefCell<Option<Rc<DocumentAttributes<'a>>>>,
}

type PendingAssignments<'a> = Rc<SourceUpdates<'a>>;

/// Document-local execution after recognition has committed a block.
pub(crate) trait SourceHandler {
    fn accepted<'a>(
        &mut self,
        _block: &Block<'a>,
        _attributes: &DocumentAttributes<'a>,
    ) -> Result<Assignments<'a>, String> {
        Ok(Vec::new())
    }

    fn construct<'a>(
        &mut self,
        block: &mut Block<'a>,
        state: &mut ParserState<'a>,
        _remaining: &Cell<usize>,
    ) -> Result<(bool, Assignments<'a>), Error> {
        self.accepted(block, &state.document_attributes)
            .map(|assignments| (true, assignments))
            .map_err(|message| {
                Error::extension(
                    state.create_error_source_location(block.location().clone()),
                    message,
                )
            })
    }
}

impl SourceHandler for () {}

#[derive(Clone, Copy)]
pub(super) enum SourceLine<'a> {
    Blank,
    Attribute,
    Metadata,
    Comment,
    Heading,
    Delimited {
        delimiter: &'a str,
        kind: Option<DelimitedKind>,
        table: bool,
        comment: bool,
    },
    List {
        kind: ListKind<'a>,
        marker: &'a str,
        empty: bool,
    },
    Macro,
    Markdown,
    Quoted,
    Continuation,
    Text,
}

pub(super) fn ordinary_kind(ordered: bool) -> ListKind<'static> {
    let kind = OrdinaryListKind {
        parent_other: None,
        parent_same: None,
        allow_continuation: true,
        has_own_metadata: true,
    };
    if ordered {
        ListKind::Ordered(kind)
    } else {
        ListKind::Unordered(kind)
    }
}

struct SourceStart<'a> {
    offset: usize,
    line: &'a str,
    form: SourceLine<'a>,
    verbatim: bool,
    compound: bool,
}

pub(super) enum DelimitedLine<'a> {
    Body(&'a str),
    End {
        offset: usize,
        close: Option<&'a str>,
    },
}

struct CellRead<'a> {
    enclosing_compound: Option<&'a str>,
    saved_attributes: Option<Box<DocumentAttributes<'static>>>,
    separator: char,
    delimiter: &'a str,
    start: usize,
    /// Where reading resumes after the cell: the start of its boundary.
    end: Option<usize>,
    /// Where the cell's own content stops. Ordinary cells trim their text, so
    /// trailing whitespace before the boundary stays outside the cell.
    content_end: Option<usize>,
}

pub(super) struct SourceInput<'a> {
    reader: Option<SourceReader<'a>>,
    pub(super) index: Rc<SourceIndex<'a>>,
    pub(super) result: Option<PreprocessorResult<'a>>,
    updates: PendingAssignments<'a>,
    failed: bool,
    stream_open: bool,
    /// The reader finishes the outer body before any of its document
    /// entries can affect a directive. Macros still commit individually.
    before_body: Option<Rc<DocumentAttributes<'a>>>,
    boundaries: Vec<&'a str>,
    cells: Vec<CellRead<'a>>,
    stream_table: bool,
}

impl<'a> SourceInput<'a> {
    fn new(
        reader: SourceReader<'a>,
        updates: PendingAssignments<'a>,
        index: Rc<SourceIndex<'a>>,
    ) -> Self {
        Self {
            reader: Some(reader),
            index,
            result: None,
            updates,
            failed: false,
            stream_open: false,
            boundaries: Vec::new(),
            before_body: None,
            cells: Vec::new(),
            stream_table: false,
        }
    }

    fn available_end(&self) -> usize {
        self.cells
            .last()
            .and_then(|cell| cell.end)
            .map_or(self.index.len(), |end| end.min(self.index.len()))
    }

    pub(super) fn line(
        &mut self,
        offset: usize,
        state: &mut ParserState<'a>,
    ) -> Result<Option<&'a str>, Error> {
        if self
            .cells
            .last()
            .and_then(|cell| cell.end)
            .is_some_and(|end| offset >= end)
        {
            return Ok(None);
        }
        let result = self.read_line(offset, state);
        self.failed |= result.is_err();
        let Some(line) = result? else {
            return Ok(None);
        };
        if let Some(cell) = self.cells.last_mut() {
            let boundary =
                if closes_enclosing_compound(line, offset, cell.enclosing_compound, state)
                    || document_parser::source_block_close(line, state, cell.delimiter, true)
                        .is_ok()
                {
                    Some(0)
                } else {
                    crate::blocks::table::next_cell_boundary(
                        line,
                        cell.separator,
                        offset != cell.start,
                    )
                    .map(|(end, _, _)| end)
                };
            if let Some(end) = boundary {
                cell.end = Some(offset + end);
                cell.content_end = Some(self.index.trim_end(cell.start..offset + end));
                return Ok((end > 0).then(|| &line[..end]));
            }
        }
        Ok(Some(line))
    }

    fn read_line(
        &mut self,
        offset: usize,
        state: &mut ParserState<'a>,
    ) -> Result<Option<&'a str>, Error> {
        loop {
            if offset < self.index.len() {
                let tail = state
                    .source_tail(offset)
                    .filter(|tail| !tail.is_empty())
                    .or_else(|| self.index.tail(offset))
                    .ok_or_else(|| source_error(state, offset, "missing emitted source line"))?;
                let end = tail.find('\n').map_or(tail.len(), |end| end + 1);
                return Ok(tail.get(..end));
            }
            let Some(reader) = self.reader.as_mut() else {
                return Ok(None);
            };
            if self.boundaries.is_empty()
                && self.cells.is_empty()
                && let Some(before) = self.before_body.take()
                && !Rc::ptr_eq(&before, &state.document_attributes)
            {
                // Preserve reader-only attributes from earlier lookahead.
                let mut pending = self.updates.assignments.borrow_mut();
                for (name, assignment) in state.document_attributes.assignments() {
                    if before.assignment(name) != Some(assignment) {
                        pending.push((name.to_owned().into(), assignment.clone().into_static()));
                    }
                }
            }
            for (name, assignment) in self.updates.assignments.borrow_mut().drain(..) {
                let value = match assignment {
                    DocumentAttributeAssignment::Set(value) => RawAttributeValue::Resolved(value),
                    DocumentAttributeAssignment::Unset => RawAttributeValue::Unset,
                };
                reader
                    .options_mut()
                    .document_attributes
                    .assign_document_value(name, value, false, false, None)?;
            }
            if let Some(chunk) = reader.next()? {
                if chunk.start != self.index.len() {
                    return Err(source_error(
                        state,
                        offset,
                        "reader emitted noncontiguous source",
                    ));
                }
                self.index.append(chunk.text);
                state.source_ranges.extend(chunk.source_ranges);
                state.leveloffset_ranges.extend(chunk.leveloffset_ranges);
                state.leveloffset_scopes.extend(chunk.leveloffset_scopes);
            } else {
                let reader = self
                    .reader
                    .take()
                    .ok_or_else(|| source_error(state, offset, "missing source reader at EOF"))?;
                let result = reader.finish()?;
                self.index.seal(result.text.len());
                self.result = Some(result);
            }
        }
    }

    fn kind(line: &'a str, state: &mut ParserState<'a>) -> SourceLine<'a> {
        // Classification is read-only and shares the document grammar's raw
        // recognizers. Only the accepted construction pass builds inline nodes.
        if line == "\n" {
            return SourceLine::Blank;
        }
        // Alphabetic lines can introduce a macro or a description item. All
        // other block openers start with punctuation, digits, or whitespace.
        // These reject filters avoid starting PEG for ordinary prose lines.
        if is_prose_line(line) {
            return SourceLine::Text;
        }
        document_parser::source_line(line, state).unwrap_or(SourceLine::Text)
    }

    fn scan(
        &mut self,
        start: usize,
        request: ReadRequest<'a>,
        state: &mut ParserState<'a>,
    ) -> Result<usize, Error> {
        self.stream_open = false;
        self.stream_table = false;
        let Some(unit) = self.block_start(start, request, state)? else {
            return Ok(self.available_end());
        };
        let mut offset = unit.offset + unit.line.len();
        if self.closes_body(unit.line, state) {
            return Ok(offset);
        }
        let capture = unit.compound
            && state.options.compatibility_mode == CompatibilityMode::Asciidoctor
            && self.boundaries.is_empty()
            && self.cells.is_empty();
        if let SourceLine::Delimited {
            delimiter, table, ..
        } = unit.form
        {
            // List lookahead can already have read the close in a later chunk.
            // Reopening the table would filter comments after that close.
            let buffered = self
                .index
                .chunks_in(offset..self.available_end())
                .flat_map(|text| text.split_inclusive('\n'))
                .any(|line| {
                    document_parser::source_block_close(line, state, delimiter, table).is_ok()
                });
            if table
                && !buffered
                && let Some(reader) = self.reader.as_mut()
            {
                reader.begin_table(delimiter);
            }
            self.stream_table = !buffered
                && state.options.extensions.is_some()
                && table
                && delimiter.starts_with(['|', '!']);
            self.stream_open = !buffered
                && unit.compound
                && self
                    .reader
                    .as_ref()
                    .is_some_and(|reader| reader.stream_compounds);
            let end = if self.stream_table || self.stream_open {
                offset
            } else {
                self.delimited_end(offset, delimiter, table, state)?
            };
            if capture {
                self.before_body = Some(Rc::clone(&state.document_attributes));
            }
            return Ok(end);
        }
        if !unit.verbatim {
            match unit.form {
                SourceLine::Continuation
                    if matches!(
                        request,
                        ReadRequest::ListNext(_, _, ListPhase::AfterPrincipal)
                    ) =>
                {
                    return Ok(offset);
                }
                SourceLine::Attribute => return self.attribute_end(unit.offset, unit.line, state),
                SourceLine::Comment | SourceLine::Heading | SourceLine::Macro => return Ok(offset),
                SourceLine::List {
                    kind,
                    marker,
                    empty,
                } => {
                    let kind = match request {
                        ReadRequest::ListHead(kind) => kind,
                        ReadRequest::Block | ReadRequest::ListNext(..) | ReadRequest::ListEnd => {
                            kind
                        }
                    };
                    return self.principal_end(start..offset, (kind, marker, empty), state);
                }
                SourceLine::Quoted => {
                    // Resume after the quote so the grammar can check the
                    // last line of the paragraph for an attribution.
                    offset = self.quoted_end(start, &unit, state)?.unwrap_or(offset);
                }
                SourceLine::Markdown
                | SourceLine::Blank
                | SourceLine::Metadata
                | SourceLine::Continuation
                | SourceLine::Text
                | SourceLine::Delimited { .. } => {}
            }
        }
        self.paragraph_end(
            unit.offset..offset,
            unit.line,
            unit.verbatim,
            request,
            state,
        )
    }

    fn block_start(
        &mut self,
        start: usize,
        request: ReadRequest<'a>,
        state: &mut ParserState<'a>,
    ) -> Result<Option<SourceStart<'a>>, Error> {
        let mut offset = start;
        let mut style = None;
        let mut pending_metadata = false;
        let mut attached = false;
        let control = matches!(
            request,
            ReadRequest::ListNext(
                _,
                _,
                ListPhase::Attachments | ListPhase::AfterChild | ListPhase::Sibling
            ) | ReadRequest::ListEnd
        );
        loop {
            let Some(line) = self.line(offset, state)? else {
                return Ok(None);
            };
            let mut form = Self::kind(line, state);
            // A list continuation accepts a block, but cannot open a section.
            if attached && matches!(form, SourceLine::Heading) {
                form = SourceLine::Text;
            }
            if (pending_metadata || control)
                && let SourceLine::Delimited {
                    delimiter,
                    table,
                    comment: true,
                    kind: _,
                } = form
            {
                offset = self.delimited_end(offset + line.len(), delimiter, table, state)?;
                continue;
            }
            if matches!(form, SourceLine::Blank | SourceLine::Metadata)
                || pending_metadata && matches!(form, SourceLine::Attribute | SourceLine::Comment)
                || control
                    && matches!(
                        form,
                        SourceLine::Continuation | SourceLine::Comment | SourceLine::Attribute
                    )
            {
                pending_metadata |= matches!(form, SourceLine::Metadata);
                attached |= matches!(form, SourceLine::Continuation);
                if let Some(list) = crate::grammar::block_attribute_line(
                    line.trim_end_matches('\n'),
                    &state.document_attributes,
                    state.options.compatibility_mode,
                ) && let Some(selected) = crate::grammar::block_attribute_style(
                    list,
                    &state.document_attributes,
                    state.options.compatibility_mode,
                ) {
                    style = Some(selected);
                }
                offset = if matches!(form, SourceLine::Attribute) {
                    self.attribute_end(offset, line, state)?
                } else {
                    offset + line.len()
                };
            } else {
                let verbatim = crate::grammar::style_overrides_block_form(
                    state.options.compatibility_mode,
                    style.as_deref(),
                );
                return Ok(Some(SourceStart {
                    offset,
                    line,
                    form,
                    verbatim,
                    compound: matches!(form, SourceLine::Delimited {kind: Some(kind), ..} if kind.has_compound_body(style.as_deref())),
                }));
            }
        }
    }

    fn attribute_end(
        &mut self,
        start: usize,
        first: &'a str,
        state: &mut ParserState<'a>,
    ) -> Result<usize, Error> {
        let mut end = start + first.len();
        let mut continued = first.trim_end_matches('\n').ends_with(" \\");
        // A wrap owns the next nonblank line even when it resembles a block opener.
        while continued {
            let Some(line) = self.line(end, state)? else {
                break;
            };
            if line.trim().is_empty() {
                break;
            }
            end += line.len();
            continued = line.trim().ends_with(" \\");
        }
        Ok(end.min(self.index.len()))
    }

    pub(super) fn delimited_line(
        &mut self,
        offset: usize,
        delimiter: &str,
        table: bool,
        state: &mut ParserState<'a>,
    ) -> Result<DelimitedLine<'a>, Error> {
        let Some(line) = self.line(offset, state)? else {
            return Ok(DelimitedLine::End {
                offset: offset.min(self.available_end()),
                close: None,
            });
        };
        if (table || state.options.compatibility_mode == CompatibilityMode::Asciidoctor)
            && self.closes_body(line, state)
            && offset > 0
            && state.source_byte(offset - 1) == Some(b'\n')
        {
            // The newline before the enclosing close belongs to the compound.
            return Ok(DelimitedLine::End {
                offset: offset - 1,
                close: None,
            });
        }
        if document_parser::source_block_close(line, state, delimiter, table).is_ok() {
            return Ok(DelimitedLine::End {
                offset,
                close: Some(line),
            });
        }
        Ok(DelimitedLine::Body(line))
    }

    /// Locate the matching close without constructing children, respecting table cell boundaries.
    pub(super) fn delimited_boundary(
        &mut self,
        mut offset: usize,
        delimiter: &str,
        table: bool,
        state: &mut ParserState<'a>,
    ) -> Result<(usize, Option<&'a str>), Error> {
        loop {
            match self.delimited_line(offset, delimiter, table, state)? {
                DelimitedLine::Body(line) => offset += line.len(),
                DelimitedLine::End { offset, close } => return Ok((offset, close)),
            }
        }
    }

    fn delimited_end(
        &mut self,
        offset: usize,
        delimiter: &str,
        table: bool,
        state: &mut ParserState<'a>,
    ) -> Result<usize, Error> {
        let (end, close) = self.delimited_boundary(offset, delimiter, table, state)?;
        Ok(end + close.map_or(0, str::len))
    }

    fn metadata_end(
        &mut self,
        mut offset: usize,
        state: &mut ParserState<'a>,
    ) -> Result<usize, Error> {
        let mut continuation = false;
        while let Some(ahead) = self.line(offset, state)? {
            offset += ahead.len();
            match Self::kind(ahead, state) {
                SourceLine::Delimited {
                    delimiter,
                    table,
                    comment: true,
                    kind: _,
                } => {
                    offset = self.delimited_end(offset, delimiter, table, state)?;
                }
                SourceLine::Continuation if !continuation => {
                    continuation = true;
                    // The last plus can fold into the principal. Its target
                    // determines whether to keep it or drop the entire run.
                    while let Some(line) = self.line(offset, state)?
                        && (line.trim_end() == "+" || line == "\n")
                    {
                        offset += line.len();
                    }
                }
                SourceLine::Metadata | SourceLine::Comment | SourceLine::Blank => {}
                SourceLine::Attribute => {
                    offset = self.attribute_end(offset - ahead.len(), ahead, state)?;
                    break;
                }
                SourceLine::Heading
                | SourceLine::Delimited { .. }
                | SourceLine::List { .. }
                | SourceLine::Macro
                | SourceLine::Markdown
                | SourceLine::Quoted
                | SourceLine::Continuation
                | SourceLine::Text => break,
            }
        }
        Ok(offset.min(self.index.len()))
    }

    fn principal_end(
        &mut self,
        range: Range<usize>,
        principal: (ListKind<'a>, &'a str, bool),
        state: &mut ParserState<'a>,
    ) -> Result<usize, Error> {
        let (kind, marker, empty) = principal;
        let mut offset = range.end;
        let mut missing_principal = empty && matches!(kind, ListKind::Description);
        let mut after_comment = false;
        let mut metadata_end = 0;
        while let Some(next) = self.line(offset, state)? {
            let next_start = offset;
            let next_form = Self::kind(next, state);
            offset += next.len();
            // A comment and a continuation can introduce indented
            // definition text. Look through the marker before committing.
            if matches!(kind, ListKind::Description) && matches!(next_form, SourceLine::Comment) {
                after_comment = true;
                continue;
            }
            if after_comment && matches!(next_form, SourceLine::Continuation) {
                missing_principal = true;
                after_comment = false;
                continue;
            }
            if missing_principal && matches!(next_form, SourceLine::Blank) {
                continue;
            }
            after_comment = false;
            missing_principal = false;
            let mut probe = next;
            if matches!(next_form, SourceLine::Metadata) {
                if metadata_end <= offset {
                    metadata_end = self.metadata_end(offset, state)?;
                }
                let view = self
                    .index
                    .window(range.start..metadata_end, state.arena)
                    .ok_or_else(|| {
                        source_error(state, next_start, "missing list principal lookahead")
                    })?;
                probe = view.get(next_start..metadata_end).ok_or_else(|| {
                    source_error(state, next_start, "missing list metadata lookahead")
                })?;
            }
            let Ok(consumed) =
                document_parser::source_principal_line(probe, state, next_start, kind, marker)
            else {
                offset = offset.max(metadata_end);
                break;
            };
            offset = next_start + consumed;
        }
        Ok(offset.min(self.index.len()))
    }

    fn quoted_end(
        &mut self,
        start: usize,
        unit: &SourceStart<'a>,
        state: &mut ParserState<'a>,
    ) -> Result<Option<usize>, Error> {
        let mut offset = unit.offset + unit.line.len();
        let mut closed = unit.line.get(1..).is_some_and(|line| line.contains('"'));
        while !closed {
            let Some(next) = self.line(offset, state)? else {
                break;
            };
            offset += next.len();
            closed = next.contains('"');
        }
        while closed && let Some(next) = self.line(offset, state)? {
            offset += next.len();
            if matches!(Self::kind(next, state), SourceLine::Comment) {
                continue;
            }
            if let Some(view) = self.index.window(start..offset, state.arena)
                && let Some(source) = view.get(unit.offset..offset)
                && document_parser::source_quoted_paragraph(source, state).is_ok()
            {
                return Ok(Some(offset));
            }
            break;
        }
        // An invalid shorthand quote remains available as an ordinary paragraph.
        Ok(None)
    }

    fn paragraph_end(
        &mut self,
        range: Range<usize>,
        line: &'a str,
        verbatim: bool,
        request: ReadRequest<'a>,
        state: &mut ParserState<'a>,
    ) -> Result<usize, Error> {
        let parent = match request {
            ReadRequest::ListNext(ListKind::Unordered(_), marker, _) => {
                Some(ListMarker::Unordered(marker))
            }
            ReadRequest::ListNext(ListKind::Ordered(_), marker, _) => {
                Some(ListMarker::Ordered(marker))
            }
            ReadRequest::ListNext(ListKind::Description, marker, _) => {
                Some(ListMarker::Description(marker))
            }
            ReadRequest::ListNext(ListKind::Callout, ..) => Some(ListMarker::Callout),
            ReadRequest::Block | ReadRequest::ListHead(_) | ReadRequest::ListEnd => None,
        };
        let mut offset = range.end;
        let boundary = ParagraphEnd::for_attachment(
            state.options.compatibility_mode,
            false,
            parent,
            None,
            line.starts_with([' ', '\t']),
        );
        let mut first = true;
        while let Some(next) = self.line(offset, state)? {
            let next_start = offset;
            offset += next.len();
            if next == "\n" {
                break;
            }
            if first
                && !verbatim
                && !matches!(
                    request,
                    ReadRequest::ListNext(_, _, ListPhase::Attachments | ListPhase::AfterChild)
                )
                && setext::is_title(line.trim_end_matches('\n'))
                && document_parser::source_setext_underline(
                    next,
                    state,
                    setext::source_title_width(line, state.raw_cell_separator),
                    range.start,
                )
                .is_ok()
            {
                break;
            }
            first = false;
            let boundary = if verbatim {
                matches!(
                    Self::kind(next, state),
                    SourceLine::Blank | SourceLine::Continuation
                )
            } else {
                let probe = self.body_line_probe(next_start, next, state)?;
                document_parser::source_paragraph_boundary(probe, state, next_start, boundary)
                    .is_ok()
            };
            if boundary {
                break;
            }
        }
        Ok(offset.min(self.index.len()))
    }

    /// The text of `line` as an ordinary body sees it. A compound body or table
    /// cell ends before its last line break, so a line that needs a following
    /// line break, such as an attribute line, stays text there.
    fn body_line_probe(
        &mut self,
        offset: usize,
        line: &'a str,
        state: &mut ParserState<'a>,
    ) -> Result<&'a str, Error> {
        if !line.ends_with('\n') {
            return Ok(line);
        }
        let end = offset + line.len();
        let content_end = match self.line(end, state)? {
            Some(next) if closes_enclosing_compound(next, end, self.boundary(), state) => end - 1,
            Some(_) => end,
            None => self
                .cells
                .last()
                .and_then(|cell| cell.content_end)
                .filter(|content_end| (offset..end).contains(content_end))
                .unwrap_or(end),
        };
        Ok(line.get(..content_end - offset).unwrap_or(line))
    }

    /// Buffer the document header and everything its grammar looks ahead at.
    pub(super) fn prepare_header(&mut self, state: &mut ParserState<'a>) -> Result<&'a str, Error> {
        let end = self.document_header_end(state)?;
        self.header_window(0, end, state)
    }

    /// Find where the document header grammar stops looking.
    ///
    /// Before the title, Asciidoctor mode reads past empty lines between
    /// attribute entries, comments and block metadata, and an untitled
    /// document reads the entries among its first block's metadata. Draft mode
    /// ends the header at the first empty line once it has started. After the
    /// title, the first empty line ends the header, and a titled document also
    /// buffers the section after it, where a manpage finds its NAME section.
    fn document_header_end(&mut self, state: &mut ParserState<'a>) -> Result<usize, Error> {
        let asciidoctor = state.options.compatibility_mode == crate::CompatibilityMode::Asciidoctor;
        let mut offset = 0;
        let mut started = false;
        loop {
            let Some(line) = self.line(offset, state)? else {
                return Ok(offset);
            };
            let kind = Self::kind(line, state);
            if let Some(end) = self.document_title_end(offset, line, kind, state)? {
                offset = end;
                break;
            }
            offset = self.header_line_end(offset, line, kind, state)?;
            match kind {
                SourceLine::Blank if started && !asciidoctor => return Ok(offset),
                SourceLine::Attribute | SourceLine::Metadata => started = true,
                SourceLine::Blank
                | SourceLine::Comment
                | SourceLine::Delimited { comment: true, .. } => {}
                SourceLine::Heading
                | SourceLine::Delimited { .. }
                | SourceLine::List { .. }
                | SourceLine::Macro
                | SourceLine::Markdown
                | SourceLine::Quoted
                | SourceLine::Continuation
                | SourceLine::Text => return Ok(offset),
            }
        }
        while let Some(line) = self.line(offset, state)? {
            let kind = Self::kind(line, state);
            offset = self.header_line_end(offset, line, kind, state)?;
            if matches!(kind, SourceLine::Blank) {
                break;
            }
        }
        self.name_section_end(offset, state)
    }

    /// The end of a document title that starts at `offset`, if `line` starts one.
    fn document_title_end(
        &mut self,
        offset: usize,
        line: &'a str,
        kind: SourceLine<'a>,
        state: &mut ParserState<'a>,
    ) -> Result<Option<usize>, Error> {
        let end = offset + line.len();
        let end = if document_parser::source_document_title(line, state).is_ok() {
            end
        } else if matches!(kind, SourceLine::Text)
            && setext::is_title(line.trim_end_matches('\n'))
            && let Some(next) = self.line(end, state)?
            && document_parser::source_document_underline(
                next,
                state,
                setext::source_title_width(line, state.raw_cell_separator),
            )
            .is_ok()
        {
            end + next.len()
        } else {
            return Ok(None);
        };
        // Check the style and offset before reading past a body heading.
        // A block macro there can set attributes for the next conditional.
        if state.options.compatibility_mode == CompatibilityMode::Asciidoctor {
            let prefix = self.header_window(0, end, state)?;
            if document_parser::metadata_before_title(prefix, state).is_err() {
                return Ok(None);
            }
        }
        Ok(Some(end))
    }

    /// The end of one header line, including an attribute's wrapped lines or a
    /// whole comment block.
    fn header_line_end(
        &mut self,
        offset: usize,
        line: &'a str,
        kind: SourceLine<'a>,
        state: &mut ParserState<'a>,
    ) -> Result<usize, Error> {
        match kind {
            SourceLine::Attribute => self.attribute_end(offset, line, state),
            SourceLine::Delimited {
                delimiter,
                table,
                comment: true,
                kind: _,
            } => {
                let mut end = offset + line.len();
                while let Some(next) = self.line(end, state)? {
                    end += next.len();
                    if document_parser::source_block_close(next, state, delimiter, table).is_ok() {
                        break;
                    }
                }
                Ok(end)
            }
            SourceLine::Blank
            | SourceLine::Metadata
            | SourceLine::Comment
            | SourceLine::Heading
            | SourceLine::Delimited { .. }
            | SourceLine::List { .. }
            | SourceLine::Macro
            | SourceLine::Markdown
            | SourceLine::Quoted
            | SourceLine::Continuation
            | SourceLine::Text => Ok(offset + line.len()),
        }
    }

    /// Extend a titled header through a following section title and its first
    /// paragraph, where a manpage reads its NAME section. Lines are only
    /// classified here; the grammar decides whether they form that section.
    /// Nothing executes between the header and those lines, so reading them
    /// early does not change how the reader evaluates them.
    fn name_section_end(
        &mut self,
        mut offset: usize,
        state: &mut ParserState<'a>,
    ) -> Result<usize, Error> {
        loop {
            let Some(line) = self.line(offset, state)? else {
                return Ok(offset);
            };
            let kind = Self::kind(line, state);
            match kind {
                SourceLine::Blank
                | SourceLine::Metadata
                | SourceLine::Comment
                | SourceLine::Attribute
                | SourceLine::Delimited { comment: true, .. } => {
                    offset = self.header_line_end(offset, line, kind, state)?;
                }
                SourceLine::Heading => {
                    offset += line.len();
                    break;
                }
                SourceLine::Text => {
                    let end = offset + line.len();
                    if setext::is_title(line.trim_end_matches('\n'))
                        && let Some(next) = self.line(end, state)?
                        && document_parser::source_setext_underline(
                            next,
                            state,
                            setext::source_title_width(line, state.raw_cell_separator),
                            offset,
                        )
                        .is_ok()
                    {
                        offset = end + next.len();
                        break;
                    }
                    return Ok(offset);
                }
                SourceLine::Delimited { .. }
                | SourceLine::List { .. }
                | SourceLine::Macro
                | SourceLine::Markdown
                | SourceLine::Quoted
                | SourceLine::Continuation => return Ok(offset),
            }
        }
        let mut paragraph = false;
        while let Some(line) = self.line(offset, state)? {
            match Self::kind(line, state) {
                SourceLine::Blank if paragraph => break,
                // A block macro that opens the paragraph runs before the
                // reader advances past it.
                SourceLine::Macro if !paragraph => break,
                SourceLine::Blank => {}
                SourceLine::Attribute
                | SourceLine::Metadata
                | SourceLine::Comment
                | SourceLine::Heading
                | SourceLine::Delimited { .. }
                | SourceLine::List { .. }
                | SourceLine::Macro
                | SourceLine::Markdown
                | SourceLine::Quoted
                | SourceLine::Continuation
                | SourceLine::Text => paragraph = true,
            }
            offset += line.len();
        }
        Ok(offset)
    }

    /// Buffer a nested `AsciiDoc` cell header, which ends at its first empty line.
    pub(super) fn prepare_header_from(
        &mut self,
        start: usize,
        state: &mut ParserState<'a>,
    ) -> Result<&'a str, Error> {
        let mut offset = start;
        let mut title = false;
        let mut header_started = false;
        while let Some(line) = self.line(offset, state)? {
            let kind = Self::kind(line, state);
            offset = self.header_line_end(offset, line, kind, state)?;
            if matches!(kind, SourceLine::Delimited { comment: true, .. }) {
                continue;
            }
            if !title
                && matches!(kind, SourceLine::Text)
                && setext::is_title(line.trim_end_matches('\n'))
                && let Some(next) = self.line(offset, state)?
                && document_parser::source_document_underline(
                    next,
                    state,
                    setext::source_title_width(line, state.raw_cell_separator),
                )
                .is_ok()
            {
                title = true;
                offset += next.len();
            }
            header_started |= title || matches!(kind, SourceLine::Attribute | SourceLine::Metadata);
            if matches!(kind, SourceLine::Blank) && header_started {
                break;
            }
            if document_parser::source_document_title(line, state).is_ok() {
                title = true;
                header_started = true;
            }
            if !title
                && !matches!(
                    kind,
                    SourceLine::Attribute
                        | SourceLine::Metadata
                        | SourceLine::Comment
                        | SourceLine::Blank
                )
            {
                break;
            }
        }
        self.header_window(start, offset, state)
    }

    fn header_window(
        &mut self,
        start: usize,
        offset: usize,
        state: &mut ParserState<'a>,
    ) -> Result<&'a str, Error> {
        let view = self
            .index
            .window(start..offset.min(self.available_end()), state.arena)
            .ok_or_else(|| source_error(state, 0, "missing document prefix window"))?;
        let base = view.origin.as_ref().map_or(0, |origin| origin.base);
        let source = view
            .input
            .get(start - base..offset.min(self.available_end()) - base)
            .ok_or_else(|| source_error(state, start, "missing nested header window"))?;
        state.set_source_view(view);
        Ok(source)
    }
}

impl<'a> SourceInput<'a> {
    #[inline]
    fn buffered_prose(&self, cursor: &mut BlockCursor, state: &ParserState<'a>) -> Option<&'a str> {
        let start = cursor.base_offset + cursor.offset;
        if let Some(origin) = state.input_origin.as_ref().filter(|origin| {
            Rc::ptr_eq(&origin.index, &self.index)
                && origin.base <= start
                && origin.base + state.input.len() <= self.index.len()
        }) && let Some(tail) = state.input.get(start - origin.base..)
            && complete_prose_prefix(tail)
        {
            cursor.offset = start - origin.base;
            cursor.base_offset = origin.base;
            return Some(state.input);
        }
        None
    }

    // The next detached plus can lie beyond the current block's window.
    // Inspect its position without advancing the preprocessor through a
    // compound block or a table whose extensions have not executed yet.
    fn probe_continuation(&self, start: usize, state: &mut ParserState<'a>) {
        let (Some(reader), Some(mut scope)) = (&self.reader, state.list_item_scope) else {
            return;
        };
        let levels = scope.ancestor_count(state, scope.offset);
        if levels == 0
            || !self
                .index
                .tail(start)
                .is_some_and(|tail| tail.starts_with('\n'))
        {
            return;
        }
        let mut lines = self
            .index
            .chunks_in(start..self.available_end())
            .flat_map(str::lines);
        let mut marker = start;
        for line in lines.by_ref() {
            if line.is_empty() {
                marker += 1;
            } else if line == "+" {
                if ListItemScope::has_later_continuations(
                    lines.chain(reader.remaining_lines()),
                    levels,
                    state,
                    scope.offset,
                ) {
                    scope.earlier_continuation = Some(marker);
                    state.list_item_scope = Some(scope);
                }
                return;
            } else {
                return;
            }
        }
    }

    fn prepare_window(
        &mut self,
        cursor: &mut BlockCursor,
        state: &mut ParserState<'a>,
        request: ReadRequest<'a>,
    ) -> Result<&'a str, Error> {
        let start = cursor.base_offset + cursor.offset;
        let end = self.scan(start, request, state)?;
        if matches!(
            request,
            ReadRequest::ListNext(_, _, ListPhase::Attachments | ListPhase::AfterChild)
        ) {
            self.probe_continuation(start, state);
        }
        if let Some(origin) = state.input_origin.as_ref().filter(|origin| {
            !self.stream_open
                && !self.stream_table
                && self.cells.is_empty()
                && self.boundaries.is_empty()
                && Rc::ptr_eq(&origin.index, &self.index)
                && origin.base <= start
                && end <= origin.base + state.input.len()
                && origin.base + state.input.len() <= self.index.len()
        }) {
            cursor.offset = start - origin.base;
            cursor.base_offset = origin.base;
            return Ok(state.input);
        }
        let mut view = self
            .index
            .window(start..end, state.arena)
            .ok_or_else(|| source_error(state, start, "missing accepted source window"))?;
        let base = view.origin.as_ref().map_or(0, |origin| origin.base);
        if self.stream_open
            || self.stream_table
            || !self.cells.is_empty()
            || !self.boundaries.is_empty()
        {
            let mut limit = end;
            if let Some(content_end) = self.cells.last().and_then(|cell| cell.content_end) {
                limit = limit.min(content_end.max(start));
            }
            if !self.boundaries.is_empty() {
                let mut offset = start;
                for line in view
                    .input
                    .get(start - base..end - base)
                    .unwrap_or_default()
                    .split_inclusive('\n')
                {
                    if offset != start && self.closes_body(line, state) {
                        limit = offset.saturating_sub(usize::from(
                            state.source_byte(offset.saturating_sub(1)) == Some(b'\n'),
                        ));
                        break;
                    }
                    offset += line.len();
                }
            }
            view.input = view
                .input
                .get(..limit - base)
                .ok_or_else(|| source_error(state, start, "missing compound opening window"))?;
        }
        cursor.offset = start - base;
        cursor.base_offset = base;
        let source = view.input;
        state.set_source_view(view);
        Ok(source)
    }
}

impl<'a> SourceInput<'a> {
    pub(super) fn streaming_table(&self) -> bool {
        self.stream_table
    }

    pub(super) fn cell_end(&self) -> Option<usize> {
        self.cells.last().and_then(|cell| cell.end)
    }
    pub(super) fn cell_content_end(&self) -> Option<usize> {
        self.cells.last().and_then(|cell| cell.content_end)
    }
    pub(super) fn table_header_lookahead(&self) -> Vec<&'a str> {
        self.reader
            .as_ref()
            .map_or_else(Vec::new, SourceReader::table_header_lookahead)
    }
    pub(super) fn begin_cell(&mut self, separator: char, delimiter: &'a str, start: usize) {
        self.cells.push(CellRead {
            enclosing_compound: self.boundary(),
            saved_attributes: None,
            separator,
            delimiter,
            start,
            end: None,
            content_end: None,
        });
    }
    pub(super) fn end_cell(&mut self, state: &ParserState<'a>) {
        let saved = self.cells.pop().and_then(|cell| cell.saved_attributes);
        if self.before_body.is_some() {
            self.updates
                .nested_parent
                .replace(state.nested_parent_attributes.clone());
            self.updates.assignments.borrow_mut().clear();
            if let (Some(saved), Some(reader)) = (saved, self.reader.as_mut()) {
                reader.options_mut().document_attributes = *saved;
            }
        } else {
            self.reader_attributes(
                &state.document_attributes,
                state.nested_parent_attributes.as_ref(),
            );
        }
    }
    pub(super) fn reader_attributes(
        &mut self,
        attributes: &DocumentAttributes<'a>,
        nested_parent: Option<&Rc<DocumentAttributes<'a>>>,
    ) {
        self.updates.nested_parent.replace(nested_parent.cloned());
        self.updates.assignments.borrow_mut().clear();
        if let Some(reader) = self.reader.as_mut() {
            let current = &mut reader.options_mut().document_attributes;
            if self.before_body.is_some()
                && let Some(cell) = self.cells.last_mut()
            {
                // Inherit the reader's pre-body values. The parser can already
                // see entries that must wait until the enclosing fence.
                cell.saved_attributes = Some(Box::new(current.clone()));
                crate::document_attribute::initialize_nested_attributes(current);
            } else {
                *current = attributes.clone().into_static();
            }
        }
    }

    pub(super) fn streaming_compound(&self) -> bool {
        self.stream_open
    }
    pub(super) fn closes_body(&self, line: &str, state: &ParserState<'_>) -> bool {
        let fence = line.trim_end_matches('\n');
        if state.options.compatibility_mode == CompatibilityMode::Asciidoctor {
            self.boundaries.contains(&fence)
        } else {
            self.boundary() == Some(fence)
        }
    }

    pub(super) fn boundary(&self) -> Option<&'a str> {
        self.boundaries.last().copied()
    }
    pub(super) fn push_boundary(&mut self, delimiter: &'a str) {
        self.boundaries.push(delimiter);
    }
    pub(super) fn pop_boundary(&mut self) {
        self.boundaries.pop();
    }
}

impl<'a> BlockInput<'a> for SourceInput<'a> {
    fn source_input(&mut self) -> Option<&mut SourceInput<'a>> {
        Some(self)
    }
    #[inline]
    fn prepare(
        &mut self,
        cursor: &mut BlockCursor,
        state: &mut ParserState<'a>,
        request: ReadRequest<'a>,
    ) -> Result<&'a str, Error> {
        if self.boundaries.is_empty()
            && self.cells.is_empty()
            && matches!(request, ReadRequest::Block)
            && let Some(source) = self.buffered_prose(cursor, state)
        {
            return Ok(source);
        }
        let result = self.prepare_window(cursor, state, request);
        self.failed |= result.is_err();
        result
    }

    fn failed(&self) -> bool {
        self.failed
    }
}

fn closes_enclosing_compound(
    line: &str,
    offset: usize,
    delimiter: Option<&str>,
    state: &ParserState<'_>,
) -> bool {
    delimiter.is_some_and(|delimiter| {
        line.trim_end_matches('\n') == delimiter
            && offset > 0
            && state.source_byte(offset - 1) == Some(b'\n')
    })
}

fn is_prose_line(line: &str) -> bool {
    line.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && !line.contains("::")
        && !line.contains(";;")
}

/// A blank after a few ordinary lines proves the first block can commit
/// within the existing buffer. Bound the probe so adjacent headings without
/// blank lines cannot repeatedly scan the remainder of a large source chunk.
fn complete_prose_prefix(source: &str) -> bool {
    for line in source.trim_start_matches('\n').lines().take(4) {
        if line.is_empty() {
            return true;
        }
        if !is_prose_line(line) {
            return false;
        }
    }
    false
}

fn source_error(state: &ParserState<'_>, offset: usize, message: &str) -> Error {
    Error::syntax(
        state.create_error_source_location(state.create_location(offset, offset)),
        message.into(),
    )
}

fn recognition_error(mut error: super::RecognitionError, state: &ParserState<'_>) -> Error {
    let source = crate::peg_error_to_source_location(&error, state);
    error.location.offset = state.input_offset(error.location.offset);
    Error::grammar(source, error)
}

pub(crate) fn document_from_source<'a>(
    mut reader: SourceReader<'a>,
    state: &mut ParserState<'a>,
    handler: &mut dyn SourceHandler,
    conditionals: &mut Vec<crate::ConditionalEvaluation>,
    finish_source: impl FnOnce(Cow<'a, str>) -> &'a str,
) -> Result<Document<'a>, Error> {
    let include_bytes = Rc::clone(&reader.remaining_include_bytes);
    if let Some(mut result) = reader.take_prepared() {
        state.leveloffset_ranges = std::mem::take(&mut result.leveloffset_ranges);
        state.source_ranges = result.source_ranges;
        state.included_files = result.included_files;
        if let Some(value) = result.front_matter {
            Rc::make_mut(&mut state.document_attributes)
                .set_text("front-matter".into(), value.into());
        }
        let source = finish_source(result.text);
        if !std::ptr::eq(state.input, source) {
            state.set_source_view(SourceView {
                input: source,
                line_map: Rc::new(LineMap::new(source)),
                origin: None,
            });
        }
        let mut callback =
            |block: &mut Block<'a>, state: &mut ParserState<'a>, output: &mut Vec<Block<'a>>| {
                execute_source_handler(handler, &include_bytes, block, state, None, output)
            };
        let document =
            document_with_execution(source, state, ConstructionMode::Ordered, &mut callback)
                .map_err(|error| recognition_error(error, state))??;
        *conditionals = result.conditionals;
        return Ok(document);
    }
    let updates = PendingAssignments::default();
    let mut callback =
        |block: &mut Block<'a>, state: &mut ParserState<'a>, output: &mut Vec<Block<'a>>| {
            execute_source_handler(
                handler,
                &include_bytes,
                block,
                state,
                Some(&updates),
                output,
            )
        };
    let index = state
        .input_origin
        .as_ref()
        .map_or_else(Rc::default, |origin| Rc::clone(&origin.index));
    let mut input = SourceInput::new(reader, Rc::clone(&updates), index);
    state.set_source_view(
        input
            .index
            .window(0..0, state.arena)
            .ok_or_else(|| source_error(state, 0, "missing initial source window"))?,
    );
    state.source_scope_offset = 0;
    let source = input.prepare_header(state)?;
    let prefix = document_parser::document_prefix(source, state)
        .map_err(|error| recognition_error(error, state))??;
    let mut cursor = BlockCursor::new(prefix.body_offset, ConstructionMode::Ordered);
    let mut blocks = prefix.comments;
    let end = cursor
        .collect(
            &mut input,
            state,
            &mut blocks,
            &mut Execution::new(&mut callback),
        )
        .map_err(|error| recognition_error(error, state))??;
    let result = input
        .result
        .take()
        .ok_or_else(|| source_error(state, end, "document ended before source exhaustion"))?;
    let source = finish_source(result.text);
    state.input = source;
    state.input_origin = None;
    state.source_scope_offset = 0;
    state.line_map = Rc::new(crate::grammar::LineMap::new(source));
    state.source_ranges = result.source_ranges;
    state.leveloffset_ranges = result.leveloffset_ranges;
    state.included_files = result.included_files;
    let document = super::finish::finish(
        state,
        prefix.start,
        end,
        prefix.header,
        prefix.attributes,
        blocks,
        None,
    )?;
    *conditionals = result.conditionals;
    Ok(document)
}

#[inline]
fn execute_source_handler<'a>(
    handler: &mut dyn SourceHandler,
    remaining: &Cell<usize>,
    block: &mut Block<'a>,
    state: &mut ParserState<'a>,
    updates: Option<&PendingAssignments<'a>>,
    output: &mut Vec<Block<'a>>,
) -> Result<bool, Error> {
    let (keep, assignments) = handler.construct(block, state, remaining)?;
    if !assignments.is_empty() {
        apply_assignments(assignments, block, state, updates, output);
    }
    Ok(keep)
}

fn apply_assignments<'a>(
    assignments: Assignments<'a>,
    block: &Block<'a>,
    state: &mut ParserState<'a>,
    updates: Option<&PendingAssignments<'a>>,
    output: &mut Vec<Block<'a>>,
) {
    for (name, assignment) in assignments {
        let name = state.intern_cow(name);
        let value = match assignment {
            DocumentAttributeAssignment::Set(value) => RawAttributeValue::Resolved(value),
            DocumentAttributeAssignment::Unset => RawAttributeValue::Unset,
        };
        if let Some(event) = state.apply_document_attribute(
            &AttributeDeclaration {
                name,
                value,
                ignored_value: None,
            },
            false,
            block.location().clone(),
        ) {
            if let Some(updates) = updates
                && state
                    .nested_parent_attributes
                    .as_ref()
                    .is_none_or(|parent| {
                        updates
                            .nested_parent
                            .borrow()
                            .as_ref()
                            .is_some_and(|selected| Rc::ptr_eq(parent, selected))
                    })
            {
                updates.assignments.borrow_mut().push((
                    name.to_owned().into(),
                    event.assignment().clone().into_static(),
                ));
            }
            output.push(Block::DocumentAttribute(event));
        }
    }
}
