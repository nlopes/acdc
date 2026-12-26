use std::{
    borrow::Cow,
    iter::{Peekable, once},
    str::SplitTerminator,
};

use bumpalo::Bump;

use crate::{Error, Options, model::LeveloffsetRange};

use super::{
    CommentScanner, ConditionalFrame, ConditionalLine, DirectiveContext, Preprocessor,
    PreprocessorResult, PreprocessorState, SkimmedFrontMatter, SourceLineOrigin, SourceOrigin,
    conditional::{self, Conditional},
    consume_front_matter, has_attribute_driven_styles, has_conditional_prefix,
    has_include_directive_shape,
    include::{IncludeInput, IncludeResult, IncludeScope},
    is_escaped_directive, normalized_lines, skim_front_matter,
};

/// Retains source-reader state between advances. A later directive is not
/// processed until the caller advances to its line.
pub(super) struct InputCursor<'input> {
    preprocessor: Preprocessor,
    source_origin: Option<SourceOrigin>,
    arena: &'input Bump,
    lines: Peekable<SplitTerminator<'input, char>>,
    line_number: usize,
    out: PreprocessorState<'input>,
    scanner: CommentScanner,
    conditionals: Vec<ConditionalFrame<'input>>,
    front_matter: Option<String>,
    include: Option<IncludeFrame<'input>>,
    bulk_consumed: bool,
    prefix_pending: bool,
}

enum ReadMode<'a> {
    Complete,
    Resumable,
    Drain {
        pending: &'a mut Option<Box<CompleteInclude>>,
        pause: bool,
    },
}

struct CompleteInclude {
    result: IncludeResult,
    preprocessor: Preprocessor,
    source_origin: SourceOrigin,
    line_origins: Vec<SourceLineOrigin>,
    front_matter: Option<SkimmedFrontMatter>,
    input_line: usize,
    scope: Option<IncludeScope>,
}

struct IncludeFrame<'input> {
    result: IncludeResult,
    cursor: Box<InputCursor<'input>>,
    input_line: usize,
    scope: Option<IncludeScope>,
    pending_blank: Option<Emission<'input>>,
    prefix_emitted: bool,
    emitted_end: usize,
}

/// Stable text emitted by one reader advance, in this cursor's coordinates.
/// The final separator is provisional until the enclosing source reaches EOF.
pub(super) struct Emission<'input> {
    pub(super) start: usize,
    pub(super) text: &'input str,
    pub(super) source_ranges: Vec<crate::model::SourceRange>,
    pub(super) leveloffset_ranges: Vec<LeveloffsetRange>,
    pub(super) leveloffset_scopes: Vec<super::LeveloffsetScope>,
}

pub(super) enum Advance<'input> {
    Progress(Vec<Emission<'input>>),
    End,
}

