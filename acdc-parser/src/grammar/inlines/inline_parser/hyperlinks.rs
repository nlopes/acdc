use super::{
    AttributeQuote, BlockParsingMetadata, Cow, Cursor, Icon, InlineNode,
    InlinePreprocessorParserState, Link, LinkContent, ParserState, Plain, ProcessedLinkContent,
    Range, Source, Stem, StemNotation,
    anchors::read_inline_anchor_match,
    escapes::{read_balanced_bracket_content, read_escaped_bracket_content, read_footnote_match},
    index::read_index_term_match,
    inline_preprocessing, link_label_opening_ahead, macro_token_allowed, parse_bracket_label,
    parse_shorthand_label,
    passthroughs::read_inline_pass_match,
    process_link_content, process_media_content,
    tokens::{
        read_email_address, read_email_at_sign_ahead, read_media_source, read_path_fragment,
        read_source, read_xref_target,
    },
    ui_macros::{
        read_inline_button_match, read_inline_implicit_menu_match, read_inline_keyboard_match,
        read_inline_menu_match,
    },
    urls::{
        read_check_index_terms, read_check_macros, read_mailto_macro_match, read_url_macro_match,
        read_url_macro_target_match,
    },
    xref_macro_text,
};

// Nested macro delimiters belong to their child nodes, not the outer
// attribute list. Keep their spans relative to this bracket content.
pub(super) fn read_link_macro_content<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<LinkContent<'input>> {
    let start = reader.pos;
    let parts = reader.collect(0, usize::MAX, |reader| {
        read_link_macro_content_part(reader, state)
    })?;
    let end = reader.pos;
    Some({
        LinkContent {
            raw: &state.input[start..end],
            protected: parts
                .into_iter()
                .flatten()
                .map(|range| range.start - start..range.end - start)
                .collect(),
        }
    })
}

#[expect(
    clippy::option_option,
    reason = "distinguish a failed match from a match with no value"
)]
pub(super) fn read_link_macro_content_part<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<Option<Range<usize>>> {
    reader
        .attempt(|reader| {
            reader.literal("\\]")?;
            Some(None)
        })
        .or_else(|| {
            reader.attempt(|reader| {
                let span_start = reader.pos;
                reader.literal("[")?;
                read_balanced_bracket_content(reader)?;
                reader.literal("]")?;
                let span_end = reader.pos;
                Some(Some(span_start..span_end))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                let span_start = reader.pos;
                // '(' starts shorthand; 'i' starts indexterm:/indexterm2:. Both forms
                // own their brackets, which must not terminate the enclosing link.
                reader
                    .ahead(|reader| reader.character(|c| matches!(c, '(' | 'i'), "['(' | 'i']"))?;
                read_check_index_terms(reader, state)?;
                read_index_term_match(reader, state)?;
                let span_end = reader.pos;
                Some(Some(span_start..span_end))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                let span_start = reader.pos;
                reader.ahead(|reader| reader.character(|c| matches!(c, '<'), "['<']"))?;
                read_cross_reference_shorthand_match(reader)?;
                let span_end = reader.pos;
                Some(Some(span_start..span_end))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.skip(1, usize::MAX, |reader| {
                    reader.absent(|reader| {
                        reader.literal("\\]").or_else(|| {
                            reader
                                .ahead(|reader| reader.character(|c| matches!(c, 'i'), "['i']"))?;
                            read_check_index_terms(reader, state)?;
                            read_index_term_match(reader, state)?;
                            Some(())
                        })
                    })?;
                    reader.character(
                        |c| !matches!(c, '[' | ']' | '(' | '<'),
                        "[^'[' | ']' | '(' | '<']",
                    )?;
                    Some(())
                })?;
                Some(None)
            })
        })
        .or_else(|| {
            reader.character(|c| matches!(c, '[' | '(' | '<'), "['[' | '(' | '<']")?;
            Some(None)
        })
}

// Match an icon without building its metadata.
pub(super) fn read_inline_icon<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let span_start = reader.pos;
    reader.literal("icon:")?;
    let source = read_source(reader, state)?;
    reader.literal("[")?;
    let start = reader.pos;
    let content = read_link_macro_content(reader, state)?;
    reader.literal("]")?;
    let span_end = reader.pos;
    reader.check((|| {
        let parsed = process_media_content(state, &content, start, true)
            .map_err(|_| "invalid icon content")?;
        let metadata = parsed.metadata.into_fields();
        Ok(InlineNode::Icon(Box::new(Icon {
            alt: parsed.alt,
            tooltip: parsed.tooltip,
            target: source,
            metadata: crate::InlineMetadata {
                id: metadata
                    .id
                    .map(|anchor| Box::new(crate::ElementId::new(anchor.id, anchor.location))),
                roles: metadata.roles,
            },
            macro_attributes: crate::model::MacroAttributes {
                attributes: metadata.attributes,
                options: metadata.options,
            },
            location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
        })))
    })())
}

