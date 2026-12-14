//! Inline preprocessing rules.

use std::{borrow::Cow, mem::take};

use crate::{
    DocumentAttributes, InlinePassthrough, PassthroughKind, Position, Substitution, Warning,
    WarningKind,
    cursor::{Cursor, SyntaxError},
    document_attribute::{continues_reference_name, starts_reference_name},
    grammar::{
        brackets::escaped_bracket_end, inline_boundaries::check_constrained_opening_boundary,
    },
};

use super::{
    InlinePreprocessorParserState, ProcessedContent, ProcessedKind,
    recognition::{constrained_passthrough_end, constrained_passthrough_start, unprocessed_end},
};

pub(in crate::grammar) fn run<'input>(
    input: &'input str,
    document_attributes: &DocumentAttributes<'input>,
    state: &InlinePreprocessorParserState<'input>,
) -> Result<ProcessedContent<'input>, SyntaxError> {
    Cursor::parse(input, true, |reader| {
        read_run(reader, document_attributes, state)
    })
}

fn read_run<'input>(
    reader: &mut Cursor<'input>,
    document_attributes: &DocumentAttributes<'input>,
    state: &InlinePreprocessorParserState<'input>,
) -> Option<ProcessedContent<'input>> {
    let content = read_processed_text(reader, document_attributes, state)?;
    Some({
        let mut source_map = take(&mut *state.source_map.borrow_mut());
        // Mapping is not read during preprocessing, so sort once after all
        // actions finish.
        source_map
            .replacements
            .sort_by_key(|replacement| replacement.absolute_start);
        ProcessedContent {
            text: content,
            passthroughs: take(&mut *state.passthroughs.borrow_mut()),
            source_map,
            attribute_substitutions: crate::model::substitution::SubstitutionPlan::default(),
        }
    })
}

pub(in crate::grammar::inline_preprocessor) fn content<'input>(
    input: &'input str,
    document_attributes: &DocumentAttributes<'input>,
    state: &InlinePreprocessorParserState<'input>,
) -> Result<String, SyntaxError> {
    Cursor::parse(input, true, |reader| {
        read_content(reader, document_attributes, state)
    })
}

fn read_content<'input>(
    reader: &mut Cursor<'input>,
    document_attributes: &DocumentAttributes<'input>,
    state: &InlinePreprocessorParserState<'input>,
) -> Option<String> {
    let text = read_processed_text(reader, document_attributes, state)?;
    Some(text.into_owned())
}

// Most references produce just one piece. Keep it as-is, and append
// subsequent pieces in place instead of collecting strings to join.
fn read_processed_text<'input>(
    reader: &mut Cursor<'input>,
    document_attributes: &DocumentAttributes<'input>,
    state: &InlinePreprocessorParserState<'input>,
) -> Option<Cow<'input, str>> {
    let mut output = read_inlines(reader, document_attributes, state)?;
    while !reader.rest().is_empty() {
        let part = reader.attempt(|reader| read_inlines(reader, document_attributes, state))?;
        if let Cow::Borrowed(first) = output {
            let mut joined = String::with_capacity(state.input.borrow().len());
            joined.push_str(first);
            output = Cow::Owned(joined);
        }
        output.to_mut().push_str(&part);
    }
    let input = *state.input.borrow();
    Some(if output == input {
        Cow::Borrowed(input)
    } else {
        output
    })
}

pub(in crate::grammar::inline_preprocessor) fn stem_content<'input>(
    input: &'input str,
    document_attributes: &DocumentAttributes<'input>,
    state: &InlinePreprocessorParserState<'input>,
) -> Result<String, SyntaxError> {
    Cursor::parse(input, true, |reader| {
        read_stem_content(reader, document_attributes, state)
    })
}

fn read_stem_content<'input>(
    reader: &mut Cursor<'input>,
    document_attributes: &DocumentAttributes<'input>,
    state: &InlinePreprocessorParserState<'input>,
) -> Option<String> {
    let parts = reader.collect(1, usize::MAX, |reader| {
        reader
            .attempt(|reader| {
                let source = reader.capture(|reader| read_monospace_pattern(reader, state))?;
                Some({
                    state.advance(source);
                    Cow::Borrowed(source)
                })
            })
            .or_else(|| {
                reader.attempt(|reader| {
                    let text = read_escaped_passthrough(reader, document_attributes, state)?;
                    Some(Cow::Owned(text))
                })
            })
            .or_else(|| {
                reader.attempt(|reader| {
                    let text = read_passthrough(reader, state)?;
                    Some(Cow::Owned(text))
                })
            })
            .or_else(|| {
                let source = read_stem_text(reader, state)?;
                Some(Cow::Borrowed(source))
            })
    })?;
    Some({
        let mut output = String::with_capacity(parts.iter().map(|part| part.len()).sum());
        for part in parts {
            output.push_str(&part);
        }
        output
    })
}