impl Emission<'_> {
    fn prepend_include(&mut self, include: &IncludeResult, base: usize) {
        self.start += base;
        for range in &mut self.source_ranges {
            range.start_offset += base;
            range.end_offset += base;
            range.file_chain.insert(0, include.target.clone());
        }
        for range in &mut self.leveloffset_ranges {
            range.start_offset += base;
            range.end_offset += base;
        }
        for scope in &mut self.leveloffset_scopes {
            scope.range.start += base;
            scope.range.end += base;
        }
        if let Some(value) = include.effective_leveloffset {
            self.leveloffset_ranges.insert(
                0,
                LeveloffsetRange::new(self.start, self.start + self.text.len(), value),
            );
        }
    }

    fn take_final_blank(&mut self) -> Option<Self> {
        if self.text != "\n" && !self.text.ends_with("\n\n") {
            return None;
        }
        let split = self.start + self.text.len() - 1;
        let source_ranges = self
            .source_ranges
            .iter()
            .filter_map(|range| {
                if range.end_offset <= split {
                    return None;
                }
                let mut tail = range.clone();
                let local_start = range.start_offset.saturating_sub(self.start);
                let prefix = self.text.get(local_start..split - self.start)?;
                tail.start_offset = split;
                tail.start_line += prefix.bytes().filter(|byte| *byte == b'\n').count();
                tail.source_start_offset += prefix.len();
                Some(tail)
            })
            .collect();
        let leveloffset_ranges = self
            .leveloffset_ranges
            .iter()
            .filter(|range| range.end_offset > split)
            .map(|range| LeveloffsetRange::new(split, range.end_offset, range.value))
            .collect();
        let blank = Self {
            start: split,
            text: "\n",
            source_ranges,
            leveloffset_ranges,
            leveloffset_scopes: self
                .leveloffset_scopes
                .iter()
                .filter(|scope| scope.range.end > split)
                .cloned()
                .map(|mut scope| {
                    scope.range.start = split.max(scope.range.start);
                    scope
                })
                .collect(),
        };
        self.text = self.text.get(..self.text.len() - 1)?;
        for range in &mut self.source_ranges {
            range.end_offset = range.end_offset.min(split);
        }
        self.source_ranges
            .retain(|range| range.start_offset < range.end_offset);
        for range in &mut self.leveloffset_ranges {
            range.end_offset = range.end_offset.min(split);
        }
        self.leveloffset_ranges
            .retain(|range| range.start_offset < range.end_offset);
        for scope in &mut self.leveloffset_scopes {
            scope.range.end = scope.range.end.min(split);
        }
        self.leveloffset_scopes
            .retain(|scope| scope.range.start < scope.range.end);
        Some(blank)
    }
}

impl<'input> InputCursor<'input> {
    /// The active offset can predate this emission, even when the previous
    /// advance emitted no text. Limit each span before shifting into a parent.
    fn emitted_leveloffsets(&mut self, start: usize, previous: usize) -> Vec<LeveloffsetRange> {
        self.out.finish_leveloffset();
        let ranges = &self.out.leveloffset_ranges;
        self.out
            .leveloffset_index
            .filter(|&index| index < previous)
            .and_then(|index| ranges.get(index))
            .into_iter()
            .chain(ranges.iter().skip(previous))
            .filter_map(|range| {
                let from = range.start_offset.max(start);
                let to = range.end_offset.min(self.out.byte_offset);
                (from < to).then(|| LeveloffsetRange::new(from, to, range.value))
            })
            .collect()
    }

    pub(super) fn begin_table(&mut self, delimiter: &str) {
        if let Some(include) = &mut self.include {
            include.cursor.begin_table(delimiter);
        } else {
            self.scanner.begin_table(delimiter);
        }
    }