pub(super) fn read_inline_icon_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader.literal("icon:")?;
    read_source(reader, state)?;
    reader.literal("[")?;
    reader.skip(0, usize::MAX, |reader| {
        reader.absent(|reader| reader.literal("]"))?;
        reader.any()?;
        Some(())
    })?;
    reader.literal("]")?;
    Some(())
}

pub(super) fn read_inline_stem<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let span_start = reader.pos;
    let prefix = reader.capture(|reader| {
        reader
            .literal("latexmath")
            .or_else(|| reader.literal("asciimath"))
            .or_else(|| reader.literal("stem"))
    })?;
    reader.literal(":[")?;
    let content = read_escaped_bracket_content(reader, state)?;
    reader.literal("]")?;
    let span_end = reader.pos;
    Some({
        let notation = match prefix {
            "latexmath" => StemNotation::Latexmath,
            "asciimath" => StemNotation::Asciimath,
            _ => StemNotation::resolve(state.document_attributes.text("stem")),
        };
        // Match legacy inline LaTeX syntax without changing the source span.
        let content = if notation == StemNotation::Latexmath {
            content
                .strip_prefix('$')
                .and_then(|content| content.strip_suffix('$'))
                .unwrap_or(content)
        } else {
            content
        };

        InlineNode::Stem(Stem {
            content: content.into(),
            notation,
            location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
        })
    })
}

// Match inline stem without consuming - for use in negative lookaheads.
// Replicates escaped_bracket_content matching pattern (handles \] escapes).
pub(super) fn read_inline_stem_match(reader: &mut Cursor<'_>) -> Option<()> {
    reader
        .literal("latexmath")
        .or_else(|| reader.literal("asciimath"))
        .or_else(|| reader.literal("stem"))?;
    reader.literal(":[")?;
    reader.skip(0, usize::MAX, |reader| {
        reader
            .literal("\\\\")
            .or_else(|| {
                reader.attempt(|reader| {
                    reader.literal("\\")?;
                    reader.character(|c| matches!(c, '[' | ']'), "['[' | ']']")?;
                    Some(())
                })
            })
            .or_else(|| {
                reader.attempt(|reader| {
                    reader.until(1, "[^(']' | '\\\\')]", |bytes| {
                        memchr::memchr2(b']', b'\\', bytes)
                    })
                })
            })
            .or_else(|| reader.literal("\\"))
    })?;
    reader.literal("]")?;
    Some(())
}

pub(super) fn read_inline_image<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let span_start = reader.pos;
    reader.literal("image:")?;
    let source = read_media_source(reader, state)?;
    reader.literal("[")?;
    let start = reader.pos;
    let content = read_link_macro_content(reader, state)?;
    reader.literal("]")?;
    let span_end = reader.pos;
    reader.check((|| {
        let parsed = process_media_content(state, &content, start, false)
            .map_err(|_| "invalid image content")?;
        let metadata = parsed.metadata.into_fields();
        Ok(InlineNode::Image(Box::new(crate::InlineImage {
            alt: parsed.alt,
            tooltip: parsed.tooltip,
            source,
            metadata: crate::InlineMetadata {
                id: metadata
                    .id
                    .map(|anchor| Box::new(crate::ElementId::new(anchor.id, anchor.location))),
                roles: metadata.roles,
            },
            macro_attributes: crate::model::MacroAttributes {
                attributes: metadata.attributes,
                options: metadata.options,
            },
            location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
        })))
    })())
}

// Match inline image without consuming - for use in negative lookaheads.
pub(super) fn read_inline_image_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader.literal("image:")?;
    read_media_source(reader, state)?;
    reader.literal("[")?;
    reader.skip(0, usize::MAX, |reader| {
        reader.absent(|reader| reader.literal("]"))?;
        reader.any()?;
        Some(())
    })?;
    reader.literal("]")?;
    Some(())
}