// Attribute references and their escapes are formula text in this context.
fn read_stem_text<'input>(
    reader: &mut Cursor<'input>,
    state: &InlinePreprocessorParserState<'input>,
) -> Option<&'input str> {
    let source = reader.capture(|reader| {
        reader.skip(1, usize::MAX, |reader| {
            reader
                .attempt(|reader| {
                    reader.skip(1, usize::MAX, |reader| {
                        reader.character(
                            |c| !matches!(c, '+' | '`' | 'p' | '\\'),
                            "[^'+' | '`' | 'p' | '\\\\']",
                        )
                    })
                })
                .or_else(|| {
                    reader.absent(|reader| {
                        reader
                            .attempt(|reader| read_escaped_passthrough_pattern(reader, state))
                            .or_else(|| {
                                reader.attempt(|reader| {
                                    read_passthrough_pattern(reader, state, false)
                                })
                            })
                            .or_else(|| read_monospace_pattern(reader, state).map(|_| ()))
                    })?;
                    reader.any()?;
                    Some(())
                })
        })
    })?;
    Some({
        state.advance(source);
        source
    })
}

fn read_inlines<'input>(
    reader: &mut Cursor<'input>,
    document_attributes: &DocumentAttributes<'input>,
    state: &InlinePreprocessorParserState<'input>,
) -> Option<Cow<'input, str>> {
    reader
        .attempt(|reader| {
            reader.quiet(|reader| {
                reader
                    .attempt(|reader| {
                        let text = reader
                            .attempt(|reader| read_inherited_attribute(reader, state))
                            .or_else(|| {
                                reader.attempt(|reader| {
                                    // Run each group only at a possible opening byte. Preserve
                                    // counter precedence and check escaped passthroughs first.
                                    reader.ahead(|reader| {
                                        reader.character(|c| matches!(c, '{'), "['{']")
                                    })?;
                                    reader
                                        .attempt(|reader| read_counter_reference(reader, state))
                                        .or_else(|| {
                                            reader.attempt(|reader| {
                                                read_attribute_reference(
                                                    reader,
                                                    document_attributes,
                                                    state,
                                                )
                                            })
                                        })
                                        .or_else(|| {
                                            read_escaped_attribute_reference(
                                                reader,
                                                document_attributes,
                                                state,
                                            )
                                        })
                                })
                            })
                            .or_else(|| {
                                reader.attempt(|reader| {
                                    reader.ahead(|reader| {
                                        reader.character(|c| matches!(c, '\\'), "['\\\\']")
                                    })?;
                                    reader
                                        .attempt(|reader| {
                                            read_escaped_passthrough(
                                                reader,
                                                document_attributes,
                                                state,
                                            )
                                        })
                                        .or_else(|| {
                                            read_escaped_attribute_reference(
                                                reader,
                                                document_attributes,
                                                state,
                                            )
                                        })
                                })
                            })
                            .or_else(|| {
                                reader.attempt(|reader| {
                                    reader.ahead(|reader| {
                                        reader.character(
                                            |c| matches!(c, 'a' | 'l' | 's'),
                                            "['a' | 'l' | 's']",
                                        )
                                    })?;
                                    reader
                                        .attempt(|reader| {
                                            read_unsupported_stem_macro(reader, state)
                                        })
                                        .or_else(|| {
                                            read_stem_macro(reader, document_attributes, state)
                                        })
                                })
                            })
                            .or_else(|| {
                                reader.attempt(|reader| {
                                    read_kbd_macro(reader, document_attributes, state)
                                })
                            })
                            .or_else(|| {
                                reader.attempt(|reader| {
                                    read_monospace(reader, document_attributes, state)
                                })
                            })
                            .or_else(|| read_passthrough(reader, state))?;
                        Some(Cow::Owned(text))
                    })
                    .or_else(|| {
                        let text = read_unprocessed_text(reader, document_attributes, state)?;
                        Some(Cow::Borrowed(text))
                    })
            })
        })
        .or_else(|| reader.reject("inlines parser failed"))
}

// Formatting and labels reparse expanded text. Copy inherited values
// without expanding their references or extracting their passthroughs again.
fn read_inherited_attribute<'input>(
    reader: &mut Cursor<'input>,
    state: &InlinePreprocessorParserState<'input>,
) -> Option<String> {
    let text = reader.scan(|input, pos| {
        let absolute = pos + state.substring_start_offset.get();
        // Inherited ranges can extend past trimmed labels; never match zero bytes at EOF.
        match state
            .attribute_value_ranges
            .iter()
            .find(|range| pos < input.len() && range.contains(&absolute))
        {
            Some(range) => {
                let end = (range.end - state.substring_start_offset.get()).min(input.len());
                Some((end, &input[pos..end]))
            }
            None => None,
        }
    })?;
    Some({
        state.advance(text);
        text.into()
    })
}

