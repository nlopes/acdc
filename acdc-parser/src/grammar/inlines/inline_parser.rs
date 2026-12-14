//! Inline recognition, macro expansion and formatting.

use crate::{
    Anchor, Autolink, Button, Footnote, FormatKind, Formatted, FormattingForm, Icon, InlineNode,
    InlinePassthrough, KeyboardShortcut, LineBreak, Link, Mailto, MenuPath, PassthroughKind, Plain,
    Raw, Source, StandaloneCurvedApostrophe, Stem, StemNotation, UrlMacro,
    cursor::{Cursor, SyntaxError},
    grammar::{
        ParserState,
        attributes::AttributeQuote,
        brackets::escaped_bracket_end,
        helpers::{BlockParsingMetadata, PositionWithOffset, is_valid_bibliography_id},
        inline_boundaries::{check_constrained_closing_at_end, check_constrained_opening_boundary},
        inline_preprocessing,
        inline_preprocessor::InlinePreprocessorParserState,
        inline_processing::process_inlines,
        inlines::{
            attributes::{
                InlineAttributes, Shorthand, formatted_span, parse_content, process_media_content,
            },
            bare_urls::bare_url_path_end,
            index_terms::{
                IndexTermForm, IndexTermSegment, expand_escaped_index_terms, parse_index_term,
                trimmed_index_term_segment,
            },
            links::{
                self, LinkContent, ProcessedLinkContent, process_link_content, xref_macro_text,
            },
            recognition::{
                autolink_start, byte_came_from_attribute, catalog_escape_allowed,
                catalog_macro_allowed, check_code_opening_boundary, code_followed_by_attribute,
                formatting_link_prefix, formatting_text_end, has_at_sign_ahead,
                has_inline_line_break_prefix, index_content_present, link_label_opening_ahead,
                macro_token_allowed, plain_text_end, plain_text_start, record_url_boundary,
                structural_token_allowed, url_opening_allowed,
            },
            text::{
                parse_bracket_label, parse_footnote_content, parse_shorthand_label,
                process_inlines_or_err, registration_source,
            },
            ui::{
                Separator, is_implicit_menu, menu_character_separator_enabled,
                menu_entity_separator_enabled, parse_keyboard_keys, parse_menu_items,
            },
        },
        state::{InlineRules, InlineUrlBoundary},
    },
    model::{Substitution, substitution::parse_substitution},
};
use std::{borrow::Cow, ops::Range};

mod anchors;
mod breaks;
mod escapes;
mod formatting;
mod hyperlinks;
mod index;
mod passthroughs;
mod text_runs;
mod tokens;
mod ui_macros;
mod urls;

use anchors::{
    read_anchor_macro_pattern, read_escaped_anchor_macro, read_inline_anchor,
    read_inline_anchor_match, read_invalid_bibliography_anchor,
};
use breaks::{read_automatic_line_break, read_hard_wrap, read_inline_line_break};
use escapes::{
    read_escaped_label_character, read_escaped_superscript_subscript, read_escaped_syntax,
    read_escaped_syntax_match, read_footnote, read_footnote_match, read_index_label_bracket,
};
use formatting::{
    read_bold_text_constrained, read_bold_text_constrained_match, read_bold_text_unconstrained,
    read_bold_text_unconstrained_match, read_curved_apostrophe_text,
    read_curved_apostrophe_text_match, read_curved_quotation_text,
    read_curved_quotation_text_match, read_highlight_text_constrained,
    read_highlight_text_constrained_match, read_highlight_text_unconstrained,
    read_highlight_text_unconstrained_match, read_italic_text_constrained,
    read_italic_text_constrained_match, read_italic_text_unconstrained,
    read_italic_text_unconstrained_match, read_monospace_text_constrained,
    read_monospace_text_constrained_match, read_monospace_text_unconstrained,
    read_monospace_text_unconstrained_match, read_standalone_curved_apostrophe,
    read_standalone_curved_apostrophe_match, read_subscript_text, read_subscript_text_match,
    read_superscript_text, read_superscript_text_match,
};
use hyperlinks::{
    read_cross_reference_macro, read_cross_reference_macro_match, read_cross_reference_shorthand,
    read_cross_reference_shorthand_match, read_inline_icon, read_inline_image, read_inline_stem,
    read_link_macro, read_link_macro_match, read_literal_link_target,
    read_literal_link_target_match,
};
use index::{
    read_escaped_index_prefix, read_index_term_attribute_ranges, read_index_term_concealed,
    read_index_term_flow, read_index_term_list, read_index_term_match, read_indexterm_macro,
    read_indexterm2_macro, read_named_index_term_list,
};
use passthroughs::read_inline_pass;
use text_runs::{
    read_autolink_ahead, read_inline_attributes, read_ordinary_text_start, read_plain_text,
    text_run,
};
use tokens::{read_digits, read_id};
use ui_macros::{
    read_inline_button, read_inline_implicit_menu, read_inline_keyboard, read_inline_menu,
    read_ui_separators,
};
use urls::{
    read_check_autolinks, read_check_hardbreaks, read_check_index_terms, read_check_macros,
    read_check_post_replacements, read_check_quotes, read_inline_autolink,
    read_inline_autolink_match, read_mailto_macro, read_mailto_macro_match, read_url_macro,
    read_url_macro_match,
};