    pub(super) fn remaining_lines(&self, options: &Options) -> impl Iterator<Item = &'input str> {
        let mut parents = Vec::new();
        let mut cursor = self;
        while let Some(include) = &cursor.include {
            parents.push(cursor);
            cursor = &include.cursor;
        }
        once(cursor)
            .chain(parents.into_iter().rev())
            .flat_map(move |input| input.preview_lines(options))
    }

    // Excluded lines cannot supply a continuation. Evaluate against the
    // current attributes without emitting content, diagnostics or events.
    fn preview_lines(&self, options: &Options) -> impl Iterator<Item = &'input str> {
        let mut open = self.conditionals.as_slice();
        let mut pending = Vec::<(Conditional<'input>, bool)>::new();
        self.lines
            .clone()
            .enumerate()
            .filter_map(move |(number, line)| {
                let line = super::trim_line_end(line, options.compatibility_mode);
                let active = pending.last().map_or_else(
                    || open.last().is_none_or(|frame| frame.active),
                    |(_, active)| *active,
                );
                if !has_conditional_prefix(line) {
                    return active.then_some(line);
                }
                let number = self.line_number + number;
                if line.starts_with("endif::") {
                    let end = conditional::parse_endif(line, number, 0, None).ok()?;
                    if let Some((branch, _)) = pending.last() {
                        if end.closes(branch) {
                            pending.pop();
                        }
                    } else if let Some((frame, rest)) = open.split_last()
                        && end.closes(&frame.conditional)
                    {
                        open = rest;
                    }
                    return None;
                }
                let branch =
                    conditional::parse_line(options.compatibility_mode, line, number, 0, None)
                        .ok()?;
                let active = active && branch.evaluate(&options.document_attributes);
                if let Some(content) = branch.inline_content() {
                    return active.then_some(content);
                }
                pending.push((branch, active));
                None
            })
    }

    pub(super) fn table_header_lookahead(&self) -> Vec<&'input str> {
        if let Some(include) = &self.include {
            include.cursor.table_header_lookahead()
        } else {
            let mut remaining = self.lines.clone();
            let Some(first) = remaining.next() else {
                return Vec::new();
            };
            let mut lines = vec![first];
            if first.trim().is_empty()
                && let Some(next) = remaining.find(|line| !line.trim().is_empty())
            {
                lines.push(next);
            }
            lines
        }
    }

    pub(super) fn can_finish_without_reading(&mut self) -> bool {
        self.lines.peek().is_none()
            && self
                .include
                .as_mut()
                .is_none_or(|include| include.cursor.can_finish_without_reading())
    }

    /// The ordered consumer sees included output as it is read. The ordinary
    /// `advance`/`read_all` path continues to merge each include only once.
    pub(super) fn advance_emitted(
        &mut self,
        options: &mut Options,
    ) -> Result<Advance<'input>, Error> {
        if std::mem::take(&mut self.prefix_pending) {
            self.out.flush_run();
            if let Some(text) = self.emitted_text(0) {
                return Ok(Advance::Progress(vec![Emission {
                    start: 0,
                    text,
                    source_ranges: self.out.source_ranges.clone(),
                    leveloffset_ranges: self.emitted_leveloffsets(0, 0),
                    leveloffset_scopes: self.out.leveloffset_scopes.clone(),
                }]));
            }
        }
        if let Some(include) = self.include.take() {
            return self.advance_include_emitted(include, options);
        }
        let start = self.out.byte_offset;
        let source_count = self.out.source_ranges.len();
        let level_count = self.out.leveloffset_ranges.len();
        let scope_count = self.out.leveloffset_scopes.len();
        let origin = self.out.origin_of_line(self.line_number);
        // A source with no preprocessing effects can be handed over as one
        // borrowed chunk. Its blocks still commit individually in the driver.
        self.skip_unchanged_input(options, true);
        if self.out.byte_offset == start {
            let Some(line) = self.lines.next() else {
                return Ok(Advance::End);
            };
            self.process_line(line, options, ReadMode::Resumable)?;
            self.line_number += 1;
        }
        let Some(text) = self.emitted_text(start) else {
            return Ok(Advance::Progress(Vec::new()));
        };
        let end = start + text.len();
        let mut source_ranges: Vec<_> = self
            .out
            .source_ranges
            .iter()
            .skip(source_count)
            .filter(|range| range.end_offset > start)
            .cloned()
            .collect();
        if source_ranges.is_empty() {
            source_ranges.push(crate::model::SourceRange {
                include_fallback: false,
                start_offset: start,
                end_offset: end,
                file: self.out.source_file.as_deref().cloned(),
                file_chain: Vec::new(),
                start_line: origin.line,
                source_start_offset: origin.offset,
                column_shift: origin.column_shift,
            });
        }
        Ok(Advance::Progress(vec![Emission {
            start,
            text,
            source_ranges,
            leveloffset_ranges: self.emitted_leveloffsets(start, level_count),
            leveloffset_scopes: self
                .out
                .leveloffset_scopes
                .iter()
                .skip(scope_count)
                .cloned()
                .collect(),
        }]))
    }

    fn advance_include_emitted(
        &mut self,
        mut include: IncludeFrame<'input>,
        options: &mut Options,
    ) -> Result<Advance<'input>, Error> {
        let prefix_len = include.scope.as_ref().map_or(0, |scope| scope.prefix.len());
        if !include.prefix_emitted {
            include.prefix_emitted = true;
            if let Some(scope) = &include.scope {
                let start = self.out.byte_offset;
                let emission = Emission {
                    start,
                    text: self.arena.alloc_str(&scope.prefix),
                    source_ranges: Vec::new(),
                    leveloffset_ranges: Vec::new(),
                    leveloffset_scopes: vec![super::LeveloffsetScope {
                        range: start..start + prefix_len,
                        assignment: scope.current.clone(),
                    }],
                };
                include.emitted_end = start + prefix_len;
                self.include = Some(include);
                return Ok(Advance::Progress(vec![emission]));
            }
        }
        match include.cursor.advance_emitted(options)? {
            Advance::Progress(emissions) => {
                let mut output = Vec::new();
                for mut emission in emissions {
                    emission.prepend_include(&include.result, self.out.byte_offset + prefix_len);
                    if let Some(blank) = include.pending_blank.take() {
                        output.push(blank);
                    }
                    include.pending_blank = emission.take_final_blank();
                    if !emission.text.is_empty() {
                        output.push(emission);
                    }
                }
                if let Some(last) = output.last() {
                    include.emitted_end = last.start + last.text.len();
                }
                self.include = Some(include);
                Ok(Advance::Progress(output))
            }
            Advance::End => {
                // The enclosing include removes one final newline. A
                // pending empty line is therefore never exposed as text.
                let result = include.cursor.read_all(options)?;
                let suffix_start = self.out.byte_offset + prefix_len + result.text.len();
                // The child's provisional final newline can already serve
                // as the first newline of the generated scope suffix.
                let suffix_skip = include.emitted_end.saturating_sub(suffix_start);
                let start = self.out.byte_offset;
                let scope_count = self.out.leveloffset_scopes.len();
                let scoped = include.scope.is_some();
                self.finish_include(
                    include.result,
                    result,
                    include.input_line,
                    include.scope,
                    options,
                )?;
                let mut emissions = Vec::new();
                if scoped
                    && let Some(text) = self
                        .emitted_text(start)
                        .and_then(|text| text.get(suffix_start - start + suffix_skip..))
                {
                    emissions.push(Emission {
                        start: suffix_start + suffix_skip,
                        text,
                        source_ranges: Vec::new(),
                        leveloffset_ranges: Vec::new(),
                        leveloffset_scopes: self
                            .out
                            .leveloffset_scopes
                            .iter()
                            .skip(scope_count)
                            .filter(|scope| scope.range.end > suffix_start)
                            .cloned()
                            .collect(),
                    });
                }
                Ok(Advance::Progress(emissions))
            }
        }
    }

    fn emitted_text(&self, start: usize) -> Option<&'input str> {
        let mut remaining = self.out.byte_offset.checked_sub(start)?;
        if remaining == 0 {
            return None;
        }
        if start == 0
            && self.out.borrowed_run.is_none()
            && let [Cow::Borrowed(text)] = self.out.output.as_slice()
            && std::ptr::eq(text.as_ptr(), self.out.input.as_ptr())
            && text.len() == self.out.input.len()
        {
            return Some(self.arena.alloc_str(&format!("{text}\n")));
        }
        let borrowed = self
            .out
            .borrowed_run
            .as_ref()
            .and_then(|range| self.out.input.get(range.clone()));
        let mut pieces = Vec::new();
        for text in borrowed
            .into_iter()
            .chain(self.out.output.iter().rev().map(Cow::as_ref))
        {
            let length = remaining.min(text.len() + 1);
            let suffix = text.get(text.len() + 1 - length..)?;
            pieces.push(suffix);
            remaining -= length;
            if remaining == 0 {
                break;
            }
        }
        if remaining != 0 {
            return None;
        }
        if pieces.len() == 1 {
            let text = pieces.pop()?;
            let offset = (text.as_ptr() as usize).checked_sub(self.out.input.as_ptr() as usize);
            if let Some(offset) = offset
                && let Some(with_separator) = self.out.input.get(offset..offset + text.len() + 1)
                && with_separator.ends_with('\n')
            {
                return Some(with_separator);
            }
            return Some(self.arena.alloc_str(&format!("{text}\n")));
        }
        let mut joined = String::new();
        for piece in pieces.into_iter().rev() {
            joined.push_str(piece);
            joined.push('\n');
        }
        Some(self.arena.alloc_str(&joined))
    }

    pub(super) fn new(
        preprocessor: Preprocessor,
        input: &'input str,
        source_origin: Option<SourceOrigin>,
        options: &mut Options,
        line_origins: Vec<SourceLineOrigin>,
        front_matter: Option<SkimmedFrontMatter>,
        arena: &'input Bump,
    ) -> Self {
        let mut lines = normalized_lines(input).peekable();
        let mut line_number = 1;
        let front_matter = consume_front_matter(
            &mut lines,
            &mut line_number,
            preprocessor.include_context.depth == 0,
            front_matter,
        );
        if let Some(value) = &front_matter {
            options
                .document_attributes
                .set_text("front-matter".into(), value.clone().into());
        }
        let mut out = PreprocessorState::new(input, source_origin.as_ref(), line_origins);
        out.record_leveloffset(options);
        let scanner = CommentScanner::new(
            crate::grammar::setext::is_enabled(options.compatibility_mode),
            preprocessor.include_context.block_context.clone(),
            options.compatibility_mode,
        );
        Self {
            preprocessor,
            source_origin,
            arena,
            lines,
            line_number,
            out,
            scanner,
            conditionals: Vec::new(),
            front_matter,
            include: None,
            bulk_consumed: false,
            prefix_pending: false,
        }
    }

    pub(super) fn advance(&mut self, options: &mut Options) -> Result<bool, Error> {
        self.advance_in(options, ReadMode::Complete)
    }

    fn advance_in(&mut self, options: &mut Options, mode: ReadMode<'_>) -> Result<bool, Error> {
        if let Some(mut include) = self.include.take() {
            if include.cursor.advance(options)? {
                self.include = Some(include);
            } else {
                let result = include.cursor.read_all(options)?;
                self.finish_include(
                    include.result,
                    result,
                    include.input_line,
                    include.scope,
                    options,
                )?;
            }
            return Ok(true);
        }
        let Some(line) = self.lines.next() else {
            return Ok(false);
        };
        self.process_line(line, options, mode)?;
        self.line_number += 1;
        Ok(true)
    }

    fn process_line(
        &mut self,
        line: &'input str,
        options: &mut Options,
        mode: ReadMode<'_>,
    ) -> Result<(), Error> {
        if self.conditionals.last().is_none_or(|frame| frame.active)
            && !self.scanner.has_pending_entry()
            && self.scanner.preserves_comment_line(line)
        {
            self.out.push_source_line(line, self.line_number);
            self.scanner.record(line, &options.document_attributes);
            return Ok(());
        }
        // Position lookup and stack handling are only needed for a possible
        // directive. Skipped bodies still need to recognize nested directives.
        if has_conditional_prefix(line) {
            let origin = self.out.origin_of_line(self.line_number);
            let ctx = DirectiveContext {
                input_line: self.line_number,
                source_line: origin.line,
                current_offset: origin.offset,
                source_origin: self.source_origin.as_ref(),
            };
            match self.preprocessor.process_conditional_line(
                line,
                &ctx,
                options,
                &mut self.conditionals,
                &mut self.out,
                &mut self.scanner,
            )? {
                ConditionalLine::Handled => return Ok(()),
                ConditionalLine::Include(include) => {
                    self.out.record_leveloffset(options);
                    return self.process_include_line(include, options, mode);
                }
                ConditionalLine::NotConditional => {}
            }
        }
        if self.conditionals.last().is_some_and(|frame| !frame.active) {
            return Ok(());
        }
        if !has_include_directive_shape(line) {
            if self.scanner.continue_entry(line, options)? {
                self.out.record_leveloffset(options);
                self.out.push_source_line(line, self.line_number);
                return Ok(());
            }
            self.scanner.observe_header(line, options);
            if line.starts_with(':') && self.scanner.allows_attribute_entries() {
                self.scanner.start_entry(line, options)?;
            }
        }
        self.out.record_leveloffset(options);
        if self.scanner.at_draft_delimiter(line) {
            self.out.push_source_line(line, self.line_number);
        } else if line.starts_with("//") {
            if self.scanner.drops(line) {
                return Ok(());
            }
            self.out.push_source_line(line, self.line_number);
        } else if line.ends_with(']') && !line.starts_with('[') && line.contains("::") {
            return self.process_directive_line(line, options, mode);
        } else {
            self.out.push_source_line(line, self.line_number);
        }
        self.scanner.record(line, &options.document_attributes);
        Ok(())
    }

    fn process_directive_line(
        &mut self,
        line: &'input str,
        options: &mut Options,
        mode: ReadMode<'_>,
    ) -> Result<(), Error> {
        if is_escaped_directive(line) {
            self.out.note_source_line(self.line_number);
            self.out.push_line(Cow::Borrowed(&line[1..]));
            self.scanner
                .record(&line[1..], &options.document_attributes);
        } else if has_include_directive_shape(line) {
            self.process_include_line(line, options, mode)?;
        } else {
            self.out.push_source_line(line, self.line_number);
            self.scanner.record(line, &options.document_attributes);
        }
        Ok(())
    }

    /// Keep an unread include directive as text. One from a single-line
    /// conditional is only part of its source line.
    fn keep_include_line(&mut self, line: &'input str, options: &mut Options) -> Result<(), Error> {
        if self.scanner.continue_entry(line, options)? {
            self.out.record_leveloffset(options);
        } else {
            self.scanner.record(line, &options.document_attributes);
        }
        if self.out.source_line_starts_with(self.line_number, line) {
            self.out.push_source_line(line, self.line_number);
        } else {
            self.out.push_chunk(line.to_owned(), self.line_number);
        }
        Ok(())
    }

    fn process_include_line(
        &mut self,
        line: &'input str,
        options: &mut Options,
        mode: ReadMode<'_>,
    ) -> Result<(), Error> {
        let origin = self.out.origin_of_line(self.line_number);
        let ctx = DirectiveContext {
            input_line: self.line_number,
            source_line: origin.line,
            current_offset: origin.offset,
            source_origin: self.source_origin.as_ref(),
        };
        if let Some(message) = self.preprocessor.include_context.blocked_reason(options) {
            self.preprocessor.recover_content_at(
                message,
                Preprocessor::create_source_location(ctx.source_line, ctx.current_file()),
            );
            return self.keep_include_line(line, options);
        }
        self.out.flush_run();
        let Some(mut included) = self.preprocessor.process_include(
            line,
            &ctx,
            options,
            &options.document_attributes,
            super::IncludeContext {
                block_context: self.scanner.block_context(),
                ..self.preprocessor.include_context.clone()
            },
        )?
        else {
            return self.keep_include_line(line, options);
        };
        if let Some(mut input) = included.input.take() {
            if let Some(attributes) = input.attributes.take() {
                options.document_attributes = attributes;
            }
            if !input.process_directives {
                let pause = matches!(mode, ReadMode::Drain { pause: true, .. });
                return self.plain_include(included, input, options, pause);
            }
            self.start_include(included, input, options, mode);
        } else {
            self.scanner
                .record_expansion(&included.content, options, |_, _| {})?;
            Preprocessor::handle_include_result(included, &mut self.out, self.line_number);
        }
        Ok(())
    }

    /// Plain includes keep directives literal, but attribute entries still
    /// take effect at their own positions inside the include scope.
    fn plain_include(
        &mut self,
        mut included: IncludeResult,
        input: IncludeInput,
        options: &mut Options,
        pause: bool,
    ) -> Result<(), Error> {
        let mut scanner = CommentScanner::new(
            crate::grammar::setext::is_enabled(options.compatibility_mode),
            input.context.block_context,
            options.compatibility_mode,
        );
        // Selection has already supplied every source line's original position.
        let mut out = PreprocessorState::new("", Some(&input.source_origin), input.line_origins);
        out.record_leveloffset(options);
        let text = std::mem::take(&mut included.content);
        let mut line_number = 0;
        let needs_body_parse = scanner.record_expansion(&text, options, |line, options| {
            line_number += 1;
            out.record_leveloffset(options);
            out.note_source_line(line_number);
            out.byte_offset += line.len() + 1;
        })?;
        // A plain include has no child cursor to pause. Its text can open
        // or close the compound, so check the lines as they are emitted.
        self.prefix_pending = pause && needs_body_parse;
        let result = out.into_result_with_text(text, None, scanner.block_context());
        self.finish_include(included, result, self.line_number, input.scope, options)
    }

    fn start_include(
        &mut self,
        mut included: IncludeResult,
        input: IncludeInput,
        options: &mut Options,
        mode: ReadMode<'_>,
    ) {
        // The include reader has already normalized each line. Only remove the
        // final LF before starting a nested cursor, preserving any content CR.
        if included.content.ends_with('\n') {
            included.content.pop();
        }
        let normalized = included.content.as_str();
        let front_matter = options
            .document_attributes
            .contains_key("skip-front-matter")
            .then(|| skim_front_matter(normalized_lines(normalized)))
            .flatten();
        let preprocessor = Preprocessor::nested(&self.preprocessor.warnings, input.context);
        // Complete-input preprocessing can retain the owned selected text when
        // the shared scanner proves it unchanged. Ordered readers must keep
        // stable cursor storage until the included blocks have committed.
        if !matches!(mode, ReadMode::Resumable)
            && input.scope.is_none()
            && front_matter.is_none()
            && !preprocessor.nested_attributes_must_propagate(normalized)
            && let Some(scanner) = preprocessor.try_pass_through(
                normalized,
                crate::grammar::setext::is_enabled(options.compatibility_mode),
                options,
            )
        {
            included.source_ranges = {
                let mut out = PreprocessorState::new(
                    normalized,
                    Some(&input.source_origin),
                    input.line_origins,
                );
                for (idx, line) in normalized_lines(normalized).enumerate() {
                    out.note_source_line(idx + 1);
                    out.byte_offset += line.len() + 1;
                }
                out.flush_run();
                out.source_ranges
            };
            self.scanner
                .record_preprocessed(&included.content, scanner.block_context());
            Preprocessor::handle_include_result(included, &mut self.out, self.line_number);
            return;
        }
        if let ReadMode::Drain { pending, pause } = mode
            && (!pause || !super::may_supply_body_input(normalized))
        {
            *pending = Some(Box::new(CompleteInclude {
                result: included,
                preprocessor,
                source_origin: input.source_origin,
                line_origins: input.line_origins,
                front_matter,
                input_line: self.line_number,
                scope: input.scope,
            }));
            return;
        }
        let text = self.arena.alloc_str(normalized);
        let cursor = Self::new(
            preprocessor,
            text,
            Some(input.source_origin),
            options,
            input.line_origins,
            front_matter,
            self.arena,
        );
        self.include = Some(IncludeFrame {
            result: included,
            cursor: Box::new(cursor),
            input_line: self.line_number,
            pending_blank: None,
            scope: input.scope,
            prefix_emitted: false,
            emitted_end: self.out.byte_offset,
        });
    }

    fn finish_include(
        &mut self,
        mut included: IncludeResult,
        mut result: PreprocessorResult<'_>,
        line: usize,
        scope: Option<IncludeScope>,
        options: &mut Options,
    ) -> Result<(), Error> {
        if let Some(scope) = scope {
            scope.finish(&mut result, options)?;
        }
        included.content = result.text.into_owned();
        included.leveloffset_ranges = result.leveloffset_ranges;
        included.leveloffset_scopes = result.leveloffset_scopes;
        included.source_ranges = result.source_ranges;
        included.included_files.extend(result.included_files);
        included.conditionals = result.conditionals;
        self.scanner
            .record_preprocessed(&included.content, result.comment_context);
        Preprocessor::handle_include_result(included, &mut self.out, line);
        Ok(())
    }

    fn skip_unchanged_input(&mut self, options: &Options, include_root: bool) {
        if (!include_root && self.preprocessor.include_context.depth == 0)
            || self.bulk_consumed
            || self.line_number != 1
            || self.front_matter.is_some()
            || include_root && has_attribute_driven_styles(self.out.input)
            || self
                .preprocessor
                .nested_attributes_must_propagate(self.out.input)
        {
            return;
        }
        let Some(scanner) = self.preprocessor.try_pass_through(
            self.out.input,
            crate::grammar::setext::is_enabled(options.compatibility_mode),
            options,
        ) else {
            return;
        };
        self.bulk_consumed = true;
        for line in self.lines.by_ref() {
            self.out.note_source_line(self.line_number);
            self.out.byte_offset += line.len() + 1;
            self.line_number += 1;
        }
        self.out.output.push(Cow::Borrowed(self.out.input));
        self.scanner = scanner;
    }

    /// Drain ordinary input without retaining completed include buffers.
    /// When a body entry could affect later reads, leave every enclosing
    /// cursor in place and expose the accumulated prefix exactly once.
    pub(super) fn drain(&mut self, options: &mut Options, pause: bool) -> Result<bool, Error> {
        self.skip_unchanged_input(options, false);
        loop {
            if let Some(mut include) = self.include.take() {
                if pause && !include.cursor.drain(options, true)? {
                    self.include = Some(include);
                    self.prefix_pending = true;
                    return Ok(false);
                }
                let result = include.cursor.read_all(options)?;
                self.finish_include(
                    include.result,
                    result,
                    include.input_line,
                    include.scope,
                    options,
                )?;
            } else {
                if pause
                    && self
                        .lines
                        .peek()
                        .is_some_and(|line| self.scanner.needs_body_parse(line))
                {
                    self.prefix_pending = true;
                    return Ok(false);
                }
                let mut pending = None;
                if !self.advance_in(
                    options,
                    ReadMode::Drain {
                        pending: &mut pending,
                        pause,
                    },
                )? {
                    return Ok(true);
                }
                if self.prefix_pending {
                    return Ok(false);
                }
                if let Some(include) = pending {
                    let result = InputCursor::new(
                        include.preprocessor,
                        &include.result.content,
                        Some(include.source_origin),
                        options,
                        include.line_origins,
                        include.front_matter,
                        self.arena,
                    )
                    .read_all(options)?;
                    self.finish_include(
                        include.result,
                        result,
                        include.input_line,
                        include.scope,
                        options,
                    )?;
                }
            }
        }
    }

    pub(super) fn read_all(
        mut self,
        options: &mut Options,
    ) -> Result<PreprocessorResult<'static>, Error> {
        self.drain(options, false)?;
        if self.preprocessor.include_context.depth == 0 {
            self.scanner.finish_entry(options)?;
        }
        let file = self.source_origin.as_ref().and_then(SourceOrigin::as_path);
        for frame in self.conditionals {
            self.preprocessor.recover_content_at(
                "conditional directive has no matching endif",
                Preprocessor::create_source_location(frame.opening_line, file),
            );
        }
        Ok(self
            .out
            .into_result(self.front_matter, self.scanner.block_context()))
    }
}