// Check code boundaries before deferring attributes to the nested parse.
// Earlier attributes still expand before the final code boundary is checked.
fn read_monospace<'input>(
    reader: &mut Cursor<'input>,
    document_attributes: &DocumentAttributes<'input>,
    state: &InlinePreprocessorParserState<'input>,
) -> Option<String> {
    let span = read_monospace_pattern(reader, state)?;
    reader.check((|| {
        let (text, width) = span;
        tracing::debug!(input_len = text.len(), "monospace matched");
        if state.defer_monospace {
            state.advance(text);
            return Ok(text.into());
        }

        let inner = &text[width..text.len() - width];
        let marker = &text[..width];
        let end = state.get_offset() + text.len();
        state.advance_by(width);
        // Passthroughs use code-local boundaries: `+{name}+` must stay
        // protected while ordinary references expand before quotes.
        let saved_input = state.input.replace(inner);
        let saved_start = state.substring_start_offset.replace(state.get_offset());
        let result = self::content(inner, document_attributes, state);
        state.input.replace(saved_input);
        state.substring_start_offset.set(saved_start);
        state.current_offset.set(end);
        result
            .map(|content| format!("{marker}{content}{marker}"))
            .map_err(|_| "could not preprocess code content")
    })())
}

fn read_kbd_macro<'input>(
    reader: &mut Cursor<'input>,
    document_attributes: &DocumentAttributes<'input>,
    state: &InlinePreprocessorParserState<'input>,
) -> Option<String> {
    let source = reader.capture(|reader| read_kbd_macro_pattern(reader))?;
    reader.check(state.preprocess_keyboard(source, document_attributes))
}

fn read_unsupported_stem_macro<'input>(
    reader: &mut Cursor<'input>,
    state: &InlinePreprocessorParserState<'input>,
) -> Option<String> {
    reader
        .ahead(|reader| reader.character(|c| matches!(c, 'l' | 'a' | 's'), "['l' | 'a' | 's']"))?;
    let start = read_position(state);
    let source = reader.capture(|reader| read_unsupported_stem_macro_pattern(reader, state))?;
    Some(state.recover_stem_substitutions(source, start))
}

fn read_unsupported_stem_macro_pattern<'input>(
    reader: &mut Cursor<'input>,
    state: &InlinePreprocessorParserState<'input>,
) -> Option<()> {
    reader
        .ahead(|reader| reader.character(|c| matches!(c, 'l' | 'a' | 's'), "['l' | 'a' | 's']"))?;
    reader.ahead(|reader| {
        reader
            .literal("latexmath:")
            .or_else(|| reader.literal("asciimath:"))
            .or_else(|| reader.literal("stem:"))
    })?;
    read_check_macros(reader, state)?;
    {
        let start = reader.pos;
        reader.check({
            (!state.input.borrow()[..start].ends_with('\\'))
                .then_some(())
                .ok_or("escaped STEM macro")
        })
    }?;
    reader
        .literal("latexmath")
        .or_else(|| reader.literal("asciimath"))
        .or_else(|| reader.literal("stem"))?;
    reader.literal(":")?;
    reader.skip(1, usize::MAX, |reader| {
        reader.character(
            |c| matches!(c,'a'..='z' | 'A'..='Z' | ',' | '+' | '-' | '_'),
            "['a'..='z' | 'A'..='Z' | ',' | '+' | '-' | '_']",
        )
    })?;
    reader.literal("[")?;
    read_balanced_bracket_content(reader)?;
    reader.literal("]")?;
    Some(())
}

fn read_stem_macro<'input>(
    reader: &mut Cursor<'input>,
    document_attributes: &DocumentAttributes<'input>,
    state: &InlinePreprocessorParserState<'input>,
) -> Option<String> {
    let source = reader.capture(|reader| read_stem_macro_pattern(reader, state))?;
    reader.check(state.preprocess_stem(source, document_attributes))
}

// Recognize unsupported counter references, remove them, and return a warning.
fn read_counter_reference<'input>(
    reader: &mut Cursor<'input>,
    state: &InlinePreprocessorParserState<'input>,
) -> Option<String> {
    reader.ahead(|reader| read_counter_reference_pattern(reader, state))?;
    let start = reader.pos;
    let start_offset = read_byte_offset(state);
    reader.literal("{")?;
    let counter_type = reader.capture(|reader| {
        reader
            .literal("counter2")
            .or_else(|| reader.literal("counter"))
    })?;
    reader.literal(":")?;
    let name = reader.capture(|reader| {
        reader.skip(1, usize::MAX, |reader| {
            reader.character(
                |c| matches!(c,'a'..='z' | 'A'..='Z' | '0'..='9' | '_' | '-'),
                "['a'..='z' | 'A'..='Z' | '0'..='9' | '_' | '-']",
            )
        })
    })?;
    reader.attempt(|reader| {
        reader.literal(":")?;
        reader.skip(1, usize::MAX, |reader| {
            reader.character(
                |c| matches!(c,'a'..='z' | 'A'..='Z' | '0'..='9'),
                "['a'..='z' | 'A'..='Z' | '0'..='9']",
            )
        })?;
        Some(())
    });
    reader.literal("}")?;
    let end = reader.pos;
    Some({
        let end_offset = start_offset + end - start;
        let source_location = state.source_location_for(start_offset, end_offset);
        state.add_warning(Warning::new(
            WarningKind::UnsupportedCounter {
                reference: format!("{{{counter_type}:{name}}}"),
            },
            Some(source_location),
        ));

        // Removed counters still occupy source bytes in later labels and diagnostics.
        state.source_map.borrow_mut().add_replacement(
            start_offset,
            end_offset,
            0,
            ProcessedKind::Attribute,
        );
        state.advance_by(end - start);
        String::new()
    })
}