// Group consecutive ordinary nodes so profiles need no vector per node.
// Expansions still run at their source position, before later macros.
pub(in crate::grammar) fn inlines<'input>(
    input: &'input str,
    state: &mut ParserState<'input>,
) -> Result<Vec<InlineNode<'input>>, SyntaxError> {
    Cursor::parse(input, true, |reader| read_inlines(reader, state))
}

fn read_inlines<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<Vec<InlineNode<'input>>> {
    reader
        .attempt(|reader| {
            read_check_attribute_profiles(reader, state)?;
            let chunks = reader.collect(1, usize::MAX, |reader| {
                reader
                    .attempt(|reader| read_profiled_attribute(reader, state))
                    .or_else(|| {
                        reader.collect(1, usize::MAX, |reader| read_normal_inline(reader, state))
                    })
            })?;
            reader.check(expand_escaped_index_terms(
                chunks.into_iter().flatten().collect(),
                state,
            ))
        })
        .or_else(|| {
            let nodes =
                reader.collect(1, usize::MAX, |reader| read_normal_inline(reader, state))?;
            reader.check(expand_escaped_index_terms(nodes, state))
        })
}

// Untransformed, single-line paragraphs can store the width and
// kind of each accepted node without collecting a Vec<InlineNode>.
// Never publish a partial buffer on failure.
pub(in crate::grammar) fn short_inlines<'input>(
    input: &'input str,
    state: &mut ParserState<'input>,
    out: &mut Vec<crate::compact::Token>,
) -> Result<(), SyntaxError> {
    Cursor::parse(input, true, |reader| read_short_inlines(reader, state, out))
}

fn read_short_inlines<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    out: &mut Vec<crate::compact::Token>,
) -> Option<()> {
    // The caller has excluded macro, escape and attribute syntax. Use
    // the same quote and text rules without probing unrelated macros.
    reader.skip(1, usize::MAX, |reader| {
        let start = reader.pos;
        let node = reader
            .attempt(|reader| {
                read_ordinary_text_start(reader, state)?;
                read_plain_text(reader, state)
            })
            .or_else(|| reader.attempt(|reader| read_quotes_non_plain_text(reader, state)))
            .or_else(|| read_plain_text(reader, state))?;
        let end = reader.pos;
        reader.check((|| {
            let text = state.input.get(start..end).ok_or("inline range")?;
            out.push(crate::compact::Token::encode(&node, text, start).ok_or("short inline")?);
            Ok(())
        })())
    })
}

fn read_normal_inline<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let node = if read_ordinary_text_start(reader, state).is_some() {
        read_plain_text(reader, state)?
    } else {
        reader
            .attempt(|reader| read_non_plain_text(reader, state))
            .or_else(|| read_plain_text(reader, state))?
    };
    record_url_boundary(state, &node, reader.pos, Substitution::Quotes);
    Some(node)
}

pub(in crate::grammar) fn inlines_no_autolinks<'input>(
    input: &'input str,
    state: &mut ParserState<'input>,
) -> Result<Vec<InlineNode<'input>>, SyntaxError> {
    Cursor::parse(input, true, |reader| {
        read_inlines_no_autolinks(reader, state)
    })
}

fn read_inlines_no_autolinks<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<Vec<InlineNode<'input>>> {
    read_inlines(reader, state)
}

pub(in crate::grammar) fn verbatim_inlines<'input>(
    input: &'input str,
    state: &mut ParserState<'input>,
) -> Result<Vec<InlineNode<'input>>, SyntaxError> {
    Cursor::parse(input, true, |reader| read_verbatim_inlines(reader, state))
}

fn read_verbatim_inlines<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<Vec<InlineNode<'input>>> {
    reader
        .attempt(|reader| {
            read_check_attribute_profiles(reader, state)?;
            let chunks = reader.collect(1, usize::MAX, |reader| {
                reader
                    .attempt(|reader| read_profiled_attribute(reader, state))
                    .or_else(|| {
                        reader.collect(1, usize::MAX, |reader| read_verbatim_inline(reader, state))
                    })
            })?;
            reader.check(expand_escaped_index_terms(
                chunks.into_iter().flatten().collect(),
                state,
            ))
        })
        .or_else(|| {
            let nodes =
                reader.collect(1, usize::MAX, |reader| read_verbatim_inline(reader, state))?;
            reader.check(expand_escaped_index_terms(nodes, state))
        })
}

fn read_verbatim_inline<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let node = reader
        .attempt(|reader| read_escaped_passthrough_attributes(reader, state))
        .or_else(|| reader.attempt(|reader| read_attributed_passthrough(reader, state)))
        .or_else(|| reader.attempt(|reader| read_verbatim_index_term(reader, state)))
        .or_else(|| reader.attempt(|reader| read_verbatim_footnote(reader, state)))
        .or_else(|| reader.attempt(|reader| read_verbatim_anchor(reader, state)))
        .or_else(|| reader.attempt(|reader| read_verbatim_link(reader, state)))
        .or_else(|| reader.attempt(|reader| read_quotes_non_plain_text(reader, state)))
        .or_else(|| read_verbatim_plain_text(reader, state))?;
    let span_end = reader.pos;
    Some({
        record_url_boundary(state, &node, span_end, Substitution::Quotes);
        node
    })
}

