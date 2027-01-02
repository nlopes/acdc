#[cfg(test)]
use super::tests::{BRACKET_SCANS, LABEL_BYTES, PATH_SPACES, ROLE_SCANS, URL_TARGET_BYTES};
use crate::{
    Anchor, Autolink, Button, CompatibilityMode, Footnote, FormatKind, Formatted, FormattingForm,
    Icon, InlineNode, InlinePassthrough, KeyboardShortcut, LineBreak, Link, Mailto, MenuPath,
    PassthroughKind, Plain, Raw, Source, StandaloneCurvedApostrophe, Stem, StemNotation, UrlMacro,
    Warning, WarningKind,
    grammar::{
        ParserState,
        attributes::AttributeQuote,
        helpers::{
            BlockParsingMetadata, PositionWithOffset, bracket_anchor_id, image_data_uri,
            is_valid_bibliography_id,
        },
        inline_boundaries::check_constrained_closing_at_end,
        inline_processing::{plain_escaped_label, process_formatted_inlines},
        inlines::{
            attributes::{
                InlineAttributes, Shorthand, formatted_span, parse_content, passthrough_metadata,
                process_media_content,
            },
            bare_urls::{bare_url_path_end, target_reference_len},
            index_terms::{
                IndexTermForm, IndexTermSegment, expand_escaped_index_terms, parse_index_term,
                trimmed_index_term_segment,
            },
            links::{
                self, LinkContent, ProcessedLinkContent, TargetKind, process_link_content,
                xref_macro_text,
            },
            recognition::{
                anchor_close, angle_macro_allowed, attribute_in_token, attribute_value_end,
                autolink_start, balanced_bracket_end, byte_came_from_attribute,
                catalog_escape_allowed, check_quote_closing_boundary, check_quote_opening_boundary,
                finish_label, finish_quote_search, first_macro, first_reference_end,
                first_role_field, formatting_link_prefix, formatting_text_end, has_at_sign_ahead,
                has_inline_line_break_prefix, index_content_present, label_close,
                label_macro_position, label_tail_available, link_label_opening_ahead,
                macro_context_allowed, macro_token_allowed, media_macro_position,
                passthrough_opening_boundary, plain_text_end, plain_text_start, profiled_url_end,
                quote_followed_by_attribute, quote_may_precede_macro, record_url_boundary,
                remember_incomplete_label, resolved_formatting, skip_quote_marker,
                spaced_target_open, structural_token_allowed, target_italic_start,
                unconstrained_pair_end, url_opening_allowed, visible_label_bracket,
            },
            text::{
                parse_bracket_label, parse_footnote_content, parse_shorthand_label,
                process_inlines_or_err, registration_source,
            },
            ui::{
                Separator, is_implicit_menu, menu_separator_enabled, parse_keyboard_keys,
                parse_menu_items,
            },
        },
        state::{InlineRules, LabelKind},
    },
};
use std::ops::Range;

