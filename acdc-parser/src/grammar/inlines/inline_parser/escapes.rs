use super::{
    Cursor, Footnote, IndexTermSegment, InlineNode, InlineRules, ParserState, Plain, Raw,
    Substitution,
    anchors::read_inline_anchor_match,
    escaped_bracket_end,
    hyperlinks::{
        read_cross_reference_macro_match, read_cross_reference_shorthand_match,
        read_inline_icon_match, read_inline_image_match, read_inline_stem_match,
        read_link_macro_match,
    },
    index::read_index_term_match,
    macro_token_allowed, parse_footnote_content,
    passthroughs::read_inline_pass_match,
    registration_source, structural_token_allowed,
    tokens::{read_bare_url, read_id},
    ui_macros::{
        read_inline_button_match, read_inline_implicit_menu_match, read_inline_keyboard_match,
        read_inline_menu_match,
    },
    urls::{
        read_check_autolinks, read_check_catalog_escape, read_check_index_terms,
        read_check_macro_escape, read_check_macros, read_check_quotes, read_mailto_macro_match,
        read_url_macro_match, read_url_macro_syntax,
    },
};

// Escaped superscript/subscript rule - matches \^content^ or \~content~.
//
// Produces Plain with empty substitutions so the content:
// 1. Gets HTML escaped by the converter (security)
// 2. Doesn't get re-parsed as formatting (no Quotes in substitutions)
//
// Only matches when there's a complete pattern (content with no spaces
// followed by closing marker).
pub(super) fn read_escaped_superscript_subscript<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let span_start = reader.pos;
    read_check_catalog_escape(reader, state)?;
    read_check_quotes(reader, state)?;
    reader.literal("\\")?;
    let content = read_escaped_super_sub_pattern(reader, state)?;
    let span_end = reader.pos;
    Some({
        InlineNode::Plain(Plain {
            content: content.into(),
            location: state.create_location(
                span_start + state.inline_ctx.offset,
                span_end + state.inline_ctx.offset,
            ),
            escaped: true,
        })
    })
}

// Match escaped superscript (^content^) or subscript (~content~) pattern.
fn read_escaped_super_sub_pattern<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<&'input str> {
    reader
        .attempt(|reader| {
            reader.literal("^")?;
            let inner = reader.capture(|reader| {
                reader.skip(1, usize::MAX, |reader| {
                    reader.character(
                        |c| !matches!(c, '^' | ' ' | '\t' | '\n'),
                        "[^'^' | ' ' | '\\t' | '\\n']",
                    )
                })
            })?;
            reader.literal("^")?;
            Some(state.intern_fmt(format_args!("^{inner}^")))
        })
        .or_else(|| {
            reader.literal("~")?;
            let inner = reader.capture(|reader| {
                reader.skip(1, usize::MAX, |reader| {
                    reader.character(
                        |c| !matches!(c, '~' | ' ' | '\t' | '\n'),
                        "[^'~' | ' ' | '\\t' | '\\n']",
                    )
                })
            })?;
            reader.literal("~")?;
            Some(state.intern_fmt(format_args!("~{inner}~")))
        })
}

// Active bracket-delimited labels consume one closing-bracket escape.
// Quote escapes apply only inside quoted link labels; the remaining text
// still needs backend escaping, but no further AsciiDoc replacements.
pub(super) fn read_escaped_label_character<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let span_start = reader.pos;
    let content = reader.capture(|reader| read_escaped_label_character_match(reader, state))?;
    let span_end = reader.pos;
    Some({
        let escapes = usize::from(structural_token_allowed(
            state,
            Substitution::Macros,
            span_start,
            content.len(),
        ));
        InlineNode::raw(Raw {
            metadata: None,
            content: std::borrow::Cow::Borrowed(&content[escapes..]),
            location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
            subs: vec![Substitution::SpecialChars],
        })
    })
}