fn read_escaped_attribute_reference<'input>(
    reader: &mut Cursor<'input>,
    document_attributes: &DocumentAttributes<'input>,
    state: &InlinePreprocessorParserState<'input>,
) -> Option<String> {
    reader.ahead(|reader| reader.character(|c| matches!(c, '\\' | '{'), "['\\\\' | '{']"))?;
    let start = read_position(state);
    let source = reader.capture(|reader| {
        read_escaped_attribute_reference_pattern(reader, document_attributes, state)
    })?;
    Some({
        let location = state.calculate_location(start, source, 0);
        let text = if state.attributes_enabled.get() {
            let text = source.strip_prefix('\\').unwrap_or(source);
            if let Some(prefix) = text.strip_suffix("\\}") {
                state.arena.alloc_str(&format!("{prefix}}}"))
            } else {
                text
            }
        } else {
            source
        };
        let index = state.pass_found_count.get();
        let placeholder = format!("���{index}���");
        state.passthroughs.borrow_mut().push(InlinePassthrough {
            attribute_fragments: Box::default(),
            text: Some(text.into()),
            substitutions: vec![Substitution::SpecialChars],
            location: location.clone(),
            kind: PassthroughKind::AttributeRef,
        });
        state.source_map.borrow_mut().add_replacement(
            location.absolute_start,
            location.absolute_end,
            placeholder.len(),
            ProcessedKind::Escape,
        );
        state.pass_found_count.set(index + 1);
        placeholder
    })
}

// Escape recognition and the text lookahead must consume the same span.
// Opening escapes also stay literal when attribute substitutions are disabled.
fn read_escaped_attribute_reference_pattern<'input>(
    reader: &mut Cursor<'input>,
    document_attributes: &DocumentAttributes<'input>,
    state: &InlinePreprocessorParserState<'input>,
) -> Option<()> {
    reader
        .attempt(|reader| {
            reader.literal("\\{")?;
            reader
                .attempt(|reader| read_counter_body_pattern(reader))
                .or_else(|| read_attribute_name_pattern(reader, document_attributes))?;
            reader.literal("}")?;
            Some(())
        })
        .or_else(|| {
            reader.attempt(|reader| reader.literal("\\"));
            reader.literal("{")?;
            reader
                .attempt(|reader| read_counter_body_pattern(reader))
                .or_else(|| read_attribute_name_pattern(reader, document_attributes))?;
            reader.literal("\\}")?;
            reader.check(
                state
                    .attributes_enabled
                    .get()
                    .then_some(())
                    .ok_or("attribute substitutions disabled"),
            )
        })
}

fn read_attribute_reference<'input>(
    reader: &mut Cursor<'input>,
    document_attributes: &DocumentAttributes<'input>,
    state: &InlinePreprocessorParserState<'input>,
) -> Option<String> {
    reader.ahead(|reader| reader.literal("{"))?;
    let start = read_position(state);
    reader.literal("{")?;
    let attribute_name = read_attribute_name(reader, document_attributes, state)?;
    reader.literal("}")?;
    Some({
        let location = state.calculate_location(start, attribute_name, 2);
        state.expand_attribute_reference(attribute_name, location, document_attributes)
    })
}

fn read_attribute_name<'input>(
    reader: &mut Cursor<'input>,
    document_attributes: &DocumentAttributes<'input>,
    state: &InlinePreprocessorParserState<'input>,
) -> Option<&'input str> {
    let _start = read_position(state);
    reader.capture(|reader| read_attribute_name_pattern(reader, document_attributes))
}

// Disabled passthroughs are ordinary text: neither extraction nor its
// lookahead may hide references from the enclosing attribute stage.
fn read_check_macros<'input>(
    reader: &mut Cursor<'input>,
    state: &InlinePreprocessorParserState<'input>,
) -> Option<()> {
    reader.check(state.macros_enabled.then_some(()).ok_or("macros disabled"))
}

fn read_escaped_passthrough<'input>(
    reader: &mut Cursor<'input>,
    document_attributes: &DocumentAttributes<'input>,
    state: &InlinePreprocessorParserState<'input>,
) -> Option<String> {
    reader.ahead(|reader| reader.literal("\\"))?;
    read_check_macros(reader, state)?;
    reader
        .attempt(|reader| {
            reader.literal("\\")?;
            let source = reader.capture(|reader| read_pass_macro_pattern(reader))?;
            Some({
                let start = state.get_offset();
                let expanded =
                    state.extract_single_passthroughs(source, start + 1, document_attributes);
                state.current_offset.set(start + source.len() + 1);
                format!("\\{expanded}")
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.literal("\\")?;
                let source = reader.capture(|reader| {
                    reader.literal("+++")?;
                    reader.skip(1, usize::MAX, |reader| {
                        reader.absent(|reader| reader.literal("+++"))?;
                        reader.any()?;
                        Some(())
                    })?;
                    reader.literal("+++")?;
                    Some(())
                })?;
                Some(state.expand_escaped_passthrough(source, document_attributes, true))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.literal("\\")?;
                let source = reader.capture(|reader| {
                    reader.literal("++")?;
                    reader.skip(1, usize::MAX, |reader| {
                        reader.absent(|reader| reader.literal("++"))?;
                        reader.any()?;
                        Some(())
                    })?;
                    reader.literal("++")?;
                    Some(())
                })?;
                Some(state.expand_escaped_passthrough(source, document_attributes, true))
            })
        })
        .or_else(|| {
            reader.literal("\\")?;
            let source = read_single_plus_pattern(reader, true)?;
            Some(state.expand_escaped_passthrough(source, document_attributes, false))
        })
}

