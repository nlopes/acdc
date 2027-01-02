//! SDR-10 processes one physical line at a time. Only the include stack is
//! file-local. Definitions and open conditionals survive a return to the parent.
use std::{borrow::Cow, collections::HashSet, sync::Arc};

use super::{
    DirectiveContext, Preprocessor, PreprocessorResult, SourceLineOrigin, SourceOrigin,
    comment::BlockContext, conditional, map_directive_content, normalized_lines, skim_front_matter,
};
use crate::{
    CompatibilityMode, ConditionalEvaluation, DocumentAttributeAssignment, DocumentAttributes,
    Error, Options,
    document_attribute::AssignmentState,
    model::{LeveloffsetRange, SourceRange},
};

mod peg;
#[cfg(test)]
mod tests;

enum Directive<'a> {
    Text,
    Escaped(&'a str),
    Define(&'a str, Option<&'a str>),
    Conditional,
    End,
    Include,
    Malformed,
}

struct Input<'a> {
    text: Cow<'a, str>,
    offset: usize,
    line: usize,
    origin: Option<SourceOrigin>,
    origins: Vec<SourceLineOrigin>,
    directives: bool,
    reader: Preprocessor,
    first_decision: usize,
}

struct Open {
    index: usize,
    reported: bool,
}

struct Stage<'a> {
    options: &'a Options,
    attributes: DocumentAttributes<'static>,
    open: Vec<Open>,
    chain: Vec<String>,
    result: PreprocessorResult<'static>,
    text: String,
    next_origin: Option<usize>,
}

pub(super) fn process<'a>(
    reader: &Preprocessor,
    text: Cow<'a, str>,
    origin: Option<SourceOrigin>,
    options: &Options,
) -> Result<PreprocessorResult<'a>, Error> {
    let front = options
        .document_attributes
        .contains_key("skip-front-matter")
        .then(|| skim_front_matter(normalized_lines(&text)))
        .flatten();
    let mut result = PreprocessorResult {
        text: Cow::Borrowed(""),
        source_ranges: Vec::new(),
        leveloffset_ranges: Vec::new(),
        leveloffset_scopes: Vec::new(),
        included_files: HashSet::new(),
        conditionals: Vec::new(),
        front_matter: None,
        comment_context: BlockContext::default(),
    };
    if front.is_none()
        && (!text.contains("::")
            || !normalized_lines(&text).any(|line| {
                let line = line.strip_prefix('\\').unwrap_or(line);
                super::has_conditional_prefix(line)
                    || line.starts_with("def::")
                    || line.starts_with("undef::")
                    || line.starts_with("include::")
            }))
    {
        return Ok(PreprocessorResult { text, ..result });
    }
    let mut line = 0;
    let mut offset = 0;
    if let Some(front) = front {
        line = front.lines_consumed;
        offset = text.split_inclusive('\n').take(line).map(str::len).sum();
        result.front_matter = Some(front.value);
    }
    let mut stage = Stage {
        options,
        attributes: options.document_attributes.for_draft_directives(),
        open: Vec::new(),
        chain: Vec::new(),
        result,
        text: String::with_capacity(text.len()),
        next_origin: None,
    };
    let mut sources = vec![Input {
        text,
        offset,
        line,
        origin,
        origins: Vec::new(),
        directives: true,
        reader: reader.clone(),
        first_decision: 0,
    }];
    while let Some(input) = sources.last_mut() {
        let Some(rest) = input
            .text
            .get(input.offset..)
            .filter(|rest| !rest.is_empty() || input.line < input.origins.len())
        else {
            stage.end_file(input);
            sources.pop();
            continue;
        };
        let raw = rest.split_once('\n').map_or(rest, |(line, _)| line);
        let source = input
            .origins
            .get(input.line)
            .copied()
            .unwrap_or_else(|| SourceLineOrigin::one_to_one(input.line + 1, input.offset));
        input.offset += raw.len() + 1;
        input.line += 1;
        if let Some(nested) = stage.line(input, raw, source)? {
            sources.push(nested);
        }
    }
    stage.text.pop();
    if let Some(last) = stage.result.source_ranges.last_mut() {
        last.end_offset = stage.text.len();
    }
    if let Some(last) = stage.result.leveloffset_ranges.last_mut() {
        last.end_offset = last.end_offset.min(stage.text.len());
    }
    stage.result.text = Cow::Owned(stage.text);
    Ok(stage.result)
}