pub(super) fn read_escaped_label_character_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    read_check_bracket_label(reader, state)?;
    reader.skip(1, usize::MAX, |reader| reader.literal("\\"))?;
    reader
        .literal("]")
        .or_else(|| {
            reader.attempt(|reader| {
                read_check_link_quote(reader, state, InlineRules::DOUBLE_QUOTED_LINK)?;
                reader.literal("\"")?;
                Some(())
            })
        })
        .or_else(|| {
            read_check_link_quote(reader, state, InlineRules::SINGLE_QUOTED_LINK)?;
            reader.literal("'")?;
            Some(())
        })?;
    Some(())
}

// A shorthand index has no square-bracket delimiter. Named macros and
// enclosing labels each consume one closing-bracket escape, in that order.
// Raw text protects remaining backslashes from converter replacements.
pub(super) fn read_index_label_bracket<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let span_start = reader.pos;
    let content = reader.capture(|reader| read_index_label_bracket_match(reader, state))?;
    let span_end = reader.pos;
    Some({
        let rules = state.inline_ctx.rules;
        // A later attribute value did not exist when either macro consumed escapes.
        let escapes = if content.ends_with(']')
            && structural_token_allowed(state, Substitution::Macros, span_start, content.len())
        {
            usize::from(rules.contains(InlineRules::NAMED_INDEX_LABEL))
                + usize::from(rules.contains(InlineRules::BRACKET_LABEL))
        } else {
            0
        };
        InlineNode::raw(Raw {
            metadata: None,
            content: (&content[escapes.min(content.len() - 1)..]).into(),
            location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
            subs: vec![Substitution::SpecialChars],
        })
    })
}

// Complete escaped anchors still belong to the ordinary macro escape rule.
pub(super) fn read_index_label_bracket_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader.skip(1, usize::MAX, |reader| reader.literal("\\"))?;
    reader.absent(|reader| {
        reader.literal("[[")?;
        reader.skip(0, usize::MAX, |reader| {
            reader.absent(|reader| reader.literal("]]"))?;
            reader.any()?;
            Some(())
        })?;
        reader.literal("]]")?;
        Some(())
    })?;
    reader.character(|c| matches!(c, '[' | ']'), "['[' | ']']")?;
    reader.check(
        state
            .inline_ctx
            .rules
            .contains(InlineRules::INDEX_LABEL)
            .then_some(())
            .ok_or("index label"),
    )
}

fn read_check_link_quote<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    mode: InlineRules,
) -> Option<()> {
    reader.check(
        state
            .inline_ctx
            .rules
            .contains(mode)
            .then_some(())
            .ok_or("quoted link label"),
    )
}

fn read_check_bracket_label<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader.check(
        state
            .inline_ctx
            .rules
            .contains(InlineRules::BRACKET_LABEL)
            .then_some(())
            .ok_or("bracket-delimited label"),
    )
}

// Remove the escape before recognized inline syntax, keeping its text literal.
pub(super) fn read_escaped_syntax<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    reader
        .attempt(|reader| {
            let span_start = reader.pos;
            read_check_catalog_escape(reader, state)?;
            let escapes = reader
                .capture(|reader| reader.skip(1, usize::MAX, |reader| reader.literal("\\")))?;
            read_check_macros(reader, state)?;
            let content = reader.capture(|reader| {
                reader
                    .attempt(|reader| read_url_macro_match(reader, state, true))
                    .or_else(|| {
                        read_check_autolinks(reader, state)?;
                        read_bare_url(reader, state, true)?;
                        Some(())
                    })
            })?;
            let span_end = reader.pos;
            Some({
                // Asciidoctor recognizes a bare URI escape only with one backslash.
                // A longer run leaves the entire URL macro literal, including the run.
                // Late attribute text also stays literal: the original reference's
                // closing brace prevents URI recognition before attributes expand.
                InlineNode::Plain(Plain {
                    content: if escapes.len() == 1 && macro_token_allowed(state, span_start, 1) {
                        content.into()
                    } else {
                        std::borrow::Cow::Borrowed(&state.input[span_start..span_end])
                    },
                    location: state.create_block_location(
                        span_start,
                        span_end,
                        state.inline_ctx.offset,
                    ),
                    escaped: false,
                })
            })
        })
        .or_else(|| {
            let span_start = reader.pos;
            read_check_catalog_escape(reader, state)?;
            reader.literal("\\")?;
            let content = read_escaped_content(reader, state)?;
            let span_end = reader.pos;
            Some({
                InlineNode::Plain(Plain {
                    content: content.into(),
                    location: state.create_block_location(
                        span_start,
                        span_end,
                        state.inline_ctx.offset,
                    ),
                    escaped: false,
                })
            })
        })
}