pub(in crate::grammar) fn extension_inlines<'input>(
    input: &'input str,
    state: &mut ParserState<'input>,
    verbatim: bool,
) -> Result<Vec<InlineNode<'input>>, SyntaxError> {
    Cursor::parse(input, true, |reader| {
        read_extension_inlines(reader, state, verbatim)
    })
}

fn read_extension_inlines<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    verbatim: bool,
) -> Option<Vec<InlineNode<'input>>> {
    reader
        .attempt(|reader| {
            read_check_attribute_profiles(reader, state)?;
            let chunks = reader.collect(1, usize::MAX, |reader| {
                reader
                    .attempt(|reader| read_profiled_attribute(reader, state))
                    .or_else(|| {
                        reader.collect(1, usize::MAX, |reader| {
                            read_registered_inline(reader, state, verbatim)
                        })
                    })
            })?;
            reader.check(expand_escaped_index_terms(
                chunks.into_iter().flatten().collect(),
                state,
            ))
        })
        .or_else(|| {
            let nodes = reader.collect(1, usize::MAX, |reader| {
                read_registered_inline(reader, state, verbatim)
            })?;
            reader.check(expand_escaped_index_terms(nodes, state))
        })
}

fn read_registered_inline<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    verbatim: bool,
) -> Option<InlineNode<'input>> {
    reader
        .attempt(|reader| {
            let node = read_extension_inline(reader, state)?;
            let span_end = reader.pos;
            Some({
                record_url_boundary(state, &node, span_end, Substitution::Quotes);
                node
            })
        })
        .or_else(|| {
            let start = reader.pos;
            let node = reader
                .attempt(|reader| {
                    { reader.check(verbatim.then_some(()).ok_or("prose")) }?;
                    read_verbatim_inline(reader, state)
                })
                .or_else(|| read_normal_inline(reader, state))?;
            let clipped = read_clip_extension(reader, state, start, node)?;
            let span_end = reader.pos;
            Some({
                record_url_boundary(state, &clipped, span_end, Substitution::Quotes);
                clipped
            })
        })
}

fn read_extension_inline<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    reader.scan(|_, pos| crate::grammar::inlines::extensions::recognize(state, pos))
}

fn read_clip_extension<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    start: usize,
    node: InlineNode<'input>,
) -> Option<InlineNode<'input>> {
    reader.scan(|_, end| {
        Some(crate::grammar::inlines::extensions::clip(
            state, start, end, node,
        ))
    })
}

fn read_check_passthrough_attributes<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader.check(
        (state.options.compatibility_mode == crate::CompatibilityMode::Asciidoctor
            && !state.attribute_passthroughs.is_empty())
        .then_some(())
        .ok_or("literal passthrough prefix"),
    )
}

fn read_attributed_passthrough_index<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    start: usize,
) -> Option<usize> {
    read_check_passthrough_attributes(reader, state)?;
    reader.literal("\u{FFFD}\u{FFFD}\u{FFFD}")?;
    let index = reader.capture(|reader| {
        reader.skip(1, usize::MAX, |reader| {
            reader.character(|c: char| c.is_ascii_digit(), "['0'..='9']")
        })
    })?;
    reader.literal("\u{FFFD}\u{FFFD}\u{FFFD}")?;
    reader.check(
        index
            .parse::<usize>()
            .ok()
            .filter(|index| {
                state
                    .attribute_passthroughs
                    .get(*index)
                    .is_some_and(|pass| {
                        matches!(
                            pass.kind,
                            PassthroughKind::Single
                                | PassthroughKind::Double
                                | PassthroughKind::Triple
                        ) && (pass.kind != PassthroughKind::Single
                            || check_constrained_opening_boundary(
                                start,
                                state.input.as_bytes(),
                                state.outer_constrained_delimiter,
                                b'+',
                            ))
                    })
            })
            .ok_or("plus passthrough"),
    )
}

fn read_check_passthrough_prefix<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    start: usize,
) -> Option<()> {
    reader.check(
        (start == 0 || state.input.as_bytes().get(start - 1) != Some(&b'\\'))
            .then_some(())
            .ok_or("escaped passthrough prefix"),
    )
}

fn read_escaped_passthrough_attributes_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    read_check_macros(reader, state)?;
    read_check_passthrough_attributes(reader, state)?;
    reader.literal("\\")?;
    read_inline_attributes(reader, state)?;
    reader.ahead(|reader| read_attributed_passthrough_index(reader, state, 0))?;
    Some(())
}

fn read_escaped_passthrough_attributes<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let span_start = reader.pos;
    read_check_macros(reader, state)?;
    read_check_passthrough_attributes(reader, state)?;
    reader.literal("\\")?;
    let content = reader.capture(|reader| read_inline_attributes(reader, state))?;
    reader.ahead(|reader| read_attributed_passthrough_index(reader, state, 0))?;
    let span_end = reader.pos;
    Some(InlineNode::Plain(Plain {
        content: content.into(),
        escaped: true,
        location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
    }))
}