// Parse a link target and its optional label or named attributes.
pub(super) fn read_link_macro<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let span_start = reader.pos;
    reader.literal("link:")?;
    let target = read_link_macro_source(reader, state)?;
    let open = reader.pos;
    reader.literal("[")?;
    let content_start = reader.pos;
    let content = read_link_macro_content(reader, state)?;
    let close = reader.pos;
    reader.literal("]")?;
    read_check_macro_delimiters(reader, state, open, close)?;
    let span_end = reader.pos;
    reader.check((|| {
        tracing::debug!("Found link macro inline");
        let bm = BlockParsingMetadata {
            substitutions: state.inline_ctx.substitutions,
            ..BlockParsingMetadata::default()
        };
        let ProcessedLinkContent {
            text,
            tooltip,
            metadata,
            macro_attributes,
            ..
        } = process_link_content(state, &bm, content_start, &content, false).map_err(|_| {
            tracing::error!("could not process link text");
            "could not process link text"
        })?;
        Ok(InlineNode::Link(Box::new(Link {
            text: text.into(),
            tooltip,
            target,
            metadata,
            macro_attributes,
            location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
            hide_uri_scheme: state.document_attributes.contains_key("hide-uri-scheme"),
        })))
    })())
}

// Recognize link syntax for escaping and inline lookahead.
pub(super) fn read_link_macro_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader.literal("link:")?;
    read_link_macro_source(reader, state)?;
    let open = reader.pos;
    reader.literal("[")?;
    reader.skip(0, usize::MAX, |reader| {
        reader.literal("\\]").or_else(|| {
            reader.absent(|reader| reader.literal("]"))?;
            reader.any()?;
            Some(())
        })
    })?;
    let close = reader.pos;
    reader.literal("]")?;
    read_check_macro_delimiters(reader, state, open, close)?;
    Some(())
}

// Later attribute values cannot supply a macro's opening or closing delimiter.
pub(super) fn read_check_macro_delimiters<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    open: usize,
    close: usize,
) -> Option<()> {
    reader.check({
        (macro_token_allowed(state, open, 1) && macro_token_allowed(state, close, 1))
            .then_some(())
            .ok_or("macro delimiter introduced after macros")
    })
}

// Asciidoctor's URI pass removes this escape before the named link pass.
pub(super) fn read_link_macro_source<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<Source<'input>> {
    reader
        .attempt(|reader| {
            reader.attempt(|reader| {
                reader.literal("\\")?;
                reader.ahead(|reader| {
                    reader
                        .literal("http://")
                        .or_else(|| reader.literal("https://"))
                        .or_else(|| reader.literal("ftp://"))
                        .or_else(|| reader.literal("irc://"))
                })?;
                Some(())
            });
            let target = read_source(reader, state)?;
            let fragment = reader.attempt(|reader| read_path_fragment(reader));
            reader.ahead(|reader| reader.literal("["))?;
            Some({
                match fragment {
                    Some(fragment) => {
                        let combined = state.intern_fmt(format_args!("{target}{fragment}"));
                        Source::from_str_borrowed(combined).unwrap_or(target)
                    }
                    None => target,
                }
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.literal("\\")?;
                reader.ahead(|reader| reader.literal("file://"))?;
                Some(())
            });
            read_colon_link_source(reader, state)
        })
}

// Explicit links accept colons beyond the shared URL and media path syntax.
fn read_colon_link_source<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<Source<'input>> {
    reader.absent(|reader| reader.literal(":"))?;
    let start = reader.pos;
    read_check_link_label_opening(reader, state, start)?;
    let target = reader
        .capture(|reader| reader.skip(1, usize::MAX, |reader| read_link_target_char(reader)))?;
    read_check_link_target_colon(reader, target)?;
    read_check_colon_link_label(reader, state, start)?;
    reader.check((|| {
        let inline_state = InlinePreprocessorParserState::new_all_enabled(
            target,
            state.source_view(),
            state.arena,
        );
        let processed =
            inline_preprocessing::run(target, &state.document_attributes, &inline_state)
                .map_err(|_| "could not preprocess link target")?;
        for warning in inline_state.drain_warnings() {
            state.add_inline_preprocessor_warning(warning);
        }
        Source::from_str_borrowed(state.intern_cow(processed.text))
            .map_err(|_| "failed to parse link target")
    })())
}

fn read_link_target_char(reader: &mut Cursor<'_>) -> Option<()> {
    reader.absent(|reader| {
        reader.character(
            |c| matches!(c, '[' | ' ' | '\t' | '\r' | '\n' | '\x0B' | '\x0C'),
            "['[' | ' ' | '\\t' | '\\r' | '\\n' | '\\x0B' | '\\x0C']",
        )
    })?;
    reader.any()?;
    Some(())
}