// Typography escapes stay intact for the converter's replacement stage.
fn read_escaped_content<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<&'input str> {
    reader
        .attempt(|reader| read_escapable_macro_pattern(reader, state))
        .or_else(|| {
            reader.attempt(|reader| {
                // Double backslash followed by escapable pattern: \\<thing> -> <thing>
                reader.literal("\\")?;
                read_escapable_pattern(reader, state)
            })
        })
        .or_else(|| {
            // Single backslash case: \<thing> -> <thing>
            read_escapable_pattern(reader, state)
        })
}

// Recognition must use the enabled macro's complete syntax. Otherwise
// disabled macros, unknown names, and escaped closing brackets lose text.
fn read_escapable_macro_pattern<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<&'input str> {
    read_check_macro_escape(reader, state)?;
    reader.capture(|reader| {
        reader
            .attempt(|reader| {
                read_check_index_terms(reader, state)?;
                read_index_term_match(reader, state)?;
                Some(())
            })
            .or_else(|| {
                read_check_macros(reader, state)?;
                // The URI pass consumes link: before named macro escapes are handled.
                reader.absent(|reader| {
                    reader.literal("link:")?;
                    read_url_macro_syntax(reader)?;
                    Some(())
                })?;
                reader
                    .attempt(|reader| read_cross_reference_shorthand_match(reader))
                    .or_else(|| {
                        reader.attempt(|reader| read_cross_reference_macro_match(reader, state))
                    })
                    .or_else(|| reader.attempt(|reader| read_footnote_match(reader).map(|_| ())))
                    .or_else(|| reader.attempt(|reader| read_link_macro_match(reader, state)))
                    .or_else(|| reader.attempt(read_mailto_macro_match))
                    .or_else(|| {
                        reader.attempt(|reader| {
                            // These empty forms still recognize an escape in Asciidoctor.
                            reader.literal("footnote:[]")
                        })
                    })
                    .or_else(|| {
                        reader.attempt(|reader| {
                            reader.literal("link:[")?;
                            reader.skip(0, usize::MAX, |reader| {
                                reader.literal("\\]").or_else(|| {
                                    reader.absent(|reader| reader.literal("]"))?;
                                    reader.any()?;
                                    Some(())
                                })
                            })?;
                            reader.literal("]")?;
                            Some(())
                        })
                    })
                    .or_else(|| reader.attempt(|reader| read_inline_image_match(reader, state)))
                    .or_else(|| reader.attempt(|reader| read_inline_icon_match(reader, state)))
                    .or_else(|| reader.attempt(|reader| read_inline_stem_match(reader)))
                    .or_else(|| reader.attempt(|reader| read_inline_keyboard_match(reader, state)))
                    .or_else(|| reader.attempt(|reader| read_inline_button_match(reader, state)))
                    .or_else(|| reader.attempt(|reader| read_inline_menu_match(reader, state)))
                    .or_else(|| {
                        reader.attempt(|reader| read_inline_implicit_menu_match(reader, state))
                    })
                    .or_else(|| reader.attempt(|reader| read_inline_pass_match(reader, state)))
                    .or_else(|| read_inline_anchor_match(reader, state))?;
                Some(())
            })
    })
}