peg::parser! {
    pub(crate) grammar inline_parser(state: &mut ParserState<'input>) for str {
        use std::borrow::Cow;
        use crate::model::{Substitution, substitution::parse_substitution};

        // Each action gets the byte range of its preceding sequence.
        inject span_start(_input, l, _r) -> usize { l }
        inject span_end(_input, _l, r) -> usize { r }

        // Group consecutive ordinary nodes so profiles need no vector per node.
        // Expansions still run at their source position, before later macros.
        pub(in crate::grammar) rule inlines() -> Vec<InlineNode<'input>>
        = check_attribute_profiles() chunks:(profiled_attribute() / nodes:normal_inline()+ { nodes })+ {? expand_escaped_index_terms(chunks.into_iter().flatten().collect(), state) }
        / nodes:normal_inline()+ {? expand_escaped_index_terms(nodes, state) }

        // Untransformed, single-line paragraphs can store the width and
        // kind of each accepted node without collecting a Vec<InlineNode>.
        // Never publish a partial buffer on failure.
        pub(in crate::grammar) rule short_inlines(out: &mut Vec<crate::storage::Token>)
        // The caller has excluded macro, escape and attribute syntax. Use
        // the same quote and text rules without probing unrelated macros.
        = (start:position!() node:(ordinary_text_start() text:plain_text() { text } / quotes_non_plain_text() / plain_text()) end:position!() {?
            let text = state.input.get(start..end).ok_or("inline range")?;
            out.push(crate::storage::Token::encode(&node, text, start).ok_or("short inline")?);
            Ok(())
        })+

        rule normal_inline() -> InlineNode<'input>
        = node:(ordinary_text_start() text:plain_text() { text } / non_plain_text() / plain_text()) {
            record_url_boundary(state, &node, span_end, Substitution::Quotes);
            node
        }

        pub(in crate::grammar) rule inlines_no_autolinks() -> Vec<InlineNode<'input>>
        = inlines()

        pub(in crate::grammar) rule verbatim_inlines() -> Vec<InlineNode<'input>>
        = check_attribute_profiles() chunks:(profiled_attribute() / nodes:verbatim_inline()+ { nodes })+ {? expand_escaped_index_terms(chunks.into_iter().flatten().collect(), state) }
        / nodes:verbatim_inline()+ {? expand_escaped_index_terms(nodes, state) }

        rule verbatim_inline() -> InlineNode<'input>
        = node:(escaped_passthrough_attributes() / attributed_passthrough() / verbatim_index_term() / verbatim_footnote() / verbatim_anchor() / verbatim_link() / quotes_non_plain_text() / verbatim_plain_text()) {
            record_url_boundary(state, &node, span_end, Substitution::Quotes);
            node
        }

        pub(in crate::grammar) rule extension_inlines(verbatim: bool) -> Vec<InlineNode<'input>>
        = check_attribute_profiles() chunks:(profiled_attribute() / nodes:registered_inline(verbatim)+ { nodes })+ {? expand_escaped_index_terms(chunks.into_iter().flatten().collect(), state) }
        / nodes:registered_inline(verbatim)+ {? expand_escaped_index_terms(nodes, state) }

        rule registered_inline(verbatim: bool) -> InlineNode<'input>
        = node:extension_inline() {
            record_url_boundary(state, &node, span_end, Substitution::Quotes);
            node
        }
        / start:position!() node:(({? verbatim.then_some(()).ok_or("prose") }) n:verbatim_inline() { n } / normal_inline()) clipped:clip_extension(start, node) {
            record_url_boundary(state, &clipped, span_end, Substitution::Quotes);
            clipped
        }

        rule extension_inline() -> InlineNode<'input>
        = #{|_, pos| crate::grammar::inlines::extensions::recognize(state, pos)}

        rule clip_extension(start: usize, node: InlineNode<'input>) -> InlineNode<'input>
        = #{|_, end| crate::grammar::inlines::extensions::clip(state, start, end, node)}

        rule check_passthrough_attributes()
        = {? (state.options.compatibility_mode == CompatibilityMode::Asciidoctor && !state.attribute_passthroughs.is_empty()).then_some(()).ok_or("literal passthrough prefix") }
        rule attributed_passthrough_index(start: usize) -> usize
        = check_passthrough_attributes() "\u{FFFD}\u{FFFD}\u{FFFD}" index:$(['0'..='9']+) "\u{FFFD}\u{FFFD}\u{FFFD}" {?
            index.parse::<usize>().ok().filter(|index| {
                state.attribute_passthroughs.get(*index).is_some_and(|pass| match pass.kind {
                    PassthroughKind::Single => passthrough_opening_boundary(state, start),
                    PassthroughKind::Double | PassthroughKind::Triple => true,
                    PassthroughKind::Macro | PassthroughKind::AttributeRef => false,
                })
            }).ok_or("plus passthrough")
        }

        rule check_passthrough_prefix(start: usize)
        = {? (start == 0 || state.input.as_bytes().get(start - 1) != Some(&b'\\')).then_some(()).ok_or("escaped passthrough prefix") }

        // Plus passthroughs take their brackets before attribute expansion.
        // The text between the two brackets can still come from a reference.
        rule passthrough_attributes() -> InlineAttributes<'input>
        = start:position!() attrs:bracket_attributes() end:position!() {?
            (!byte_came_from_attribute(state, start) && !byte_came_from_attribute(state, end - 1)
                && state.empty_attribute_offsets.binary_search(&end).is_err())
                .then_some(attrs).ok_or("later passthrough attributes")
        }

        rule escaped_passthrough_attributes_match()
        = check_macros() check_passthrough_attributes() "\\" passthrough_attributes() &attributed_passthrough_index(0)

        rule escaped_passthrough_attributes() -> InlineNode<'input>
        = check_macros() check_passthrough_attributes() "\\" content:$(passthrough_attributes()) &attributed_passthrough_index(0) {
            InlineNode::Plain(Plain { content: content.into(), escaped: true, location: state.create_block_location(span_start, span_end, state.inline_ctx.offset) })
        }

        rule attributed_passthrough_match()
        = check_macros() check_passthrough_attributes() start:position!() passthrough_attributes() check_passthrough_prefix(start) attributed_passthrough_index(start)

        rule attributed_passthrough() -> InlineNode<'input>
        = check_macros() check_passthrough_attributes() start:position!() attrs:passthrough_attributes() end:position!() check_passthrough_prefix(start) index:attributed_passthrough_index(start) {?
            let pass = state.attribute_passthroughs.get(index).ok_or("plus passthrough")?;
            let (roles, id) = passthrough_metadata(state, start..end, attrs).ok_or("invalid passthrough attributes")?;
            let roles = if roles.is_empty() {
                crate::TokenAssignment::default()
            } else {
                roles.into_iter().flat_map(crate::model::split_tokens).collect()
            };
            Ok(InlineNode::raw(Raw {
                metadata: Some(Box::new(crate::InlineMetadata { roles, id: id.map(Box::new) })),
                content: pass.text.clone().unwrap_or_default(),
                subs: pass.substitutions.clone(),
                location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
            }))
        }

        rule check_attribute_profiles()
        = {? (!state.attribute_passthroughs.is_empty()).then_some(()).ok_or("no attribute profiles") }

        rule profiled_attribute_match() -> usize
        = "���" index:$(digits()) "���" {?
            index.parse::<usize>().ok().filter(|index| {
                state.attribute_passthroughs.get(*index).is_some_and(|pass| !pass.attribute_fragments.is_empty())
            }).ok_or("not a profiled attribute")
        }

        rule profiled_attribute() -> Vec<InlineNode<'input>>
        = nodes:profiled_attribute_nodes() attribute_break_end(&nodes)? { nodes }

        // A break already emitted by the declaration owns one newline,
        // just like a space and plus written directly in the paragraph.
        rule attribute_break_end(nodes: &[InlineNode<'input>])
        = line_break_eol() !check_hardbreaks() {?
            matches!(nodes.last(), Some(InlineNode::LineBreak(_))).then_some(()).ok_or("attribute line break")
        }

        rule profiled_attribute_nodes() -> Vec<InlineNode<'input>>
        = index:profiled_attribute_match() {
            let nodes = crate::grammar::passthrough_processing::process_attribute_placeholder(index, span_start, span_end, state);
            // Empty profiles keep the preceding boundary; nonempty profiles
            // use their final nonempty node rather than the opaque placeholder.
            if let Some(node) = nodes.iter().rfind(|node|
                !matches!(node, InlineNode::Plain(text) if text.content.is_empty())
                    && !matches!(node, InlineNode::Raw(text) if text.content.is_empty())) {
                record_url_boundary(state, node, span_end, Substitution::Attributes);
            } else {
                state.last_url_boundary = Some(state.move_url_boundary(span_start, span_end));
            }
            nodes
        }

        rule verbatim_anchor() -> InlineNode<'input>
        = check_macros() node:(
            node:escaped_anchor_macro() { node }
            / &("\\"+ "[[") node:escaped_syntax() { node }
            / node:inline_anchor() { node }
        ) { node }

        rule verbatim_footnote() -> InlineNode<'input>
        = check_macros() node:(
            "\\" &footnote_match() content:$("footnote:" id()? "[") {
                InlineNode::Plain(Plain {
                    content: content.into(),
                    location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
                    escaped: false,
                })
            }
            / node:footnote() { node }
        ) { node }

        rule verbatim_link() -> InlineNode<'input>
        = check_macros() node:(
            &("\\"+ verbatim_link_match(true)) node:escaped_syntax() { node }
            / "\\" content:$(check_autolinks() inline_autolink_match(true)) {
                InlineNode::Plain(Plain {
                    content: content.into(),
                    location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
                    escaped: false,
                })
            }
            / &['<'] node:cross_reference_shorthand() { node }
            / &['x'] node:cross_reference_macro() { node }
            / &['l'] node:link_macro() { node }
            / &['l'] node:literal_link_target() { node }
            / &['m'] node:mailto_macro() { node }
            / &['h' | 'f' | 'i'] node:url_macro() { node }
            / check_autolinks() node:inline_autolink() { node }
        ) { node }

        rule verbatim_link_match(escaped: bool)
        = cross_reference_shorthand_match() / cross_reference_macro_match()
        / link_macro_match() / mailto_macro_match() / url_macro_match(escaped)
        / literal_link_target_match()
        / check_autolinks() inline_autolink_match(escaped)

        rule verbatim_index_term() -> InlineNode<'input>
        = check_index_terms() node:(
            &['\\'] node:escaped_index_prefix() { node }
            / &("\\"+ index_term_match()) node:escaped_syntax() { node }
            / &['('] node:index_term_concealed() { node }
            / &['('] node:index_term_flow() { node }
            / &['i'] node:indexterm_macro() { node }
            / &['i'] node:indexterm2_macro() { node }
        ) { node }

        rule verbatim_plain_text() -> InlineNode<'input>
        = content:$((
            !profiled_attribute_match()
            !(check_index_terms() (
                &("\\"+ index_term_match()) escaped_syntax_match() / index_term_match()
            ))
            !escaped_passthrough_attributes_match()
            !attributed_passthrough_match()
            !(check_macros() ("\\"? footnote_match()))
            !escaped_passthrough_attributes_match()
            !attributed_passthrough_match()
            !(check_macros() (
                "\\"? anchor_macro_pattern() / inline_anchor_match()
                / &("\\"+ "[[") escaped_syntax_match()
            ))
            !escaped_passthrough_attributes_match()
            !attributed_passthrough_match()
            !(check_macros() (
                verbatim_link_match(false)
                / &("\\"+ verbatim_link_match(true)) escaped_syntax_match()
                / "\\" check_autolinks() inline_autolink_match(true)
            ))
            !(check_quotes() (
                escaped_syntax_match() / bold_text_unconstrained_match() / bold_text_constrained_match()
                / italic_text_unconstrained_match() / italic_text_constrained_match()
                / monospace_text_unconstrained_match() / monospace_text_constrained_match()
                / highlight_text_unconstrained_match() / highlight_text_constrained_match()
                / superscript_text_match() / subscript_text_match()
                / curved_quotation_text_match() / curved_apostrophe_text_match() / standalone_curved_apostrophe_match()
            ))
            literal_character()
        )+) {
            InlineNode::Plain(Plain {
                content: content.into(),
                location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
                escaped: false,
            })
        }

        /// Reduced inline rule set for "quotes" substitution in passthroughs.
        /// Only matches formatting markup + escaped markup + plain text.
        /// Explicit attribute profiles can insert their own enabled constructs.
        pub(in crate::grammar) rule quotes_only_inlines() -> Vec<InlineNode<'input>>
        = check_attribute_profiles() chunks:(profiled_attribute() / nodes:quotes_inline()+ { nodes })+ { chunks.into_iter().flatten().collect() }
        / quotes_inline()+

        rule quotes_inline() -> InlineNode<'input>
        = quotes_non_plain_text() / quotes_plain_text()

        /// Non-plain-text alternatives for quotes-only mode: formatting markup only.
        /// Keep in sync with the formatting entries in `non_plain_text` above.
        rule quotes_non_plain_text() -> InlineNode<'input>
        = check_quotes() inline:(
            escaped_super_sub:escaped_superscript_subscript() { escaped_super_sub }
            / escaped_syntax:escaped_syntax() { escaped_syntax }
            / bold_text_unconstrained:bold_text_unconstrained() { bold_text_unconstrained }
            / bold_text_constrained:bold_text_constrained() { bold_text_constrained }
            / italic_text_unconstrained:italic_text_unconstrained() { italic_text_unconstrained }
            / italic_text_constrained:italic_text_constrained() { italic_text_constrained }
            / monospace_text_unconstrained:monospace_text_unconstrained() { monospace_text_unconstrained }
            / monospace_text_constrained:monospace_text_constrained() { monospace_text_constrained }
            / highlight_text_unconstrained:highlight_text_unconstrained() { highlight_text_unconstrained }
            / highlight_text_constrained:highlight_text_constrained() { highlight_text_constrained }
            / superscript_text:superscript_text() { superscript_text }
            / subscript_text:subscript_text() { subscript_text }
            / curved_quotation_text:curved_quotation_text() { curved_quotation_text }
            / curved_apostrophe_text:curved_apostrophe_text() { curved_apostrophe_text }
            / standalone_curved_apostrophe:standalone_curved_apostrophe() { standalone_curved_apostrophe }
        ) {
            inline
        }

        /// Plain text for quotes-only mode: reduced negative lookaheads (formatting patterns only).
        /// Keep in sync with the formatting lookaheads in `plain_text` below.
        rule quotes_plain_text() -> InlineNode<'input>
        = start_pos:position!()
        content:$((
            "\\" "^" !([^'^' | ' ' | '\t' | '\n']+ "^")
            / "\\" "~" !([^'~' | ' ' | '\t' | '\n']+ "~")
            // Fast path: characters that can never start any quotes inline construct.
            // Fewer triggers than plain_text since quotes context has no macros/autolinks.
            / [^('\n' | '\r' | '\\' | '[' | '*' | '_' | '`' | '#' | '^' | '~' | '"' | '\'' | '\u{FFFD}')]+
            / (
                !(
                    profiled_attribute_match()
                    / paragraph_break()
                    / ![_]
                    / &['\\'] escaped_syntax_match()
                    / &['*' | '_' | '`' | '#' | '^' | '~' | '"' | '\'' | '['] check_quotes() (
                        bold_text_unconstrained_match() / bold_text_constrained_match() / italic_text_unconstrained_match() / italic_text_constrained_match() / monospace_text_unconstrained_match() / monospace_text_constrained_match() / highlight_text_unconstrained_match() / highlight_text_constrained_match() / superscript_text_match() / subscript_text_match() / curved_quotation_text_match() / curved_apostrophe_text_match() / standalone_curved_apostrophe_match()
                    )
                )
                [_]
            )
        )+)
        end:position!()
        {
            tracing::debug!(input_len = content.len(), "Found quotes-only plain text inline");
            InlineNode::Plain(Plain {
                content: content.into(),
                location: state.create_block_location(start_pos, end, state.inline_ctx.offset),
                escaped: false,
            })
        }

        rule non_plain_text() -> InlineNode<'input>
        = inline:(
            // Each alternative is prefixed with a `&[...]` byte-lookahead that
            // rejects most call sites before the real rule is entered. On
            // macro-dense docs `non_plain_text` was the top hotspot: packrat
            // memoization pays its fair share, but the alternation still had
            // to TRY each of ~30 rules on every candidate position. The
            // byte guards cut that to the subset whose first byte matches.
            // Preserves original ordering to keep PEG first-match semantics.

            // Escaped superscript/subscript must come first - produces Raw to prevent re-parsing
            &['\\'] escaped_super_sub:escaped_superscript_subscript() { escaped_super_sub }
            / &['\\'] check_index_terms() prefix:escaped_index_prefix() { prefix }
            // Escaped syntax must come next - backslash prevents any following syntax from being parsed
            / &['\\'] check_macros() anchor:escaped_anchor_macro() { anchor }
            / &['\\'] bracket:index_label_bracket() { bracket }
            / &['\\'] bracket:escaped_label_character() { bracket }
            / &['\\'] passthrough:escaped_passthrough_attributes() { passthrough }
            / &['\\'] escaped_syntax:escaped_syntax() { escaped_syntax }
            // Index terms: concealed (triple parens) must come before flow (double parens)
            / &['('] check_index_terms() index_term:index_term_concealed() { index_term }
            / &['('] check_index_terms() index_term:index_term_flow() { index_term }
            / &['i'] check_index_terms() indexterm:indexterm_macro() { indexterm }
            / &['i'] check_index_terms() indexterm2:indexterm2_macro() { indexterm2 }
            / &['['] passthrough:attributed_passthrough() { passthrough }
            / &['['] check_macros() invalid_bibliography_anchor:invalid_bibliography_anchor() { invalid_bibliography_anchor }
            / &['[' | 'a'] check_macros() inline_anchor:inline_anchor() { inline_anchor }
            / &['<'] check_macros() cross_reference_shorthand:cross_reference_shorthand() { cross_reference_shorthand }
            / &['x'] check_macros() cross_reference_macro:cross_reference_macro() { cross_reference_macro }
            / &['\n' | '\r'] check_hardbreaks() automatic_line_break:automatic_line_break() { automatic_line_break }
            / &[' '] check_post_replacements() hard_wrap:hard_wrap() { hard_wrap }
            / &"footnote:" check_macros() footnote:footnote() { footnote }
            / &['s' | 'a' | 'l'] check_macros() stem:inline_stem() { stem }
            / &['i'] check_macros() image:inline_image() { image }
            / &['i'] check_macros() icon:inline_icon() { icon }
            / &['k'] check_macros() keyboard:inline_keyboard() { keyboard }
            / &['b'] check_macros() button:inline_button() { button }
            / &['m'] check_macros() menu:inline_menu() { menu }
            / &['"'] check_macros() menu:inline_implicit_menu() { menu }
            // mailto has to come before the url_macro because url_macro calls url() which
            // also matches against mailto:
            / &['m'] check_macros() mailto_macro:mailto_macro() { mailto_macro }
            / &['h' | 'f' | 'i'] check_macros() url_macro:url_macro() { url_macro }
            / &['p'] check_macros() pass:inline_pass() { pass }
            / &['l'] check_macros() link_macro:link_macro() { link_macro }
            / &['l'] check_macros() target:literal_link_target() { target }
            // Include quoted and punctuation-started emails as well as URL schemes.
            / autolink_ahead() check_macros() check_autolinks() inline_autolink:inline_autolink() { inline_autolink }
            / &[' '] check_post_replacements() inline_line_break:inline_line_break() { inline_line_break }
            / &['[' | '*'] check_quotes() bold_text_unconstrained:bold_text_unconstrained() { bold_text_unconstrained }
            / &['[' | '*'] check_quotes() bold_text_constrained:bold_text_constrained() { bold_text_constrained }
            / &['[' | '_'] check_quotes() italic_text_unconstrained:italic_text_unconstrained() { italic_text_unconstrained }
            / &['[' | '_'] check_quotes() italic_text_constrained:italic_text_constrained() { italic_text_constrained }
            / &['[' | '`'] check_quotes() monospace_text_unconstrained:monospace_text_unconstrained() { monospace_text_unconstrained }
            / &['[' | '`'] check_quotes() monospace_text_constrained:monospace_text_constrained() { monospace_text_constrained }
            / &['[' | '#'] check_quotes() highlight_text_unconstrained:highlight_text_unconstrained() { highlight_text_unconstrained }
            / &['[' | '#'] check_quotes() highlight_text_constrained:highlight_text_constrained() { highlight_text_constrained }
            / &['[' | '^'] check_quotes() superscript_text:superscript_text() { superscript_text }
            / &['[' | '~'] check_quotes() subscript_text:subscript_text() { subscript_text }
            / &['[' | '"'] check_quotes() curved_quotation_text:curved_quotation_text() { curved_quotation_text }
            / &['[' | '\''] check_quotes() curved_apostrophe_text:curved_apostrophe_text() { curved_apostrophe_text }
            / &['`'] check_quotes() standalone_curved_apostrophe:standalone_curved_apostrophe() { standalone_curved_apostrophe }
            ) {
                inline
            }

        /// Escaped superscript/subscript rule - matches \^content^ or \~content~.
        ///
        /// Produces Plain with empty substitutions so the content:
        /// 1. Gets HTML escaped by the converter (security)
        /// 2. Doesn't get re-parsed as formatting (no Quotes in substitutions)
        ///
        /// Only matches when there's a complete pattern (content with no spaces
        /// followed by closing marker).
        rule escaped_superscript_subscript() -> InlineNode<'input>
        = check_catalog_escape() check_quotes() "\\" content:escaped_super_sub_pattern() {
            InlineNode::Plain(Plain {
                content: content.into(),
                location: state.create_location(span_start + state.inline_ctx.offset, span_end + state.inline_ctx.offset),
                escaped: true,
            })
        }

        /// Match escaped superscript (^content^) or subscript (~content~) pattern.
        rule escaped_super_sub_pattern() -> &'input str
        = "^" inner:$([^'^' | ' ' | '\t' | '\n']+) "^" { state.intern_fmt(format_args!("^{inner}^")) }
        / "~" inner:$([^'~' | ' ' | '\t' | '\n']+) "~" { state.intern_fmt(format_args!("~{inner}~")) }

        // Active bracket-delimited labels consume one closing-bracket escape.
        // Quote escapes apply only inside quoted link labels; the remaining text
        // still needs backend escaping, but no further AsciiDoc replacements.
        rule escaped_label_character() -> InlineNode<'input>
        = content:$(escaped_label_character_match()) {
            let escapes = usize::from(structural_token_allowed(
                state, Substitution::Macros, span_start, content.len(),
            ));
            InlineNode::raw(Raw {
                metadata: None,
                content: std::borrow::Cow::Borrowed(&content[escapes..]),
                location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
                subs: vec![Substitution::SpecialChars],
            })
        }

        rule escaped_label_character_match()
        = check_bracket_label() "\\"+ (
            "]"
            / check_link_quote(InlineRules::DOUBLE_QUOTED_LINK) "\""
            / check_link_quote(InlineRules::SINGLE_QUOTED_LINK) "'"
        )

        // A shorthand index has no square-bracket delimiter. Named macros and
        // enclosing labels each consume one closing-bracket escape, in that order.
        // Raw text protects remaining backslashes from converter replacements.
        rule index_label_bracket() -> InlineNode<'input>
        = content:$(index_label_bracket_match()) {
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
        }

        // Complete escaped anchors still belong to the ordinary macro escape rule.
        rule index_label_bracket_match()
        = "\\"+ !("[[" (!"]]" [_])* "]]") ['[' | ']']
          {? state.inline_ctx.rules.contains(InlineRules::INDEX_LABEL).then_some(()).ok_or("index label") }

        rule check_link_quote(mode: InlineRules)
        = {? state.inline_ctx.rules.contains(mode).then_some(()).ok_or("quoted link label") }

        rule check_bracket_label()
        = {? state.inline_ctx.rules.contains(InlineRules::BRACKET_LABEL).then_some(()).ok_or("bracket-delimited label") }

        /// Remove the escape before recognized inline syntax, keeping its text literal.
        rule escaped_syntax() -> InlineNode<'input>
        = check_catalog_escape() escapes:$("\\"+) check_macros() start:position!() bounds:escaped_url() {
            // Asciidoctor recognizes a bare URI escape only with one backslash.
            // A longer run leaves the entire URL macro literal, including the run.
            // Late attribute text also stays literal: the original reference's
            // closing brace prevents URI recognition before attributes expand.
            InlineNode::Plain(Plain {
                content: if let Some(bounds) = bounds
                    && escapes.len() == 1 && macro_token_allowed(state, span_start, 1)
                {
                    (state.escaped_labels.url, state.escaped_labels.url_label) = bounds;
                    state.input[start..span_end].into()
                } else {
                    std::borrow::Cow::Borrowed(&state.input[span_start..span_end])
                },
                location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
                escaped: false,
            })
        }
        / check_catalog_escape() "\\" content:escaped_content() {
            InlineNode::Plain(Plain {
                content: content.into(),
                location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
                escaped: false,
            })
        }

        // The escape suppresses one macro pass. Let the paragraph parse
        // formatting and other macro types inside the same brackets.
        rule escaped_labeled_macro()
        = escaped_footnote_prefix()
        / &"mailto:" matched:&escaped_mailto()
          end:#{|_, _| peg::RuleResult::Matched(matched.0, matched.1)} {
            state.escaped_labels.link = end;
          }
        / !named_url() start:position!() kind:(
            "link:" link_macro_source() { TargetKind::Labeled }
            / ("image:" media_source() / "icon:" icon_source()) { TargetKind::Media }
            / kind:escaped_attribute_source(true) { kind }
          ) open:position!() end:escaped_macro_label()
          #{|_, pos| {
              let resume = if kind == TargetKind::Media {
                  links::escaped_media_resume(state, start, open).unwrap_or(pos)
              } else {
                  pos
              };
              peg::RuleResult::Matched(resume, ())
          }} {
            if kind == TargetKind::Media {
                state.escaped_labels.media = end;
            } else {
                state.escaped_labels.link = end;
            }
          }

        rule escaped_mailto() -> (usize, usize)
        = start:position!() mailto_target() open:position!() end:escaped_macro_label()
          resume:position!() {
            let address = links::mail_after_reference(state, start + "mailto:".len(), open);
            (address.unwrap_or(resume), end)
          }

        rule escaped_macro_label() -> usize
        = open:position!() &bracket_anchor_pattern() { open }
        / escaped_quote_label()
        / open:position!() "[" end:escaped_label_tail() check_macro_delimiters(open, end - 1) { end }

        // A later quote can reuse the brackets of an escaped macro.
        // Leave the attributes in place for that span.
        rule escaped_quote_label() -> usize
        = open:position!() &quote_attributes(open) &("[" label_end(open)) {?
            state.inline_ctx.substitutions.precedes(Substitution::Macros, Substitution::Quotes)
                .then_some(open).ok_or("no later role list")
          }

        // Footnotes run after named links and cross-references. Resume at
        // the footnote even when the escaped target shares its brackets.
        rule escaped_footnote_prefix()
        = &("xref:" / ("link:" / "mailto:") path:position!() check_link_label_opening(path))
          start:position!() open:check_spaced_target(start, false)
          note:#{|input, _| {
              if let Some(at) = media_macro_position(input, start, open)
                  && input[at..].starts_with("footnote:")
                  && links::expanded_target(state, start, at)
                  && (!input[start..].starts_with("mailto:")
                      || links::mail_after_reference(state, start + "mailto:".len(), at).is_none())
              {
                  peg::RuleResult::Matched(start, at)
              } else {
                  peg::RuleResult::Failed
              }
          }}
          !named_url()
          // The domain scanner can include the word "footnote" up to its colon.
          &(link_macro_match() / mailto_macro_match() / cross_reference_macro_match()
              / escaped_attribute_macro() / "mailto:" email_address() ":" id()? "[")
          #{|_, _| peg::RuleResult::Matched(note, ())} &footnote_match()

        // Typography escapes stay intact for the converter's replacement stage.
        rule escaped_content() -> &'input str
        = text:$(&['i' | 'l' | 'm'] check_macro_escape() check_macros() escaped_labeled_macro()) { text }
        / escapable_macro_pattern()
        // Double backslash followed by escapable pattern: \\<thing> -> <thing>
        / "\\" inner:escapable_pattern() { inner }
        // Single backslash case: \<thing> -> <thing>
        / escapable_pattern()

        // Recognition must use the enabled macro's complete syntax. Otherwise
        // disabled macros, unknown names, and escaped closing brackets lose text.
        rule escapable_macro_pattern() -> &'input str
        = check_macro_escape() content:$(
            check_index_terms() index_term_match()
            / check_macros()
            // The URI pass consumes link: before named macro escapes are handled.
            !named_url()
            (escaped_footnote_prefix() / cross_reference_shorthand_match() / cross_reference_macro_match()
            / footnote_match() / link_macro_match() / mailto_macro_match()
            // These empty forms still recognize an escape in Asciidoctor.
            / "footnote:[]" / "link:[" ("\\]" / !"]" [_])* "]"
            / inline_image_match() / inline_icon_match() / inline_stem_match()
            / inline_keyboard_match() / inline_button_match() / inline_menu_match() / inline_implicit_menu_match()
            / inline_pass_match() / inline_anchor_match() / escaped_attribute_macro()
            / escaped_angle_url() / escaped_email())
        ) { content }

        // An escaped URI has no destination to validate. Parse its text
        // through a formatted host and keep a final reference intact.
        rule escaped_url() -> Option<(usize, usize)>
        = check_autolinks() check_url_opening(true, true) start:position!() url_macro_scheme()
          matched:(escaped_empty_host(start) / path:escaped_url_path(start) { Some(path) }) { matched }
        / (url_macro_match(true) / check_autolinks() bare_url(true)) end:position!() { Some((end, end)) }

        rule escaped_empty_host(start: usize) -> Option<(usize, usize)>
        = (empty_profiled_attribute()+ / pos:position!() {?
              state.empty_attribute_offsets.binary_search(&pos)
                  .map(|_| ()).map_err(|_| "no empty host")
          })
          path:position!() bounds:(empty_host_span(start, path) / empty_host_punctuation(start, path)) { bounds }

        // A span processed before macros leaves only the scheme when
        // the host is empty. A complete label can still consume the escape.
        rule empty_host_span(start: usize, path: usize) -> Option<(usize, usize)>
        = &['*' | '_' | '#' | '~' | '^' | '`']
          take_escape:&(
            check_quotes() &(literal_link_span() / monospace_text_unconstrained_match()
              / monospace_text_constrained_match() / superscript_text_match())
            // The whole unbroken target can contain more spans and a path.
            // A space, a new escape or a label for an earlier macro ends it.
            label:((!['\\' | ']'] link_target_char())+ &"["
                   !quote_attributes(path) !earlier_label_macro(start, TargetKind::Labeled)
                   open:position!() "[" label_end(open))? {
                let plan = state.inline_ctx.substitutions;
                label.is_some() || !plan.precedes(Substitution::Attributes, Substitution::Macros)
                    || !plan.precedes(Substitution::Quotes, Substitution::Macros)
            }
            / &['^' | '`'] { true }
          ) { take_escape.then_some((path, path)) }

        // An escaped URL can have only punctuation before its label.
        // Leave the label in the paragraph for later macros and quotes.
        rule empty_host_punctuation(start: usize, path: usize) -> Option<(usize, usize)>
        = found:&(
            (url_after_paren() / url_punctuation()+) &"["
            bounds:(earlier_label_macro(start, TargetKind::Labeled) {
                state.inline_ctx.substitutions.precedes(Substitution::Macros, Substitution::Attributes)
                    .then_some((path, path))
            }
            / !earlier_span_attributes(start)
              open:position!() "[" label_end(open) close:position!() { Some((close, close)) })
            { bounds }
          ) { found }
        / end:&(
            &")" url_punctuation()+ !empty_profiled_attribute()
            !(check_quotes() earlier_quotes(start, path) italic_text_constrained_match())
            &bare_url_safe_char() url_after_punctuation()* end:position!() { end }
          ) { Some((end, end)) }
        / take:&(
            marks:$(url_punctuation()*)
            angle:(">" { true } / &([' ' | '\t' | '\n' | '[' | ']'] / ![_]) { false }) {?
                let plan = state.inline_ctx.substitutions;
                if !plan.precedes(Substitution::Attributes, Substitution::Macros)
                    || (!angle && marks.is_empty())
                {
                    return Err("no preceding empty attribute");
                }
                Ok(angle || marks.contains([':', ';', '*', '\''])
                    || links::replaced_ellipsis(state, path, marks))
            }
          ) { take.then_some((path, path)) }

        rule url_after_paren() = ")" url_after_punctuation()*
        rule url_after_punctuation() = !"\\" (url_macro_char() / profiled_attribute_match())
        rule url_punctuation() = ['.' | ',' | '!' | '?' | ')' | ':' | ';' | '*' | '\'']

        rule escaped_url_path(start: usize) -> (usize, usize)
        = path_start:position!()
          unbroken_end:#{|input, path| {
              let end = bare_url_path_end(input, path, state.inline_ctx.rules.contains(InlineRules::LATE_SCALAR_ATTRIBUTES));
              if end > path && links::expanded_escaped_url(state, start, end) {
                  // A bare scan can leave the last dot of an earlier ellipsis
                  // outside the text node that owns the first two.
                  let ellipsis = input.get(end - 2..=end)
                      .is_some_and(|text| links::replaced_ellipsis(state, end - 2, text));
                  let end = end + usize::from(ellipsis || input.as_bytes().get(end) == Some(&b';'));
                  match links::escaped_url_value_end(state, &input[path..end]) {
                      Some(len) => peg::RuleResult::Matched(path + len, Some(end)),
                      None => peg::RuleResult::Matched(end, None),
                  }
              } else {
                  peg::RuleResult::Failed
              }
          }}
          // The escape covers the URL. Quotes in the label still belong
          // to the paragraph and keep their original source positions.
          end:position!()
          label_end:(&bracket_anchor_pattern() { end }
            // A bare scan stops at an unmatched parenthesis. The
            // escaped target can continue up to a complete label.
            / label:(escaped_quote_label()
                / (url_after_paren() / url_macro_char()) !earlier_span_attributes(start)
                  open:position!() "[" label_end(open) close:position!() { close })
              #{|input, _| {
                  let path = &input[path_start..end];
                  let resume = if path.contains(['*', '_', '~', '#']) { path_start } else { end };
                  peg::RuleResult::Matched(resume, ())
              }} { label }
            / !attributed_passthrough_match() !quote_attributes(end) "[" close:escaped_label_tail() { close })? {?
              let path = &state.input[path_start..end];
              let kind = if label_end.is_some() { TargetKind::Labeled } else { TargetKind::Plain };
              if links::link_target_len(state, path, TargetKind::Plain) == 0
                  && !links::escaped_attribute_target(state, path_start, end, kind)
              {
                  return Err("formatted URI without a label");
              }
              let label = label_end.unwrap_or(end);
              let early = state.inline_ctx.substitutions.precedes(Substitution::Attributes, Substitution::Macros);
              // With late attributes the complete path was still a single
              // URL at the macro step, even if a space now splits its text.
              let url = match unbroken_end {
                  Some(_) if early => end,
                  Some(path_end) => path_end.max(label),
                  None if !early => attribute_value_end(state, end)
                      .map_or(label, |stop| bare_url_path_end(state.input, stop, true)),
                  None => label,
              };
              Ok((url, label))
          }
        // Keep simple labels in the original text node. For other labels,
        // resume at their content so inline formatting keeps its source span.
        rule escaped_label_tail() -> usize
        = text:&(label:$(flat_label()) "]" { label })
          end:#{|_, pos| {
              let end = pos + text.len() + 1;
              let resume = if plain_escaped_label(text) { end } else { pos };
              peg::RuleResult::Matched(resume, end)
          }} { end }

        rule escaped_angle_url()
        = check_autolinks() autolink_angle() start:position!() url() end:position!() ">" {?
            (state.escaped_labels.contains(start) || links::expanded_target(state, start, end))
                .then_some(()).ok_or("literal angle URL")
        }

        rule escaped_email()
        = check_autolinks() start:position!() bare_email() end:position!() continues:mailbox_continuation() {?
            let ellipsis = state.input[end..].get(..3)
                .is_some_and(|text| links::replaced_ellipsis(state, end, text));
            (!continues && (links::expanded_target(state, start, end) || ellipsis))
                .then_some(()).ok_or("incomplete escaped address")
        }

        // Escaping suppresses the macro. A formatted attribute can remain
        // visible here even when it cannot supply a link or image destination.
        rule escaped_attribute_macro()
        = escaped_attribute_source(false) open:position!() "[" label_end(open)

        // The label parser can resume at an anchor. A standalone escape
        // needs a label of its own before it can consume the backslash.
        rule escaped_attribute_source(allow_anchor: bool) -> TargetKind
        = check_attribute_profiles()
          kind:(("link:" / "mailto:") path:position!() check_link_label_opening(path) { TargetKind::Labeled }
            / ("image:" / "icon:") !empty_media_target() { TargetKind::Media }
            / "xref:" { TargetKind::Xref })
          start:position!() ![':' | ' '] open:check_spaced_target(start, true)
          earlier_media_macro(kind, open)* escaped_path() end:position!()
          &"[" ({? allow_anchor.then_some(()).ok_or("label required") } / !bracket_anchor_pattern())
          !earlier_span_attributes(start) !earlier_label_macro(start, kind)
          {? links::escaped_attribute_target(state, start, end, kind)
              .then_some(kind).ok_or("invalid escaped target") }

        // Every suffix of this run stops at the same delimiter. A rejected
        // label can leave many escaped prefixes in front of it.
        rule escaped_path()
        = #{|_, start| {
            if let Some((from, end)) = state.labels.escaped_path.get()
                && from <= start && start <= end
            {
                peg::RuleResult::Matched(end, ())
            } else {
                peg::RuleResult::Failed
            }
        }}
        / start:position!()
          ([^('[' | '\r' | '\n' | '\t' | ' ')] / internal_media_path_spaces())*
          end:position!() {
            state.labels.escaped_path.set(Some((start, end)));
        }

        // UI macros and passthroughs take their brackets before images.
        // Look for a label after them, without walking the whole path again.
        rule earlier_media_macro(kind: TargetKind, open: usize)
        = #{|input, start| {
              if kind == TargetKind::Media
                  && let Some(pos) = media_macro_position(input, start, open)
              {
                  peg::RuleResult::Matched(pos, ())
              } else {
                  peg::RuleResult::Failed
              }
          }}
          (inline_stem_match() / inline_button_match() / inline_keyboard_match()
            / inline_menu_match() / inline_pass_match())

        /// Non-macro patterns that can be escaped with a backslash.
        rule escapable_pattern() -> &'input str
        = check_quotes() content:(
        // Formatting escapes belong to quote substitution. Code and labels
        // with quotes disabled must retain the complete authored text.
        // Attribute escapes are consumed by the attribute stage, not formatting.
        // Unconstrained formatting: match entire span including content and closing marker
        // \**not bold** -> **not bold**
        "**" inner:$((!"**" [_])*) "**" { state.intern_fmt(format_args!("**{inner}**")) }
        / "__" inner:$((!("__" !['_']) [_])*) "__" { state.intern_fmt(format_args!("__{inner}__")) }
        / "``" inner:$((!"``" [_])*) "``" { state.intern_fmt(format_args!("``{inner}``")) }
        / "##" inner:$((!"##" [_])*) "##" { state.intern_fmt(format_args!("##{inner}##")) }
        // Typography patterns are NOT handled here — they are handled by the
        // converter's strip_backslash_escapes() pipeline. If the parser stripped the
        // backslash, the converter would never see it and would apply the replacement.
        //
        // Superscript: ^content^ where content has no whitespace (must check complete pattern)
        / "^" inner:$([^'^' | ' ' | '\t' | '\n']+) "^" { state.intern_fmt(format_args!("^{inner}^")) }
        // Subscript: ~content~ where content has no whitespace (must check complete pattern)
        / "~" inner:$([^'~' | ' ' | '\t' | '\n']+) "~" { state.intern_fmt(format_args!("~{inner}~")) }
        // Bracket escapes belong to active macro labels, not ordinary text.
        // Constrained formatting markers and other single escapable chars
        // Note: ^ and ~ are NOT included here - they require complete patterns above
        / c:$(['*' | '_' | '#' | '`']) { c }
        ) { content }

        /// Match escaped syntax without consuming - for use in negative lookaheads.
        rule escaped_syntax_match() -> ()
        = check_catalog_escape() (
            "\\"+ check_macros() escaped_url()
            / "\\" (escapable_macro_pattern() / "\\"? escapable_pattern_match())
        )

        /// Match escapable patterns without consuming
        rule escapable_pattern_match() -> ()
        = check_quotes() (
        // Unconstrained formatting: match entire span
        "**" (!"**" [_])* "**"
        / "__" (!("__" !['_']) [_])* "__"
        / "``" (!"``" [_])* "``"
        / "##" (!"##" [_])* "##"
        // Typography patterns handled by converter, not here (see escapable_pattern)
        // Superscript/subscript: require complete pattern
        / "^" [^'^' | ' ' | '\t' | '\n']+ "^"
        / "~" [^'~' | ' ' | '\t' | '\n']+ "~"
        // Single escapable chars (excluding ^ and ~ which need complete patterns)
        / ['*' | '_' | '#' | '`'] {}
        )

        rule footnote() -> InlineNode<'input>
        = footnote_match:footnote_match()
        {?
            let (start, id, content_start, content_str, end) = footnote_match;

            tracing::debug!(input_len = content_str.len(), start, end, "Found footnote inline");

            // Repeated definitions use the first body without registering its macros again.
            let content = if content_str.is_empty()
                || id.is_some_and(|id| state.footnote_tracker.borrow().contains(id))
            {
                vec![]
            } else if content_str.trim().is_empty() {
                vec![InlineNode::Plain(Plain {
                    content: content_str.into(),
                    location: state.create_block_location(content_start, end - 1, state.inline_ctx.offset),
                    escaped: false,
                })]
            } else {
                // The note body belongs to the footnote, not the link's quoted attribute.
                let rules = state.inline_ctx.rules;
                state.inline_ctx.rules.remove(InlineRules::QUOTED_LINK);
                state.inline_ctx.rules.insert(InlineRules::BRACKET_LABEL);
                let content = parse_footnote_content(state, IndexTermSegment { text: content_str, start: content_start });
                state.inline_ctx.rules = rules;
                content?
            };

            let plan = state.inline_ctx.substitutions;
            let registration_substitutions = [Substitution::Attributes, Substitution::Quotes, Substitution::Replacements]
                .into_iter().any(|stage| plan.precedes(Substitution::Macros, stage)).then_some(plan);
            let mut node = InlineNode::Footnote(Box::new(Footnote {
                definition_source: (id.is_some() && !content_str.is_empty()).then(|| {
                    registration_source(state, IndexTermSegment { text: content_str, start: content_start }).0
                }),
                registration_substitutions,
                id: id.map(Into::into),
                content: Some(std::sync::Arc::new(content.into())),
                number: 0,
                location: state.create_block_location(start, end, state.inline_ctx.offset),
            }));
            state.register_footnote(&mut node);
            Ok(node)
        }

        rule footnote_match() -> (usize, Option<&'input str>, usize, &'input str, usize)
        = start:position!() "footnote:"
        // Inline anchors resolve before footnotes. An actual anchor
        // leaves the preceding footnote prefix without a body.
        id:id()? !bracket_anchor_pattern() macro_label_open(start) content_start:position!() content:escaped_balanced_bracket_content() "]"
        {?
            (id.is_some() || !content.is_empty())
                .then_some((span_start, id, content_start, content, span_end))
                .ok_or("footnote body or reference id")
        }

        // Nested brackets and bracket escapes stay in the captured body.
        // The owning macro consumes its own delimiter escapes.
        rule escaped_balanced_bracket_content() -> &'input str
        = #{|input, start| match balanced_bracket_end(state, start, true) {
            Some(end) => peg::RuleResult::Matched(end, &input[start..end]),
            None => peg::RuleResult::Failed,
        }}

        // Link attributes balance nested brackets before their own escape decoding.
        #[cache]
        rule balanced_bracket_content()
        = #{|_, start| {
            #[cfg(test)]
            BRACKET_SCANS.with(|n| n.set(n.get() + 1));
            match balanced_bracket_end(state, start, false) {
                Some(end) => peg::RuleResult::Matched(end, ()),
                None => peg::RuleResult::Failed,
            }
        }}

        /// Parse content within brackets using escape handling (no bracket balancing).
        /// Used for stem macros where `\]` and `\[` are common (math notation).
        /// - `\\` → literal `\`
        /// - `\[` or `\]` → literal bracket (backslash stripped)
        /// - `\` before other chars → preserved
        /// - `[` → regular text (no nesting)
        /// - `]` → ends content (consumed by caller)
        rule escaped_bracket_content() -> &'input str
        = parts:escaped_bracket_content_part()* {
            match parts.as_slice() {
                [one] => *one,
                _ => state.intern_join(parts.iter(), ""),
            }
        }

        rule escaped_bracket_content_part() -> &'input str
        = "\\\\" { "\\" }
        / "\\" c:$(['[' | ']']) { c }
        / s:$([^(']' | '\\')]+) { s }
        / "\\" { "\\" }

        rule to_label_close(stage: Substitution)
        = #{|_, start| match label_close(state, start, stage) {
            Some(end) => peg::RuleResult::Matched(end, ()),
            None => peg::RuleResult::Failed,
        }}

        // Nested macro delimiters belong to their child nodes, not the outer
        // attribute list. Keep their spans relative to this bracket content.
        rule link_macro_content() -> LinkContent<'input>
        = content:balanced_label(LabelKind::Link) { content }

        rule balanced_label(kind: LabelKind) -> LinkContent<'input>
        = &flat_label() parts:(check_label_tail(kind)
            part:link_macro_content_part(kind == LabelKind::Link) { part })* {?
            finish_label(state, kind, span_start, span_end, &parts).map(|()| LinkContent {
                raw: &state.input[span_start..span_end],
                protected: parts.into_iter().flatten().filter(|r| !r.is_empty())
                    .map(|r| r.start - span_start..r.end - span_start).collect(),
            })
        }

        rule check_label_tail(kind: LabelKind)
        = pos:position!() {?
            label_tail_available(state, kind, pos).then_some(()).ok_or("incomplete label suffix")
        }

        rule link_macro_content_part(protect_icons: bool) -> Option<Range<usize>>
        = "\\]" { None }
        / late_bracket(Substitution::Macros) { None }
        / &"icon:" nested_label_icon(protect_icons) { Some(span_start..span_end) }
        / "[" balanced_bracket_content() "]" { Some(span_start..span_end) }
        // '(' starts shorthand; 'i' starts indexterm:/indexterm2:. Both forms
        // own their brackets, which must not terminate the enclosing link.
        / &['(' | 'i'] check_index_terms() index_term_match() { Some(span_start..span_end) }
        / &['<'] cross_reference_shorthand_match() { Some(span_start..span_end) }
        / (!("\\]" / "icon:" / (&['i'] check_index_terms() index_term_match())) [^'[' | ']' | '(' | '<'])+ { None }
        // An unmatched opener can begin a later label. On failure,
        // cache its suffix too. On success it protects no label text.
        / "[" { Some(span_end..span_end) }
        / ['(' | '<' | 'i'] { None }

        // Icons run before links and anchors. Inside another media macro
        // the same text still belongs to the outer attribute list.
        rule nested_label_icon(protect_icons: bool)
        = start:position!() inline_icon_match() {?
            (protect_icons && !state.input[..start].ends_with('\\')).then_some(()).ok_or("literal icon")
        }

        rule inline_pass() -> InlineNode<'input>
        = check_pass_token() "pass:"
        substitutions:($([^('[' | ']' | ',')]+) ** comma())
        "["
        content:$(("\\]" / [^']'])*)
        "]"
        {
            tracing::debug!("Found pass inline");
            let location = state.create_block_location(span_start, span_end, state.inline_ctx.offset);
            InlineNode::Passthrough(Box::new(InlinePassthrough {
                attribute_fragments: Box::default(),
                text: Some(content.into()),
                substitutions: substitutions.into_iter().filter_map(|s| parse_substitution(s.trim())).collect(),
                location,
                kind: PassthroughKind::Macro,
            }))
        }

        /// Match inline pass without consuming - for use in negative lookaheads.
        rule inline_pass_match()
        = check_pass_token() "pass:" ([^('[' | ']' | ',')]+ ("," [^('[' | ']' | ',')]+)*)? "[" ("\\]" / [^']'])* "]"

        // Whole-value pass wrappers are resolved at definition time. Substitution must
        // not activate a wrapper that remains inside the stored attribute value.
        rule check_pass_token()
        = start:position!() {?
            let tail = state.input[start..].strip_prefix("pass:").ok_or("passthrough")?;
            // A slash or another macro ends this candidate before its label.
            let end = tail.find(['[', '/', '\\', ':']).ok_or("passthrough label")?;
            if !tail[end..].starts_with('[') {
                Err("passthrough label")
            } else if attribute_in_token(state, start, start + 6 + end) {
                Err("passthrough introduced by attribute")
            } else {
                Ok(())
            }
        }

        rule index_term_concealed() -> InlineNode<'input>
        = content:index_term_concealed_content() {?
            let location = state.create_block_location(span_start, span_end, state.inline_ctx.offset);
            parse_index_term(state, content, IndexTermForm::Concealed, location)
        }

        rule index_term_flow() -> InlineNode<'input>
        = content:index_term_flow_content() {?
            let location = state.create_block_location(span_start, span_end, state.inline_ctx.offset);
            parse_index_term(state, content, IndexTermForm::Flow, location)
        }

        rule indexterm_macro() -> InlineNode<'input>
        = start:position!() "indexterm:" content:index_term_macro_content(start) check_index_token(start, 11) {?
            let location = state.create_block_location(span_start, span_end, state.inline_ctx.offset);
            parse_index_term(state, content, IndexTermForm::NamedConcealed, location)
        }

        rule indexterm2_macro() -> InlineNode<'input>
        = start:position!() "indexterm2:" content:index_term_macro_content(start) check_index_token(start, 12) {?
            let location = state.create_block_location(span_start, span_end, state.inline_ctx.offset);
            parse_index_term(state, content, IndexTermForm::NamedFlow, location)
        }

        pub(in crate::grammar::inlines) rule index_term_attribute_ranges() -> Vec<Range<usize>>
        = parts:(
            start:position!() (formatting_link_match() / bracket_label_macro_match()) end:position!() { Some(start..end) }
            / [_] { None }
        )* { parts.into_iter().flatten().collect() }

        pub(in crate::grammar::inlines) rule named_index_term_list(base: usize) -> Vec<IndexTermSegment<'input>>
        = terms:(index_term_segment(base) ** ",") { terms }

        /// Parse comma-separated index term list with support for quoted segments
        /// e.g., "knight, Knight of the Round Table, Lancelot"
        /// or "knight, \"Arthur, King\"" (quoted segment with embedded comma)
        pub(in crate::grammar::inlines) rule index_term_list(base: usize) -> Vec<IndexTermSegment<'input>>
        = terms:(index_term_segment(base) ** ",") {
            terms.into_iter().filter(|segment| !segment.text.is_empty()).collect()
        }

        /// Parse a single index term segment, either quoted or unquoted
        rule index_term_segment(base: usize) -> IndexTermSegment<'input>
        = whitespace()? segment:(index_term_quoted(base) / index_term_unquoted(base)) whitespace()? { segment }

        /// Quotes group commas; the macro delimiter can leave the quote unclosed.
        rule index_term_quoted(base: usize) -> IndexTermSegment<'input>
        = "\"" start:position!() content:$([^'"']*) "\""? &(whitespace()* ("," / ![_])) {
            trimmed_index_term_segment(content, base + start)
        }

        /// Unquoted segment: term without comma
        rule index_term_unquoted(base: usize) -> IndexTermSegment<'input>
        = start:position!() content:$([^',']+) {
            trimmed_index_term_segment(content, base + start)
        }

        rule check_index_token(start: usize, len: usize)
        = {? macro_token_allowed(state, start, len).then_some(()).ok_or("index syntax introduced after macros") }

        rule index_term_shorthand_close() = start:position!() "))" check_index_token(start, 2) !")"
        rule index_term_concealed_close() = start:position!() ")" index_term_shorthand_close() check_index_token(start, 3)

        // Concealed shorthand retains its legacy delimiter precedence.
        rule index_term_concealed_content() -> IndexTermSegment<'input>
        = !escaped_index_inner() open:position!() "(((" check_index_token(open, 3) start:position!()
          content:$((!(index_term_concealed_close() / index_term_shorthand_close()) [_])*)
          index_term_concealed_close() {
            IndexTermSegment { text: content, start }
        }

        // Fallback for literal, unbalanced parentheses in pre-spec labels.
        rule index_term_flow_close() = start:position!() "))" check_index_token(start, 2) !"))"

        rule index_term_flow_content() -> IndexTermSegment<'input>
        = (escaped_index_inner() / !"(((") open:position!() "((" check_index_token(open, 2) start:position!()
          content:index_term_flow_body() {?
            index_content_present(state, start, content)
                .then_some(IndexTermSegment { text: content, start })
                .ok_or("empty index term")
        }

        // Preserve internal pairs before selecting the outer delimiter. If the
        // label is not balanced, retain the existing literal-parenthesis rules.
        rule index_term_flow_body() -> &'input str
        = content:$((index_term_parenthesis_group() / "\\" [_] / [^'(' | ')' | '\\'])*)
          close:position!() "))" check_index_token(close, 2) { content }
        / content:$((!index_term_flow_close() [_])*) index_term_flow_close() { content }

        rule index_term_parenthesis_group()
        = "(" (index_term_parenthesis_group() / "\\" [_] / [^'(' | ')' | '\\'])* ")"

        // Escaping a concealed shorthand leaves its inner visible term active.
        rule escaped_index_prefix() -> InlineNode<'input>
        = escapes:$("\\"+) &index_term_concealed_content() "(" {
            InlineNode::Plain(Plain {
                content: state.intern_fmt(format_args!("{}(", &escapes[..escapes.len() - 1])).into(),
                location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
                escaped: false,
            })
        }

        rule escaped_index_inner() -> ()
        = pos:position!() {?
            state.input[..pos].ends_with("\\(").then_some(()).ok_or("unescaped index term")
        }

        rule index_term_macro_content(prefix: usize) -> IndexTermSegment<'input>
        = macro_label_open(prefix) start:position!() content:index_term_macro_body() {?
            index_content_present(state, start, content)
                .then_some(IndexTermSegment { text: content, start })
                .ok_or("empty index term")
        }

        // Complete child macros own their delimiters. If no outer close remains,
        // preserve the legacy interpretation, including escaped child brackets.
        // Index terms themselves stay disabled inside an index label.
        rule index_term_macro_body() -> &'input str
        = content:$(("\\]" / formatting_link_match() / bracket_label_macro_match()
            / !index_term_macro_close() [_])*) index_term_macro_close() { content }
        / content:$(("\\]" / !index_term_macro_close() [_])*) index_term_macro_close() { content }

        rule index_term_macro_close() = start:position!() "]" check_index_token(start, 1)

        /// Match index term patterns without consuming (for negative lookahead in plain_text)
        rule index_term_match() -> ()
        = index_term_concealed_content() {}
        / index_term_flow_content() {}
        / start:position!() "indexterm:" index_term_macro_content(start) check_index_token(start, 11) {}
        / start:position!() "indexterm2:" index_term_macro_content(start) check_index_token(start, 12) {}

        pub(in crate::grammar::inlines) rule ui_separators() -> Vec<Separator>
        = separators:(
            bracket_label_macro_match() { None }
            / check_macros() cross_reference_shorthand_match() { None }
            / check_macros() check_index_terms() index_term_match() { None }
            / "[" escaped_balanced_bracket_content() "]" { None }
            / "\\" ['[' | ']'] { None }
            / start:position!() character:(
                token:$("&gt;" / ">") { menu_separator_enabled(state, start, token).then_some('>') }
                / "+" { Some('+') }
                / "," { Some(',') }
            ) end:position!() {
                character.map(|character| Separator { range: start..end, character })
            }
            / [_] { None }
        )* { separators.into_iter().flatten().collect() }

        rule inline_menu() -> InlineNode<'input>
        = target:menu_target() start:position!() items:escaped_balanced_bracket_content() "]"
        {?
            let target = parse_content(state, target, span_start + 5, AttributeQuote::Unquoted).map_err(|_| "invalid menu target")?;
            let items = parse_menu_items(state, items, start).map_err(|_| "invalid menu items")?;
            Ok(InlineNode::MenuPath(Box::new(MenuPath {
                target,
                items,
                location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
            })))
        }

        /// Match inline menu without consuming.
        rule inline_menu_match()
        = menu_target() escaped_balanced_bracket_content() "]"

        rule menu_target() -> &'input str
        = check_ui_macros() start:position!() "menu:" target:$([^'[']+) macro_label_open(start) { target }

        rule inline_implicit_menu() -> InlineNode<'input>
        = content:implicit_menu_source() {?
            let mut labels = parse_menu_items(state, content.text, content.start)
                .map_err(|_| "invalid implicit menu labels")?.into_iter();
            let target = labels.next().ok_or("missing implicit menu target")?;
            Ok(InlineNode::MenuPath(Box::new(MenuPath {
                target,
                items: labels.collect(),
                location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
            })))
        }

        rule inline_implicit_menu_match()
        = implicit_menu_source() {}

        rule implicit_menu_source() -> IndexTermSegment<'input>
        = check_ui_macros() open:position!() "\"" start:position!()
          content:$((!['"'] (bracket_label_macro_match() / [_]))*)
          close:position!() "\"" check_macro_delimiters(open, close) {?
            is_implicit_menu(state, content, start)
                .then_some(IndexTermSegment { text: content, start })
                .ok_or("not an implicit menu")
        }

        rule inline_button() -> InlineNode<'input>
        = check_ui_macros() prefix:position!() "btn:" macro_label_open(prefix) start:position!() label:$escaped_balanced_bracket_content() "]"
        {?
            let start = start + label.len() - label.trim_start().len();
            let label = label.trim();
            let label = parse_content(state, label, start, crate::grammar::attributes::AttributeQuote::Unquoted).map_err(|_| "invalid button label")?;
            Ok(InlineNode::Button(Button {
                label,
                location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
            }))
        }

        /// Match inline button without consuming - for use in negative lookaheads.
        rule inline_button_match()
        = check_ui_macros() prefix:position!() "btn:" macro_label_open(prefix) escaped_balanced_bracket_content() "]"

        rule inline_keyboard() -> InlineNode<'input>
        = check_ui_macros() prefix:position!() "kbd:" macro_label_open(prefix) start:position!() source:escaped_balanced_bracket_content() "]"
        {?
            let keys = parse_keyboard_keys(state, source, start).map_err(|_| "invalid keyboard labels")?;
            Ok(InlineNode::KeyboardShortcut(KeyboardShortcut {
                keys,
                location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
            }))
        }

        /// Match inline keyboard without consuming.
        rule inline_keyboard_match()
        = check_ui_macros() prefix:position!() "kbd:" macro_label_open(prefix) escaped_balanced_bracket_content() "]"

        /// Parse URL macros with attribute handling.
        ///
        /// URL macros have the format: `https://example.com[text,attr1=value1,attr2=value2]`
        ///
        /// This is similar to link macros but the URL is directly specified rather than
        /// using the `link:` prefix.
        rule url_macro() -> InlineNode<'input>
        = check_url_opening(false, false) start:position!() target:url()
        !profiled_url_anchor(start, false) macro_label_open(start)
        content_start:position!() content:link_macro_content() "]"
        {?
            tracing::debug!("Found url macro");
            let interned_target = state.intern_cow(target);
            let target_source = Source::from_str_borrowed(interned_target).map_err(|_| "failed to parse URL target")?;
            let bm = BlockParsingMetadata {
                substitutions: state.inline_ctx.substitutions,
                ..BlockParsingMetadata::default()
            };
            let ProcessedLinkContent { text, tooltip, metadata, macro_attributes, .. } = process_link_content(state, &bm, content_start, &content, false)
                .map_err(|_| {
                    tracing::error!("could not process link text");
                    "could not process link text"
                })?;
            Ok(InlineNode::UrlMacro(Box::new(UrlMacro {
                text: text.into(),
                tooltip,
                target: target_source,
                metadata,
                macro_attributes,
                location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
                hide_uri_scheme: state.document_attributes.contains_key("hide-uri-scheme"),
            })))
        }

        /// Recognize URL macro syntax for escaping and inline lookahead.
        rule url_macro_match(escaped: bool)
        = check_url_opening(false, escaped) url_macro_syntax(escaped)

        // Explicit `link:` macros consume their own prefix and bypass URI boundaries.
        rule url_macro_syntax(escaped: bool)
        = url_macro_target_match(escaped) "[" ("\\]" / !"]" [_])* "]"

        // Plain text may stop only for a complete label. The closing
        // bracket of a nested link cannot finish the surrounding URL.
        rule complete_url_macro_match()
        = check_url_opening(false, false) start:position!() target:url()
          check_expanded_url(start, Some(&target)) !profiled_url_anchor(start, false)
          macro_label_open(start) link_macro_content() "]"

        // A complete anchor does not supply a label or extend a URL.
        // An actual path suffix still belongs to the bare URL.
        rule profiled_url_anchor(start: usize, bare: bool)
        = &"[[" end:position!() ({?
            profiled_url_end(state, start).is_some_and(|stop| !bare || stop == end)
                .then_some(()).ok_or("anchor after a formatted URL")
          }) bracket_anchor_pattern() {}

        rule check_url_opening(bare: bool, escaped: bool)
        = position:position!() {?
            url_opening_allowed(state, position, bare, escaped)
                .then_some(()).ok_or("URL opening boundary")
        }

        // The URI pass sees the whole named URL before processing a
        // backslash on a local link. A late value can occupy the host.
        rule named_url()
        = "link:" url_macro_syntax(false)
        / "link:" &url_macro_scheme() check_attribute_profiles() start:position!()
          link_macro_source() open:position!() "[" label_end(open) {?
              (state.inline_ctx.substitutions.precedes(Substitution::Macros, Substitution::Attributes)
                  && links::expanded_target(state, start, open))
                  .then_some(()).ok_or("no late reference in named URL")
          }

        rule url_macro_target_match(escaped: bool)
        = start:position!() url:$(url_macro_scheme() url_macro_char()+)
          check_expanded_url(start, (!escaped).then_some(url)) !earlier_span_attributes(start)

        rule url_macro_scheme() = ("https" / "http" / "ftp" / "irc") "://"
        rule url_macro_char() = ['A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '.' | '_' | '~' | ':' | '/' | '?' | '#' | '@' | '!' | '$' | '&' | '\'' | '(' | ')' | '*' | '+' | ',' | ';' | '=' | '%' | '\\']

        // A syntactically complete but invalid URL must leave the rest of
        // the attribute available to the inline grammar.
        // Escaped URLs are text and do not need a valid destination.
        rule check_expanded_url(start: usize, target: Option<&str>)
        = end:position!() {? target.is_none_or(|url| links::valid_expanded_url(state, url, start, end))
            .then_some(()).ok_or("invalid URL") }

        /// Parse `mailto:` macros with attribute handling.
        ///
        /// `mailto:` macros accept `[text,subject,body]`, followed by named attributes.
        ///
        /// This is similar to link macros but the `mailto:` is directly specified rather
        /// than using the `link:` prefix.
        rule mailto_macro() -> InlineNode<'input>
        = target:mailto_target()
        open:position!() "["
        content_start:position!() content:mailto_content() close:position!() "]"
        check_macro_delimiters(open, close)
        {?
            tracing::debug!("Found mailto macro");
            let bm = BlockParsingMetadata {
                substitutions: state.inline_ctx.substitutions,
                ..BlockParsingMetadata::default()
            };
            let ProcessedLinkContent { text, tooltip, metadata, macro_attributes, subject, body } = process_link_content(state, &bm, content_start, &content, true)
                .map_err(|_| {
                    tracing::error!("could not process link text");
                    "could not process link text"
                })?;
            let target_source = Source::from_str_borrowed(target).map_err(|_| "failed to parse mailto target")?;
            Ok(InlineNode::Mailto(Box::new(Mailto {
                text: text.into(),
                tooltip,
                subject: subject.map(Into::into),
                body: body.map(Into::into),
                target: target_source,
                metadata,
                macro_attributes,
                location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
            })))
        }

        rule macro_label_open(start: usize)
        = !earlier_span_attributes(start) "["

        // Passthroughs take their attributes before macros. A quoted span
        // such as [#id]__text__ takes them only if quotes have already run.
        rule earlier_span_attributes(start: usize)
        = end:position!() &"["
          (attributed_passthrough_match() / earlier_quotes(start, end) quote_attributes(start))

        rule before_quote_attributes()
        = &"[" !late_bracket(Substitution::Quotes) !empty_quote_attributes()
          &("[" to_label_close(Substitution::Quotes) "]" marker:position!()
            ['*' | '_' | '`' | '#' | '~' | '^' | '"' | '\''] {?
                (!quote_followed_by_attribute(state, marker))
                    .then_some(()).ok_or("later reference between attributes and formatting")
            })

        rule empty_quote_attributes()
        = "[" empty_profiled_attribute()+ "]" {?
            state.inline_ctx.substitutions.precedes(Substitution::Attributes, Substitution::Quotes)
                .then_some(()).ok_or("later role list")
        }

        rule quote_attributes(start: usize)
        = before_quote_attributes() check_quotes()
          (bold_text_unconstrained_match() / italic_text_unconstrained_match()
            / monospace_text_unconstrained_match() / highlight_text_unconstrained_match()
            / superscript_text_match() / subscript_text_match() / constrained_label_span(start))

        // A constrained span also depends on the character before its
        // attributes. Keep this lookahead independent of link recognition.
        rule constrained_label_span(start: usize)
        = edge:position!() inline_attributes() open:position!() marker:['*' | '_' | '#' | '`']
          body:position!() constrained_formatting_edge(body)
          (constrained_formatting_text(marker) / unconstrained_pair_match(marker)
            / !constrained_formatting_close(marker) [_])+
          close:position!() constrained_formatting_close(marker)
          check_quote_markers((open, 1), (close, 1))
          (({? check_quote_opening_boundary(state, edge, marker as u8)
              .then_some(()).ok_or("word before attributed span") })
            / &target_italic(start..edge, marker))

        rule target_italic(target: Range<usize>, marker: char)
        = #{|_, _| match target_italic_start(state, target.start, target.end, marker) {
               Some(pos) => peg::RuleResult::Matched(pos, ()),
               None => peg::RuleResult::Failed,
          }}
          // The constrained rule also consumes the following boundary.
          (italic_text_unconstrained_match() "[" / !"__" italic_text_constrained_match())
          stop:position!() {? (stop == target.end + 1).then_some(()).ok_or("text after emphasis") }

        rule quotes_before_macros()
        = {? state.inline_ctx.substitutions.precedes(Substitution::Quotes, Substitution::Macros)
            .then_some(()).ok_or("quotes after macros") }

        rule earlier_quotes(start: usize, end: usize)
        = quotes_before_macros()
          {? (start == end || links::expanded_target(state, start, end)
                || state.inline_ctx.substitutions.precedes(Substitution::Quotes, Substitution::Attributes)
                    && label_close(state, end + 1, Substitution::Quotes)
                        .is_some_and(|close| attribute_in_token(state, end, close + 1)))
            .then_some(()).ok_or("no earlier quote after a reference") }

        rule empty_media_target()
        = empty_profiled_attribute()+ &"[" {?
            state.inline_ctx.substitutions.precedes(Substitution::Attributes, Substitution::Macros)
                .then_some(()).ok_or("late media attributes")
        }

        rule empty_profiled_attribute()
        = index:profiled_attribute_match() {?
            state.attribute_passthroughs.get(index)
                .is_some_and(|pass| pass.text.as_deref() == Some(""))
                .then_some(()).ok_or("nonempty attribute")
        }

        rule mailto_target() -> &'input str
        = check_named_link() start:position!() target:mailto_recipient()
          !earlier_span_attributes(start + "mailto:".len())
          !earlier_label_macro(start + "mailto:".len(), TargetKind::Labeled) { target }

        rule mailto_recipient() -> &'input str
        = raw:$("mailto:" (email_address() / marker:passthrough_placeholder() {?
            links::mailto_placeholder(state, marker).then_some(()).ok_or("invalid mailbox")
          })? ("?" url_path_char()*)?) &"[" !late_bracket(Substitution::Macros)
          { state.intern_cow(state.expand_inline_scalar(raw)) }
        // A reference can supply any part of the mailbox. Validate the
        // expanded address before accepting the macro.
        / raw:$("mailto:" declared_target_start() quoted_local_part()? url_path_char()+) &"[" {?
            let target = links::declared_target(state, raw)?;
            crate::grammar::inlines::inline_parser::expanded_mailto(target, state)
                .map_err(|_| "invalid expanded mailbox")?;
            Ok(target)
        }
        // A later reference occupies one slot in the target, even when
        // its value contains brackets or spaces. Only an authored [ can
        // start the label in this order.
        / raw:$("mailto:" late_mailto_attributes() quoted_local_part()? late_mail_path()) { raw }

        rule late_mailto_attributes()
        = pos:position!() {?
            (state.inline_ctx.substitutions.precedes(Substitution::Macros, Substitution::Attributes)
                && (!state.attribute_value_ranges.is_empty() || !state.attribute_passthroughs.is_empty())
                && !state.labels.failed_mailto.get().is_some_and(|(start, end)| start <= pos && pos < end))
                .then_some(()).ok_or("no later mailbox attributes")
        }

        rule late_mail_path()
        = start:position!() (!late_mail_value() url_path_char())*
          value:(late_mail_value() (late_mail_value() / url_path_char())*)? open:position!() {?
            links::late_mail_label(state, start, open, value.is_some())
                .then_some(()).ok_or("missing mail label")
        }

        rule late_mail_value()
        = profiled_attribute_match() {}
        / #{|_, pos| match attribute_value_end(state, pos) {
            Some(end) => peg::RuleResult::Matched(end, ()),
            None => peg::RuleResult::Failed,
        }}

        pub(in crate::grammar::inlines) rule expanded_mailto()
        = "mailto:" mailbox(false) ("?" [_]*)?

        rule mailto_macro_match()
        = mailto_target() open:position!() "[" mailto_flat_label() close:position!() "]" check_macro_delimiters(open, close)

        rule check_named_link()
        = pos:position!() {? (pos >= state.escaped_labels.link).then_some(()).ok_or("escaped link label") }

        rule check_autolinks() -> ()
        = {? if state.inline_ctx.rules.contains(InlineRules::AUTOLINKS) { Ok(()) } else { Err("autolinks suppressed") } }

        rule check_macros() -> ()
        = position:position!() {?
            if state.inline_ctx.substitutions.enabled(Substitution::Macros)
                && structural_token_allowed(state, Substitution::Macros, position, 1)
                && macro_context_allowed(state, position)
            {
                Ok(())
            } else {
                Err("macros disabled")
            }
        }

        rule check_index_terms() -> ()
        = position:position!() {?
            if state.inline_ctx.rules.contains(InlineRules::INDEX_TERMS)
                && state.inline_ctx.substitutions.enabled(Substitution::Macros)
                && structural_token_allowed(state, Substitution::Macros, position, 1)
            {
                Ok(())
            } else {
                Err("index terms suppressed")
            }
        }

        rule check_ui_macros() -> ()
        = {? if state.options.compatibility_mode.ui_macros_enabled(&state.document_attributes) { Ok(()) } else { Err("UI macros require the experimental attribute in Asciidoctor mode") } }

        rule check_post_replacements() -> ()
        = {? if state.inline_ctx.substitutions.enabled(Substitution::PostReplacements) { Ok(()) } else { Err("post_replacements disabled") } }

        rule check_replacements_before_post_replacements() -> ()
        = {? if state.inline_ctx.substitutions.precedes(
            Substitution::Replacements,
            Substitution::PostReplacements,
        ) { Ok(()) } else { Err("replacements do not precede post_replacements") } }

        rule check_hardbreaks() -> ()
        = {? if state.inline_ctx.rules.contains(InlineRules::HARD_BREAKS) { Ok(()) } else { Err("hard breaks disabled") } }

        rule check_quotes() -> ()
        = pos:position!() {?
            (state.inline_ctx.substitutions.enabled(Substitution::Quotes)
                && !resolved_formatting(state, pos, 1))
                .then_some(()).ok_or("quotes disabled")
        }

        // A later empty expansion leaves a valid quote body, unlike literal
        // adjacent delimiters. Callers also check for their closing delimiter.
        rule empty_quote_content()
        = position:position!() {?
            (state.inline_ctx.substitutions.precedes(Substitution::Quotes, Substitution::Attributes)
                && state.empty_attribute_offsets.binary_search(&position).is_ok())
                .then_some(()).ok_or("quote content was already empty")
        }

        rule check_catalog_escape()
        = position:position!() {? catalog_escape_allowed(state, position).then_some(()).ok_or("escape belongs to a later substitution") }

        // This position follows the backslash. An attribute expanded after
        // macros cannot introduce an escape for that earlier substitution.
        rule check_macro_escape()
        = position:position!() {?
            macro_token_allowed(state, position.saturating_sub(1), 1)
                .then_some(()).ok_or("escape introduced after macros")
        }

        // A two-byte closer can straddle the start of a resolved value.
        // Advance one character so the next pair remains a candidate.
        rule paired_quote_content(close: rule<()>)
        = empty_quote_content() &close() / (!close() [_] / literal_quote_marker(2))+

        rule literal_quote_marker(width: usize)
        = pos:position!() [_] {? skip_quote_marker(state, pos, width)
            .then_some(()).ok_or("quote marker from a later reference") }

        rule resolved_marker(width: usize)
        = pos:position!() [_] {? resolved_formatting(state, pos, width)
            .then_some(()).ok_or("resolved marker") }

        rule check_quote_markers(open: (usize, usize), close: (usize, usize)) -> ()
        = {?
            if structural_token_allowed(state, Substitution::Quotes, open.0, open.1)
                && structural_token_allowed(state, Substitution::Quotes, close.0, close.1)
            {
                Ok(())
            } else {
                Err("formatting markers were introduced after quote substitution")
            }
        }

        rule autolink_angle()
        = pos:position!() "<" {?
            (pos >= state.escaped_labels.url && angle_macro_allowed(state, pos))
                .then_some(()).ok_or("literal opening angle")
        }

        rule inline_autolink() -> InlineNode<'input>
        = url_info:(
            autolink_angle() url:url() ">" { (url, true, false, false) }
            / autolink_angle() url:automatic_email_address() ">" { (url, true, true, false) }
            / url:bare_url(false) { (url, false, false, false) }
            / url:bare_email() more:mailbox_continuation() { (url, false, true, more) }
        )
        {?
            let (target, bracketed, email, continues) = url_info;
            // Consume a rejected mailbox as a whole. Retrying after a dot
            // in the local part could silently change the recipient.
            if email && !links::mailbox_boundary(state, span_start, span_end, bracketed, continues) {
                // A later quote pass can still format a rejected recipient.
                // Keep its entire range out of automatic email recognition.
                if !bracketed && target.contains('_')
                    && state.inline_ctx.substitutions.precedes(Substitution::Macros, Substitution::Quotes)
                {
                    state.mailbox_resume = span_end;
                    return Err("unlinked address before quote substitution");
                }
                return Ok(InlineNode::Plain(Plain {
                    content: Cow::Borrowed(&state.input[span_start..span_end]),
                    location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
                    escaped: false,
                }));
            }
            let url = if email { Cow::Owned(format!("mailto:{target}")) } else { target };
            tracing::debug!("Found autolink inline");
            let interned_url = state.intern_cow(url);
            let url_source = Source::from_str_borrowed(interned_url).map_err(|_| "failed to parse autolink URL")?;
            Ok(InlineNode::Autolink(Box::new(Autolink {
                url: url_source,
                bracketed,
                location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
                hide_uri_scheme: state.document_attributes.contains_key("hide-uri-scheme"),
            })))
        }

        /// Match inline autolink without consuming - for use in negative lookaheads.
        rule inline_autolink_match(escaped: bool)
        = autolink_angle() start:position!() target:url() check_expanded_url(start, (!escaped).then_some(target.as_ref())) ">"
        / autolink_angle() automatic_email_address() ">"
        / start:position!() target:bare_url(escaped) check_expanded_url(start, (!escaped).then_some(target.as_ref()))
        / bare_email()

        // An italic span can start anywhere in the local part, including
        // inside a word. Recognize it before committing a recipient.
        rule italic_mailbox(address: &str)
        = start:position!() ({?
            (address.contains('_') && !address.starts_with('"')
                && state.inline_ctx.substitutions.precedes(Substitution::Quotes, Substitution::Macros)
                && (address.starts_with("__") || links::expanded_target(state, start, start + address.len())
                    || state.last_autolink_end == Some(start))
                && links::possible_italic_end(state, start))
                .then_some(()).ok_or("expanded mailbox")
        }) (!mailbox_italic_span() [^'@'])* mailbox_italic_span()

        rule mailbox_italic_span()
        = &"_" check_quotes() (
            italic_text_unconstrained_match()
            / start:position!() ({? links::constrained_mailbox_opening(state, start)
                .then_some(()).ok_or("literal mailbox underscore") })
              italic_text_constrained_match()
        )

        // Quotes can turn "__" into an opening tag or an escaped
        // underscore into literal text before the address is recognized.
        rule mailbox_continuation() -> bool
        = &['_' | '\\'] ({?
            state.inline_ctx.substitutions.precedes(Substitution::Quotes, Substitution::Macros)
                .then_some(()).ok_or("quotes must precede automatic email")
        }) result:(
            &italic_text_unconstrained_match() { false }
            / &("\\"+ &"_" (italic_text_unconstrained_match() / italic_text_constrained_match())) { true }
        ) { result }
        // Anchors, xrefs and footnotes still start with an adjacent word
        // when automatic email links run. Leave that address as plain text.
        / &("anchor:" / "xref:" / "footnote:") { true }
        / pos:position!() { links::continues_mailbox(state, pos) }

        rule bare_email() -> Cow<'input, str>
        = email_at_sign_ahead() pos:position!() ({?
              (pos >= state.mailbox_resume).then_some(()).ok_or("inside a preceding token")
          }) address:&automatic_email_address() !italic_mailbox(&address)
          #{|_, start| peg::RuleResult::Matched(start + address.len(), ())} { address }

        // The entire address must be present at the macro stage.
        rule automatic_email_address() -> Cow<'input, str>
        = address:&checked_email_address(true) cut:&(mailbox_macro(&address)?) target:#{|_, start| {
            match links::automatic_email_end(state, start, start + address.len(), cut) {
                Some(end) if macro_token_allowed(state, start, end - start) =>
                    peg::RuleResult::Matched(end, Cow::Borrowed(&state.input[start..end])),
                _ => peg::RuleResult::Failed,
            }
        }} { target }

        // A domain scan can consume the name of the next macro. Check
        // the complete syntax before treating that name as a boundary.
        rule mailbox_macro(address: &str) -> usize
        = at:position!() cut:#{|input, start| {
            let end = start + address.len();
            if input.as_bytes().get(end) == Some(&b':')
                && let Some((_, domain)) = address.rsplit_once('@')
                && let Some(offset) = input.as_bytes().get(end - domain.len()..=end).and_then(first_macro)
                && macro_token_allowed(state, end - domain.len() + offset, domain.len() - offset + 1)
            {
                let position = end - domain.len() + offset;
                peg::RuleResult::Matched(position, position)
            } else {
                peg::RuleResult::Failed
            }
        }}
        (macro_after_address(at) / earlier_bracket_macro(if state.input[..at].ends_with("mailto:") {
            TargetKind::Labeled
        } else {
            TargetKind::Plain
        })) { cut }

        // Only split a complete address. In jane@docs.xref: the word
        // "xref" is the domain suffix. An explicit mailto takes its label
        // before cross-references and footnotes run.
        rule macro_after_address(start: usize)
        = at:position!() &("xref:" / "footnote:") check_macros() &flat_label() ({?
            (!state.input[..start].ends_with("mailto:")
                && links::automatic_email_end(state, start, at, None) == Some(at))
                .then_some(()).ok_or("no complete mailbox")
        }) raw:$(cross_reference_macro_match() / footnote_match()) {?
            let open = raw.find('[').ok_or("no macro label")?;
            (macro_token_allowed(state, at + open, 1)
                && macro_token_allowed(state, span_end - 1, 1))
                .then_some(()).ok_or("late macro label")
        }

        rule replacement_consumes_eol()
        = check_replacements_before_post_replacements() eol() "--" (" " / eol() / ![_])

        rule line_break_eol()
        = !replacement_consumes_eol() eol()

        /// End of a hard line break: either a newline, or — only in a top-level
        /// block-content parse — end of input. The block-level gate keeps a
        /// nested span ending in ` +` (e.g. `` `code +` ``, a footnote/link)
        /// literal, since `process_inlines` re-parses that inner content and
        /// would otherwise see its trailing ` +` as ending the input.
        rule inline_line_break_end()
        = line_break_eol()
        / ![_] {? if state.inline_ctx.rules.contains(InlineRules::EOI_HARD_BREAK) { Ok(()) } else { Err("hard line break at EOI requires block level") } }

        rule inline_line_break() -> InlineNode<'input>
        = " +" end:position!() inline_line_break_end()
        {?
            // `end` captures position before the trailing eol so the line break's
            // location doesn't include the newline.
            if !has_inline_line_break_prefix(state, span_start) {
                return Err("hard line break requires preceding content or an empty attribute");
            }

            tracing::debug!("Found inline line break");
            Ok(InlineNode::LineBreak(LineBreak {
                location: state.create_block_location(span_start, end, state.inline_ctx.offset),
            }))
        }

        /// Match inline line break without consuming - for use in negative lookaheads.
        rule inline_line_break_match()
        = " +" inline_line_break_end()
        {?
            if has_inline_line_break_prefix(state, span_start) {
                Ok(())
            } else {
                Err("hard line break requires preceding content or an empty attribute")
            }
        }

        rule automatic_line_break() -> InlineNode<'input>
        = line_break_eol()
        {
            InlineNode::LineBreak(LineBreak {
                location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
            })
        }

        rule hard_wrap() -> InlineNode<'input>
            = " + \\" &eol()
        {
            tracing::debug!("Found hard wrap inline");
            // The trailing `&eol()` is a zero-width lookahead, so `span_end` matches
            // the position right after `\` (before the newline).
            InlineNode::LineBreak(LineBreak {
                location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
            })
        }

        /// Match hard wrap without consuming - for use in negative lookaheads.
        rule hard_wrap_match()
        = " + \\" &eol()

        // A literal opening bracket in the label can precede the only
        // closing bracket. Prefer complete nested macros when possible.
        rule label_content() -> LinkContent<'input>
        = content:balanced_label(LabelKind::Media) &"]" { content }
        / raw:$(flat_label()) { LinkContent { raw, protected: Vec::new() } }

        rule mailto_content() -> LinkContent<'input>
        = content:link_macro_content() &"]" { content }
        / raw:$(mailto_flat_label()) { LinkContent { raw, protected: Vec::new() } }

        rule mailto_flat_label()
        = &flat_label() parts:(check_label_tail(LabelKind::Mailto) part:mailto_label_part() { part })* {?
            finish_label(state, LabelKind::Mailto, span_start, span_end, &parts)
        }

        rule mailto_label_part() -> Option<Range<usize>>
        = &"icon:" nested_label_icon(true) { Some(span_start..span_end) }
        / ("\\]" / !macro_label_close() !"icon:" [_])+ { None }
        / "i" { None }

        rule flat_label()
        = to_label_close(Substitution::Macros)

        // A bracket introduced after this stage is ordinary label text.
        // The next authored closing bracket can still finish the label.
        rule late_bracket(stage: Substitution)
        = pos:position!() ['[' | ']'] {?
            (!visible_label_bracket(state, stage, pos)).then_some(()).ok_or("later bracket")
        }

        rule label_end(open: usize)
        = flat_label() close:position!() "]" check_macro_delimiters(open, close)

        rule inline_icon() -> InlineNode<'input>
        = "icon:" source:icon_source() "[" start:position!() content:label_content() "]"
        {?
            let parsed = process_media_content(state, &content, start, true).map_err(|_| "invalid icon content")?;
            let metadata = parsed.metadata.into_fields();
            Ok(InlineNode::Icon(Box::new(Icon {
                alt: parsed.alt,
                tooltip: parsed.tooltip,
                target: source,
                metadata: crate::InlineMetadata {
                    id: metadata.id.map(|anchor| Box::new(crate::ElementId::new(anchor.id, anchor.location))),
                    roles: metadata.roles,
                },
                macro_attributes: crate::model::MacroAttributes {
                    attributes: metadata.attributes,
                    options: metadata.options,
                },
                location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
            })))
        }

        /// Match an icon without building its metadata.
        rule inline_icon_match()
        = "icon:" icon_source() "[" flat_label() "]"

        rule icon_source() -> Source<'input>
        = !empty_media_target() start:position!() target:source() check_file_target(start, TargetKind::Media) { target }

        rule inline_stem() -> InlineNode<'input>
        = start:position!() prefix:$("latexmath" / "asciimath" / "stem") ":[" check_stem_source(start) content:escaped_bracket_content() "]"
        {
            let notation = match prefix {
                "latexmath" => StemNotation::Latexmath,
                "asciimath" => StemNotation::Asciimath,
                _ => StemNotation::resolve(state.document_attributes.text("stem")),
            };
            // Match legacy inline LaTeX syntax without changing the source span.
            let content = if notation == StemNotation::Latexmath {
                content.strip_prefix('$').and_then(|content| content.strip_suffix('$'))
                    .unwrap_or(content)
            } else {
                content
            };

            InlineNode::Stem(Stem {
                content: content.into(),
                notation,
                location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
            })
        }

        /// Match inline stem without consuming - for use in negative lookaheads.
        /// Replicates escaped_bracket_content matching pattern (handles \] escapes).
        rule inline_stem_match()
        = start:position!() ("latexmath" / "asciimath" / "stem") ":[" check_stem_source(start) ("\\\\" / "\\" ['[' | ']'] / [^(']' | '\\')]+ / "\\")* "]"

        // STEM passthroughs are extracted before attribute expansion.
        rule check_stem_source(start: usize)
        = end:position!() {? ((!state.inline_ctx.rules.contains(InlineRules::ATTRIBUTE_TEXT)
            || state.attribute_replay.is_none()) && !attribute_in_token(state, start, end))
            .then_some(()).ok_or("inserted STEM macro") }

        rule inline_image() -> InlineNode<'input>
        = "image:" source:media_source() "[" start:position!() content:label_content() "]"
        {?
            let parsed = process_media_content(state, &content, start, false).map_err(|_| "invalid image content")?;
            let metadata = parsed.metadata.into_fields();
            Ok(InlineNode::Image(Box::new(crate::InlineImage {
                alt: parsed.alt,
                tooltip: parsed.tooltip,
                source,
                metadata: crate::InlineMetadata {
                    id: metadata.id.map(|anchor| Box::new(crate::ElementId::new(anchor.id, anchor.location))),
                    roles: metadata.roles,
                },
                macro_attributes: crate::model::MacroAttributes {
                    attributes: metadata.attributes,
                    options: metadata.options,
                },
                location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
            })))
        }

        /// Match inline image without consuming - for use in negative lookaheads.
        rule inline_image_match()
        = "image:" media_source() "[" flat_label() "]"

        /// Parse a link target and its optional label or named attributes.
        rule link_macro() -> InlineNode<'input>
        = "link:" target:link_macro_source() open:position!() "["
        content_start:position!() content:link_macro_content() close:position!() "]" check_macro_delimiters(open, close)
        {?
            tracing::debug!("Found link macro inline");
            let bm = BlockParsingMetadata {
                substitutions: state.inline_ctx.substitutions,
                ..BlockParsingMetadata::default()
            };
            let ProcessedLinkContent { text, tooltip, metadata, macro_attributes, .. } = process_link_content(state, &bm, content_start, &content, false)
                .map_err(|_| {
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
        }

        /// Recognize link syntax for escaping and inline lookahead.
        rule link_macro_match()
        = "link:" link_macro_source() open:position!() "[" label_end(open)

        // Later attribute values cannot supply a macro's opening or closing delimiter.
        rule check_macro_delimiters(open: usize, close: usize)
        = {?
            (macro_token_allowed(state, open, 1) && macro_token_allowed(state, close, 1))
                .then_some(()).ok_or("macro delimiter introduced after macros")
        }

        // Asciidoctor's URI pass removes this escape before the named link pass.
        rule link_macro_source() -> Source<'input>
        = check_named_link() &flat_label() start:position!() target:link_source() check_file_target(start, TargetKind::Labeled)
          !earlier_label_macro(start, TargetKind::Labeled) { target }

        rule check_file_target(start: usize, kind: TargetKind)
        = end:position!() !earlier_span_attributes(start) {?
            let raw = &state.input[start..end];
            (links::link_target_len(state, raw, kind) == raw.len())
                .then_some(()).ok_or("invalid file target")
        }

        rule link_source() -> Source<'input>
        = ("\\" &("http://" / "https://" / "ftp://" / "irc://"))? target:source() fragment:path_fragment()? &"[" {
            match fragment {
                Some(fragment) => {
                    let combined = state.intern_fmt(format_args!("{target}{fragment}"));
                    Source::from_str_borrowed(combined).unwrap_or(target)
                }
                None => target,
            }
        }
        / ("\\" &"file://")? target:colon_link_source() { target }

        // Explicit links accept colons beyond the shared URL and media path syntax.
        rule colon_link_source() -> Source<'input>
        = !":" start:position!() check_link_label_opening(start)
          target:$(link_target_char()+) check_link_target_colon(target)
          check_colon_link_label(start) {?
            let path = links::macro_path(state, target, start, "could not preprocess link target")?;
            let source = Source::from_str_borrowed(state.intern_cow(path))
                .map_err(|_| "failed to parse link target")?;
            links::checked_source(state, target, source)
        }

        rule link_target_char()
        = !['[' | ' ' | '\t' | '\r' | '\n' | '\x0B' | '\x0C'] [_]

        rule check_spaced_target(start: usize, require_profile: bool) -> usize
        = {? spaced_target_open(state, start, require_profile).ok_or("missing target or label") }

        rule check_link_label_opening(start: usize)
        = {? link_label_opening_ahead(state, start).then_some(()).ok_or("link label opener") }

        rule check_link_target_colon(target: &str)
        = {? target.contains(':').then_some(()).ok_or("link target containing a colon") }

        // Every later target prefix before this opener has the same label.
        rule check_colon_link_label(start: usize)
        = &(open:position!() "[" link_macro_content() close:position!() "]" check_macro_delimiters(open, close))
        / end:position!() {?
            state.failed_link_target_range.set(Some((start, end)));
            Err("incomplete link label")
        }

        // Complete links are tried first. An unfinished link target stays text,
        // while its remaining label can still contain formatting and other links.
        rule literal_link_target() -> InlineNode<'input>
        = content:$(literal_link_target_match())
          span:(&"__" check_quotes() &italic_text_unconstrained_match())? {
            // Keep a complete span available when quotes run after macros.
            // Without a closer the underscores belong to the recipient.
            if span.is_some() {
                state.mailbox_resume = span_end + 2;
            }
            InlineNode::Plain(Plain {
                content: content.into(),
                location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
                escaped: false,
            })
        }

        // An unfinished named URL stays literal. A reference can leave only
        // the scheme. Keep a complete span or address available to the inline grammar.
        rule literal_link_url()
        = start:position!() literal_url_prefix()
          #{|_, end| peg::RuleResult::Matched(links::path_mailbox(state, start, end).unwrap_or(end), ())}

        rule literal_url_prefix()
        = check_quotes() start:position!() first:({?
              first_reference_end(state, start).ok_or("no URL reference")
          })
          stop:&(url:$(url_macro_scheme() (!literal_link_span() url_macro_char())*)
             &['*' | '_' | '#' | '~'] end:position!() {?
                #[cfg(test)]
                URL_TARGET_BYTES.with(|n| n.set(n.get() + url.len()));
                (end >= first).then(|| start + url.trim_end_matches('\\').len())
                    .ok_or("inside URL reference")
             })
          #{|_, _| peg::RuleResult::Matched(stop, ())}
        // Leave an earlier macro intact, including a possible escape.
        / start:position!() url_macro_target_match(false)
          (&flat_label() next:&earlier_label_macro(start, TargetKind::Labeled)
            !(open:check_spaced_target(start, false)
              #{|_, _| peg::RuleResult::Matched(open, ())} earlier_span_attributes(start))
            #{|input, _| peg::RuleResult::Matched(input[..next].trim_end_matches('\\').len(), ())})?

        rule literal_link_span()
        = &['*' | '_' | '#' | '~']
          (url_quote_span() / italic_text_constrained_match()
            / bold_text_constrained_match() / highlight_text_constrained_match())

        rule literal_link_target_match()
        = "link:" ("\\"* literal_link_url()
            / "mailto:" email_address()
            / email_at_sign_ahead() email_address())
        // Local targets need recovery only when lookahead accepts a closer that
        // belongs to a nested macro. Other unfinished paths stay ordinary text.
        / &link_macro_match() "link:" link_macro_source()

        /// Parse cross-reference shorthand syntax: <<id>> or <<id,custom text>>
        rule cross_reference_shorthand() -> InlineNode<'input>
        = shorthand:cross_reference_shorthand_pattern()
        {?
            let (target, raw_text) = shorthand;
            let target_str = state.expand_inline_scalar(target);
            let bm = BlockParsingMetadata {
                substitutions: state.inline_ctx.substitutions,
                ..BlockParsingMetadata::default()
            };
            let text = if let Some((content_start, text)) = raw_text {
                parse_shorthand_label(state, &bm, text, content_start)
                    .map_err(|_| "could not process xref text")?
            } else { vec![] };
            tracing::debug!("Found cross-reference shorthand");
            let location = state.create_block_location(span_start, span_end, state.inline_ctx.offset);
            let mut xref = crate::CrossReference::new(target_str, location).with_text(text);
            if !state.options.compatibility_mode.legacy_controls_enabled(&state.document_attributes) {
                xref.resolve_natural_target = if state.inline_ctx.substitutions.precedes(crate::Substitution::Quotes, crate::Substitution::Macros) {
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
        }

        /// Pattern for cross-reference shorthand: <<id>> or <<reference text,custom text>>
        rule cross_reference_shorthand_pattern() -> (&'input str, Option<(usize, &'input str)>)
        = "<<" escaped_angles() start:position!() target:$((!("," / ">>") [_])+) content:("," content_start:position!() text:$((!">>" [_])*) { (content_start, text) })? ">>" escaped_angles()
        {?
            links::shorthand_target(state, target, start)
                .then_some((target, content)).ok_or("invalid cross-reference shorthand")
        }

        rule escaped_angles()
        = end:position!() {? (!state.inline_ctx.rules.contains(InlineRules::LITERAL_ANGLES)
            && angle_macro_allowed(state, end - 2)
            && (!state.inline_ctx.rules.contains(InlineRules::ATTRIBUTE_TEXT)
                || state.options.compatibility_mode == CompatibilityMode::Draft
                || state.resolved_references_in(end - 2..end).next().is_none()))
            .then_some(()).ok_or("literal angle brackets") }

        /// Parse cross-reference macro syntax: xref:id[text] or xref:file.adoc#anchor[text]
        rule cross_reference_macro() -> InlineNode<'input>
        = "xref:" target_str:xref_target() "[" content_start:position!() raw_text:cross_reference_macro_text() "]"
        {?
            let bm = BlockParsingMetadata {
                substitutions: state.inline_ctx.substitutions,
                ..BlockParsingMetadata::default()
            };
            let mut macro_text = xref_macro_text(
                raw_text,
                state.options.compatibility_mode.legacy_controls_enabled(&state.document_attributes),
            );
            let (metadata, macro_attributes) = macro_text.take_metadata(state, content_start + state.inline_ctx.offset);
            let text = if macro_text.text.is_empty() {
                vec![]
            } else {
                let start = content_start + macro_text.offset;
                let parsed = match macro_text.text {
                    Cow::Borrowed(text) => parse_bracket_label(state, &bm, text, start, AttributeQuote::Unquoted, None),
                    Cow::Owned(text) => {
                        let text = state.intern_str(&text);
                        parse_bracket_label(state, &bm, text, start, AttributeQuote::Unquoted, Some(&macro_text.source_map))
                    }
                };
                parsed
                    .map_err(|_| {
                        tracing::error!("could not process xref text");
                        "could not process xref text"
                    })?
            };
            tracing::debug!("Found cross-reference macro");
            let location = state.create_block_location(span_start, span_end, state.inline_ctx.offset);
            let mut xref = crate::CrossReference::new(state.expand_inline_scalar(target_str), location).with_text(text);
            if !state.options.compatibility_mode.legacy_controls_enabled(&state.document_attributes) {
                xref.source_syntax = crate::model::XrefSourceSyntax::Macro;
            }
            xref.target_is_local = xref.source_syntax.target_is_local(&xref.target);
            // A per-reference `xrefstyle=` wins over the document's, including
            // an unrecognized one, which Asciidoctor treats as `basic`.
            xref.xrefstyle = crate::XrefStyle::from_attribute(
                macro_text
                    .xrefstyle
                    .as_deref()
                    .or_else(|| {
                        state.document_attributes.get("xrefstyle")
                            .map(|value| value.text().unwrap_or_default())
                    }),
            );
            xref.metadata = metadata;
            xref.macro_attributes = macro_attributes;
            if xref.text.is_empty() {
                xref.caption_label_snapshot_id = Some(state.capture_xref_caption_labels());
            }
            Ok(InlineNode::CrossReference(Box::new(xref)))
        }

        /// Parse explicit xref text without balancing arbitrary brackets.
        ///
        /// Escaped closing brackets and supported nested macros belong to the label.
        /// Other closing brackets end the xref.
        rule cross_reference_macro_text() -> &'input str
        = check_label_tail(LabelKind::Xref) cross_reference_macro_text_part()*
          opens:(pos:position!() "[" cross_reference_macro_text_part()* { pos + 1 })* {?
            #[cfg(test)]
            LABEL_BYTES.with(|n| n.set(n.get() + span_end - span_start));
            if state.input.as_bytes().get(span_end) == Some(&b']') {
                return Ok(&state.input[span_start..span_end]);
            }
            // Only literal openers share this missing close. Brackets consumed
            // by nested macros can still have labels of their own.
            remember_incomplete_label(state, LabelKind::Xref, span_start, opens.into_iter());
            Err("incomplete xref label")
          }

        rule cross_reference_macro_text_part()
        = "\\]"
        / &"]" resolved_marker(1)
        / &['i'] check_macros() check_index_terms() index_term_match()
        / bracket_label_macro_match()
        / [^'[' | ']']

        pub(in crate::grammar::inlines) rule plain_macro_target()
        = plain_text() {}

        rule bracket_label_macro_match()
        = &['p'] inline_pass_match()
        / check_macros() (
            &['[' | 'a'] inline_anchor_match()
            / &['a' | 's'] inline_stem_match()
            / &['b'] inline_button_match()
            / &['f'] footnote_match() {}
            / &['f' | 'h'] url_macro_match(false)
            / &['i'] (
                inline_image_match()
                / inline_icon_match()
                / url_macro_match(false)
            )
            / &['k'] inline_keyboard_match()
            / &['l'] (inline_stem_match() / link_macro_match())
            / &['m'] (inline_menu_match() / mailto_macro_match())
            / &['"'] inline_implicit_menu_match()
        )

        /// Match cross-reference shorthand syntax without consuming.
        rule cross_reference_shorthand_match() -> ()
        = cross_reference_shorthand_pattern() {}

        /// Match cross-reference macro syntax without consuming: xref:id[text] or xref:file.adoc#anchor[text]
        rule cross_reference_macro_match()
        = "xref:" xref_target() "[" cross_reference_macro_text() "]"

        rule bold_text_unconstrained() -> InlineNode<'input>
            = attrs:inline_attributes()? start:position!() "**" content_start:position!() content:$paired_quote_content(<"**">) close:position!() "**" check_quote_markers((start, 2), (close, 2)) end:position!()
        {?
            let bm = BlockParsingMetadata {
                substitutions: state.inline_ctx.substitutions,
                ..BlockParsingMetadata::default()
            };
            tracing::debug!(start, content_start, end, offset = state.inline_ctx.offset, "Found unconstrained bold text inline");
            let content = process_inlines_or_err!(
                process_formatted_inlines(state, &bm, content_start, end - 2, state.inline_ctx.offset, content),
                "could not process unconstrained bold text content"
            )?;
            Ok(formatted_span(state, attrs, Formatted::new(
                FormatKind::Bold,
                FormattingForm::Unconstrained,
                content,
                state.create_block_location(start, end, state.inline_ctx.offset),
            )))
        }

        /// Match unconstrained bold without consuming - for use in negative lookaheads.
        rule bold_text_unconstrained_match()
        = inline_attributes()? open:position!() "**" paired_quote_content(<"**">) close:position!() "**" check_quote_markers((open, 2), (close, 2))

        /// A different non-word character or end of input closes constrained formatting.
        /// Formatting marks are punctuation too; an underscore remains a word
        /// character. A repeated marker stays inside its delimiter run. Consuming
        /// the boundary supports both `&` and `!` lookaheads.
        rule constrained_boundary_follow(marker: char)
        = pos:position!() c:[_] {?
            check_quote_closing_boundary(state, pos, marker, c)
                .then_some(()).ok_or("word following constrained formatting")
        }
        // A complete earlier macro starts with a tag, even when an empty
        // reference brought it next to the closing quote.
        / pos:position!() ({?
            quote_may_precede_macro(state, pos)
                .then_some(()).ok_or("earlier macro next to an attribute")
        }) &(
            // STEM is extracted with passthroughs, ahead of the substitution list.
            check_macros() inline_stem_match()
            / ({? state.inline_ctx.substitutions.precedes(Substitution::Macros, Substitution::Quotes)
                .then_some(()).ok_or("macros must precede quotes")
            }) (bracket_label_macro_match() / cross_reference_macro_match() / inline_autolink_match(false))
        ) [_]
        // Italics are processed before highlighting, but after bold and monospace.
        / &"_" ({? (marker == '#').then_some(()).ok_or("highlight before italics") })
          &check_quotes() &(italic_text_unconstrained_match() / italic_text_constrained_match()) [_]
        / ![_]

        // A complete link owns its label's markers. Recognition has no catalog
        // side effects; its content is parsed only after the outer span succeeds.
        rule formatting_link_match()
        = #{|input, start| {
            if formatting_link_prefix(&input[start..]) { peg::RuleResult::Matched(start, ()) } else { peg::RuleResult::Failed }
        }} check_macros() (
            (url_macro_target_match(false)
                / "link:" link_macro_source()
                / mailto_target())
                "[" link_macro_content() "]"
            / cross_reference_macro_match() / cross_reference_shorthand_match()
        )

        rule constrained_formatting_edge(content_position: usize)
        = edge:position!() {?
            let whitespace = state.input.as_bytes().get(content_position)
                .is_some_and(|byte| matches!(byte, b' ' | b'\t'..=b'\r'));
            // Before attribute expansion, the edge was a reference rather than whitespace.
            (!whitespace || (state.inline_ctx.substitutions.precedes(Substitution::Quotes, Substitution::Attributes)
                && (byte_came_from_attribute(state, content_position)
                    || state.empty_attribute_offsets.binary_search(&edge).is_ok())))
                .then_some(()).ok_or("whitespace at constrained content edge")
        }

        // Reject invalid closers while scanning so a later marker can close the span.
        rule constrained_formatting_close(marker: char)
        = &(c:[_] {? (c == marker).then_some(()).ok_or("constrained formatting delimiter") })
        start:position!() constrained_formatting_edge(start.saturating_sub(1))
        c:[_] next:position!() &constrained_boundary_follow(marker) {?
            (c == marker && !skip_quote_marker(state, start, 1)
                && (c != '`' || quote_followed_by_attribute(state, next)
                || !matches!(state.input.as_bytes().get(next), Some(b'"' | b'\''))))
                .then_some(()).ok_or("constrained formatting delimiter")
        }

        rule constrained_formatting_content(marker: char)
        = empty_quote_content() &constrained_formatting_close(marker)
        / start:position!() constrained_formatting_edge(start) (formatting_link_match() / [_])
          before_quote_marker(marker)
          tried:(pos:position!() check_label_tail(LabelKind::Quote(marker))
            (unconstrained_pair_match(marker) / !constrained_formatting_close(marker) [_])
            before_quote_marker(marker) { pos })* {?
                finish_quote_search(state, marker, start, span_end, &tried)
          }

        rule before_quote_marker(marker: char)
        = (constrained_formatting_text(marker) / formatting_link_match()
            / c:[_] {? (c != marker).then_some(()).ok_or("quote marker") })*

        // Doubled markers pair up before single ones, so neither half of a
        // complete pair can close the span around it.
        rule unconstrained_pair_match(marker: char)
        = open:position!() end:unconstrained_pair(marker) check_quote_markers((open, 2), (end - 2, 2))

        rule unconstrained_pair(marker: char) -> usize
        = #{|_input, start| {
            match unconstrained_pair_end(state, start, marker) {
                Some(end) => peg::RuleResult::Matched(end, end),
                None => peg::RuleResult::Failed,
            }
        }}

        rule constrained_formatting_text(marker: char)
        = #{|input, start| {
            let end = formatting_text_end(input, start, marker);
            if end > start { peg::RuleResult::Matched(end, ()) } else { peg::RuleResult::Failed }
        }}

        rule bold_text_constrained() -> InlineNode<'input>
        = boundary_pos:position!() attrs:inline_attributes()?
        start:position!()
        content_start:position()
        "*"
        content:$constrained_formatting_content('*')
        close:position!() "*" check_quote_markers((start, 1), (close, 1))
        end:position!() &constrained_boundary_follow('*')
        {?
            let absolute_pos = boundary_pos + state.inline_ctx.offset;
            if !check_quote_opening_boundary(state, absolute_pos, b'*') {
                tracing::debug!(absolute_pos, "Invalid word boundary for constrained bold");
                return Err("invalid word boundary for constrained bold");
            }

            // Check closing boundary: if at end of input, validate outer delimiter
            if !check_constrained_closing_at_end(end, state.input.len(), state.outer_constrained_delimiter) {
                return Err("invalid closing boundary for constrained bold");
            }

            let bm = BlockParsingMetadata {
                substitutions: state.inline_ctx.substitutions,
                ..BlockParsingMetadata::default()
            };
            tracing::debug!(offset = state.inline_ctx.offset, "Found constrained bold text inline");
            let adjusted_content_start = PositionWithOffset {
                offset: content_start.offset + 1,
                position: content_start.position,
            };
            let saved_delimiter = state.outer_constrained_delimiter;
            state.outer_constrained_delimiter = Some(b'*');
            let result = process_inlines_or_err!(
                process_formatted_inlines(state, &bm, adjusted_content_start.offset, end - 1, state.inline_ctx.offset, content),
                "could not process constrained bold text content"
            );
            state.outer_constrained_delimiter = saved_delimiter;
            let content = result?;

            Ok(formatted_span(state, attrs, Formatted::new(
                FormatKind::Bold,
                FormattingForm::Constrained,
                content,
                state.create_block_location(start, end, state.inline_ctx.offset),
            )))
        }

        rule bold_text_constrained_match() -> ()
        = boundary_pos:position!()
        inline_attributes()?
        open:position!() "*"
        constrained_formatting_content('*')
        close:position!() "*" check_quote_markers((open, 1), (close, 1))
        closing_pos:position!()
        constrained_boundary_follow('*')
        {?
            let valid_opening = check_quote_opening_boundary(state, boundary_pos, b'*');
            let valid_closing = check_constrained_closing_at_end(closing_pos, state.input.len(), state.outer_constrained_delimiter);

            if valid_opening && valid_closing { Ok(()) } else { Err("invalid word boundary") }
        }

        rule italic_text_constrained() -> InlineNode<'input>
        = boundary_pos:position!() attrs:inline_attributes()?
        start:position!()
        content_start:position()
        "_"
        content:$constrained_formatting_content('_')
        close:position!() "_" check_quote_markers((start, 1), (close, 1))
        end:position!() &constrained_boundary_follow('_')
        {?
            let absolute_pos = boundary_pos + state.inline_ctx.offset;
            if !check_quote_opening_boundary(state, absolute_pos, b'_') {
                return Err("invalid word boundary for constrained italic");
            }

            // Check closing boundary: if at end of input, validate outer delimiter
            if !check_constrained_closing_at_end(end, state.input.len(), state.outer_constrained_delimiter) {
                return Err("invalid closing boundary for constrained italic");
            }

            let bm = BlockParsingMetadata {
                substitutions: state.inline_ctx.substitutions,
                ..BlockParsingMetadata::default()
            };
            tracing::debug!(offset = state.inline_ctx.offset, "Found constrained italic text inline");
            let adjusted_content_start = PositionWithOffset {
                offset: content_start.offset + 1,
                position: content_start.position,
            };
            let saved_delimiter = state.outer_constrained_delimiter;
            state.outer_constrained_delimiter = Some(b'_');
            let result = process_inlines_or_err!(
                process_formatted_inlines(state, &bm, adjusted_content_start.offset, end - 1, state.inline_ctx.offset, content),
                "could not process constrained italic text content"
            );
            state.outer_constrained_delimiter = saved_delimiter;
            let content = result?;
            state.last_italic = Some((end, FormattingForm::Constrained));
            Ok(formatted_span(state, attrs, Formatted::new(
                FormatKind::Italic,
                FormattingForm::Constrained,
                content,
                state.create_block_location(start, end, state.inline_ctx.offset),
            )))
        }

        rule italic_text_constrained_match() -> ()
        = boundary_pos:position!()
        inline_attributes()?
        open:position!() "_"
        constrained_formatting_content('_')
        close:position!() "_" check_quote_markers((open, 1), (close, 1))
        closing_pos:position!()
        constrained_boundary_follow('_')
        {?
            let valid_opening = check_quote_opening_boundary(state, boundary_pos, b'_');
            let valid_closing = check_constrained_closing_at_end(closing_pos, state.input.len(), state.outer_constrained_delimiter);

            if valid_opening && valid_closing { Ok(()) } else { Err("invalid word boundary") }
        }

        rule italic_text_unconstrained() -> InlineNode<'input>
            = attrs:inline_attributes()? start:position!() "__" content_start:position!() content:$paired_quote_content(<"__">) close:position!() "__" check_quote_markers((start, 2), (close, 2)) end:position!()
        {?
            let bm = BlockParsingMetadata {
                substitutions: state.inline_ctx.substitutions,
                ..BlockParsingMetadata::default()
            };
            tracing::debug!(start, content_start, end, offset = state.inline_ctx.offset, "Found unconstrained italic text inline");
            let content = process_inlines_or_err!(
                process_formatted_inlines(state, &bm, content_start, end - 2, state.inline_ctx.offset, content),
                "could not process unconstrained italic text content"
            )?;
            state.last_italic = Some((end, FormattingForm::Unconstrained));
            Ok(formatted_span(state, attrs, Formatted::new(
                FormatKind::Italic,
                FormattingForm::Unconstrained,
                content,
                state.create_block_location(start, end, state.inline_ctx.offset),
            )))
        }

        /// Match unconstrained italic without consuming - for use in negative lookaheads.
        rule italic_text_unconstrained_match()
        = inline_attributes()? open:position!() "__" paired_quote_content(<"__">) close:position!() "__" check_quote_markers((open, 2), (close, 2))

        rule monospace_text_unconstrained() -> InlineNode<'input>
            = attrs:inline_attributes()? start:position!() "``" content_start:position!() content:$paired_quote_content(<"``">) close:position!() "``" check_quote_markers((start, 2), (close, 2)) end:position!()
        {?
            let bm = BlockParsingMetadata {
                substitutions: state.inline_ctx.substitutions,
                ..BlockParsingMetadata::default()
            };
            tracing::debug!(start, content_start, end, offset = state.inline_ctx.offset, "Found unconstrained monospace text inline");
            let content = process_inlines_or_err!(
                process_formatted_inlines(state, &bm, content_start, end - 2, state.inline_ctx.offset, content),
                "could not process unconstrained monospace text content"
            )?;
            Ok(formatted_span(state, attrs, Formatted::new(
                FormatKind::Monospace,
                FormattingForm::Unconstrained,
                content,
                state.create_block_location(start, end, state.inline_ctx.offset),
            )))
        }

        /// Match unconstrained monospace without consuming - for use in negative lookaheads.
        rule monospace_text_unconstrained_match()
        = inline_attributes()? open:position!() "``" paired_quote_content(<"``">) close:position!() "``" check_quote_markers((open, 2), (close, 2))

        // Reserve backticks beside quotes for curved quotation syntax.
        rule monospace_boundary_follow()
        = (position:position!() {? quote_followed_by_attribute(state, position)
            .then_some(()).ok_or("code followed by an original attribute reference") }) ([_] / ![_])
        / !['"' | '\''] constrained_boundary_follow('`')

        rule monospace_text_constrained() -> InlineNode<'input>
        = boundary_pos:position!() attrs:inline_attributes()?
        start:position!()
        content_start:position()
        "`"
        content:$constrained_formatting_content('`')
        close:position!() "`" check_quote_markers((start, 1), (close, 1))
        end:position!()
        &monospace_boundary_follow()
        {?
            let absolute_pos = boundary_pos + state.inline_ctx.offset;
            if !check_quote_opening_boundary(state, absolute_pos, b'`') {
                return Err("monospace must be at word boundary");
            }

            // Check closing boundary: if at end of input, validate outer delimiter
            if !check_constrained_closing_at_end(end, state.input.len(), state.outer_constrained_delimiter) {
                return Err("invalid closing boundary for constrained monospace");
            }

            let bm = BlockParsingMetadata {
                substitutions: state.inline_ctx.substitutions,
                ..BlockParsingMetadata::default()
            };
            tracing::debug!(start, content_start = content_start.offset, end, offset = state.inline_ctx.offset, "Found constrained monospace text inline");
            let adjusted_content_start = PositionWithOffset {
                offset: content_start.offset + 1,
                position: content_start.position,
            };
            let saved_delimiter = state.outer_constrained_delimiter;
            state.outer_constrained_delimiter = Some(b'`');
            let result = process_inlines_or_err!(
                process_formatted_inlines(state, &bm, adjusted_content_start.offset, end - 1, state.inline_ctx.offset, content),
                "could not process constrained monospace text content"
            );
            state.outer_constrained_delimiter = saved_delimiter;
            let content = result?;
            Ok(formatted_span(state, attrs, Formatted::new(
                FormatKind::Monospace,
                FormattingForm::Constrained,
                content,
                state.create_block_location(start, end, state.inline_ctx.offset),
            )))
        }

        rule monospace_text_constrained_match() -> ()
        = boundary_pos:position!()
        inline_attributes()?
        open:position!() "`"
        constrained_formatting_content('`')
        close:position!() "`" check_quote_markers((open, 1), (close, 1))
        closing_pos:position!()
        monospace_boundary_follow()
        {?
            let valid_opening = check_quote_opening_boundary(state, boundary_pos, b'`');
            let valid_closing = check_constrained_closing_at_end(closing_pos, state.input.len(), state.outer_constrained_delimiter);

            if valid_opening && valid_closing { Ok(()) } else { Err("monospace must be at word boundary") }
        }

        rule highlight_text_unconstrained() -> InlineNode<'input>
            = attrs:inline_attributes()? start:position!() "##" content_start:position!() content:$paired_quote_content(<"##">) close:position!() "##" check_quote_markers((start, 2), (close, 2)) end:position!()
        {?
            let bm = BlockParsingMetadata {
                substitutions: state.inline_ctx.substitutions,
                ..BlockParsingMetadata::default()
            };
            tracing::debug!(start, content_start, end, offset = state.inline_ctx.offset, "Found unconstrained highlight text inline");
            let content = process_inlines_or_err!(
                process_formatted_inlines(state, &bm, content_start, end - 2, state.inline_ctx.offset, content),
                "could not process unconstrained highlight text content"
            )?;
            Ok(formatted_span(state, attrs, Formatted::new(
                FormatKind::Highlight,
                FormattingForm::Unconstrained,
                content,
                state.create_block_location(start, end, state.inline_ctx.offset),
            )))
        }

        /// Match unconstrained highlight without consuming - for use in negative lookaheads.
        rule highlight_text_unconstrained_match()
        = inline_attributes()? open:position!() "##" paired_quote_content(<"##">) close:position!() "##" check_quote_markers((open, 2), (close, 2))

        rule highlight_text_constrained() -> InlineNode<'input>
        = boundary_pos:position!() attrs:inline_attributes()?
        start:position!()
        content_start:position()
        "#"
        content:$constrained_formatting_content('#')
        close:position!() "#" check_quote_markers((start, 1), (close, 1))
        end:position!()
        &constrained_boundary_follow('#')
        {?
            let absolute_pos = boundary_pos + state.inline_ctx.offset;
            if !check_quote_opening_boundary(state, absolute_pos, b'#') {
                tracing::debug!(absolute_pos, "Invalid word boundary for constrained highlight");
                return Err("invalid word boundary for constrained highlight");
            }

            // Check closing boundary: if at end of input, validate outer delimiter
            if !check_constrained_closing_at_end(end, state.input.len(), state.outer_constrained_delimiter) {
                return Err("invalid closing boundary for constrained highlight");
            }

            let bm = BlockParsingMetadata {
                substitutions: state.inline_ctx.substitutions,
                ..BlockParsingMetadata::default()
            };
            tracing::debug!(start, content_start = content_start.offset, end, offset = state.inline_ctx.offset, "Found constrained highlight text inline");
            let adjusted_content_start = PositionWithOffset {
                offset: content_start.offset + 1,
                position: content_start.position,
            };
            let saved_delimiter = state.outer_constrained_delimiter;
            state.outer_constrained_delimiter = Some(b'#');
            let result = process_inlines_or_err!(
                process_formatted_inlines(state, &bm, adjusted_content_start.offset, end - 1, state.inline_ctx.offset, content),
                "could not process constrained highlight text content"
            );
            state.outer_constrained_delimiter = saved_delimiter;
            let content = result?;
            Ok(formatted_span(state, attrs, Formatted::new(
                FormatKind::Highlight,
                FormattingForm::Constrained,
                content,
                state.create_block_location(start, end, state.inline_ctx.offset),
            )))
        }

        rule highlight_text_constrained_match() -> ()
        = boundary_pos:position!()
        inline_attributes()?
        open:position!() "#"
        constrained_formatting_content('#')
        close:position!() "#" check_quote_markers((open, 1), (close, 1))
        closing_pos:position!()
        constrained_boundary_follow('#')
        {?
            let valid_opening = check_quote_opening_boundary(state, boundary_pos, b'#');
            let valid_closing = check_constrained_closing_at_end(closing_pos, state.input.len(), state.outer_constrained_delimiter);

            if valid_opening && valid_closing { Ok(()) } else { Err("invalid word boundary") }
        }

        /// Parse superscript text (^text^)
        rule superscript_text() -> InlineNode<'input>
            = attrs:inline_attributes()? start:position!() "^" content_start:position!() content:$(empty_quote_content() &"^" / ([^('^' | ' ' | '\t' | '\n')]+ / &"^" literal_quote_marker(1))+) close:position!() "^" check_quote_markers((start, 1), (close, 1)) end:position!()
        {?
            let bm = BlockParsingMetadata {
                substitutions: state.inline_ctx.substitutions,
                ..BlockParsingMetadata::default()
            };
            tracing::debug!(start, content_start, end, offset = state.inline_ctx.offset, "Found superscript text inline");
            let content = process_inlines_or_err!(
                process_formatted_inlines(state, &bm, content_start, end - 1, state.inline_ctx.offset, content),
                "could not process superscript text content"
            )?;
            Ok(formatted_span(state, attrs, Formatted::new(
                FormatKind::Superscript,
                FormattingForm::Unconstrained,
                content,
                state.create_block_location(start, end, state.inline_ctx.offset),
            )))
        }

        /// Match superscript text without consuming - for use in negative lookaheads.
        rule superscript_text_match()
        = inline_attributes()? open:position!() "^" (empty_quote_content() &"^" / ([^('^' | ' ' | '\t' | '\n')]+ / &"^" literal_quote_marker(1))+) close:position!() "^" check_quote_markers((open, 1), (close, 1))

        /// Parse subscript text (~text~)
        rule subscript_text() -> InlineNode<'input>
            = attrs:inline_attributes()? start:position!() "~" content_start:position!() content:$(empty_quote_content() &"~" / ([^('~' | ' ' | '\t' | '\n')]+ / &"~" literal_quote_marker(1))+) close:position!() "~" check_quote_markers((start, 1), (close, 1)) end:position!()
        {?
            let bm = BlockParsingMetadata {
                substitutions: state.inline_ctx.substitutions,
                ..BlockParsingMetadata::default()
            };
            tracing::debug!(start, content_start, end, offset = state.inline_ctx.offset, "Found subscript text inline");
            let content = process_inlines_or_err!(
                process_formatted_inlines(state, &bm, content_start, end - 1, state.inline_ctx.offset, content),
                "could not process subscript text content"
            )?;
            Ok(formatted_span(state, attrs, Formatted::new(
                FormatKind::Subscript,
                FormattingForm::Unconstrained,
                content,
                state.create_block_location(start, end, state.inline_ctx.offset),
            )))
        }

        /// Match subscript text without consuming - for use in negative lookaheads.
        rule subscript_text_match()
        = inline_attributes()? open:position!() "~" (empty_quote_content() &"~" / ([^('~' | ' ' | '\t' | '\n')]+ / &"~" literal_quote_marker(1))+) close:position!() "~" check_quote_markers((open, 1), (close, 1))

        /// Parse curved quotation text (`"text"`)
        rule curved_quotation_text() -> InlineNode<'input>
            = attrs:inline_attributes()? start:position!() "\"`" content_start:position!() content:$paired_quote_content(<"`\"">) close:position!() "`\"" check_quote_markers((start, 2), (close, 2)) end:position!()
        {?
            let bm = BlockParsingMetadata {
                substitutions: state.inline_ctx.substitutions,
                ..BlockParsingMetadata::default()
            };
            tracing::debug!(start, content_start, end, offset = state.inline_ctx.offset, "Found curved quotation text inline");
            let content = process_inlines_or_err!(
                process_formatted_inlines(state, &bm, content_start, end - 2, state.inline_ctx.offset, content),
                "could not process curved quotation text content"
            )?;
            Ok(formatted_span(state, attrs, Formatted::new(
                FormatKind::DoubleQuoted,
                FormattingForm::Unconstrained,
                content,
                state.create_block_location(start, end, state.inline_ctx.offset),
            )))
        }

        /// Match curved quotation text without consuming - for use in negative lookaheads.
        rule curved_quotation_text_match()
        = inline_attributes()? open:position!() "\"`" paired_quote_content(<"`\"">) close:position!() "`\"" check_quote_markers((open, 2), (close, 2))

        /// Parse curved apostrophe text (`'text'`)
        rule curved_apostrophe_text() -> InlineNode<'input>
            = attrs:inline_attributes()? start:position!() "'`" content_start:position!() content:$paired_quote_content(<"`'">) close:position!() "`'" check_quote_markers((start, 2), (close, 2)) end:position!()
        {?
            let bm = BlockParsingMetadata {
                substitutions: state.inline_ctx.substitutions,
                ..BlockParsingMetadata::default()
            };
            tracing::debug!(start, content_start, end, offset = state.inline_ctx.offset, "Found curved apostrophe text inline");
            let content = process_inlines_or_err!(
                process_formatted_inlines(state, &bm, content_start, end - 2, state.inline_ctx.offset, content),
                "could not process curved apostrophe text content"
            )?;
            Ok(formatted_span(state, attrs, Formatted::new(
                FormatKind::SingleQuoted,
                FormattingForm::Unconstrained,
                content,
                state.create_block_location(start, end, state.inline_ctx.offset),
            )))
        }

        /// Match curved apostrophe text without consuming - for use in negative lookaheads.
        rule curved_apostrophe_text_match()
        = inline_attributes()? open:position!() "'`" paired_quote_content(<"`'">) close:position!() "`'" check_quote_markers((open, 2), (close, 2))

        /// Match standalone curved apostrophe without consuming - for use in negative lookaheads.
        rule standalone_curved_apostrophe_match()
        = start:position!() "`'" check_quote_markers((start, 2), (start, 2))

        /// Parse standalone curved apostrophe (`')
        rule standalone_curved_apostrophe() -> InlineNode<'input>
            = start:position!() "`'" check_quote_markers((start, 2), (start, 2))
        {?
            tracing::debug!(start = span_start, end = span_end, offset = state.inline_ctx.offset, "Found standalone curved apostrophe inline");
            Ok(InlineNode::StandaloneCurvedApostrophe(StandaloneCurvedApostrophe {
                location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
            }))
        }

        // Consume only one escape and only for complete syntax. Invalid or disabled
        // anchor macros must retain their backslash instead of using the generic escape.
        rule escaped_anchor_macro() -> InlineNode<'input>
        = "\\" content:$(anchor_macro_pattern()) {
            InlineNode::Plain(Plain {
                content: content.into(),
                location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
                escaped: false,
            })
        }

        rule anchor_macro() -> InlineNode<'input>
        = parts:anchor_macro_pattern() {?
            let (id, text, start) = parts;
            let mut anchor = Anchor::new(id, state.create_block_location(span_start, span_end, state.inline_ctx.offset));
            if !text.is_empty() {
                let source = crate::grammar::reference_text::capture_macro(state, text, start + state.inline_ctx.offset);
                anchor.xreflabel = Some(crate::grammar::reference_text::resolve(state, source).map_err(|_| "reference label")?);
                anchor.reftext_source = Some(source);
            }
            Ok(InlineNode::Anchor(Box::new(anchor)))
        }

        // Share recognition with lookaheads so plain text and xref labels stop at
        // exactly the syntax that creates an anchor. Labels are text, not attributes.
        rule anchor_macro_pattern() -> (&'input str, &'input str, usize)
        = start:position!() "anchor:" id:anchor_macro_id() macro_label_open(start)
          open_end:position!() check_anchor_macro_token(start, open_end - start)
          text_start:position!() text:$(anchor_text()) macro_label_close()
        { (id, text, text_start) }

        rule anchor_text()
        = &flat_label() parts:(check_label_tail(LabelKind::Anchor) part:anchor_label_part() { part })* {?
            finish_label(state, LabelKind::Anchor, span_start, span_end, &parts)
        }

        rule anchor_label_part() -> Option<Range<usize>>
        = anchor_label_macro() { Some(span_start..span_end) }
        / ("\\]" / !macro_label_close() !eol() !anchor_label_macro() [_])+ { None }

        rule anchor_label_macro()
        = start:position!() (
            &['i'] (inline_icon_match() / inline_image_match())
            / &['l'] link_macro_match()
            / &['m'] mailto_macro_match()
            / &['h' | 'f' | 'i'] url_macro_match(false)
        ) {?
            let child = &state.input[start..span_end];
            // A single escape keeps a bracket in the reference text.
            // A doubled escape belongs to the link. Icons consume their
            // brackets before the reference text is read.
            (!state.input[..start].ends_with('\\') && !child.contains('\n')
                && (child.starts_with("icon:") || child.match_indices("\\]")
                    .all(|(index, _)| child[..index].ends_with('\\'))))
                .then_some(()).ok_or("literal macro in anchor")
        }

        // Keep combining marks and other non-ASCII ID characters without category
        // tables. This is broader than Asciidoctor's word class; ASCII syntax,
        // whitespace, controls, and the first character remain constrained.
        rule anchor_macro_id() -> &'input str
        = id:$((anchor_id_start_char() / passthrough_placeholder() / target_reference())
          (['a'..='z' | 'A'..='Z' | '0'..='9' | '_' | '-' | ':' | '.']
          / non_ascii_id_char() / target_reference())*) {?
            if !id.contains("���") && !id.contains('{') {
                return Ok(id);
            }
            if !links::plain_target(state, id) {
                return Err("formatted anchor ID");
            }
            let restored = links::bracket_target(state, id);
            if bracket_anchor_id(&restored) != Some(restored.as_ref()) {
                return Err("invalid anchor ID");
            }
            Ok(state.intern_cow(restored))
        }

        rule anchor_id_start_char()
        = ['_' | ':'] / c:[_] {? c.is_alphabetic().then_some(()).ok_or("anchor ID start") }

        rule non_ascii_id_char()
        = c:['\u{80}'..='\u{10FFFF}'] {?
            (!c.is_whitespace() && !c.is_control())
                .then_some(()).ok_or("anchor ID character")
        }

        rule check_anchor_macro_token(start: usize, len: usize)
        = {? macro_token_allowed(state, start, len).then_some(()).ok_or("anchor syntax introduced after macros") }

        rule macro_label_close()
        = start:position!() "]" check_anchor_macro_token(start, 1)

        rule bracket_id() -> Cow<'input, str>
        = raw:$([^'\'' | ',' | ']' | '[' | ' ' | '\t' | '\n' | '\r']+) {?
            let id = links::bracket_target(state, raw);
            if links::plain_target(state, raw) && bracket_anchor_id(&id) == Some(id.as_ref()) {
                Ok(id)
            } else {
                Err("invalid bracket anchor ID")
            }
        }

        rule inline_anchor() -> InlineNode<'input>
        = anchor_macro()
        / anchor:bracket_anchor_pattern() {?
            let (id, reftext) = anchor;
            let substituted_id = state.intern_cow(id);
            let source = reftext.map(|(start, text)| crate::grammar::reference_text::capture_inline(state, text, start + state.inline_ctx.offset, true));
            let xreflabel = source.map(|id| crate::grammar::reference_text::resolve(state, id)).transpose().map_err(|_| "reference label")?;
            Ok(InlineNode::Anchor(Box::new(Anchor {
                id: substituted_id.into(),
                xreflabel,
                location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
                reftext_source: source,
                ..Anchor::default()
            })))
        }

        rule inline_anchor_match() -> ()
        = anchor_macro_pattern() {}
        / bracket_anchor_pattern() {}

        // Check through the comma or first bracket to catch empty references
        // on either edge of the ID. The reference text can still expand later.
        rule bracket_anchor_pattern() -> (Cow<'input, str>, Option<(usize, &'input str)>)
        = start:position!() double_open_square_bracket() id:bracket_id() id_end:position!()
          check_anchor_macro_token(start, id_end + 1 - start)
          reftext:(comma() pos:position!() text:anchor_reftext(start) { (pos, text) })?
          close:position!() double_close_square_bracket() check_anchor_macro_token(close, 2)
          { (id, reftext) }

        rule bibliography_anchor_start(start: usize)
        = {?
            start.checked_sub(1)
                .and_then(|offset| state.input.get(offset..start))
                .filter(|previous| *previous == "[")
                .map(|_| ())
                .ok_or("not a bibliography anchor")
        }

        rule anchor_reftext(start: usize) -> &'input str
        // Reserve the last three closing brackets for the bibliography delimiter.
        = bibliography_anchor_start(start)
          label:$((!("]]]" !"]") [^'\n' | '\r'])*) { label }
        / !bibliography_anchor_start(start) label:#{|input, pos| {
            match anchor_close(state, pos) {
                Some(end) if end > pos => peg::RuleResult::Matched(end, &input[pos..end]),
                _ => peg::RuleResult::Failed,
            }
        }} { label }

        rule invalid_bibliography_anchor() -> InlineNode<'input>
        = syntax:$("[[[" [^']' | '\n']* "]]]") {?
            let body = &syntax[3..syntax.len() - 3];
            let id = body.split_once(',').map_or(body, |(id, _)| id);
            if is_valid_bibliography_id(id) {
                Err("valid bibliography anchor")
            } else {
                Ok(InlineNode::Plain(Plain {
                    content: syntax.into(),
                    location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
                    escaped: false,
                }))
            }
        }

        // A valid anchor has already stopped the plain text run. Check for a
        // complete, unescaped invalid one here, where we know the opening
        // bracket is literal. Consume only that character so substitutions
        // inside a rejected label still run normally.
        rule literal_character()
        = &"[[" check_macros() start:position!() "[" &(
            "[" id_start:position!() raw:$([^',' | ']' | '[' | '\n' | '\r']+) id_end:position!()
            (comma() anchor_reftext(start))? double_close_square_bracket() {
                if !state.input[..start].ends_with(['\\', '[']) {
                    let location = state.create_block_location(id_start, id_end, state.inline_ctx.offset);
                    let id = links::bracket_target(state, raw);
                    if raw.chars().any(char::is_whitespace) {
                        // Share the block parser's diagnostic when both see the same line.
                        state.add_generic_warning_at(
                            format!("anchor id '{id}' contains whitespace which is not allowed, treating as literal text"),
                            location,
                        );
                    } else if bracket_anchor_id(&id) != Some(id.as_ref()) {
                        state.add_warning(Warning::new(
                            WarningKind::InvalidInlineAnchor { id: id.into_owned() },
                            Some(state.create_error_source_location(location)),
                        ));
                    }
                }
            }
        )
        / [_]

        rule autolink_ahead()
        = #{|_input, start| {
            if autolink_start(state, start) { peg::RuleResult::Matched(start, ()) } else { peg::RuleResult::Failed }
        }}

        rule ordinary_text_start()
        = #{|_input, start| {
            if plain_text_start(state, start) { peg::RuleResult::Matched(start, ()) } else { peg::RuleResult::Failed }
        }}

        rule ordinary_text()
        = #{|_input, start| {
            let end = plain_text_end(state, start);
            if end > start { peg::RuleResult::Matched(end, ()) } else { peg::RuleResult::Failed }
        }}

        rule plain_text() -> InlineNode<'input>
        = start_pos:position!()
        content:$((
            // Escape sequences for superscript/subscript markers - only when NOT followed by
            // a complete pattern (those are handled by escaped_superscript_subscript rule)
            "\\" "^" !([^'^' | ' ' | '\t' | '\n']+ "^")
            / "\\" "~" !([^'~' | ' ' | '\t' | '\n']+ "~")
            // Fast path: characters that can never start any inline construct.
            / ['\t' | ',' | ';' | '.' | '?' | '!' | ':' | '/' | '>' | ')' | ']' | '}' | '|' | '@' | '&' | '=' | '{' | '-' | '\u{00A0}'..='\u{FFFC}' | '\u{FFFE}'..='\u{10FFFF}']+
            // Ordinary runs stop before potential syntax and leave recognition to PEG.
            / ordinary_text()
            // Slow path: potential construct trigger character. Use character-class guards to
            // skip groups of rules whose starting character doesn't match.
            / (
                !(
                    // Attribute expansion can create an internal empty line. Let
                    // plain text absorb it when post replacements cannot handle it.
                    check_post_replacements() paragraph_break()
                    / profiled_attribute_match()
                    / &['\\'] escaped_passthrough_attributes_match()
                    / &['['] attributed_passthrough_match()
                    / check_hardbreaks() line_break_eol()
                    / ![_]
                    / &['\\'] (check_macros() "\\" anchor_macro_pattern() / index_label_bracket_match() / escaped_label_character_match() / escaped_syntax_match())
                    / &[' '] check_post_replacements() (hard_wrap_match() / inline_line_break_match())
                    // Macro guard: [ ( < for delimiters, then first letters of each macro:
                    // a=anchor/asciimath, b=btn, f=footnote/ftp, h=http(s), i=image/icon/indexterm/irc,
                    // k=kbd, l=link/latexmath, m=menu/mailto, p=pass, s=stem, x=xref
                    / (&['"' | '[' | '(' | '<' | 'a' | 'b' | 'f' | 'h' | 'i' | 'k' | 'l' | 'm' | 'p' | 's' | 'x'] check_macros() (&['[' | 'a'] inline_anchor_match() / &['(' | 'i'] (check_index_terms() index_term_match()) / &['<'] cross_reference_shorthand_match() / &['x'] cross_reference_macro_match() / &['f'] footnote_match() / &['i'] inline_image_match() / &['i'] inline_icon_match() / &['s' | 'a' | 'l'] inline_stem_match() / &['k'] inline_keyboard_match() / &['b'] inline_button_match() / &['m'] inline_menu_match() / &['"'] inline_implicit_menu_match() / &['m'] mailto_macro_match() / &['h' | 'f' | 'i'] complete_url_macro_match() / &['p'] inline_pass_match() / &['l'] link_macro_match()))
                    / (&['l'] check_macros() literal_link_target_match())
                    / (autolink_ahead() check_macros() check_autolinks() inline_autolink_match(false))
                    / (&['*' | '_' | '`' | '#' | '^' | '~' | '"' | '\'' | '['] check_quotes() (bold_text_unconstrained_match() / bold_text_constrained_match() / italic_text_unconstrained_match() / italic_text_constrained_match() / monospace_text_unconstrained_match() / monospace_text_constrained_match() / highlight_text_unconstrained_match() / highlight_text_constrained_match() / superscript_text_match() / subscript_text_match() / curved_quotation_text_match() / curved_apostrophe_text_match() / standalone_curved_apostrophe_match()))
                ) literal_character()
            )
        )+)
        end:position!()
        {
            tracing::trace!(input_len = content.len(), "Found plain text inline");
            // Note: Backslash escape stripping (e.g., \^ -> ^) is handled by the converter,
            // not here, so that verbatim contexts (like monospace) preserve backslashes.
            InlineNode::Plain(Plain {
                content: content.into(),
                location: state.create_block_location(start_pos, end, state.inline_ctx.offset),
                escaped: false,
            })
        }

        // Check the two brackets independently. The label itself may be
        // supplied by an attribute after the quote stage.
        rule inline_attributes() -> InlineAttributes<'input>
        = before_quote_attributes() attrs:bracket_attributes() { attrs }

        /// Parse optional attribute list for inline elements
        /// Returns (roles, id) extracted from attributes like [.role1.role2] or [#id.role]
        /// This is a simplified version of block attributes, used for inline formatting
        /// A bare first positional value is a role; only a leading . or # starts shorthand.
        /// In inline context, % is a literal character, not an option separator.
        pub(in crate::grammar::inlines) rule bracket_attributes() -> InlineAttributes<'input>
        = "[" role:bare_inline_role() "]"
        { (vec![role], None) }
        / "[" &to_label_close(Substitution::Quotes) whitespace()* shorthands:inline_shorthand()+ to_label_close(Substitution::Quotes) "]"
        {
            let mut roles: Vec<&'input str> = Vec::new();
            let mut id = None;

            for s in shorthands {
                match s {
                    Shorthand::Role(r) => roles.push(state.intern_cow(r)),
                    Shorthand::Id(i) => {
                        // If multiple IDs are specified, last one wins
                        id = Some(i);
                    }
                }
            }

            (roles, id)
        }

        /// Parse inline .role and #id shorthand, preserving % as literal text.
        rule inline_shorthand() -> Shorthand<'input>
        = "#" start:position!() id:inline_id() end:position!() {
            Shorthand::Id(crate::ElementId::new(id, state.create_block_location(start, end, state.inline_ctx.offset)))
        }
        / "." role:inline_role() { Shorthand::Role(role.into()) }

        // Bare roles are positional text, not CSS identifiers. Preserve Unicode,
        // spaces and punctuation instead of silently discarding an unmatched tail.
        rule bare_inline_role() -> &'input str
        = start:position!() to_label_close(Substitution::Quotes) end:position!() {?
            #[cfg(test)]
            ROLE_SCANS.with(|n| n.set(n.get() + 1));
            let role = first_role_field(state, start, end);
            (!role.is_empty() && !role.starts_with(['.', '#']))
                .then_some(role).ok_or("bare inline role")
        }

        /// Role pattern for inline contexts - allows % as literal character
        rule inline_role() -> &'input str = $(([^(',' | ']' | '#' | '.')]+ / late_bracket(Substitution::Quotes))+)

        /// ID pattern for inline contexts - allows % as literal character
        rule inline_id() -> &'input str
        = $((anchor_id_start_char() / passthrough_placeholder() / target_reference() / profiled_id_char()) inline_id_subsequent_char()*)
        rule inline_id_subsequent_char()
        = ['A'..='Z' | 'a'..='z' | '0'..='9' | '_' | '-' | ':' | '%'] / non_ascii_id_char() / target_reference() / profiled_id_char()

        // A dot can introduce a role. Other punctuation from a formatted
        // value belongs to the ID, even when a literal would end the ID.
        rule profiled_id_char()
        = pos:position!() [^'.' | ']' | ',' | '\r' | '\n'] {?
            (byte_came_from_attribute(state, pos) && resolved_formatting(state, pos, 1))
                .then_some(()).ok_or("formatted ID character")
        }

        rule double_open_square_bracket() = "[["
        rule double_close_square_bracket() = "]]"
        rule comma() = ","
        rule id() -> &'input str
            = id:$((['A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_'])+) { id }

        /// URL rule matches both web URLs (proto://) and mailto: URLs
        rule url() -> Cow<'input, str> =
        proto:$("https" / "http" / "ftp" / "irc") "://" path:url_path() { links::url_target(&state.input[span_start..span_end], proto, &path) }
        / address:$("mailto:" email_address()) { Cow::Borrowed(address) }

        rule media_url() -> Cow<'input, str> =
        data:#{image_data_uri} { Cow::Borrowed(data) }
        / proto:$("https" / "http" / "ftp" / "irc") "://" path:media_url_path() { links::url_target(&state.input[span_start..span_end], proto, &path) }
        / address:$("mailto:" email_address()) { Cow::Borrowed(address) }

        /// Email address pattern (RFC 822 simplified)
        ///
        /// Local part: alphanumeric plus . _ % + -
        /// Domain: alphanumeric plus . - (must contain TLD, must end with alphanumeric)
        ///
        /// - Domain must contain at least one dot (e.g., `foo@bar` is not valid,
        ///   `foo@bar.com` is)
        ///
        /// - Domain must end with alphanumeric (prevents capturing trailing punctuation
        ///   like `user@example.com.` - the dot stays outside the email for sentence
        ///   endings)

        /// Fast Rust-native guard: check if '@' appears within the next 64 bytes
        /// (RFC 5321 max local-part length). Prevents the expensive `email_address()`
        /// greedy scan at positions where no email can possibly start.
        rule email_at_sign_ahead() -> ()
        = pos:position!() {?
            if has_at_sign_ahead(state, pos) {
                Ok(())
            } else {
                Err("no @ sign ahead")
            }
        }

        rule email_address() -> Cow<'input, str> = checked_email_address(false)

        rule checked_email_address(automatic: bool) -> Cow<'input, str>
        = address:$(mailbox(automatic)) {?
            // In R&{department}@example.org the ampersand is literal.
            // Check for a reference anywhere in the complete address.
            if address.contains('&') && !address.starts_with('"')
                && !links::expanded_target(state, span_start, span_end)
            {
                return Err("ampersand outside an expanded address");
            }
            Ok(Cow::Borrowed(address))
        }

        rule quoted_local_part() = "\"" [^'"']+ "\""

        rule local_part_word()
        = ['a'..='z' | 'A'..='Z' | '0'..='9' | '.' | '_' | '%' | '+' | '-']+

        // A second @ can turn the whole domain into a new local part.
        // Look for its last valid suffix before committing the first one.
        rule overlapping_domain(automatic: bool)
        = &("_" / ['.' | '-'] ['_' | '.']) ({? automatic.then_some(()).ok_or("explicit address") })
          start:position!() email_at_sign_ahead()
          !(quotes_before_macros() italic_text_unconstrained_match())
          ext:$(['a'..='z' | 'A'..='Z' | '0'..='9' | '_' | '.' | '-']+)
          &(local_part_word()? "@") {?
            let plan = state.inline_ctx.substitutions;
            (macro_token_allowed(state, start, ext.len())
                && !links::replaced_ellipsis(state, start, ext)
                && (plan.precedes(Substitution::Attributes, Substitution::Macros)
                    || state.empty_attribute_offsets.binary_search(&start).is_err()))
                .then_some(()).ok_or("separate addresses")
          }

        rule mailbox(automatic: bool)
        = (
            quoted_local_part()
            / local_part_word() ("&"+ local_part_word()?)*
        )
        "@"
        domain:$(
            ['a'..='z' | 'A'..='Z' | '0'..='9']+
            (['.' | '-'] ['a'..='z' | 'A'..='Z' | '0'..='9']+)*
            overlapping_domain(automatic)?
        )
        {?
            // Require TLD - domain must contain at least one dot. This prevents `foo@bar`
            // from becoming a mailto link.
            if !domain.contains('.') {
                return Err("email domain must have TLD (contain a dot)");
            }

            Ok(())
        }

        /// URL target content following `://`.
        /// Supports query parameters, fragments, and percent escapes while excluding
        /// brackets that delimit the macro attributes.
        rule url_path() -> Cow<'input, str> = path:$(url_path_char()+)
        {?
            if links::link_target_len(state, path, TargetKind::Labeled) < path.len() {
                return Err("space in a URL");
            }
            links::url_path(state, path, "could not preprocess url path")
        }

        /// URL target content for an inline media macro.
        /// Spaces must be internal to the target.
        rule media_url_path() -> Cow<'input, str> = path:$(url_path_char() (url_path_char() / internal_url_path_spaces())*)
        {?
            links::url_path(state, path, "could not preprocess media URL path")
        }

        rule spaced_url_tail(head: &str, open: usize)
        = &" " pos:position!() ({? links::possible_url_prefix(state, head, &state.input[pos..open]).then_some(()).ok_or("missing URL scheme") })
          (internal_url_path_spaces() url_path_char()+)+

        rule late_scalar_attributes()
        = {? state.inline_ctx.rules.contains(InlineRules::LATE_SCALAR_ATTRIBUTES)
            .then_some(()).ok_or("no later attribute stage") }

        rule declared_target_start()
        = {? state.attribute_replay.is_some().then_some(()).ok_or("outside an attribute") }

        rule expanded_url_start()
        = declared_target_start() / &profiled_attribute_match()

        rule target_reference()
        = &"{" late_scalar_attributes() #{|input, start| {
            if let Some(len) = target_reference_len(&input[start..]) {
                peg::RuleResult::Matched(start + len, ())
            } else {
                peg::RuleResult::Failed
            }
        }}

        rule url_path_char() = passthrough_placeholder() / url_macro_char() / target_reference()
        rule internal_url_path_spaces() = [' ']+ &url_path_char() {
            #[cfg(test)]
            PATH_SPACES.with(|n| n.set(n.get() + 1));
        }

        /// URL for bare autolinks — avoids capturing trailing sentence punctuation
        /// (., ;, !, etc.) by only consuming punctuation when more URL chars follow.
        rule bare_url(escaped: bool) -> Cow<'input, str> =
        check_url_opening(true, escaped) start:position!() proto:$("https" / "http" / "ftp" / "irc") "://"
        path:bare_url_path(proto) !profiled_url_anchor(start, true)
        {?
            // An unclosed angle URL cannot become a bare link on retry.
            if !escaped && state.input[..span_start].ends_with('<')
                && state.inactive_link_delimiters.binary_search(&(span_start - 1)).is_err()
                && !state.input[span_end..].starts_with('>')
            {
                return Err("unclosed URL in angle brackets");
            }
            Ok(links::url_target(&state.input[span_start..span_end], proto, &path))
        }

        /// URL path for bare autolinks. Like url_path() but trailing punctuation
        /// (. , ; ! ? : ' *) stays only before more of the path, and `)` only when it
        /// closes an earlier `(`, so `(see http://example.com)` leaves its `)` outside.
        rule bare_url_path(scheme: &str) -> Cow<'input, str> = begin:position!() path:$(
            profiled_attribute_match() &url_trailing_quote() check_file_target(begin, TargetKind::Plain)
            // An empty IRC authority can be followed by a query.
            // Leave punctuation at the end of a sentence outside the link.
            / (bare_url_safe_char() / "?" &bare_url_safe_char() {?
                (scheme == "irc").then_some(()).ok_or("IRC query")
            })
            #{|input, start| {
                let end = bare_url_path_end(input, start, state.inline_ctx.rules.contains(InlineRules::LATE_SCALAR_ATTRIBUTES));
                let length = links::link_target_len(state, &input[begin..end], TargetKind::Plain);
                if length == 0 {
                    peg::RuleResult::Failed
                } else {
                    peg::RuleResult::Matched(begin + length, ())
                }
            }}
            before_attributed_italic(begin)?
        )
        {?
            links::url_path(state, path, "could not preprocess bare url path")
        }

        // Once the brackets belong to a span, preceding emphasis is
        // outside the automatic URL as well.
        rule before_attributed_italic(begin: usize)
        = end:position!() &"[" open:({?
              state.input[begin..end].strip_suffix("__")
                  .and_then(|path| path.split_once("__"))
                  .filter(|(path, _)| !path.is_empty() && !path.ends_with('\\'))
                  .map(|(path, _)| begin + path.len()).ok_or("no preceding emphasis")
          })
          earlier_quotes(begin, end) &quote_attributes(begin)
          #{|_, _| peg::RuleResult::Matched(open, ())}
          &italic_text_unconstrained_match()

        // The protected path of an expanded URL can end immediately
        // before a complete span produced by the earlier quotes pass.
        rule url_trailing_quote()
        = &url_quote_marker() ({?
            state.inline_ctx.substitutions.precedes(Substitution::Quotes, Substitution::Macros)
                .then_some(()).ok_or("quotes must precede automatic URLs")
          })
          url_quote_span()

        rule url_quote_marker() = "__" / "##" / "**" / "~"

        rule url_quote_span()
        = italic_text_unconstrained_match() / highlight_text_unconstrained_match()
          / bold_text_unconstrained_match() / subscript_text_match()

        /// The first character of a bare URL path. `bare_url_path_end` scans the rest.
        rule bare_url_safe_char() = passthrough_placeholder() / ['A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_' | '~'
            | '/' | '#' | '@' | '$' | '&'
            | '+' | '=' | '%' | '\\'] / target_reference()

        // Xref targets are IDs or source paths, not media URLs. Keep their
        // punctuation intact until source syntax selects a local or external link.
        rule xref_target() -> &'input str
            = start:position!() target:$((passthrough_placeholder() / path_char() / [':' | '#']) (!['[' | ' ' | '\t' | '\r' | '\n'] [_])*)
            &"[" !earlier_span_attributes(start) !bracket_anchor_pattern() !earlier_label_macro(start, TargetKind::Xref)
        {? (links::link_target_len(state, target, TargetKind::Xref) == target.len())
            .then_some(target).ok_or("formatted xref target") }

        // A URI or image can take the brackets before named links run.
        // An xref runs even later, after named links and anchors.
        rule earlier_label_macro(start: usize, kind: TargetKind) -> usize
        = #{|_, end| match label_macro_position(state, start, end, kind) {
              Some(pos) => peg::RuleResult::Matched(pos, ()),
              None => peg::RuleResult::Failed,
          }}
          pos:position!() earlier_bracket_macro(kind) { pos }

        rule earlier_bracket_macro(kind: TargetKind)
        = (check_index_terms() index_term_match()
            / "link:" url_macro_syntax(false)
            / pos:position!() url_macro_syntax(false) {?
                links::url_after_formatted_reference(state, pos)
                    .then_some(()).ok_or("no formatted URL boundary")
            }
            / !later_label_macro(kind) bracket_label_macro_match())

        rule later_label_macro(kind: TargetKind)
        = "footnote:"
        / ("link:" / "mailto:" / "anchor:") {?
            (kind == TargetKind::Labeled).then_some(()).ok_or("before xrefs")
        }

        /// Fragment identifier for a `link:` macro.
        rule path_fragment() -> Cow<'input, str>
            = fragment:$("#" (['a'..='z' | 'A'..='Z' | '0'..='9' | '_' | '-']
                / "\\"? target_reference() / passthrough_placeholder())+)
        {
            state.expand_inline_scalar(fragment)
        }

        /// Filesystem path accepted by inline macros.
        ///
        /// ASCII input uses a conservative filename set. Non-ASCII Unicode characters
        /// are accepted unchanged, and `{`/`}` permit `AsciiDoc` attribute substitution.
        rule path() -> Cow<'input, str> = start:position!() path:$(path_char()+)
        {?
            links::macro_path(state, path, start, "could not preprocess path")
        }

        /// Filesystem path for an inline media target.
        /// Existing percent escapes and internal spaces are preserved.
        rule media_path() -> Cow<'input, str> = start:position!() path:$((['A'..='Z' | 'a'..='z'] ":" &['/' | '\\'])? media_path_char() (media_path_char() / internal_media_path_spaces())*)
        {?
            links::macro_path(state, path, start, "could not preprocess media path")
        }

        rule path_char() = ['A'..='Z' | 'a'..='z' | '0'..='9' | '{' | '}' | '_' | '-' | '.' | '/' | '\\' | '\u{80}'..='\u{10FFFF}' ]
        rule media_path_char() = path_char() / ['%' | '\'' | '"']
        rule internal_media_path_spaces() = [' ']+ &media_path_char() {
            #[cfg(test)]
            PATH_SPACES.with(|n| n.set(n.get() + 1));
        }

        rule source() -> Source<'input>
            = source:
        (
            p:passthrough_placeholder() &("[" / "#") {
                Source::name(p)
            }
            / u:url() {?
                let interned = state.intern_cow(u);
                Source::from_str_borrowed(interned).map_err(|_| "failed to parse URL")
            }
            / p:path() &("[" / "#") {?
                let interned = state.intern_cow(p);
                Source::from_str_borrowed(interned).map_err(|_| "failed to parse path")
            }
            / expanded_url_start() raw:$(url_path_char()+) &"[" {? links::expanded_url(state, raw) }
        )
        {? links::checked_source(state, &state.input[span_start..span_end], source) }

        // Reject a label owned by quotes or a formatted target before
        // allocating an expanded URL for each image prefix on the line.
        rule media_source() -> Source<'input>
        = !empty_media_target() start:position!() open:check_spaced_target(start, false)
          &(#{|_, _| peg::RuleResult::Matched(open, ())}
            !attributed_passthrough_match() !(quotes_before_macros() quote_attributes(start)))
          ({? links::valid_media_target(state, start, open).then_some(()).ok_or("invalid media target") })
          source:
        (
            p:passthrough_placeholder() &"[" {
                Source::name(p)
            }
            / u:media_url() {?
                let interned = state.intern_cow(u);
                Source::from_str_borrowed(interned).map_err(|_| "failed to parse media URL")
            }
            / p:media_path() &"[" {?
                let interned = state.intern_cow(p);
                Source::from_str_borrowed(interned).map_err(|_| "failed to parse media path")
            }
            / expanded_url_start() raw:$(head:$(url_path_char()+) spaced_url_tail(head, open)?) &"[" {?
                links::expanded_url(state, raw)
            }
        )
        {? links::checked_source(state, &state.input[span_start..span_end], source) }

        rule passthrough_placeholder() -> &'input str
            = placeholder:$(
                "\u{FFFD}\u{FFFD}\u{FFFD}"
                digits()
                "\u{FFFD}\u{FFFD}\u{FFFD}"
            ) {
                placeholder
            }

        rule digits() = ['0'..='9']+

        // Verse stanzas share one inline body; an empty line is not a block boundary.
        rule paragraph_break()
        = eol()*<2,> {?
            if state.inline_ctx.rules.contains(InlineRules::PRESERVE_BLANK_LINES) {
                Err("verse preserves empty lines")
            } else {
                Ok(())
            }
        }

        rule whitespace() = quiet!{ " " / "\t" }
        rule eol() = quiet!{ "\n" }

        rule position() -> PositionWithOffset = offset:position!() {
            PositionWithOffset {
                offset,
                position: state.line_map.offset_to_position(offset, state.input)
            }
        }
    }
}