fn read_passthrough<'input>(
    reader: &mut Cursor<'input>,
    state: &InlinePreprocessorParserState<'input>,
) -> Option<String> {
    reader
        .attempt(|reader| {
            reader.quiet(|reader| {
                reader
                    .ahead(|reader| reader.character(|c| matches!(c, '+' | 'p'), "['+' | 'p']"))?;
                reader.ahead(|reader| reader.literal("+").or_else(|| reader.literal("pass:")))?;
                read_check_macros(reader, state)?;
                reader
                    .attempt(|reader| read_triple_plus_passthrough(reader, state))
                    .or_else(|| {
                        reader.attempt(|reader| read_double_plus_passthrough(reader, state))
                    })
                    .or_else(|| {
                        reader.attempt(|reader| read_single_plus_passthrough(reader, state))
                    })
                    .or_else(|| read_pass_macro(reader, state))
            })
        })
        .or_else(|| reader.reject("passthrough parser failed"))
}

fn read_single_plus_passthrough<'input>(
    reader: &mut Cursor<'input>,
    state: &InlinePreprocessorParserState<'input>,
) -> Option<String> {
    let start = read_position(state);
    let source = read_single_plus_pattern(reader, false)?;
    Some({
        let content = &source[1..source.len() - 1];
        let location = state.calculate_location(start, content, 2);
        state.passthroughs.borrow_mut().push(InlinePassthrough {
            attribute_fragments: Box::default(),
            text: Some(content.into()),
            substitutions: vec![Substitution::SpecialChars],
            location: location.clone(),
            kind: PassthroughKind::Single,
        });
        let new_content = format!(
            "\u{FFFD}\u{FFFD}\u{FFFD}{}\u{FFFD}\u{FFFD}\u{FFFD}",
            state.pass_found_count.get()
        );
        state.source_map.borrow_mut().add_replacement(
            location.absolute_start,
            location.absolute_end,
            new_content.len(),
            ProcessedKind::Passthrough,
        );
        state.pass_found_count.set(state.pass_found_count.get() + 1);
        new_content
    })
}

fn read_double_plus_passthrough<'input>(
    reader: &mut Cursor<'input>,
    state: &InlinePreprocessorParserState<'input>,
) -> Option<String> {
    let start = read_position(state);
    reader.literal("++")?;
    let content = reader.capture(|reader| {
        reader.skip(1, usize::MAX, |reader| {
            reader.absent(|reader| reader.literal("++"))?;
            reader.any()?;
            Some(())
        })
    })?;
    reader.literal("++")?;
    Some({
        let location = state.calculate_location(start, content, 4);
        state.passthroughs.borrow_mut().push(InlinePassthrough {
            attribute_fragments: Box::default(),
            text: Some(content.into()),
            // Converters apply special-character substitution to single and double passthroughs.
            substitutions: vec![Substitution::SpecialChars].into_iter().collect(),
            location: location.clone(),
            kind: PassthroughKind::Double,
        });
        let new_content = format!(
            "\u{FFFD}\u{FFFD}\u{FFFD}{}\u{FFFD}\u{FFFD}\u{FFFD}",
            state.pass_found_count.get()
        );

        state.source_map.borrow_mut().add_replacement(
            location.absolute_start,
            location.absolute_end,
            new_content.len(),
            ProcessedKind::Passthrough,
        );
        state.pass_found_count.set(state.pass_found_count.get() + 1);
        new_content
    })
}

fn read_triple_plus_passthrough<'input>(
    reader: &mut Cursor<'input>,
    state: &InlinePreprocessorParserState<'input>,
) -> Option<String> {
    let start = read_position(state);
    reader.literal("+++")?;
    let content = reader.capture(|reader| {
        reader.skip(1, usize::MAX, |reader| {
            reader.absent(|reader| reader.literal("+++"))?;
            reader.any()?;
            Some(())
        })
    })?;
    reader.literal("+++")?;
    Some({
        let location = state.calculate_location(start, content, 6);
        state.passthroughs.borrow_mut().push(InlinePassthrough {
            attribute_fragments: Box::default(),
            text: Some(content.into()),
            substitutions: Vec::new(),
            location: location.clone(),
            kind: PassthroughKind::Triple,
        });
        let new_content = format!(
            "\u{FFFD}\u{FFFD}\u{FFFD}{}\u{FFFD}\u{FFFD}\u{FFFD}",
            state.pass_found_count.get()
        );

        state.source_map.borrow_mut().add_replacement(
            location.absolute_start,
            location.absolute_end,
            new_content.len(),
            ProcessedKind::Passthrough,
        );
        state.pass_found_count.set(state.pass_found_count.get() + 1);
        new_content
    })
}