// Non-macro patterns that can be escaped with a backslash.
fn read_escapable_pattern<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<&'input str> {
    read_check_quotes(reader, state)?;
    reader
        .attempt(|reader| {
            // Formatting escapes belong to quote substitution. Code and labels
            // with quotes disabled must retain the complete authored text.
            // Attribute escapes are consumed by the attribute stage, not formatting.
            // Unconstrained formatting: match entire span including content and closing marker
            // \**not bold** -> **not bold**
            reader.literal("**")?;
            let inner = reader.capture(|reader| {
                reader.skip(0, usize::MAX, |reader| {
                    reader.absent(|reader| reader.literal("**"))?;
                    reader.any()?;
                    Some(())
                })
            })?;
            reader.literal("**")?;
            Some(state.intern_fmt(format_args!("**{inner}**")))
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.literal("__")?;
                let inner = reader.capture(|reader| {
                    reader.skip(0, usize::MAX, |reader| {
                        reader.absent(|reader| {
                            reader.literal("__")?;
                            reader
                                .absent(|reader| reader.character(|c| matches!(c, '_'), "['_']"))?;
                            Some(())
                        })?;
                        reader.any()?;
                        Some(())
                    })
                })?;
                reader.literal("__")?;
                Some(state.intern_fmt(format_args!("__{inner}__")))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.literal("``")?;
                let inner = reader.capture(|reader| {
                    reader.skip(0, usize::MAX, |reader| {
                        reader.absent(|reader| reader.literal("``"))?;
                        reader.any()?;
                        Some(())
                    })
                })?;
                reader.literal("``")?;
                Some(state.intern_fmt(format_args!("``{inner}``")))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.literal("##")?;
                let inner = reader.capture(|reader| {
                    reader.skip(0, usize::MAX, |reader| {
                        reader.absent(|reader| reader.literal("##"))?;
                        reader.any()?;
                        Some(())
                    })
                })?;
                reader.literal("##")?;
                Some(state.intern_fmt(format_args!("##{inner}##")))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                // Typography patterns are NOT handled here — they are handled by the
                // converter's strip_backslash_escapes() pipeline. If the parser stripped the
                // backslash, the converter would never see it and would apply the replacement.
                //
                // Superscript: ^content^ where content has no whitespace (must check complete pattern)
                reader.literal("^")?;
                let inner = reader.capture(|reader| {
                    reader.skip(1, usize::MAX, |reader| {
                        reader.character(
                            |c| !matches!(c, '^' | ' ' | '\t' | '\n'),
                            "[^'^' | ' ' | '\\t' | '\\n']",
                        )
                    })
                })?;
                reader.literal("^")?;
                Some(state.intern_fmt(format_args!("^{inner}^")))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                // Subscript: ~content~ where content has no whitespace (must check complete pattern)
                reader.literal("~")?;
                let inner = reader.capture(|reader| {
                    reader.skip(1, usize::MAX, |reader| {
                        reader.character(
                            |c| !matches!(c, '~' | ' ' | '\t' | '\n'),
                            "[^'~' | ' ' | '\\t' | '\\n']",
                        )
                    })
                })?;
                reader.literal("~")?;
                Some(state.intern_fmt(format_args!("~{inner}~")))
            })
        })
        .or_else(|| {
            // Bracket escapes belong to active macro labels, not ordinary text.
            // Constrained formatting markers and other single escapable chars
            // Note: ^ and ~ are NOT included here - they require complete patterns above
            reader.capture(|reader| {
                reader.character(
                    |c| matches!(c, '*' | '_' | '#' | '`'),
                    "['*' | '_' | '#' | '`']",
                )
            })
        })
}

// Match escaped syntax without consuming - for use in negative lookaheads.
pub(super) fn read_escaped_syntax_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    read_check_catalog_escape(reader, state)?;
    reader
        .attempt(|reader| {
            reader.skip(1, usize::MAX, |reader| reader.literal("\\"))?;
            read_check_macros(reader, state)?;
            reader
                .attempt(|reader| read_url_macro_match(reader, state, true))
                .or_else(|| {
                    read_check_autolinks(reader, state)?;
                    read_bare_url(reader, state, true)?;
                    Some(())
                })?;
            Some(())
        })
        .or_else(|| {
            reader.literal("\\")?;
            reader
                .attempt(|reader| read_escapable_macro_pattern(reader, state).map(|_| ()))
                .or_else(|| {
                    reader.attempt(|reader| reader.literal("\\"));
                    read_escapable_pattern_match(reader, state)?;
                    Some(())
                })?;
            Some(())
        })?;
    Some(())
}