fn read_check_link_label_opening<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    start: usize,
) -> Option<()> {
    reader.check(
        link_label_opening_ahead(state, start)
            .then_some(())
            .ok_or("link label opener"),
    )
}

fn read_check_link_target_colon(reader: &mut Cursor<'_>, target: &str) -> Option<()> {
    reader.check(
        target
            .contains(':')
            .then_some(())
            .ok_or("link target containing a colon"),
    )
}

// Every later target prefix before this opener has the same label.
fn read_check_colon_link_label<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    start: usize,
) -> Option<()> {
    reader
        .attempt(|reader| {
            reader.ahead(|reader| {
                let open = reader.pos;
                reader.literal("[")?;
                reader.skip(0, usize::MAX, |reader| {
                    read_link_macro_content_part(reader, state)
                })?;
                let close = reader.pos;
                reader.literal("]")?;
                read_check_macro_delimiters(reader, state, open, close)?;
                Some(())
            })
        })
        .or_else(|| {
            let end = reader.pos;
            reader.check({
                state.failed_link_target_range.set(Some((start, end)));
                Err("incomplete link label")
            })
        })
}

// Complete links are tried first. An unfinished link target stays text,
// while its remaining label can still contain formatting and other links.
pub(super) fn read_literal_link_target<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let span_start = reader.pos;
    let content = reader.capture(|reader| read_literal_link_target_match(reader, state))?;
    let span_end = reader.pos;
    Some({
        InlineNode::Plain(Plain {
            content: content.into(),
            location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
            escaped: false,
        })
    })
}

pub(super) fn read_literal_link_target_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader
        .attempt(|reader| {
            reader.literal("link:")?;
            reader
                .attempt(|reader| {
                    reader.skip(0, usize::MAX, |reader| reader.literal("\\"))?;
                    read_url_macro_target_match(reader)?;
                    Some(())
                })
                .or_else(|| {
                    reader.attempt(|reader| {
                        reader.literal("mailto:")?;
                        read_email_address(reader)?;
                        Some(())
                    })
                })
                .or_else(|| {
                    read_email_at_sign_ahead(reader, state)?;
                    read_email_address(reader)?;
                    Some(())
                })?;
            Some(())
        })
        .or_else(|| {
            // Local targets need recovery only when lookahead accepts a closer that
            // belongs to a nested macro. Other unfinished paths stay ordinary text.
            reader.ahead(|reader| read_link_macro_match(reader, state))?;
            reader.literal("link:")?;
            read_link_macro_source(reader, state)?;
            Some(())
        })
}

// Parse cross-reference shorthand syntax: <<id>> or <<id,custom text>>
pub(super) fn read_cross_reference_shorthand<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let span_start = reader.pos;
    let shorthand = read_cross_reference_shorthand_pattern(reader)?;
    let span_end = reader.pos;
    reader.check((|| {
        let (target, raw_text) = shorthand;
        let target_str: &'input str = target;
        let bm = BlockParsingMetadata {
            substitutions: state.inline_ctx.substitutions,
            ..BlockParsingMetadata::default()
        };
        let text = if let Some((content_start, text)) = raw_text {
            parse_shorthand_label(state, &bm, text, content_start)
                .map_err(|_| "could not process xref text")?
        } else {
            vec![]
        };
        tracing::debug!("Found cross-reference shorthand");
        let location = state.create_block_location(span_start, span_end, state.inline_ctx.offset);
        let mut xref = crate::CrossReference::new(target_str, location).with_text(text);
        if !state
            .options
            .compatibility_mode
            .legacy_controls_enabled(&state.document_attributes)
        {
            xref.resolve_natural_target = if state
                .inline_ctx
                .substitutions
                .precedes(crate::Substitution::Quotes, crate::Substitution::Macros)
            {
                crate::model::NaturalLookup::WithQuotes
            } else {
                crate::model::NaturalLookup::Source
            };
            xref.source_syntax = crate::model::XrefSourceSyntax::Shorthand;
        }
        xref.target_is_local = xref.source_syntax.target_is_local(&xref.target);
        xref.xrefstyle = crate::XrefStyle::from_attribute(
            state
                .document_attributes
                .get("xrefstyle")
                .map(|value| value.text().unwrap_or_default()),
        );
        if xref.text.is_empty() {
            xref.caption_label_snapshot_id = Some(state.capture_xref_caption_labels());
        }
        Ok(InlineNode::CrossReference(Box::new(xref)))
    })())
}