fn read_attributed_passthrough_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    read_check_macros(reader, state)?;
    read_check_passthrough_attributes(reader, state)?;
    let start = reader.pos;
    read_inline_attributes(reader, state)?;
    read_check_passthrough_prefix(reader, state, start)?;
    read_attributed_passthrough_index(reader, state, start)?;
    Some(())
}

fn read_attributed_passthrough<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let span_start = reader.pos;
    read_check_macros(reader, state)?;
    read_check_passthrough_attributes(reader, state)?;
    let start = reader.pos;
    let attrs = read_inline_attributes(reader, state)?;
    read_check_passthrough_prefix(reader, state, start)?;
    let index = read_attributed_passthrough_index(reader, state, start)?;
    let span_end = reader.pos;
    reader.check((|| {
        let pass = state
            .attribute_passthroughs
            .get(index)
            .ok_or("plus passthrough")?;
        let (roles, id) = attrs;
        let roles = if roles.is_empty() {
            crate::TokenAssignment::default()
        } else {
            roles
                .into_iter()
                .flat_map(crate::model::split_tokens)
                .collect()
        };
        Ok(InlineNode::raw(Raw {
            metadata: Some(Box::new(crate::InlineMetadata {
                roles,
                id: id.map(Box::new),
            })),
            content: pass.text.clone().unwrap_or_default(),
            subs: pass.substitutions.clone(),
            location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
        }))
    })())
}

fn read_check_attribute_profiles<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader.check(
        (!state.attribute_passthroughs.is_empty())
            .then_some(())
            .ok_or("no attribute profiles"),
    )
}

fn read_profiled_attribute_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<usize> {
    reader.literal("���")?;
    let index = reader.capture(|reader| read_digits(reader))?;
    reader.literal("���")?;
    reader.check({
        index
            .parse::<usize>()
            .ok()
            .filter(|index| {
                state
                    .attribute_passthroughs
                    .get(*index)
                    .is_some_and(|pass| !pass.attribute_fragments.is_empty())
            })
            .ok_or("not a profiled attribute")
    })
}

fn read_profiled_attribute<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<Vec<InlineNode<'input>>> {
    let span_start = reader.pos;
    let index = read_profiled_attribute_match(reader, state)?;
    let span_end = reader.pos;
    Some({
        let nodes = crate::grammar::passthrough_processing::process_attribute_placeholder(
            index, span_start, span_end, state,
        );
        // Empty profiles keep the preceding boundary; nonempty profiles
        // use their final nonempty node rather than the opaque placeholder.
        if let Some(node) = nodes.iter().rfind(|node| {
            !matches!(node, InlineNode::Plain(text) if text.content.is_empty())
                && !matches!(node, InlineNode::Raw(text) if text.content.is_empty())
        }) {
            record_url_boundary(state, node, span_end, Substitution::Attributes);
        } else {
            state.last_url_boundary = match state.last_url_boundary {
                Some(InlineUrlBoundary::Formatted(end)) if end == span_start => {
                    Some(InlineUrlBoundary::Formatted(span_end))
                }
                Some(InlineUrlBoundary::Protected(end)) if end == span_start => {
                    Some(InlineUrlBoundary::Protected(span_end))
                }
                Some(InlineUrlBoundary::Text(end, previous)) if end == span_start => {
                    Some(InlineUrlBoundary::Text(span_end, previous))
                }
                _ => Some(InlineUrlBoundary::Text(
                    span_end,
                    state.input[..span_start].chars().next_back(),
                )),
            };
        }
        nodes
    })
}

fn read_verbatim_anchor<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    read_check_macros(reader, state)?;
    reader
        .attempt(|reader| read_escaped_anchor_macro(reader, state))
        .or_else(|| {
            reader.attempt(|reader| {
                reader.ahead(|reader| {
                    reader.skip(1, usize::MAX, |reader| reader.literal("\\"))?;
                    reader.literal("[[")?;
                    Some(())
                })?;
                read_escaped_syntax(reader, state)
            })
        })
        .or_else(|| read_inline_anchor(reader, state))
}

fn read_verbatim_footnote<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    read_check_macros(reader, state)?;
    reader
        .attempt(|reader| {
            let span_start = reader.pos;
            reader.literal("\\")?;
            reader.ahead(|reader| read_footnote_match(reader))?;
            let content = reader.capture(|reader| {
                reader.literal("footnote:")?;
                reader.attempt(|reader| read_id(reader));
                reader.literal("[")?;
                Some(())
            })?;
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
        .or_else(|| read_footnote(reader, state))
}

fn read_verbatim_link<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    read_check_macros(reader, state)?;
    reader
        .attempt(|reader| {
            reader.ahead(|reader| {
                reader.skip(1, usize::MAX, |reader| reader.literal("\\"))?;
                read_verbatim_link_match(reader, state, true)?;
                Some(())
            })?;
            read_escaped_syntax(reader, state)
        })
        .or_else(|| {
            reader.attempt(|reader| {
                let span_start = reader.pos;
                reader.literal("\\")?;
                let content = reader.capture(|reader| {
                    read_check_autolinks(reader, state)?;
                    read_inline_autolink_match(reader, state, true)?;
                    Some(())
                })?;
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
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.ahead(|reader| reader.character(|c| matches!(c, '<'), "['<']"))?;
                read_cross_reference_shorthand(reader, state)
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.ahead(|reader| reader.character(|c| matches!(c, 'x'), "['x']"))?;
                read_cross_reference_macro(reader, state)
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.ahead(|reader| reader.character(|c| matches!(c, 'l'), "['l']"))?;
                read_link_macro(reader, state)
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.ahead(|reader| reader.character(|c| matches!(c, 'l'), "['l']"))?;
                read_literal_link_target(reader, state)
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.ahead(|reader| reader.character(|c| matches!(c, 'm'), "['m']"))?;
                read_mailto_macro(reader, state)
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader
                    .ahead(|reader| reader.character(|c| matches!(c, 'h' | 'f'), "['h' | 'f']"))?;
                read_url_macro(reader, state)
            })
        })
        .or_else(|| {
            read_check_autolinks(reader, state)?;
            read_inline_autolink(reader, state)
        })
}