// Match escapable patterns without consuming
fn read_escapable_pattern_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    read_check_quotes(reader, state)?;
    reader
        .attempt(|reader| {
            // Unconstrained formatting: match entire span
            reader.literal("**")?;
            reader.skip(0, usize::MAX, |reader| {
                reader.absent(|reader| reader.literal("**"))?;
                reader.any()?;
                Some(())
            })?;
            reader.literal("**")?;
            Some(())
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.literal("__")?;
                reader.skip(0, usize::MAX, |reader| {
                    reader.absent(|reader| {
                        reader.literal("__")?;
                        reader.absent(|reader| reader.character(|c| matches!(c, '_'), "['_']"))?;
                        Some(())
                    })?;
                    reader.any()?;
                    Some(())
                })?;
                reader.literal("__")?;
                Some(())
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.literal("``")?;
                reader.skip(0, usize::MAX, |reader| {
                    reader.absent(|reader| reader.literal("``"))?;
                    reader.any()?;
                    Some(())
                })?;
                reader.literal("``")?;
                Some(())
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.literal("##")?;
                reader.skip(0, usize::MAX, |reader| {
                    reader.absent(|reader| reader.literal("##"))?;
                    reader.any()?;
                    Some(())
                })?;
                reader.literal("##")?;
                Some(())
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                // Typography patterns handled by converter, not here (see escapable_pattern)
                // Superscript/subscript: require complete pattern
                reader.literal("^")?;
                reader.skip(1, usize::MAX, |reader| {
                    reader.character(
                        |c| !matches!(c, '^' | ' ' | '\t' | '\n'),
                        "[^'^' | ' ' | '\\t' | '\\n']",
                    )
                })?;
                reader.literal("^")?;
                Some(())
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.literal("~")?;
                reader.skip(1, usize::MAX, |reader| {
                    reader.character(
                        |c| !matches!(c, '~' | ' ' | '\t' | '\n'),
                        "[^'~' | ' ' | '\\t' | '\\n']",
                    )
                })?;
                reader.literal("~")?;
                Some(())
            })
        })
        .or_else(|| {
            // Single escapable chars (excluding ^ and ~ which need complete patterns)
            reader.character(
                |c| matches!(c, '*' | '_' | '#' | '`'),
                "['*' | '_' | '#' | '`']",
            )?;
            Some(())
        })?;
    Some(())
}

pub(super) fn read_footnote<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let footnote_match = read_footnote_match(reader)?;
    reader.check((|| {
        let (start, id, content_start, content_str, end) = footnote_match;

        tracing::debug!(
            input_len = content_str.len(),
            start,
            end,
            "Found footnote inline"
        );

        // Repeated definitions use the first body without registering its macros again.
        let content = if content_str.is_empty()
            || id.is_some_and(|id| state.footnote_tracker.borrow().contains(id))
        {
            vec![]
        } else if content_str.trim().is_empty() {
            vec![InlineNode::Plain(Plain {
                content: content_str.into(),
                location: state.create_block_location(
                    content_start,
                    end - 1,
                    state.inline_ctx.offset,
                ),
                escaped: false,
            })]
        } else {
            // The note body belongs to the footnote, not the link's quoted attribute.
            let rules = state.inline_ctx.rules;
            state.inline_ctx.rules.remove(InlineRules::QUOTED_LINK);
            state.inline_ctx.rules.insert(InlineRules::BRACKET_LABEL);
            let content = parse_footnote_content(
                state,
                IndexTermSegment {
                    text: content_str,
                    start: content_start,
                },
            );
            state.inline_ctx.rules = rules;
            content?
        };

        let plan = state.inline_ctx.substitutions;
        let registration_substitutions = [
            Substitution::Attributes,
            Substitution::Quotes,
            Substitution::Replacements,
        ]
        .into_iter()
        .any(|stage| plan.precedes(Substitution::Macros, stage))
        .then_some(plan);
        let mut footnote = Footnote {
            definition_source: (id.is_some() && !content_str.is_empty()).then(|| {
                registration_source(
                    state,
                    IndexTermSegment {
                        text: content_str,
                        start: content_start,
                    },
                )
                .0
            }),
            registration_substitutions,
            id: id.map(Into::into),
            content: Some(std::sync::Arc::new(content.into())),
            number: 0,
            location: state.create_block_location(start, end, state.inline_ctx.offset),
        };
        if !state.footnote_tracker.borrow_mut().push(&mut footnote) {
            let id = id.unwrap_or_default();
            state.add_warning(crate::Warning::new(
                crate::WarningKind::ContentRecovery {
                    message: format!("invalid footnote reference: {id}").into(),
                },
                Some(state.create_error_source_location(footnote.location.clone())),
            ));
            return Ok(InlineNode::Plain(Plain {
                content: state.intern_fmt(format_args!("[{id}]")).into(),
                location: footnote.location,
                escaped: false,
            }));
        }

        Ok(InlineNode::Footnote(Box::new(footnote)))
    })())
}