fn read_pass_macro<'input>(
    reader: &mut Cursor<'input>,
    state: &InlinePreprocessorParserState<'input>,
) -> Option<String> {
    let start = read_position(state);
    let full = reader.capture(|reader| read_pass_macro_pattern(reader))?;
    Some(state.extract_pass_macro(full, start))
}

// An escaped closing bracket belongs to the content, even after another
// backslash. Share this boundary with extraction and its lookaheads.
fn read_pass_macro_pattern(reader: &mut Cursor<'_>) -> Option<()> {
    reader.literal("pass:")?;
    {
        let mut first = true;
        reader.skip(0, usize::MAX, |reader| {
            if !first {
                reader.literal(",")?;
            }
            first = false;
            read_substitution_value(reader)
        })
    }?;
    reader.literal("[")?;
    reader.skip(0, usize::MAX, |reader| {
        reader.literal("\\]").or_else(|| {
            reader
                .character(|c| !matches!(c, ']'), "[^']']")
                .map(|_| ())
        })
    })?;
    reader.literal("]")?;
    Some(())
}

fn read_substitution_value<'input>(reader: &mut Cursor<'input>) -> Option<&'input str> {
    reader.capture(|reader| {
        reader.skip(1, usize::MAX, |reader| {
            reader.character(
                |c| matches!(c,'a'..='z' | 'A'..='Z' | '0'..='9' | '_'),
                "['a'..='z' | 'A'..='Z' | '0'..='9' | '_']",
            )
        })
    })
}

fn read_unprocessed_text<'input>(
    reader: &mut Cursor<'input>,
    document_attributes: &DocumentAttributes<'input>,
    state: &InlinePreprocessorParserState<'input>,
) -> Option<&'input str> {
    let text = reader.capture(|reader| {
        reader.skip(1, usize::MAX, |reader| {
            reader
                .attempt(|reader| {
                    reader.scan(|input, start| {
                        let end = unprocessed_end(input, start);
                        if end > start { Some((end, ())) } else { None }
                    })
                })
                .or_else(|| reader.attempt(|reader| read_stem_literal_pattern(reader, state)))
                .or_else(|| {
                    reader.absent(|reader| {
                        reader
                            .attempt(|reader| read_unsupported_stem_macro_pattern(reader, state))
                            .or_else(|| {
                                reader.attempt(|reader| read_stem_macro_pattern(reader, state))
                            })
                            .or_else(|| {
                                reader.attempt(|reader| {
                                    read_escaped_passthrough_pattern(reader, state)
                                })
                            })
                            .or_else(|| {
                                reader.attempt(|reader| {
                                    read_escaped_attribute_reference_pattern(
                                        reader,
                                        document_attributes,
                                        state,
                                    )
                                })
                            })
                            .or_else(|| {
                                reader.attempt(|reader| {
                                    read_passthrough_pattern(reader, state, false)
                                })
                            })
                            .or_else(|| {
                                reader
                                    .attempt(|reader| read_counter_reference_pattern(reader, state))
                            })
                            .or_else(|| {
                                reader.attempt(|reader| {
                                    read_attribute_reference_pattern(reader, document_attributes)
                                })
                            })
                            .or_else(|| reader.attempt(|reader| read_kbd_macro_pattern(reader)))
                            .or_else(|| read_monospace_pattern(reader, state).map(|_| ()))
                    })?;
                    reader.any()?;
                    Some(())
                })
        })
    })?;
    Some({
        state.advance(text);
        text
    })
}

// Copy simple formulas with the surrounding text to avoid extra allocations.
// Formulas with passthroughs use the normal extraction rules instead.
fn read_stem_literal_pattern<'input>(
    reader: &mut Cursor<'input>,
    state: &InlinePreprocessorParserState<'input>,
) -> Option<()> {
    let source = reader.capture(|reader| read_stem_macro_pattern(reader, state))?;
    reader.check({
        (!source.contains(['+', '`']) && !source.contains("pass:"))
            .then_some(())
            .ok_or("STEM content needs passthrough extraction")
    })
}