fn read_verbatim_link_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    escaped: bool,
) -> Option<()> {
    reader
        .attempt(|reader| read_cross_reference_shorthand_match(reader))
        .or_else(|| reader.attempt(|reader| read_cross_reference_macro_match(reader, state)))
        .or_else(|| reader.attempt(|reader| read_link_macro_match(reader, state)))
        .or_else(|| reader.attempt(read_mailto_macro_match))
        .or_else(|| reader.attempt(|reader| read_url_macro_match(reader, state, escaped)))
        .or_else(|| reader.attempt(|reader| read_literal_link_target_match(reader, state)))
        .or_else(|| {
            read_check_autolinks(reader, state)?;
            read_inline_autolink_match(reader, state, escaped)?;
            Some(())
        })
}

fn read_verbatim_index_term<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    read_check_index_terms(reader, state)?;
    reader
        .attempt(|reader| {
            reader.ahead(|reader| reader.character(|c| matches!(c, '\\'), "['\\\\']"))?;
            read_escaped_index_prefix(reader, state)
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.ahead(|reader| {
                    reader.skip(1, usize::MAX, |reader| reader.literal("\\"))?;
                    read_index_term_match(reader, state)?;
                    Some(())
                })?;
                read_escaped_syntax(reader, state)
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.ahead(|reader| reader.character(|c| matches!(c, '('), "['(']"))?;
                read_index_term_concealed(reader, state)
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.ahead(|reader| reader.character(|c| matches!(c, '('), "['(']"))?;
                read_index_term_flow(reader, state)
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.ahead(|reader| reader.character(|c| matches!(c, 'i'), "['i']"))?;
                read_indexterm_macro(reader, state)
            })
        })
        .or_else(|| {
            reader.ahead(|reader| reader.character(|c| matches!(c, 'i'), "['i']"))?;
            read_indexterm2_macro(reader, state)
        })
}