// Pattern for cross-reference shorthand: <<id>> or <<reference text,custom text>>
fn read_cross_reference_shorthand_pattern<'input>(
    reader: &mut Cursor<'input>,
) -> Option<(&'input str, Option<(usize, &'input str)>)> {
    reader.literal("<<")?;
    let target = reader.capture(|reader| {
        reader.skip(1, usize::MAX, |reader| {
            reader.absent(|reader| reader.literal(",").or_else(|| reader.literal(">>")))?;
            reader.any()?;
            Some(())
        })
    })?;
    let content = reader.attempt(|reader| {
        reader.literal(",")?;
        let content_start = reader.pos;
        let text = reader.capture(|reader| {
            reader.skip(1, usize::MAX, |reader| {
                reader.absent(|reader| reader.literal(">>"))?;
                reader.any()?;
                Some(())
            })
        })?;
        Some((content_start, text))
    });
    reader.literal(">>")?;
    reader.check({
        if target.chars().next().is_some_and(|character| {
            character.is_alphanumeric() || matches!(character, '_' | '#' | '/' | '.' | ':' | '{')
        }) {
            Ok((target, content))
        } else {
            Err("invalid first character in cross-reference shorthand")
        }
    })
}

// Parse cross-reference macro syntax: xref:id[text] or xref:file.adoc#anchor[text]
pub(super) fn read_cross_reference_macro<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let span_start = reader.pos;
    reader.literal("xref:")?;
    let target_str = read_xref_target(reader)?;
    reader.literal("[")?;
    let content_start = reader.pos;
    let raw_text = read_cross_reference_macro_text(reader, state)?;
    reader.literal("]")?;
    let span_end = reader.pos;
    reader.check((|| {
        let bm = BlockParsingMetadata {
            substitutions: state.inline_ctx.substitutions,
            ..BlockParsingMetadata::default()
        };
        let mut macro_text = xref_macro_text(
            raw_text,
            state
                .options
                .compatibility_mode
                .legacy_controls_enabled(&state.document_attributes),
        );
        let (metadata, macro_attributes) =
            macro_text.take_metadata(state, content_start + state.inline_ctx.offset);
        let text = if macro_text.text.is_empty() {
            vec![]
        } else {
            let start = content_start + macro_text.offset;
            let parsed = match macro_text.text {
                Cow::Borrowed(text) => {
                    parse_bracket_label(state, &bm, text, start, AttributeQuote::Unquoted, None)
                }
                Cow::Owned(text) => {
                    let text = state.intern_str(&text);
                    parse_bracket_label(
                        state,
                        &bm,
                        text,
                        start,
                        AttributeQuote::Unquoted,
                        Some(&macro_text.source_map),
                    )
                }
            };
            parsed.map_err(|_| {
                tracing::error!("could not process xref text");
                "could not process xref text"
            })?
        };
        tracing::debug!("Found cross-reference macro");
        let location = state.create_block_location(span_start, span_end, state.inline_ctx.offset);
        let mut xref = crate::CrossReference::new(target_str, location).with_text(text);
        if !state
            .options
            .compatibility_mode
            .legacy_controls_enabled(&state.document_attributes)
        {
            xref.source_syntax = crate::model::XrefSourceSyntax::Macro;
        }
        xref.target_is_local = xref.source_syntax.target_is_local(&xref.target);
        // A per-reference `xrefstyle=` wins over the document's, including
        // an unrecognized one, which Asciidoctor treats as `basic`.
        xref.xrefstyle =
            crate::XrefStyle::from_attribute(macro_text.xrefstyle.as_deref().or_else(|| {
                state
                    .document_attributes
                    .get("xrefstyle")
                    .map(|value| value.text().unwrap_or_default())
            }));
        xref.metadata = metadata;
        xref.macro_attributes = macro_attributes;
        if xref.text.is_empty() {
            xref.caption_label_snapshot_id = Some(state.capture_xref_caption_labels());
        }
        Ok(InlineNode::CrossReference(Box::new(xref)))
    })())
}

// Parse explicit xref text without balancing arbitrary brackets.
//
// Escaped closing brackets and supported nested macros belong to the label.
// Other closing brackets end the xref.
fn read_cross_reference_macro_text<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<&'input str> {
    reader.capture(|reader| {
        reader.skip(0, usize::MAX, |reader| {
            read_cross_reference_macro_text_part(reader, state)
        })
    })
}