fn read_stem_macro_pattern<'input>(
    reader: &mut Cursor<'input>,
    state: &InlinePreprocessorParserState<'input>,
) -> Option<()> {
    reader
        .ahead(|reader| reader.character(|c| matches!(c, 'l' | 'a' | 's'), "['l' | 'a' | 's']"))?;
    reader.ahead(|reader| {
        reader
            .literal("latexmath:[")
            .or_else(|| reader.literal("asciimath:["))
            .or_else(|| reader.literal("stem:["))
    })?;
    {
        read_check_macros(reader, state)?;
        reader.check(
            state
                .attributes_enabled
                .get()
                .then_some(())
                .ok_or("STEM attributes already protected"),
        )
    }?;
    {
        let start = reader.pos;
        reader.check({
            (!state.input.borrow()[..start].ends_with('\\'))
                .then_some(())
                .ok_or("escaped STEM macro")
        })
    }?;
    reader
        .literal("latexmath")
        .or_else(|| reader.literal("asciimath"))
        .or_else(|| reader.literal("stem"))?;
    reader.literal(":[")?;
    reader.skip(0, usize::MAX, |reader| {
        reader
            .attempt(|reader| read_escaped_passthrough_pattern(reader, state))
            .or_else(|| reader.attempt(|reader| read_passthrough_pattern(reader, state, false)))
            .or_else(|| reader.literal("\\\\"))
            .or_else(|| {
                reader.attempt(|reader| {
                    reader.literal("\\")?;
                    reader.character(|c| matches!(c, '[' | ']'), "['[' | ']']")?;
                    Some(())
                })
            })
            .or_else(|| {
                reader.attempt(|reader| {
                    reader.skip(1, usize::MAX, |reader| {
                        reader.character(
                            |c| !matches!(c, ']' | '\\' | '+' | 'p'),
                            "[^(']' | '\\\\' | '+' | 'p')]",
                        )
                    })
                })
            })
            .or_else(|| reader.literal("\\"))
            .or_else(|| {
                reader
                    .character(|c| matches!(c, '+' | 'p'), "['+' | 'p']")
                    .map(|_| ())
            })
    })?;
    reader.literal("]")?;
    Some(())
}

// Pattern for counter references: {counter:name} or {counter:name:initial} or {counter2:...}
fn read_counter_reference_pattern<'input>(
    reader: &mut Cursor<'input>,
    state: &InlinePreprocessorParserState<'input>,
) -> Option<()> {
    reader.literal("{")?;
    read_counter_body_pattern(reader)?;
    reader.literal("}")?;
    reader.check(
        state
            .attributes_enabled
            .get()
            .then_some(())
            .ok_or("attribute substitutions disabled"),
    )
}

fn read_counter_body_pattern(reader: &mut Cursor<'_>) -> Option<()> {
    reader
        .literal("counter2")
        .or_else(|| reader.literal("counter"))?;
    reader.literal(":")?;
    reader.skip(1, usize::MAX, |reader| {
        reader.character(
            |c| matches!(c,'a'..='z' | 'A'..='Z' | '0'..='9' | '_' | '-'),
            "['a'..='z' | 'A'..='Z' | '0'..='9' | '_' | '-']",
        )
    })?;
    reader.attempt(|reader| {
        reader.literal(":")?;
        reader.skip(1, usize::MAX, |reader| {
            reader.character(
                |c| matches!(c,'a'..='z' | 'A'..='Z' | '0'..='9'),
                "['a'..='z' | 'A'..='Z' | '0'..='9']",
            )
        })?;
        Some(())
    });
    Some(())
}

fn read_attribute_reference_pattern<'input>(
    reader: &mut Cursor<'input>,
    document_attributes: &DocumentAttributes<'input>,
) -> Option<()> {
    reader.literal("{")?;
    read_attribute_name_pattern(reader, document_attributes)?;
    reader.literal("}")?;
    Some(())
}

// As in Asciidoctor, a name starts with a word character and continues
// with word characters and `-`.
fn read_attribute_name_pattern<'input>(
    reader: &mut Cursor<'input>,
    document_attributes: &DocumentAttributes<'input>,
) -> Option<()> {
    reader.character(
        |c| starts_reference_name(c, document_attributes.reference_mode()),
        "[c if starts_reference_name(c, document_attributes.reference_mode())]",
    )?;
    reader.skip(0, usize::MAX, |reader| {
        reader.character(
            |c| continues_reference_name(c, document_attributes.reference_mode()),
            "[c if continues_reference_name(c, document_attributes.reference_mode())]",
        )
    })?;
    Some(())
}

fn read_kbd_macro_pattern(reader: &mut Cursor<'_>) -> Option<()> {
    reader.literal("kbd:[")?;
    read_balanced_bracket_content(reader)?;
    reader.literal("]")?;
    Some(())
}

fn read_balanced_bracket_content(reader: &mut Cursor<'_>) -> Option<()> {
    reader.scan(|input, start| escaped_bracket_end(input, start).map(|end| (end, ())))
}

fn read_monospace_pattern<'input>(
    reader: &mut Cursor<'input>,
    state: &InlinePreprocessorParserState<'input>,
) -> Option<(&'input str, usize)> {
    reader
        .attempt(|reader| {
            let text = reader.capture(|reader| {
                reader.ahead(|reader| reader.literal("``"))?;
                reader
                    .attempt(|reader| read_attributes_before_quotes(reader, state))
                    .or_else(|| read_unescaped_code_start(reader, state))?;
                reader.literal("``")?;
                reader.skip(1, usize::MAX, |reader| {
                    reader.absent(|reader| reader.literal("``"))?;
                    reader.any()?;
                    Some(())
                })?;
                reader.literal("``")?;
                Some(())
            })?;
            Some((text, 2))
        })
        .or_else(|| {
            let text = reader.capture(|reader| {
                reader.ahead(|reader| reader.literal("`"))?;
                reader
                    .attempt(|reader| {
                        read_attributes_before_quotes(reader, state)?;
                        reader.literal("`")?;
                        reader.character(
                            |c| !matches!(c, '`' | ' ' | '\t' | '\n'),
                            "[^('`' | ' ' | '\\t' | '\\n')]",
                        )?;
                        reader.until(0, "[^'`']", |bytes| memchr::memchr(b'`', bytes))?;
                        reader.literal("`")?;
                        Some(())
                    })
                    .or_else(|| {
                        read_unescaped_code_start(reader, state)?;
                        {
                            let start = reader.pos;
                            reader.check({
                                check_constrained_opening_boundary(
                                    start,
                                    state.input.borrow().as_bytes(),
                                    None,
                                    b'`',
                                )
                                .then_some(())
                                .ok_or("code opening boundary")
                            })
                        }?;
                        reader.literal("`")?;
                        reader.absent(|reader| {
                            reader.character(
                                |c| matches!(c, ' ' | '\t'..='\r'),
                                "[' ' | '\\t'..='\\r']",
                            )
                        })?;
                        reader.any()?;
                        reader.skip(0, usize::MAX, |reader| {
                            reader.absent(|reader| read_monospace_close(reader, state))?;
                            reader.any()?;
                            Some(())
                        })?;
                        read_monospace_close(reader, state)?;
                        Some(())
                    })?;
                Some(())
            })?;
            Some((text, 1))
        })
}