pub(super) fn read_footnote_match<'input>(
    reader: &mut Cursor<'input>,
) -> Option<(usize, Option<&'input str>, usize, &'input str, usize)> {
    let span_start = reader.pos;
    reader.literal("footnote:")?;
    let id = reader.attempt(|reader| read_id(reader));
    reader.literal("[")?;
    let content_start = reader.pos;
    let content = read_escaped_balanced_bracket_content(reader)?;
    reader.literal("]")?;
    let span_end = reader.pos;
    reader.check({
        (id.is_some() || !content.is_empty())
            .then_some((span_start, id, content_start, content, span_end))
            .ok_or("footnote body or reference id")
    })
}

// Nested brackets and bracket escapes stay in the captured body.
// The owning macro consumes its own delimiter escapes.
pub(super) fn read_escaped_balanced_bracket_content<'input>(
    reader: &mut Cursor<'input>,
) -> Option<&'input str> {
    reader
        .scan(|input, start| escaped_bracket_end(input, start).map(|end| (end, &input[start..end])))
}

// Link attributes balance nested brackets before their own escape decoding.
pub(super) fn read_balanced_bracket_content(reader: &mut Cursor<'_>) -> Option<()> {
    reader.skip(0, usize::MAX, |reader| {
        reader
            .attempt(|reader| {
                reader.literal("[")?;
                read_balanced_bracket_content(reader)?;
                reader.literal("]")?;
                Some(())
            })
            .or_else(|| {
                reader.until(1, "[^'[' | ']']", |bytes| {
                    memchr::memchr2(b'[', b']', bytes)
                })
            })
    })
}

// Parse content within brackets using escape handling (no bracket balancing).
// Used for stem macros where `\]` and `\[` are common (math notation).
// - `\\` → literal `\`
// - `\[` or `\]` → literal bracket (backslash stripped)
// - `\` before other chars → preserved
// - `[` → regular text (no nesting)
// - `]` → ends content (consumed by caller)
pub(super) fn read_escaped_bracket_content<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<&'input str> {
    let parts = reader.collect(0, usize::MAX, |reader| {
        read_escaped_bracket_content_part(reader)
    })?;
    Some({
        match parts.as_slice() {
            [one] => *one,
            _ => state.intern_join(parts.iter(), ""),
        }
    })
}

fn read_escaped_bracket_content_part<'input>(reader: &mut Cursor<'input>) -> Option<&'input str> {
    reader
        .attempt(|reader| {
            reader.literal("\\\\")?;
            Some("\\")
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.literal("\\")?;
                reader.capture(|reader| reader.character(|c| matches!(c, '[' | ']'), "['[' | ']']"))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.capture(|reader| {
                    reader.until(1, "[^(']' | '\\\\')]", |bytes| {
                        memchr::memchr2(b']', b'\\', bytes)
                    })
                })
            })
        })
        .or_else(|| {
            reader.literal("\\")?;
            Some("\\")
        })
}