#[expect(
    clippy::too_many_lines,
    reason = "keep alternatives in recognition order with their commit points"
)]
fn read_verbatim_plain_text<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let span_start = reader.pos;
    let content = reader.capture(|reader| {
        reader.skip(1, usize::MAX, |reader| {
            reader.absent(|reader| read_profiled_attribute_match(reader, state))?;
            reader.absent(|reader| {
                read_check_index_terms(reader, state)?;
                reader
                    .attempt(|reader| {
                        reader.ahead(|reader| {
                            reader.skip(1, usize::MAX, |reader| reader.literal("\\"))?;
                            read_index_term_match(reader, state)?;
                            Some(())
                        })?;
                        read_escaped_syntax_match(reader, state)?;
                        Some(())
                    })
                    .or_else(|| read_index_term_match(reader, state))?;
                Some(())
            })?;
            reader.absent(|reader| read_escaped_passthrough_attributes_match(reader, state))?;
            reader.absent(|reader| read_attributed_passthrough_match(reader, state))?;
            reader.absent(|reader| {
                read_check_macros(reader, state)?;
                {
                    reader.attempt(|reader| reader.literal("\\"));
                    read_footnote_match(reader)?;
                    Some(())
                }?;
                Some(())
            })?;
            reader.absent(|reader| read_escaped_passthrough_attributes_match(reader, state))?;
            reader.absent(|reader| read_attributed_passthrough_match(reader, state))?;
            reader.absent(|reader| {
                read_check_macros(reader, state)?;
                reader
                    .attempt(|reader| {
                        reader.attempt(|reader| reader.literal("\\"));
                        read_anchor_macro_pattern(reader, state)?;
                        Some(())
                    })
                    .or_else(|| reader.attempt(|reader| read_inline_anchor_match(reader, state)))
                    .or_else(|| {
                        reader.ahead(|reader| {
                            reader.skip(1, usize::MAX, |reader| reader.literal("\\"))?;
                            reader.literal("[[")?;
                            Some(())
                        })?;
                        read_escaped_syntax_match(reader, state)?;
                        Some(())
                    })?;
                Some(())
            })?;
            reader.absent(|reader| read_escaped_passthrough_attributes_match(reader, state))?;
            reader.absent(|reader| read_attributed_passthrough_match(reader, state))?;
            reader.absent(|reader| {
                read_check_macros(reader, state)?;
                reader
                    .attempt(|reader| read_verbatim_link_match(reader, state, false))
                    .or_else(|| {
                        reader.attempt(|reader| {
                            reader.ahead(|reader| {
                                reader.skip(1, usize::MAX, |reader| reader.literal("\\"))?;
                                read_verbatim_link_match(reader, state, true)?;
                                Some(())
                            })?;
                            read_escaped_syntax_match(reader, state)?;
                            Some(())
                        })
                    })
                    .or_else(|| {
                        reader.literal("\\")?;
                        read_check_autolinks(reader, state)?;
                        read_inline_autolink_match(reader, state, true)?;
                        Some(())
                    })?;
                Some(())
            })?;
            reader.absent(|reader| {
                read_check_quotes(reader, state)?;
                reader
                    .attempt(|reader| read_escaped_syntax_match(reader, state))
                    .or_else(|| {
                        reader.attempt(|reader| read_bold_text_unconstrained_match(reader, state))
                    })
                    .or_else(|| {
                        reader.attempt(|reader| read_bold_text_constrained_match(reader, state))
                    })
                    .or_else(|| {
                        reader.attempt(|reader| read_italic_text_unconstrained_match(reader, state))
                    })
                    .or_else(|| {
                        reader.attempt(|reader| read_italic_text_constrained_match(reader, state))
                    })
                    .or_else(|| {
                        reader.attempt(|reader| {
                            read_monospace_text_unconstrained_match(reader, state)
                        })
                    })
                    .or_else(|| {
                        reader
                            .attempt(|reader| read_monospace_text_constrained_match(reader, state))
                    })
                    .or_else(|| {
                        reader.attempt(|reader| {
                            read_highlight_text_unconstrained_match(reader, state)
                        })
                    })
                    .or_else(|| {
                        reader
                            .attempt(|reader| read_highlight_text_constrained_match(reader, state))
                    })
                    .or_else(|| reader.attempt(|reader| read_superscript_text_match(reader, state)))
                    .or_else(|| reader.attempt(|reader| read_subscript_text_match(reader, state)))
                    .or_else(|| {
                        reader.attempt(|reader| read_curved_quotation_text_match(reader, state))
                    })
                    .or_else(|| {
                        reader.attempt(|reader| read_curved_apostrophe_text_match(reader, state))
                    })
                    .or_else(|| read_standalone_curved_apostrophe_match(reader, state))?;
                Some(())
            })?;
            reader.any()?;
            Some(())
        })
    })?;
    let span_end = reader.pos;
    Some({
        InlineNode::Plain(Plain {
            content: content.into(),
            location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
            escaped: false,
        })
    })
}

// Reduced inline rule set for "quotes" substitution in passthroughs.
// Only matches formatting markup + escaped markup + plain text.
// Explicit attribute profiles can insert their own enabled constructs.
pub(in crate::grammar) fn quotes_only_inlines<'input>(
    input: &'input str,
    state: &mut ParserState<'input>,
) -> Result<Vec<InlineNode<'input>>, SyntaxError> {
    Cursor::parse(input, true, |reader| {
        read_quotes_only_inlines(reader, state)
    })
}

fn read_quotes_only_inlines<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<Vec<InlineNode<'input>>> {
    reader
        .attempt(|reader| {
            read_check_attribute_profiles(reader, state)?;
            let chunks = reader.collect(1, usize::MAX, |reader| {
                reader
                    .attempt(|reader| read_profiled_attribute(reader, state))
                    .or_else(|| {
                        reader.collect(1, usize::MAX, |reader| read_quotes_inline(reader, state))
                    })
            })?;
            Some(chunks.into_iter().flatten().collect())
        })
        .or_else(|| reader.collect(1, usize::MAX, |reader| read_quotes_inline(reader, state)))
}

fn read_quotes_inline<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    reader
        .attempt(|reader| read_quotes_non_plain_text(reader, state))
        .or_else(|| read_quotes_plain_text(reader, state))
}

// Non-plain-text alternatives for quotes-only mode: formatting markup only.
// Keep in sync with the formatting entries in `non_plain_text` above.
fn read_quotes_non_plain_text<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    read_check_quotes(reader, state)?;
    reader
        .attempt(|reader| read_escaped_superscript_subscript(reader, state))
        .or_else(|| reader.attempt(|reader| read_escaped_syntax(reader, state)))
        .or_else(|| reader.attempt(|reader| read_bold_text_unconstrained(reader, state)))
        .or_else(|| reader.attempt(|reader| read_bold_text_constrained(reader, state)))
        .or_else(|| reader.attempt(|reader| read_italic_text_unconstrained(reader, state)))
        .or_else(|| reader.attempt(|reader| read_italic_text_constrained(reader, state)))
        .or_else(|| reader.attempt(|reader| read_monospace_text_unconstrained(reader, state)))
        .or_else(|| reader.attempt(|reader| read_monospace_text_constrained(reader, state)))
        .or_else(|| reader.attempt(|reader| read_highlight_text_unconstrained(reader, state)))
        .or_else(|| reader.attempt(|reader| read_highlight_text_constrained(reader, state)))
        .or_else(|| reader.attempt(|reader| read_superscript_text(reader, state)))
        .or_else(|| reader.attempt(|reader| read_subscript_text(reader, state)))
        .or_else(|| reader.attempt(|reader| read_curved_quotation_text(reader, state)))
        .or_else(|| reader.attempt(|reader| read_curved_apostrophe_text(reader, state)))
        .or_else(|| read_standalone_curved_apostrophe(reader, state))
}