fn read_attributes_before_quotes<'input>(
    reader: &mut Cursor<'input>,
    state: &InlinePreprocessorParserState<'input>,
) -> Option<()> {
    reader.check(
        (!state.defer_monospace)
            .then_some(())
            .ok_or("attributes precede quotes"),
    )
}

fn read_unescaped_code_start<'input>(
    reader: &mut Cursor<'input>,
    state: &InlinePreprocessorParserState<'input>,
) -> Option<()> {
    let start = reader.pos;
    reader.check({
        (!state.input.borrow()[..start]
            .trim_end_matches('`')
            .ends_with('\\'))
        .then_some(())
        .ok_or("escaped code delimiter")
    })
}

// Skip invalid closing candidates so passthroughs stay inside the code
// scope selected by the inline parser. Lookahead uses this same rule.
fn read_monospace_close<'input>(
    reader: &mut Cursor<'input>,
    state: &InlinePreprocessorParserState<'input>,
) -> Option<()> {
    let close = reader.pos;
    reader.literal("`")?;
    let after = reader.pos;
    reader.check({
        let input = state.input.borrow();
        let trailing_space = input
            .as_bytes()
            .get(close.saturating_sub(1))
            .is_some_and(|byte| matches!(byte, b' ' | b'\t'..=b'\r'));
        let valid_follow = input[after..]
            .chars()
            .next()
            .is_none_or(|ch| !ch.is_alphanumeric() && !matches!(ch, '_' | '`' | '\'' | '"'));
        (!trailing_space && valid_follow)
            .then_some(())
            .ok_or("code closing boundary")
    })
}

// Extraction and lookahead must reject the same candidates without advancing
// source offsets, so invalid spans leave references and later pluses visible.
fn read_single_plus_pattern<'input>(
    reader: &mut Cursor<'input>,
    escaped: bool,
) -> Option<&'input str> {
    reader.scan(|input, position| {
        let previous = input[..position].chars().next_back();
        // An explicit escape bypasses the opening context, even after a word;
        // content edges and the closing boundary still determine its extent.
        if input.as_bytes().get(position) != Some(&b'+')
            || (!escaped && !constrained_passthrough_start(previous))
        {
            return None;
        }
        constrained_passthrough_end(input, position).map(|end| (end + 1, &input[position..=end]))
    })
}

fn read_passthrough_pattern<'input>(
    reader: &mut Cursor<'input>,
    state: &InlinePreprocessorParserState<'input>,
    escaped: bool,
) -> Option<()> {
    reader.ahead(|reader| reader.character(|c| matches!(c, '+' | 'p'), "['+' | 'p']"))?;
    reader.ahead(|reader| reader.literal("+").or_else(|| reader.literal("pass:")))?;
    read_check_macros(reader, state)?;
    reader
        .attempt(|reader| {
            reader.literal("+++")?;
            reader.skip(1, usize::MAX, |reader| {
                reader.absent(|reader| reader.literal("+++"))?;
                reader.any()?;
                Some(())
            })?;
            reader.literal("+++")?;
            Some(())
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.literal("++")?;
                reader.skip(1, usize::MAX, |reader| {
                    reader.absent(|reader| reader.literal("++"))?;
                    reader.any()?;
                    Some(())
                })?;
                reader.literal("++")?;
                Some(())
            })
        })
        .or_else(|| reader.attempt(|reader| read_single_plus_pattern(reader, escaped).map(|_| ())))
        .or_else(|| read_pass_macro_pattern(reader))?;
    Some(())
}

fn read_escaped_passthrough_pattern<'input>(
    reader: &mut Cursor<'input>,
    state: &InlinePreprocessorParserState<'input>,
) -> Option<()> {
    reader.literal("\\")?;
    read_passthrough_pattern(reader, state, true)?;
    Some(())
}

fn read_position(state: &InlinePreprocessorParserState<'_>) -> Position {
    state.get_position()
}

fn read_byte_offset(state: &InlinePreprocessorParserState<'_>) -> usize {
    state.get_offset()
}