fn read_cross_reference_macro_text_part<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader
        .literal("\\]")
        .or_else(|| {
            reader.attempt(|reader| {
                reader.ahead(|reader| reader.character(|c| matches!(c, 'i'), "['i']"))?;
                read_check_macros(reader, state)?;
                read_check_index_terms(reader, state)?;
                read_index_term_match(reader, state)?;
                Some(())
            })
        })
        .or_else(|| reader.attempt(|reader| read_bracket_label_macro_match(reader, state)))
        .or_else(|| {
            reader.absent(|reader| reader.literal("]"))?;
            reader.any()?;
            Some(())
        })
}

pub(super) fn read_bracket_label_macro_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader
        .attempt(|reader| {
            reader.ahead(|reader| reader.character(|c| matches!(c, 'p'), "['p']"))?;
            read_inline_pass_match(reader, state)?;
            Some(())
        })
        .or_else(|| {
            read_check_macros(reader, state)?;
            reader
                .attempt(|reader| {
                    reader.ahead(|reader| {
                        reader.character(|c| matches!(c, '[' | 'a'), "['[' | 'a']")
                    })?;
                    read_inline_anchor_match(reader, state)?;
                    Some(())
                })
                .or_else(|| {
                    reader.attempt(|reader| {
                        reader.ahead(|reader| {
                            reader.character(|c| matches!(c, 'a' | 's'), "['a' | 's']")
                        })?;
                        read_inline_stem_match(reader)?;
                        Some(())
                    })
                })
                .or_else(|| {
                    reader.attempt(|reader| {
                        reader.ahead(|reader| reader.character(|c| matches!(c, 'b'), "['b']"))?;
                        read_inline_button_match(reader, state)?;
                        Some(())
                    })
                })
                .or_else(|| {
                    reader.attempt(|reader| {
                        reader.ahead(|reader| reader.character(|c| matches!(c, 'f'), "['f']"))?;
                        read_footnote_match(reader)?;
                        Some(())
                    })
                })
                .or_else(|| {
                    reader.attempt(|reader| {
                        reader.ahead(|reader| {
                            reader.character(|c| matches!(c, 'f' | 'h'), "['f' | 'h']")
                        })?;
                        read_url_macro_match(reader, state, false)?;
                        Some(())
                    })
                })
                .or_else(|| {
                    reader.attempt(|reader| {
                        reader.ahead(|reader| reader.character(|c| matches!(c, 'i'), "['i']"))?;
                        reader
                            .attempt(|reader| read_inline_image_match(reader, state))
                            .or_else(|| {
                                reader.attempt(|reader| read_inline_icon_match(reader, state))
                            })
                            .or_else(|| read_url_macro_match(reader, state, false))?;
                        Some(())
                    })
                })
                .or_else(|| {
                    reader.attempt(|reader| {
                        reader.ahead(|reader| reader.character(|c| matches!(c, 'k'), "['k']"))?;
                        read_inline_keyboard_match(reader, state)?;
                        Some(())
                    })
                })
                .or_else(|| {
                    reader.attempt(|reader| {
                        reader.ahead(|reader| reader.character(|c| matches!(c, 'l'), "['l']"))?;
                        reader
                            .attempt(|reader| read_inline_stem_match(reader))
                            .or_else(|| read_link_macro_match(reader, state))?;
                        Some(())
                    })
                })
                .or_else(|| {
                    reader.attempt(|reader| {
                        reader.ahead(|reader| reader.character(|c| matches!(c, 'm'), "['m']"))?;
                        reader
                            .attempt(|reader| read_inline_menu_match(reader, state))
                            .or_else(|| read_mailto_macro_match(reader))?;
                        Some(())
                    })
                })
                .or_else(|| {
                    reader.ahead(|reader| reader.character(|c| matches!(c, '"'), "['\"']"))?;
                    read_inline_implicit_menu_match(reader, state)?;
                    Some(())
                })?;
            Some(())
        })
}

// Match cross-reference shorthand syntax without consuming.
pub(super) fn read_cross_reference_shorthand_match(reader: &mut Cursor<'_>) -> Option<()> {
    read_cross_reference_shorthand_pattern(reader)?;
    Some(())
}

// Match cross-reference macro syntax without consuming: xref:id[text] or xref:file.adoc#anchor[text]
pub(super) fn read_cross_reference_macro_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader.literal("xref:")?;
    read_xref_target(reader)?;
    reader.literal("[")?;
    read_cross_reference_macro_text(reader, state)?;
    reader.literal("]")?;
    Some(())
}