// Plain text for quotes-only mode: reduced negative lookaheads (formatting patterns only).
// Keep in sync with the formatting lookaheads in `plain_text` below.
fn read_quotes_plain_text<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    text_run(reader, state, true)
}

#[expect(
    clippy::too_many_lines,
    reason = "keep alternatives in recognition order with their commit points"
)]
fn read_non_plain_text<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    // Prefixes disambiguate most candidates. Preserve precedence within
    // each group, including escapes before markup and mailto before URLs.
    let first = *reader.rest().as_bytes().first()?;
    let node = match first {
        b'f' if reader.rest().starts_with("footnote:") => reader
            .attempt(|reader| {
                read_check_macros(reader, state)?;
                read_footnote(reader, state)
            })
            .or_else(|| {
                reader.attempt(|reader| {
                    read_check_macros(reader, state)?;
                    read_url_macro(reader, state)
                })
            }),
        b'h' | b'f' => reader.attempt(|reader| {
            read_check_macros(reader, state)?;
            read_url_macro(reader, state)
        }),
        b'\\' => reader
            .attempt(|reader| read_escaped_superscript_subscript(reader, state))
            .or_else(|| {
                reader.attempt(|reader| {
                    read_check_index_terms(reader, state)?;
                    read_escaped_index_prefix(reader, state)
                })
            })
            .or_else(|| {
                reader.attempt(|reader| {
                    read_check_macros(reader, state)?;
                    read_escaped_anchor_macro(reader, state)
                })
            })
            .or_else(|| reader.attempt(|reader| read_index_label_bracket(reader, state)))
            .or_else(|| reader.attempt(|reader| read_escaped_label_character(reader, state)))
            .or_else(|| reader.attempt(|reader| read_escaped_passthrough_attributes(reader, state)))
            .or_else(|| reader.attempt(|reader| read_escaped_syntax(reader, state))),
        b'(' => reader
            .attempt(|reader| {
                read_check_index_terms(reader, state)?;
                read_index_term_concealed(reader, state)
            })
            .or_else(|| {
                reader.attempt(|reader| {
                    read_check_index_terms(reader, state)?;
                    read_index_term_flow(reader, state)
                })
            }),
        b'i' => reader
            .attempt(|reader| {
                read_check_index_terms(reader, state)?;
                read_indexterm_macro(reader, state)
            })
            .or_else(|| {
                reader.attempt(|reader| {
                    read_check_index_terms(reader, state)?;
                    read_indexterm2_macro(reader, state)
                })
            })
            .or_else(|| {
                reader.attempt(|reader| {
                    read_check_macros(reader, state)?;
                    read_inline_image(reader, state)
                })
            })
            .or_else(|| {
                reader.attempt(|reader| {
                    read_check_macros(reader, state)?;
                    read_inline_icon(reader, state)
                })
            }),
        b'[' => reader
            .attempt(|reader| read_attributed_passthrough(reader, state))
            .or_else(|| {
                reader.attempt(|reader| {
                    read_check_macros(reader, state)?;
                    read_invalid_bibliography_anchor(reader, state)
                })
            })
            .or_else(|| {
                reader.attempt(|reader| {
                    read_check_macros(reader, state)?;
                    read_inline_anchor(reader, state)
                })
            }),
        b'a' => reader
            .attempt(|reader| {
                read_check_macros(reader, state)?;
                read_inline_anchor(reader, state)
            })
            .or_else(|| {
                reader.attempt(|reader| {
                    read_check_macros(reader, state)?;
                    read_inline_stem(reader, state)
                })
            }),
        b'<' => reader.attempt(|reader| {
            read_check_macros(reader, state)?;
            read_cross_reference_shorthand(reader, state)
        }),
        b'x' => reader.attempt(|reader| {
            read_check_macros(reader, state)?;
            read_cross_reference_macro(reader, state)
        }),
        b'\n' | b'\r' => reader.attempt(|reader| {
            read_check_hardbreaks(reader, state)?;
            read_automatic_line_break(reader, state)
        }),
        b' ' => reader.attempt(|reader| {
            read_check_post_replacements(reader, state)?;
            read_hard_wrap(reader, state)
        }),
        b's' => reader.attempt(|reader| {
            read_check_macros(reader, state)?;
            read_inline_stem(reader, state)
        }),
        b'l' => reader
            .attempt(|reader| {
                read_check_macros(reader, state)?;
                read_inline_stem(reader, state)
            })
            .or_else(|| {
                reader.attempt(|reader| {
                    read_check_macros(reader, state)?;
                    read_link_macro(reader, state)
                })
            })
            .or_else(|| {
                reader.attempt(|reader| {
                    read_check_macros(reader, state)?;
                    read_literal_link_target(reader, state)
                })
            }),
        b'k' => reader.attempt(|reader| {
            read_check_macros(reader, state)?;
            read_inline_keyboard(reader, state)
        }),
        b'b' => reader.attempt(|reader| {
            read_check_macros(reader, state)?;
            read_inline_button(reader, state)
        }),
        b'm' => reader
            .attempt(|reader| {
                read_check_macros(reader, state)?;
                read_inline_menu(reader, state)
            })
            .or_else(|| {
                reader.attempt(|reader| {
                    read_check_macros(reader, state)?;
                    read_mailto_macro(reader, state)
                })
            }),
        b'"' => reader.attempt(|reader| {
            read_check_macros(reader, state)?;
            read_inline_implicit_menu(reader, state)
        }),
        b'p' => reader.attempt(|reader| {
            read_check_macros(reader, state)?;
            read_inline_pass(reader, state)
        }),
        _ => None,
    };
    if node.is_some() {
        return node;
    }
    // An email address can begin with punctuation, even a quote.
    if let Some(link) = reader.attempt(|reader| {
        read_autolink_ahead(reader, state)?;
        read_check_macros(reader, state)?;
        read_check_autolinks(reader, state)?;
        read_inline_autolink(reader, state)
    }) {
        return Some(link);
    }
    if first == b' ' {
        read_check_post_replacements(reader, state)?;
        return read_inline_line_break(reader, state);
    }
    read_check_quotes(reader, state)?;
    match first {
        b'[' => reader
            .attempt(|reader| read_bold_text_unconstrained(reader, state))
            .or_else(|| reader.attempt(|reader| read_bold_text_constrained(reader, state)))
            .or_else(|| reader.attempt(|reader| read_italic_text_unconstrained(reader, state)))
            .or_else(|| reader.attempt(|reader| read_italic_text_constrained(reader, state)))
            .or_else(|| reader.attempt(|reader| read_monospace_text_unconstrained(reader, state)))
            .or_else(|| reader.attempt(|reader| read_monospace_text_constrained(reader, state)))
            .or_else(|| reader.attempt(|reader| read_highlight_text_unconstrained(reader, state)))
            .or_else(|| reader.attempt(|reader| read_highlight_text_constrained(reader, state)))
            .or_else(|| reader.attempt(|reader| read_superscript_text(reader, state)))
            .or_else(|| reader.attempt(|reader| read_subscript_text(reader, state)))
            .or_else(|| reader.attempt(|reader| read_curved_quotation_text(reader, state)))
            .or_else(|| reader.attempt(|reader| read_curved_apostrophe_text(reader, state))),
        b'*' => reader
            .attempt(|reader| read_bold_text_unconstrained(reader, state))
            .or_else(|| reader.attempt(|reader| read_bold_text_constrained(reader, state))),
        b'_' => reader
            .attempt(|reader| read_italic_text_unconstrained(reader, state))
            .or_else(|| reader.attempt(|reader| read_italic_text_constrained(reader, state))),
        b'`' => reader
            .attempt(|reader| read_monospace_text_unconstrained(reader, state))
            .or_else(|| reader.attempt(|reader| read_monospace_text_constrained(reader, state)))
            .or_else(|| reader.attempt(|reader| read_standalone_curved_apostrophe(reader, state))),
        b'#' => reader
            .attempt(|reader| read_highlight_text_unconstrained(reader, state))
            .or_else(|| reader.attempt(|reader| read_highlight_text_constrained(reader, state))),
        b'^' => reader.attempt(|reader| read_superscript_text(reader, state)),
        b'~' => reader.attempt(|reader| read_subscript_text(reader, state)),
        b'"' => reader.attempt(|reader| read_curved_quotation_text(reader, state)),
        b'\'' => reader.attempt(|reader| read_curved_apostrophe_text(reader, state)),
        _ => None,
    }
}