impl Stage<'_> {
    fn end_file(&mut self, input: &Input<'_>) {
        // A child can leave a conditional open in its parent. Report it
        // once, at the end of the source that contains the opening line.
        for open in self.open.iter_mut().rev() {
            if open.index < input.first_decision {
                break;
            }
            if open.reported {
                continue;
            }
            open.reported = true;
            let Some(evaluation) = self.result.conditionals.get(open.index) else {
                continue;
            };
            input.reader.recover_content_at(
                "conditional directive has no matching endif",
                Preprocessor::create_source_location(
                    evaluation.start_line,
                    evaluation.source_file(),
                ),
            );
        }
        self.chain.pop();
        self.next_origin = None;
    }

    fn line(
        &mut self,
        input: &Input<'_>,
        line: &str,
        source: SourceLineOrigin,
    ) -> Result<Option<Input<'static>>, Error> {
        let directive = if input.directives && line.contains("::") {
            peg::line::classify(line).unwrap_or(Directive::Text)
        } else {
            Directive::Text
        };
        let ctx = DirectiveContext {
            input_line: input.line,
            source_line: source.line,
            current_offset: source.offset,
            source_origin: input.origin.as_ref(),
        };
        let active = self
            .open
            .last()
            .and_then(|open| self.result.conditionals.get(open.index))
            .is_none_or(|test| test.active);
        match directive {
            Directive::Conditional => self.conditional(&ctx, input, line, source, active)?,
            Directive::End => {
                if let Some(test) = self
                    .open
                    .pop()
                    .and_then(|open| self.result.conditionals.get_mut(open.index))
                {
                    test.end_line = Some(source.line);
                } else {
                    input.reader.recover_content_at(
                        "endif directive has no matching conditional",
                        Preprocessor::conditional_location(&ctx, 1),
                    );
                }
            }
            _ if !active => {}
            Directive::Define(name, value) => {
                let name = name.to_ascii_lowercase();
                if !self.attributes.directive_locked(&name) {
                    let assignment = value.map_or(DocumentAttributeAssignment::Unset, |text| {
                        let value = self.attributes.substitute_attributes(text);
                        DocumentAttributeAssignment::Set(value.into_owned().into())
                    });
                    self.attributes
                        .set_entry(name.into(), assignment, AssignmentState::PROCESSOR);
                }
            }
            Directive::Include => return self.include(&ctx, input, line, source),
            Directive::Escaped(text) => {
                self.emit_directive_content(input, source, line, text, None);
            }
            Directive::Malformed | Directive::Text => {
                if matches!(directive, Directive::Malformed) {
                    input.reader.recover_content_at(
                        "malformed preprocessor directive, preserving source",
                        Preprocessor::conditional_location(&ctx, 1),
                    );
                }
                self.emit(input, source, line);
            }
        }
        Ok(None)
    }

    fn conditional(
        &mut self,
        ctx: &DirectiveContext<'_>,
        input: &Input<'_>,
        line: &str,
        source: SourceLineOrigin,
        parent_active: bool,
    ) -> Result<(), Error> {
        let expression = input.reader.draft_ifeval_column(line, ctx);
        let mut content = String::new();
        let (active, inline) = match conditional::parse_line(
            CompatibilityMode::Draft,
            line,
            source.line,
            source.offset,
            ctx.current_file(),
        ) {
            Ok(test) => (
                parent_active && test.is_true(&self.attributes, &mut content),
                test.has_inline_content(),
            ),
            Err(error) => {
                let Some(column) = expression else {
                    return Err(error);
                };
                input.reader.recover_content_at(
                    "malformed ifeval expression, excluding unevaluable content",
                    Preprocessor::conditional_location(ctx, column),
                );
                (false, false)
            }
        };
        let index = self.result.conditionals.len();
        self.result.conditionals.push(ConditionalEvaluation {
            file: ctx.current_file().map(|path| Arc::new(path.to_path_buf())),
            start_line: source.line,
            active,
            inline,
            end_line: None,
        });
        if !inline {
            self.open.push(Open {
                index,
                reported: false,
            });
        } else if active {
            self.emit_directive_content(input, source, line, &content, None);
        }
        Ok(())
    }

    fn include(
        &mut self,
        ctx: &DirectiveContext<'_>,
        input: &Input<'_>,
        line: &str,
        source: SourceLineOrigin,
    ) -> Result<Option<Input<'static>>, Error> {
        let reader = &input.reader;
        if let Some(reason) = reader.include_context.blocked_reason(self.options) {
            reader.recover_content_at(reason, Preprocessor::conditional_location(ctx, 1));
            self.emit(input, source, line);
            return Ok(None);
        }
        // The provider, permissions and budget always come from the caller.
        let Some(included) = reader.process_include(
            line,
            ctx,
            self.options,
            &self.attributes,
            reader.include_context.clone(),
        )?
        else {
            self.emit(input, source, line);
            return Ok(None);
        };
        self.result.included_files.extend(included.included_files);
        let Some(child) = included.input else {
            if included.synthetic {
                self.emit_directive_content(input, source, line, &included.content, Some(line));
            } else if !included.content.is_empty() {
                self.emit(input, source, &included.content);
                self.next_origin = None;
            }
            return Ok(None);
        };
        if child.line_origins.is_empty() {
            return Ok(None);
        }
        self.chain.push(included.target);
        self.next_origin = None;
        Ok(Some(Input {
            text: Cow::Owned(included.content),
            offset: 0,
            line: 0,
            origin: Some(child.source_origin),
            origins: child.line_origins,
            directives: child.process_directives,
            reader: Preprocessor::nested(&reader.warnings, child.context),
            first_decision: self.result.conditionals.len(),
        }))
    }

    fn emit_directive_content(
        &mut self,
        input: &Input<'_>,
        source: SourceLineOrigin,
        line: &str,
        content: &str,
        include: Option<&str>,
    ) {
        self.next_origin = None;
        self.emit(input, source, content);
        self.next_origin = None;
        if let Some(range) = self.result.source_ranges.last_mut() {
            map_directive_content(range, line, include);
        }
    }

    fn emit(&mut self, input: &Input<'_>, source: SourceLineOrigin, line: &str) {
        let start = self.text.len();
        self.text.push_str(line);
        self.text.push('\n');
        let end = self.text.len();
        let offset = input.reader.include_context.draft_leveloffset;
        if offset != 0 {
            if let Some(previous) = self.result.leveloffset_ranges.last_mut()
                && previous.end_offset == start
                && previous.value == offset
            {
                previous.end_offset = end;
            } else {
                self.result
                    .leveloffset_ranges
                    .push(LeveloffsetRange::new(start, end, offset));
            }
        }
        if self.next_origin == Some(source.line)
            && let Some(previous) = self.result.source_ranges.last_mut()
            && previous.column_shift == source.column_shift
        {
            previous.end_offset = end;
        } else {
            self.result.source_ranges.push(SourceRange {
                start_offset: start,
                end_offset: end,
                start_line: source.line,
                file: input
                    .origin
                    .as_ref()
                    .and_then(SourceOrigin::as_path)
                    .map(ToOwned::to_owned),
                file_chain: self.chain.clone(),
                source_start_offset: source.offset,
                prefix_columns: 0,
                column_shift: source.column_shift,
                include_fallback: None,
            });
        }
        self.next_origin = Some(source.line + 1);
    }
}