pub(in crate::grammar::inlines) fn index_term_attribute_ranges<'input>(
    input: &'input str,
    state: &mut ParserState<'input>,
) -> Result<Vec<Range<usize>>, SyntaxError> {
    Cursor::parse(input, true, |reader| {
        read_index_term_attribute_ranges(reader, state)
    })
}

pub(in crate::grammar::inlines) fn named_index_term_list<'input>(
    input: &'input str,
    _state: &mut ParserState<'input>,
    base: usize,
) -> Result<Vec<IndexTermSegment<'input>>, SyntaxError> {
    Cursor::parse(input, true, |reader| {
        read_named_index_term_list(reader, base)
    })
}

// Parse comma-separated index term list with support for quoted segments
// e.g., "knight, Knight of the Round Table, Lancelot"
// or "knight, \"Arthur, King\"" (quoted segment with embedded comma)
pub(in crate::grammar::inlines) fn index_term_list<'input>(
    input: &'input str,
    _state: &mut ParserState<'input>,
    base: usize,
) -> Result<Vec<IndexTermSegment<'input>>, SyntaxError> {
    Cursor::parse(input, true, |reader| read_index_term_list(reader, base))
}

pub(in crate::grammar::inlines) fn ui_separators<'input>(
    input: &'input str,
    state: &mut ParserState<'input>,
) -> Result<Vec<Separator>, SyntaxError> {
    Cursor::parse(input, true, |reader| read_ui_separators(reader, state))
}
