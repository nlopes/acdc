use crate::{
    Anchor, Autolink, Button, Footnote, FormatKind, Formatted, FormattingForm, Icon, InlineNode,
    InlinePassthrough, KeyboardShortcut, LineBreak, Link, Mailto, MenuPath, PassthroughKind, Plain,
    Raw, Source, StandaloneCurvedApostrophe, Stem, StemNotation, UrlMacro,
    grammar::{
        ParserState,
        attributes::AttributeQuote,
        brackets::escaped_bracket_end,
        helpers::{
            BlockParsingMetadata, PositionWithOffset, is_valid_bibliography_id, restore_url_path,
        },
        inline_boundaries::{check_constrained_closing_at_end, check_constrained_opening_boundary},
        inline_preprocessing,
        inline_preprocessor::InlinePreprocessorParserState,
        inline_processing::process_inlines,
        inlines::{
            attributes::{Shorthand, parse_content, process_media_content},
            index_terms::{
                IndexTermForm, IndexTermSegment, expand_escaped_index_terms, parse_index_term,
                trimmed_index_term_segment,
            },
            links::{LinkContent, ProcessedLinkContent, process_link_content, xref_macro_text},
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
        state::{InlineRules, InlineUrlBoundary, ParserScope},
    },
    model::substitution::HEADER,
};
use std::ops::Range;

peg::parser! {
    pub(crate) grammar inline_parser(state: &mut ParserState<'input>) for str {
        use std::borrow::Cow;
        use crate::model::{apply_attribute_substitutions, Substitution, substitution::parse_substitution};

        // Each action gets the byte range of its preceding sequence.
        inject span_start(_input, l, _r) -> usize { l }
        inject span_end(_input, _l, r) -> usize { r }

        // Group consecutive ordinary nodes so profiles need no vector per node.
        // Expansions still run at their source position, before later macros.
        pub(in crate::grammar) rule inlines() -> Vec<InlineNode<'input>>
        = check_attribute_profiles() chunks:(profiled_attribute() / nodes:normal_inline()+ { nodes })+ {? expand_escaped_index_terms(chunks.into_iter().flatten().collect(), state) }
        / nodes:normal_inline()+ {? expand_escaped_index_terms(nodes, state) }

        rule normal_inline() -> InlineNode<'input>
        = node:(ordinary_text_start() text:plain_text() { text } / non_plain_text() / plain_text()) {
            record_url_boundary(state, &node, span_end, &Substitution::Quotes);
            node
        }

        pub(in crate::grammar) rule inlines_no_autolinks() -> Vec<InlineNode<'input>>
        = inlines()

        pub(in crate::grammar) rule verbatim_inlines() -> Vec<InlineNode<'input>>
        = check_attribute_profiles() chunks:(profiled_attribute() / nodes:verbatim_inline()+ { nodes })+ {? expand_escaped_index_terms(chunks.into_iter().flatten().collect(), state) }
        / nodes:verbatim_inline()+ {? expand_escaped_index_terms(nodes, state) }

        rule verbatim_inline() -> InlineNode<'input>
        = node:(escaped_passthrough_attributes() / attributed_passthrough() / verbatim_index_term() / verbatim_footnote() / verbatim_anchor() / verbatim_link() / quotes_non_plain_text() / verbatim_plain_text()) {
            record_url_boundary(state, &node, span_end, &Substitution::Quotes);
            node
        }

        pub(in crate::grammar) rule extension_inlines(verbatim: bool) -> Vec<InlineNode<'input>>
        = check_attribute_profiles() chunks:(profiled_attribute() / nodes:registered_inline(verbatim)+ { nodes })+ {? expand_escaped_index_terms(chunks.into_iter().flatten().collect(), state) }
        / nodes:registered_inline(verbatim)+ {? expand_escaped_index_terms(nodes, state) }

        rule registered_inline(verbatim: bool) -> InlineNode<'input>
        = node:extension_inline() {
            record_url_boundary(state, &node, span_end, &Substitution::Quotes);
            node
        }
        / start:position!() node:(({? verbatim.then_some(()).ok_or("prose") }) n:verbatim_inline() { n } / normal_inline()) clipped:clip_extension(start, node) {
            record_url_boundary(state, &clipped, span_end, &Substitution::Quotes);
            clipped
        }

        rule extension_inline() -> InlineNode<'input>
        = #{|_, pos| crate::grammar::inlines::extensions::recognize(state, pos)}

        rule clip_extension(start: usize, node: InlineNode<'input>) -> InlineNode<'input>
        = #{|_, end| crate::grammar::inlines::extensions::clip(state, start, end, node)}

        rule check_passthrough_attributes()
        = {? (state.options.compatibility_mode == crate::CompatibilityMode::Asciidoctor && !state.attribute_passthroughs.is_empty()).then_some(()).ok_or("literal passthrough prefix") }
        rule attributed_passthrough_index(start: usize) -> usize
        = check_passthrough_attributes() "\u{FFFD}\u{FFFD}\u{FFFD}" index:$(['0'..='9']+) "\u{FFFD}\u{FFFD}\u{FFFD}"
          {? index.parse::<usize>().ok().filter(|index| state.attribute_passthroughs.get(*index).is_some_and(|pass| matches!(pass.kind, PassthroughKind::Single | PassthroughKind::Double | PassthroughKind::Triple) && (pass.kind != PassthroughKind::Single || check_constrained_opening_boundary(start, state.input.as_bytes(), state.outer_constrained_delimiter, b'+')))).ok_or("plus passthrough") }

        rule check_passthrough_prefix(start: usize)
        = {? (start == 0 || state.input.as_bytes().get(start - 1) != Some(&b'\\')).then_some(()).ok_or("escaped passthrough prefix") }

        rule escaped_passthrough_attributes_match()
        = check_macros() check_passthrough_attributes() "\\" inline_attributes() &attributed_passthrough_index(0)

        rule escaped_passthrough_attributes() -> InlineNode<'input>
        = check_macros() check_passthrough_attributes() "\\" content:$(inline_attributes()) &attributed_passthrough_index(0) {
            InlineNode::Plain(Plain { content: content.into(), escaped: true, location: state.create_block_location(span_start, span_end, state.inline_ctx.offset) })
        }

        rule attributed_passthrough_match()
        = check_macros() check_passthrough_attributes() start:position!() inline_attributes() check_passthrough_prefix(start) attributed_passthrough_index(start)

        rule attributed_passthrough() -> InlineNode<'input>
        = check_macros() check_passthrough_attributes() start:position!() attrs:inline_attributes() check_passthrough_prefix(start) index:attributed_passthrough_index(start) {?
            let pass = state.attribute_passthroughs.get(index).ok_or("plus passthrough")?;
            let (roles, id) = attrs;
            let roles = if roles.is_empty() {
                crate::TokenAssignment::default()
            } else {
                roles.into_iter().flat_map(crate::model::split_tokens).collect()
            };
            Ok(InlineNode::Raw(Raw {
                metadata: Some(Box::new(crate::InlineMetadata { roles, id })),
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
        = index:profiled_attribute_match() {
            let nodes = crate::grammar::passthrough_processing::process_attribute_placeholder(index, span_start, span_end, state);
            // Empty profiles keep the preceding boundary; nonempty profiles
            // use their final nonempty node rather than the opaque placeholder.
            if let Some(node) = nodes.iter().rfind(|node|
                !matches!(node, InlineNode::Plain(text) if text.content.is_empty())
                    && !matches!(node, InlineNode::Raw(text) if text.content.is_empty())) {
                record_url_boundary(state, node, span_end, &Substitution::Attributes);
            } else {
                state.last_url_boundary = match state.last_url_boundary {
                    Some(InlineUrlBoundary::Formatted(end)) if end == span_start =>
                        Some(InlineUrlBoundary::Formatted(span_end)),
                    Some(InlineUrlBoundary::Protected(end)) if end == span_start =>
                        Some(InlineUrlBoundary::Protected(span_end)),
                    Some(InlineUrlBoundary::Text(end, previous)) if end == span_start =>
                        Some(InlineUrlBoundary::Text(span_end, previous)),
                    _ => Some(InlineUrlBoundary::Text(span_end, state.input[..span_start].chars().next_back())),
                };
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
            / &['h' | 'f'] node:url_macro() { node }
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
            [_]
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
            / &['h' | 'f'] check_macros() url_macro:url_macro() { url_macro }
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
                state, &Substitution::Macros, span_start, content.len(),
            ));
            InlineNode::Raw(Raw {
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
                && structural_token_allowed(state, &Substitution::Macros, span_start, content.len())
            {
                usize::from(rules.contains(InlineRules::NAMED_INDEX_LABEL))
                    + usize::from(rules.contains(InlineRules::BRACKET_LABEL))
            } else {
                0
            };
            InlineNode::Raw(Raw {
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
        = check_catalog_escape() escapes:$("\\"+) check_macros() content:$(url_macro_match(true) / check_autolinks() bare_url(true)) {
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

        // Typography escapes stay intact for the converter's replacement stage.
        rule escaped_content() -> &'input str
        = escapable_macro_pattern()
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
            !("link:" url_macro_syntax())
            (cross_reference_shorthand_match() / cross_reference_macro_match()
            / footnote_match() / link_macro_match() / mailto_macro_match()
            // These empty forms still recognize an escape in Asciidoctor.
            / "footnote:[]" / "link:[" ("\\]" / !"]" [_])* "]"
            / inline_image_match() / inline_icon_match() / inline_stem_match()
            / inline_keyboard_match() / inline_button_match() / inline_menu_match() / inline_implicit_menu_match()
            / inline_pass_match() / inline_anchor_match())
        ) { content }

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
            "\\"+ check_macros() (url_macro_match(true) / check_autolinks() bare_url(true))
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
                .iter().any(|stage| plan.precedes(&Substitution::Macros, stage)).then_some(plan);
            let mut footnote = Footnote {
                definition_source: (id.is_some() && !content_str.is_empty()).then(|| {
                    registration_source(state, IndexTermSegment { text: content_str, start: content_start }).0
                }),
                registration_substitutions,
                id: id.map(Into::into),
                content: Some(content.into()),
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

            Ok(InlineNode::Footnote(footnote))
        }

        rule footnote_match() -> (usize, Option<&'input str>, usize, &'input str, usize)
        = "footnote:"
        id:id()? "[" content_start:position!() content:escaped_balanced_bracket_content() "]"
        {?
            (id.is_some() || !content.is_empty())
                .then_some((span_start, id, content_start, content, span_end))
                .ok_or("footnote body or reference id")
        }

        // Nested brackets and bracket escapes stay in the captured body.
        // The owning macro consumes its own delimiter escapes.
        rule escaped_balanced_bracket_content() -> &'input str
        = #{|input, start| match escaped_bracket_end(input, start) {
            Some(end) => peg::RuleResult::Matched(end, &input[start..end]),
            None => peg::RuleResult::Failed,
        }}

        // Link attributes balance nested brackets before their own escape decoding.
        rule balanced_bracket_content()
        = ("[" balanced_bracket_content() "]" / [^'[' | ']']+)*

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

        // Nested macro delimiters belong to their child nodes, not the outer
        // attribute list. Keep their spans relative to this bracket content.
        rule link_macro_content() -> LinkContent<'input>
        = start:position!() parts:link_macro_content_part()* end:position!() {
            LinkContent {
                raw: &state.input[start..end],
                protected: parts.into_iter().flatten().map(|range| range.start - start..range.end - start).collect(),
            }
        }

        rule link_macro_content_part() -> Option<Range<usize>>
        = "\\]" { None }
        / "[" balanced_bracket_content() "]" { Some(span_start..span_end) }
        // '(' starts shorthand; 'i' starts indexterm:/indexterm2:. Both forms
        // own their brackets, which must not terminate the enclosing link.
        / &['(' | 'i'] check_index_terms() index_term_match() { Some(span_start..span_end) }
        / &['<'] cross_reference_shorthand_match() { Some(span_start..span_end) }
        / (!("\\]" / (&['i'] check_index_terms() index_term_match())) [^'[' | ']' | '(' | '<'])+ { None }
        / ['[' | '(' | '<'] { None }

        rule inline_pass() -> InlineNode<'input>
        = check_pass_token() "pass:"
        substitutions:($([^('[' | ']' | ',')]+) ** comma())
        "["
        content:$(("\\]" / [^']'])*)
        "]"
        {
            tracing::debug!("Found pass inline");
            let location = state.create_block_location(span_start, span_end, state.inline_ctx.offset);
            InlineNode::Passthrough(InlinePassthrough {
                attribute_fragments: Box::default(),
                text: Some(content.into()),
                substitutions: substitutions.into_iter().filter_map(|s| parse_substitution(s.trim())).collect(),
                location,
                kind: PassthroughKind::Macro,
            })
        }

        /// Match inline pass without consuming - for use in negative lookaheads.
        rule inline_pass_match()
        = check_pass_token() "pass:" ([^('[' | ']' | ',')]+ ("," [^('[' | ']' | ',')]+)*)? "[" ("\\]" / [^']'])* "]"

        // Whole-value pass wrappers are resolved at definition time. Substitution must
        // not activate a wrapper that remains inside the stored attribute value.
        rule check_pass_token()
        = start:position!() {?
            if let Some((names, _)) = state.input[start..].strip_prefix("pass:").and_then(|tail| tail.split_once('['))
                && (start..start + 6 + names.len()).any(|pos| byte_came_from_attribute(state, pos))
            {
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
        = start:position!() "indexterm:" content:index_term_macro_content() check_index_token(start, 11) {?
            let location = state.create_block_location(span_start, span_end, state.inline_ctx.offset);
            parse_index_term(state, content, IndexTermForm::NamedConcealed, location)
        }

        rule indexterm2_macro() -> InlineNode<'input>
        = start:position!() "indexterm2:" content:index_term_macro_content() check_index_token(start, 12) {?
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

        rule index_term_macro_content() -> IndexTermSegment<'input>
        = "[" start:position!() content:index_term_macro_body() {?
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
        / start:position!() "indexterm:" index_term_macro_content() check_index_token(start, 11) {}
        / start:position!() "indexterm2:" index_term_macro_content() check_index_token(start, 12) {}

        pub(in crate::grammar::inlines) rule ui_separators() -> Vec<Separator>
        = separators:(
            bracket_label_macro_match() { None }
            / check_macros() cross_reference_shorthand_match() { None }
            / check_macros() check_index_terms() index_term_match() { None }
            / "[" escaped_balanced_bracket_content() "]" { None }
            / "\\" ['[' | ']'] { None }
            / start:position!() character:(
                "&gt;" { menu_entity_separator_enabled(state).then_some('>') }
                / ">" { menu_character_separator_enabled(state).then_some('>') }
                / "+" { Some('+') }
                / "," { Some(',') }
            ) end:position!() {
                character.map(|character| Separator { range: start..end, character })
            }
            / [_] { None }
        )* { separators.into_iter().flatten().collect() }

        rule inline_menu() -> InlineNode<'input>
        = check_ui_macros() "menu:" target:$([^'[']+) "[" start:position!() items:escaped_balanced_bracket_content() "]"
        {?
            let target = parse_content(state, target, span_start + 5, AttributeQuote::Unquoted).map_err(|_| "invalid menu target")?;
            let items = parse_menu_items(state, items, start).map_err(|_| "invalid menu items")?;
            Ok(InlineNode::MenuPath(MenuPath {
                target,
                items,
                location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
            }))
        }

        /// Match inline menu without consuming.
        rule inline_menu_match()
        = check_ui_macros() "menu:" [^'[']+ "[" escaped_balanced_bracket_content() "]"

        rule inline_implicit_menu() -> InlineNode<'input>
        = content:implicit_menu_source() {?
            let mut labels = parse_menu_items(state, content.text, content.start)
                .map_err(|_| "invalid implicit menu labels")?.into_iter();
            let target = labels.next().ok_or("missing implicit menu target")?;
            Ok(InlineNode::MenuPath(MenuPath {
                target,
                items: labels.collect(),
                location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
            }))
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
        = check_ui_macros() "btn:[" start:position!() label:$escaped_balanced_bracket_content() "]"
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
        = check_ui_macros() "btn:[" escaped_balanced_bracket_content() "]"

        rule inline_keyboard() -> InlineNode<'input>
        = check_ui_macros() "kbd:[" start:position!() source:escaped_balanced_bracket_content() "]"
        {?
            let keys = parse_keyboard_keys(state, source, start).map_err(|_| "invalid keyboard labels")?;
            Ok(InlineNode::KeyboardShortcut(KeyboardShortcut {
                keys,
                location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
            }))
        }

        /// Match inline keyboard without consuming.
        rule inline_keyboard_match()
        = check_ui_macros() "kbd:[" escaped_balanced_bracket_content() "]"

        /// Parse URL macros with attribute handling.
        ///
        /// URL macros have the format: `https://example.com[text,attr1=value1,attr2=value2]`
        ///
        /// This is similar to link macros but the URL is directly specified rather than
        /// using the `link:` prefix.
        rule url_macro() -> InlineNode<'input>
        = check_url_opening(false, false) target:url()
        "["
        content_start:position!() content:link_macro_content() "]"
        {?
            tracing::debug!("Found url macro");
            let bm = BlockParsingMetadata {
                substitutions: state.inline_ctx.substitutions,
                ..BlockParsingMetadata::default()
            };
            let ProcessedLinkContent { text, tooltip, metadata, macro_attributes, .. } = process_link_content(state, &bm, content_start, &content, false)
                .map_err(|_| {
                    tracing::error!("could not process link text");
                    "could not process link text"
                })?;
            let interned_target = state.intern_cow(target);
            let target_source = Source::from_str_borrowed(interned_target).map_err(|_| "failed to parse URL target")?;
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
        = check_url_opening(false, escaped) url_macro_syntax()

        // Explicit `link:` macros consume their own prefix and bypass URI boundaries.
        rule url_macro_syntax()
        = url_macro_target_match() "[" ("\\]" / !"]" [_])* "]"

        rule check_url_opening(bare: bool, escaped: bool)
        = position:position!() {?
            url_opening_allowed(state, position, bare, escaped)
                .then_some(()).ok_or("URL opening boundary")
        }

        rule url_macro_target_match()
        = ("https" / "http" / "ftp" / "irc") "://" ['A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '.' | '_' | '~' | ':' | '/' | '?' | '#' | '@' | '!' | '$' | '&' | '\'' | '(' | ')' | '*' | '+' | ',' | ';' | '=' | '%' | '\\']+

        /// Parse `mailto:` macros with attribute handling.
        ///
        /// `mailto:` macros accept `[text,subject,body]`, followed by named attributes.
        ///
        /// This is similar to link macros but the `mailto:` is directly specified rather
        /// than using the `link:` prefix.
        rule mailto_macro() -> InlineNode<'input>
        = target:$("mailto:" email_address() ("?" url_path_char()*)?)
        "["
        content_start:position!() content:link_macro_content() "]"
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

        /// Match mailto macro without consuming - for use in negative lookaheads.
        /// Inlines the url/email_address patterns to avoid action-block processing.
        rule mailto_macro_match()
        = "mailto:" email_address() ("?" url_path_char()*)? "[" ("\\]" / !"]" [_])* "]"

        rule check_autolinks() -> ()
        = {? if state.inline_ctx.rules.contains(InlineRules::AUTOLINKS) { Ok(()) } else { Err("autolinks suppressed") } }

        rule check_macros() -> ()
        = position:position!() {?
            if state.inline_ctx.substitutions.enabled(&Substitution::Macros)
                && structural_token_allowed(state, &Substitution::Macros, position, 1)
                && catalog_macro_allowed(state, position)
            {
                Ok(())
            } else {
                Err("macros disabled")
            }
        }

        rule check_index_terms() -> ()
        = position:position!() {?
            if state.inline_ctx.rules.contains(InlineRules::INDEX_TERMS)
                && state.inline_ctx.substitutions.enabled(&Substitution::Macros)
                && structural_token_allowed(state, &Substitution::Macros, position, 1)
            {
                Ok(())
            } else {
                Err("index terms suppressed")
            }
        }

        rule check_ui_macros() -> ()
        = {? if state.options.compatibility_mode.ui_macros_enabled(&state.document_attributes) { Ok(()) } else { Err("UI macros require the experimental attribute in Asciidoctor mode") } }

        rule check_post_replacements() -> ()
        = {? if state.inline_ctx.substitutions.enabled(&Substitution::PostReplacements) { Ok(()) } else { Err("post_replacements disabled") } }

        rule check_replacements_before_post_replacements() -> ()
        = {? if state.inline_ctx.substitutions.precedes(
            &Substitution::Replacements,
            &Substitution::PostReplacements,
        ) { Ok(()) } else { Err("replacements do not precede post_replacements") } }

        rule check_hardbreaks() -> ()
        = {? if state.inline_ctx.rules.contains(InlineRules::HARD_BREAKS) { Ok(()) } else { Err("hard breaks disabled") } }

        rule check_quotes() -> ()
        = {? if state.inline_ctx.substitutions.enabled(&Substitution::Quotes) { Ok(()) } else { Err("quotes disabled") } }

        // A later empty expansion leaves a valid quote body, unlike literal
        // adjacent delimiters. Callers also check for their closing delimiter.
        rule empty_quote_content()
        = position:position!() {?
            (state.inline_ctx.substitutions.precedes(&Substitution::Quotes, &Substitution::Attributes)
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

        rule check_quote_markers(open: (usize, usize), close: (usize, usize)) -> ()
        = {?
            if structural_token_allowed(state, &Substitution::Quotes, open.0, open.1)
                && structural_token_allowed(state, &Substitution::Quotes, close.0, close.1)
            {
                Ok(())
            } else {
                Err("formatting markers were introduced after quote substitution")
            }
        }

        rule inline_autolink() -> InlineNode<'input>
        = url_info:(
            "<" url:url() ">" { (url, true) }
            / "<" url:email_address() ">" { (Cow::Owned(format!("mailto:{url}")), true) }
            / url:bare_url(false) { (url, false) }
            / email_at_sign_ahead() url:email_address() { (Cow::Owned(format!("mailto:{url}")), false) }
        )
        {?
            let (url, bracketed) = url_info;
            tracing::debug!("Found autolink inline");
            let interned_url = state.intern_cow(url);
            let url_source = Source::from_str_borrowed(interned_url).map_err(|_| "failed to parse autolink URL")?;
            Ok(InlineNode::Autolink(Autolink {
                url: url_source,
                bracketed,
                location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
                hide_uri_scheme: state.document_attributes.contains_key("hide-uri-scheme"),
            }))
        }

        /// Match inline autolink without consuming - for use in negative lookaheads.
        /// Uses existing sub-rules (url, bare_url, email_address) for correctness;
        /// avoids Source::from_str_borrowed and Autolink struct allocation.
        rule inline_autolink_match(escaped: bool)
        = "<" url() ">"
        / "<" email_address() ">"
        / bare_url(escaped)
        / email_at_sign_ahead() email_address()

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

        rule inline_icon() -> InlineNode<'input>
        = "icon:" source:source() "[" start:position!() content:link_macro_content() "]"
        {?
            let parsed = process_media_content(state, &content, start, true).map_err(|_| "invalid icon content")?;
            Ok(InlineNode::Icon(Box::new(Icon {
                alt: parsed.alt,
                tooltip: parsed.tooltip,
                target: source,
                metadata: crate::InlineMetadata {
                    id: parsed.metadata.id.map(|anchor| crate::ElementId::new(anchor.id, anchor.location)),
                    roles: parsed.metadata.roles,
                },
                macro_attributes: crate::model::MacroAttributes {
                    attributes: parsed.metadata.attributes,
                    options: parsed.metadata.options,
                },
                location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
            })))
        }

        /// Match an icon without building its metadata.
        rule inline_icon_match()
        = "icon:" source() "[" (!"]" [_])* "]"

        rule inline_stem() -> InlineNode<'input>
        = prefix:$("latexmath" / "asciimath" / "stem") ":[" content:escaped_bracket_content() "]"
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
        = ("latexmath" / "asciimath" / "stem") ":[" ("\\\\" / "\\" ['[' | ']'] / [^(']' | '\\')]+ / "\\")* "]"

        rule inline_image() -> InlineNode<'input>
        = "image:" source:media_source() "[" start:position!() content:link_macro_content() "]"
        {?
            let parsed = process_media_content(state, &content, start, false).map_err(|_| "invalid image content")?;
            Ok(InlineNode::Image(Box::new(crate::InlineImage {
                alt: parsed.alt,
                tooltip: parsed.tooltip,
                source,
                metadata: crate::InlineMetadata {
                    id: parsed.metadata.id.map(|anchor| crate::ElementId::new(anchor.id, anchor.location)),
                    roles: parsed.metadata.roles,
                },
                macro_attributes: crate::model::MacroAttributes {
                    attributes: parsed.metadata.attributes,
                    options: parsed.metadata.options,
                },
                location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
            })))
        }

        /// Match inline image without consuming - for use in negative lookaheads.
        rule inline_image_match()
        = "image:" media_source() "[" (!"]" [_])* "]"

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
        = "link:" link_macro_source() open:position!() "["
          ("\\]" / !"]" [_])* close:position!() "]" check_macro_delimiters(open, close)

        // Later attribute values cannot supply a macro's opening or closing delimiter.
        rule check_macro_delimiters(open: usize, close: usize)
        = {?
            (macro_token_allowed(state, open, 1) && macro_token_allowed(state, close, 1))
                .then_some(()).ok_or("macro delimiter introduced after macros")
        }

        // Asciidoctor's URI pass removes this escape before the named link pass.
        rule link_macro_source() -> Source<'input>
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
            let inline_state = InlinePreprocessorParserState::new_all_enabled(
                target,
                state.source_view(),
                state.arena,
            );
            let processed = inline_preprocessing::run(target, &state.document_attributes, &inline_state)
                .map_err(|_| "could not preprocess link target")?;
            for warning in inline_state.drain_warnings() {
                state.add_inline_preprocessor_warning(warning);
            }
            Source::from_str_borrowed(state.intern_cow(processed.text))
                .map_err(|_| "failed to parse link target")
        }

        rule link_target_char()
        = !['[' | ' ' | '\t' | '\r' | '\n' | '\x0B' | '\x0C'] [_]

        rule check_link_label_opening(start: usize)
        = {? link_label_opening_ahead(state, start).then_some(()).ok_or("link label opener") }

        rule check_link_target_colon(target: &str)
        = {? target.contains(':').then_some(()).ok_or("link target containing a colon") }

        // Every later target prefix before this opener has the same label.
        rule check_colon_link_label(start: usize)
        = &(open:position!() "[" link_macro_content_part()* close:position!() "]" check_macro_delimiters(open, close))
        / end:position!() {?
            state.failed_link_target_range.set(Some((start, end)));
            Err("incomplete link label")
        }

        // Complete links are tried first. An unfinished link target stays text,
        // while its remaining label can still contain formatting and other links.
        rule literal_link_target() -> InlineNode<'input>
        = content:$(literal_link_target_match()) {
            InlineNode::Plain(Plain {
                content: content.into(),
                location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
                escaped: false,
            })
        }

        rule literal_link_target_match()
        = "link:" ("\\"* url_macro_target_match()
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
            let target_str: &'input str = target;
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
                xref.resolve_natural_target = if state.inline_ctx.substitutions.precedes(&crate::Substitution::Quotes, &crate::Substitution::Macros) {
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
        = "<<" target:$((!("," / ">>") [_])+) content:("," content_start:position!() text:$((!">>" [_])+) { (content_start, text) })? ">>"
        {?
            if target
                .chars()
                .next()
                .is_some_and(|character| character.is_alphanumeric() || matches!(character, '_' | '#' | '/' | '.' | ':' | '{'))
            {
                Ok((target, content))
            } else {
                Err("invalid first character in cross-reference shorthand")
            }
        }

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
            let mut xref = crate::CrossReference::new(target_str, location).with_text(text);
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
        = text:$(cross_reference_macro_text_part()*) { text }

        rule cross_reference_macro_text_part()
        = "\\]"
        / &['i'] check_macros() check_index_terms() index_term_match()
        / bracket_label_macro_match()
        / !"]" [_]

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
            = attrs:inline_attributes()? start:position!() "**" content_start:position!() content:$(empty_quote_content() &"**" / (!"**" [_])+) close:position!() "**" check_quote_markers((start, 2), (close, 2)) end:position!()
        {?
            let role = attrs.as_ref().and_then(|(roles, _id)| {
                if roles.is_empty() {
                    None
                } else {
                    Some(state.intern_join(roles.iter(), " "))
                }
            });
            let id = attrs.and_then(|(_roles, id)| id);

            let bm = BlockParsingMetadata {
                substitutions: state.inline_ctx.substitutions,
                ..BlockParsingMetadata::default()
            };
            tracing::debug!(start, content_start, end, offset = state.inline_ctx.offset, "Found unconstrained bold text inline");
            let (content, _) = process_inlines_or_err!(
                process_inlines(state, &bm, content_start, end - 2, state.inline_ctx.offset, content),
                "could not process unconstrained bold text content"
            )?;
            Ok(InlineNode::Formatted(Formatted {
                kind: FormatKind::Bold,
                content: content.into(),
                role: role.map(Into::into),
                id: id.map(Box::new),
                form: FormattingForm::Unconstrained,
                location: state.create_block_location(start, end, state.inline_ctx.offset),
            }))
        }

        /// Match unconstrained bold without consuming - for use in negative lookaheads.
        rule bold_text_unconstrained_match()
        = inline_attributes()? open:position!() "**" (empty_quote_content() &"**" / (!"**" [_])+) close:position!() "**" check_quote_markers((open, 2), (close, 2))

        /// A different non-word character or end of input closes constrained formatting.
        /// Formatting marks are punctuation too; an underscore remains a word
        /// character. A repeated marker stays inside its delimiter run. Consuming
        /// the boundary supports both `&` and `!` lookaheads.
        rule constrained_boundary_follow(marker: char)
        = (position:position!() {? (marker == '`' && code_followed_by_attribute(state, position))
            .then_some(()).ok_or("code followed by an original attribute reference") }) ([_] / ![_])
        / !['a'..='z' | 'A'..='Z' | '0'..='9' | '_'] c:['\0'..='\x7f'] {?
            if c == marker { Err("same formatting marker") } else { Ok(()) }
        }
        / non_word_non_ascii_char()
        / ![_]

        /// Non-ASCII text outside Rust's alphabetic and numeric properties.
        rule non_word_non_ascii_char()
        = c:$([_]) {?
            match c.chars().next() {
                Some(ch) if !ch.is_ascii() && !ch.is_alphanumeric() => Ok(()),
                _ => Err("not a non-word non-ASCII character"),
            }
        }

        // A complete link owns its label's markers. Recognition has no catalog
        // side effects; its content is parsed only after the outer span succeeds.
        rule formatting_link_match()
        = #{|input, start| {
            if formatting_link_prefix(&input[start..]) { peg::RuleResult::Matched(start, ()) } else { peg::RuleResult::Failed }
        }} check_macros() (
            (url_macro_target_match()
                / "link:" link_macro_source()
                / "mailto:" email_address() ("?" url_path_char()*)?)
                "[" link_macro_content_part()* "]"
            / cross_reference_macro_match() / cross_reference_shorthand_match()
        )

        rule constrained_formatting_edge(content_position: usize)
        = edge:position!() {?
            let whitespace = state.input.as_bytes().get(content_position)
                .is_some_and(|byte| matches!(byte, b' ' | b'\t'..=b'\r'));
            // Before attribute expansion, the edge was a reference rather than whitespace.
            (!whitespace || (state.inline_ctx.substitutions.precedes(&Substitution::Quotes, &Substitution::Attributes)
                && (byte_came_from_attribute(state, content_position)
                    || state.empty_attribute_offsets.binary_search(&edge).is_ok())))
                .then_some(()).ok_or("whitespace at constrained content edge")
        }

        // Reject invalid closers while scanning so a later marker can close the span.
        rule constrained_formatting_close(marker: char)
        = &(c:[_] {? (c == marker).then_some(()).ok_or("constrained formatting delimiter") })
        start:position!() constrained_formatting_edge(start.saturating_sub(1))
        c:[_] next:position!() &constrained_boundary_follow(marker) {?
            (c == marker && (c != '`' || code_followed_by_attribute(state, next)
                || !matches!(state.input.as_bytes().get(next), Some(b'"' | b'\''))))
                .then_some(()).ok_or("constrained formatting delimiter")
        }

        rule constrained_formatting_content(marker: char)
        = empty_quote_content() &constrained_formatting_close(marker)
        / start:position!() constrained_formatting_edge(start) (formatting_link_match() / [_])
          (constrained_formatting_text(marker) / formatting_link_match() / !constrained_formatting_close(marker) [_])*

        rule constrained_formatting_text(marker: char)
        = #{|input, start| {
            let end = formatting_text_end(input, start, marker);
            if end > start { peg::RuleResult::Matched(end, ()) } else { peg::RuleResult::Failed }
        }}

        rule bold_text_constrained() -> InlineNode<'input>
        = attrs:inline_attributes()?
        start:position!()
        content_start:position()
        "*"
        content:$constrained_formatting_content('*')
        close:position!() "*" check_quote_markers((start, 1), (close, 1))
        end:position!() &constrained_boundary_follow('*')
        {?
            let role = attrs.as_ref().and_then(|(roles, _id)| {
                if roles.is_empty() {
                    None
                } else {
                    Some(state.intern_join(roles.iter(), " "))
                }
            });
            let id = attrs.and_then(|(_roles, id)| id);

            // Check if we're at start of input OR preceded by word boundary character
            let absolute_pos = start + state.inline_ctx.offset;
            if !check_constrained_opening_boundary(absolute_pos, state.input.as_bytes(), state.outer_constrained_delimiter, b'*') {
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
                process_inlines(state, &bm, adjusted_content_start.offset, end - 1, state.inline_ctx.offset, content),
                "could not process constrained bold text content"
            );
            state.outer_constrained_delimiter = saved_delimiter;
            let (content, _) = result?;

            Ok(InlineNode::Formatted(Formatted {
                kind: FormatKind::Bold,
                content: content.into(),
                role: role.map(Into::into),
                id: id.map(Box::new),
                form: FormattingForm::Constrained,
                location: state.create_block_location(start, end, state.inline_ctx.offset),
            }))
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
            let valid_opening = check_constrained_opening_boundary(boundary_pos, state.input.as_bytes(), state.outer_constrained_delimiter, b'*');
            let valid_closing = check_constrained_closing_at_end(closing_pos, state.input.len(), state.outer_constrained_delimiter);

            if valid_opening && valid_closing { Ok(()) } else { Err("invalid word boundary") }
        }

        rule italic_text_constrained() -> InlineNode<'input>
        = attrs:inline_attributes()?
        start:position!()
        content_start:position()
        "_"
        content:$constrained_formatting_content('_')
        close:position!() "_" check_quote_markers((start, 1), (close, 1))
        end:position!() &constrained_boundary_follow('_')
        {?
            let role = attrs.as_ref().and_then(|(roles, _id)| {
                if roles.is_empty() {
                    None
                } else {
                    Some(state.intern_join(roles.iter(), " "))
                }
            });
            let id = attrs.and_then(|(_roles, id)| id);

            // Check if we're at start of input OR preceded by word boundary character
            let absolute_pos = start + state.inline_ctx.offset;
            if !check_constrained_opening_boundary(absolute_pos, state.input.as_bytes(), state.outer_constrained_delimiter, b'_') {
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
                process_inlines(state, &bm, adjusted_content_start.offset, end - 1, state.inline_ctx.offset, content),
                "could not process constrained italic text content"
            );
            state.outer_constrained_delimiter = saved_delimiter;
            let (content, _) = result?;
            Ok(InlineNode::Formatted(Formatted {
                kind: FormatKind::Italic,
                content: content.into(),
                role: role.map(Into::into),
                id: id.map(Box::new),
                form: FormattingForm::Constrained,
                location: state.create_block_location(start, end, state.inline_ctx.offset),
            }))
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
            let valid_opening = check_constrained_opening_boundary(boundary_pos, state.input.as_bytes(), state.outer_constrained_delimiter, b'_');
            let valid_closing = check_constrained_closing_at_end(closing_pos, state.input.len(), state.outer_constrained_delimiter);

            if valid_opening && valid_closing { Ok(()) } else { Err("invalid word boundary") }
        }

        rule italic_text_unconstrained() -> InlineNode<'input>
            = attrs:inline_attributes()? start:position!() "__" content_start:position!() content:$(empty_quote_content() &"__" / (!"__" [_])+) close:position!() "__" check_quote_markers((start, 2), (close, 2)) end:position!()
        {?
            let role = attrs.as_ref().and_then(|(roles, _id)| {
                if roles.is_empty() {
                    None
                } else {
                    Some(state.intern_join(roles.iter(), " "))
                }
            });
            let id = attrs.and_then(|(_roles, id)| id);

            let bm = BlockParsingMetadata {
                substitutions: state.inline_ctx.substitutions,
                ..BlockParsingMetadata::default()
            };
            tracing::debug!(start, content_start, end, offset = state.inline_ctx.offset, "Found unconstrained italic text inline");
            let (content, _) = process_inlines_or_err!(
                process_inlines(state, &bm, content_start, end - 2, state.inline_ctx.offset, content),
                "could not process unconstrained italic text content"
            )?;
            Ok(InlineNode::Formatted(Formatted {
                kind: FormatKind::Italic,
                content: content.into(),
                role: role.map(Into::into),
                id: id.map(Box::new),
                form: FormattingForm::Unconstrained,
                location: state.create_block_location(start, end, state.inline_ctx.offset),
            }))
        }

        /// Match unconstrained italic without consuming - for use in negative lookaheads.
        rule italic_text_unconstrained_match()
        = inline_attributes()? open:position!() "__" (empty_quote_content() &"__" / (!"__" [_])+) close:position!() "__" check_quote_markers((open, 2), (close, 2))

        rule monospace_text_unconstrained() -> InlineNode<'input>
            = attrs:inline_attributes()? start:position!() "``" content_start:position!() content:$(empty_quote_content() &"``" / (!"``" [_])+) close:position!() "``" check_quote_markers((start, 2), (close, 2)) end:position!()
        {?
            let role = attrs.as_ref().and_then(|(roles, _id)| {
                if roles.is_empty() {
                    None
                } else {
                    Some(state.intern_join(roles.iter(), " "))
                }
            });
            let id = attrs.and_then(|(_roles, id)| id);

            let bm = BlockParsingMetadata {
                substitutions: state.inline_ctx.substitutions,
                ..BlockParsingMetadata::default()
            };
            tracing::debug!(start, content_start, end, offset = state.inline_ctx.offset, "Found unconstrained monospace text inline");
            let (content, _) = process_inlines_or_err!(
                process_inlines(state, &bm, content_start, end - 2, state.inline_ctx.offset, content),
                "could not process unconstrained monospace text content"
            )?;
            Ok(InlineNode::Formatted(Formatted {
                kind: FormatKind::Monospace,
                content: content.into(),
                role: role.map(Into::into),
                id: id.map(Box::new),
                form: FormattingForm::Unconstrained,
                location: state.create_block_location(start, end, state.inline_ctx.offset),
            }))
        }

        /// Match unconstrained monospace without consuming - for use in negative lookaheads.
        rule monospace_text_unconstrained_match()
        = inline_attributes()? open:position!() "``" (empty_quote_content() &"``" / (!"``" [_])+) close:position!() "``" check_quote_markers((open, 2), (close, 2))

        // Reserve backticks beside quotes for curved quotation syntax.
        rule monospace_boundary_follow()
        = (position:position!() {? code_followed_by_attribute(state, position)
            .then_some(()).ok_or("code followed by an original attribute reference") }) ([_] / ![_])
        / !['"' | '\''] constrained_boundary_follow('`')

        rule monospace_text_constrained() -> InlineNode<'input>
        = attrs:inline_attributes()?
        start:position!()
        content_start:position()
        "`"
        content:$constrained_formatting_content('`')
        close:position!() "`" check_quote_markers((start, 1), (close, 1))
        end:position!()
        &monospace_boundary_follow()
        {?
            let role = attrs.as_ref().and_then(|(roles, _id)| {
                if roles.is_empty() {
                    None
                } else {
                    Some(state.intern_join(roles.iter(), " "))
                }
            });
            let id = attrs.and_then(|(_roles, id)| id);

            // Check if we're at start of input OR preceded by word boundary character
            let absolute_pos = start + state.inline_ctx.offset;
            if !check_code_opening_boundary(state, absolute_pos) {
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
                process_inlines(state, &bm, adjusted_content_start.offset, end - 1, state.inline_ctx.offset, content),
                "could not process constrained monospace text content"
            );
            state.outer_constrained_delimiter = saved_delimiter;
            let (content, _) = result?;
            Ok(InlineNode::Formatted(Formatted {
                kind: FormatKind::Monospace,
                content: content.into(),
                role: role.map(Into::into),
                id: id.map(Box::new),
                form: FormattingForm::Constrained,
                location: state.create_block_location(start, end, state.inline_ctx.offset),
            }))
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
            let valid_opening = check_code_opening_boundary(state, boundary_pos);
            let valid_closing = check_constrained_closing_at_end(closing_pos, state.input.len(), state.outer_constrained_delimiter);

            if valid_opening && valid_closing { Ok(()) } else { Err("monospace must be at word boundary") }
        }

        rule highlight_text_unconstrained() -> InlineNode<'input>
            = attrs:inline_attributes()? start:position!() "##" content_start:position!() content:$(empty_quote_content() &"##" / (!"##" [_])+) close:position!() "##" check_quote_markers((start, 2), (close, 2)) end:position!()
        {?
            let role = attrs.as_ref().and_then(|(roles, _id)| {
                if roles.is_empty() {
                    None
                } else {
                    Some(state.intern_join(roles.iter(), " "))
                }
            });
            let id = attrs.and_then(|(_roles, id)| id);

            let bm = BlockParsingMetadata {
                substitutions: state.inline_ctx.substitutions,
                ..BlockParsingMetadata::default()
            };
            tracing::debug!(start, content_start, end, offset = state.inline_ctx.offset, "Found unconstrained highlight text inline");
            let (content, _) = process_inlines_or_err!(
                process_inlines(state, &bm, content_start, end - 2, state.inline_ctx.offset, content),
                "could not process unconstrained highlight text content"
            )?;
            Ok(InlineNode::Formatted(Formatted {
                kind: FormatKind::Highlight,
                content: content.into(),
                role: role.map(Into::into),
                id: id.map(Box::new),
                form: FormattingForm::Unconstrained,
                location: state.create_block_location(start, end, state.inline_ctx.offset),
            }))
        }

        /// Match unconstrained highlight without consuming - for use in negative lookaheads.
        rule highlight_text_unconstrained_match()
        = inline_attributes()? open:position!() "##" (empty_quote_content() &"##" / (!"##" [_])+) close:position!() "##" check_quote_markers((open, 2), (close, 2))

        rule highlight_text_constrained() -> InlineNode<'input>
        = attrs:inline_attributes()?
        start:position!()
        content_start:position()
        "#"
        content:$constrained_formatting_content('#')
        close:position!() "#" check_quote_markers((start, 1), (close, 1))
        end:position!()
        &constrained_boundary_follow('#')
        {?
            let role = attrs.as_ref().and_then(|(roles, _id)| {
                if roles.is_empty() {
                    None
                } else {
                    Some(state.intern_join(roles.iter(), " "))
                }
            });
            let id = attrs.and_then(|(_roles, id)| id);

            // Check if we're at start of input OR preceded by word boundary character
            let absolute_pos = start + state.inline_ctx.offset;
            if !check_constrained_opening_boundary(absolute_pos, state.input.as_bytes(), state.outer_constrained_delimiter, b'#') {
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
                process_inlines(state, &bm, adjusted_content_start.offset, end - 1, state.inline_ctx.offset, content),
                "could not process constrained highlight text content"
            );
            state.outer_constrained_delimiter = saved_delimiter;
            let (content, _) = result?;
            Ok(InlineNode::Formatted(Formatted {
                kind: FormatKind::Highlight,
                content: content.into(),
                role: role.map(Into::into),
                id: id.map(Box::new),
                form: FormattingForm::Constrained,
                location: state.create_block_location(start, end, state.inline_ctx.offset),
            }))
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
            let valid_opening = check_constrained_opening_boundary(boundary_pos, state.input.as_bytes(), state.outer_constrained_delimiter, b'#');
            let valid_closing = check_constrained_closing_at_end(closing_pos, state.input.len(), state.outer_constrained_delimiter);

            if valid_opening && valid_closing { Ok(()) } else { Err("invalid word boundary") }
        }

        /// Parse superscript text (^text^)
        rule superscript_text() -> InlineNode<'input>
            = attrs:inline_attributes()? start:position!() "^" content_start:position!() content:$(empty_quote_content() &"^" / [^('^' | ' ' | '\t' | '\n')]+) close:position!() "^" check_quote_markers((start, 1), (close, 1)) end:position!()
        {?
            let role = attrs.as_ref().and_then(|(roles, _id)| {
                if roles.is_empty() {
                    None
                } else {
                    Some(state.intern_join(roles.iter(), " "))
                }
            });
            let id = attrs.and_then(|(_roles, id)| id);

            let bm = BlockParsingMetadata {
                substitutions: state.inline_ctx.substitutions,
                ..BlockParsingMetadata::default()
            };
            tracing::debug!(start, content_start, end, offset = state.inline_ctx.offset, "Found superscript text inline");
            let (content, _) = process_inlines_or_err!(
                process_inlines(state, &bm, content_start, end - 1, state.inline_ctx.offset, content),
                "could not process superscript text content"
            )?;
            Ok(InlineNode::Formatted(Formatted {
                kind: FormatKind::Superscript,
                content: content.into(),
                role: role.map(Into::into),
                id: id.map(Box::new),
                form: FormattingForm::Unconstrained,
                location: state.create_block_location(start, end, state.inline_ctx.offset),
            }))
        }

        /// Match superscript text without consuming - for use in negative lookaheads.
        rule superscript_text_match()
        = inline_attributes()? open:position!() "^" (empty_quote_content() &"^" / [^('^' | ' ' | '\t' | '\n')]+) close:position!() "^" check_quote_markers((open, 1), (close, 1))

        /// Parse subscript text (~text~)
        rule subscript_text() -> InlineNode<'input>
            = attrs:inline_attributes()? start:position!() "~" content_start:position!() content:$(empty_quote_content() &"~" / [^('~' | ' ' | '\t' | '\n')]+) close:position!() "~" check_quote_markers((start, 1), (close, 1)) end:position!()
        {?
            let role = attrs.as_ref().and_then(|(roles, _id)| {
                if roles.is_empty() {
                    None
                } else {
                    Some(state.intern_join(roles.iter(), " "))
                }
            });
            let id = attrs.and_then(|(_roles, id)| id);

            let bm = BlockParsingMetadata {
                substitutions: state.inline_ctx.substitutions,
                ..BlockParsingMetadata::default()
            };
            tracing::debug!(start, content_start, end, offset = state.inline_ctx.offset, "Found subscript text inline");
            let (content, _) = process_inlines_or_err!(
                process_inlines(state, &bm, content_start, end - 1, state.inline_ctx.offset, content),
                "could not process subscript text content"
            )?;
            Ok(InlineNode::Formatted(Formatted {
                kind: FormatKind::Subscript,
                content: content.into(),
                role: role.map(Into::into),
                id: id.map(Box::new),
                form: FormattingForm::Unconstrained,
                location: state.create_block_location(start, end, state.inline_ctx.offset),
            }))
        }

        /// Match subscript text without consuming - for use in negative lookaheads.
        rule subscript_text_match()
        = inline_attributes()? open:position!() "~" (empty_quote_content() &"~" / [^('~' | ' ' | '\t' | '\n')]+) close:position!() "~" check_quote_markers((open, 1), (close, 1))

        /// Parse curved quotation text (`"text"`)
        rule curved_quotation_text() -> InlineNode<'input>
            = attrs:inline_attributes()? start:position!() "\"`" content_start:position!() content:$(empty_quote_content() &"`\"" / (!("`\"") [_])+) close:position!() "`\"" check_quote_markers((start, 2), (close, 2)) end:position!()
        {?
            let role = attrs.as_ref().and_then(|(roles, _id)| {
                if roles.is_empty() {
                    None
                } else {
                    Some(state.intern_join(roles.iter(), " "))
                }
            });
            let id = attrs.and_then(|(_roles, id)| id);

            let bm = BlockParsingMetadata {
                substitutions: state.inline_ctx.substitutions,
                ..BlockParsingMetadata::default()
            };
            tracing::debug!(start, content_start, end, offset = state.inline_ctx.offset, "Found curved quotation text inline");
            let (content, _) = process_inlines_or_err!(
                process_inlines(state, &bm, content_start, end - 2, state.inline_ctx.offset, content),
                "could not process curved quotation text content"
            )?;
            Ok(InlineNode::Formatted(Formatted {
                kind: FormatKind::DoubleQuoted,
                content: content.into(),
                role: role.map(Into::into),
                id: id.map(Box::new),
                form: FormattingForm::Unconstrained,
                location: state.create_block_location(start, end, state.inline_ctx.offset),
            }))
        }

        /// Match curved quotation text without consuming - for use in negative lookaheads.
        rule curved_quotation_text_match()
        = inline_attributes()? open:position!() "\"`" (empty_quote_content() &"`\"" / (!("`\"") [_])+) close:position!() "`\"" check_quote_markers((open, 2), (close, 2))

        /// Parse curved apostrophe text (`'text'`)
        rule curved_apostrophe_text() -> InlineNode<'input>
            = attrs:inline_attributes()? start:position!() "'`" content_start:position!() content:$(empty_quote_content() &"`'" / (!("`'") [_])+) close:position!() "`'" check_quote_markers((start, 2), (close, 2)) end:position!()
        {?
            let role = attrs.as_ref().and_then(|(roles, _id)| {
                if roles.is_empty() {
                    None
                } else {
                    Some(state.intern_join(roles.iter(), " "))
                }
            });
            let id = attrs.and_then(|(_roles, id)| id);

            let bm = BlockParsingMetadata {
                substitutions: state.inline_ctx.substitutions,
                ..BlockParsingMetadata::default()
            };
            tracing::debug!(start, content_start, end, offset = state.inline_ctx.offset, "Found curved apostrophe text inline");
            let (content, _) = process_inlines_or_err!(
                process_inlines(state, &bm, content_start, end - 2, state.inline_ctx.offset, content),
                "could not process curved apostrophe text content"
            )?;
            Ok(InlineNode::Formatted(Formatted {
                kind: FormatKind::SingleQuoted,
                content: content.into(),
                role: role.map(Into::into),
                id: id.map(Box::new),
                form: FormattingForm::Unconstrained,
                location: state.create_block_location(start, end, state.inline_ctx.offset),
            }))
        }

        /// Match curved apostrophe text without consuming - for use in negative lookaheads.
        rule curved_apostrophe_text_match()
        = inline_attributes()? open:position!() "'`" (empty_quote_content() &"`'" / (!("`'") [_])+) close:position!() "`'" check_quote_markers((open, 2), (close, 2))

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

        rule warn_anchor_id_with_whitespace() -> ()
        = &(
            id:$([^'\'' | ',' | ']' | '.' | '#']+)
            {?
                if id.chars().any(char::is_whitespace) {
                    let location = state.create_block_location(span_start, span_end, state.inline_ctx.offset);
                    state.add_generic_warning_at(
                        format!("anchor id '{id}' contains whitespace which is not allowed, treating as literal text"),
                        location,
                    );
                }
                // Always fail so the lookahead doesn't match - we just want the side
                // effect
                Err::<(), &'static str>("")
            }
        )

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
            Ok(InlineNode::Anchor(anchor))
        }

        // Share recognition with lookaheads so plain text and xref labels stop at
        // exactly the syntax that creates an anchor. Labels are text, not attributes.
        rule anchor_macro_pattern() -> (&'input str, &'input str, usize)
        = start:position!() "anchor:" id:anchor_macro_id() "["
          open_end:position!() check_anchor_macro_token(start, open_end - start)
          text_start:position!() text:$(("\\]" / !anchor_macro_close() !eol() [_])*) anchor_macro_close()
        { (id, text, text_start) }

        // Keep combining marks and other non-ASCII ID characters without category
        // tables. This is broader than Asciidoctor's word class; ASCII syntax,
        // whitespace, controls, and the first character remain constrained.
        rule anchor_macro_id() -> &'input str
        = id:$(anchor_id_start_char()
          (['a'..='z' | 'A'..='Z' | '0'..='9' | '_' | '-' | ':' | '.']
          / non_ascii_id_char())*) { id }

        rule anchor_id_start_char()
        = ['_' | ':'] / c:[_] {? c.is_alphabetic().then_some(()).ok_or("anchor ID start") }

        rule non_ascii_id_char()
        = c:['\u{80}'..='\u{10FFFF}'] {?
            (!c.is_whitespace() && !c.is_control())
                .then_some(()).ok_or("anchor ID character")
        }

        rule check_anchor_macro_token(start: usize, len: usize)
        = {? macro_token_allowed(state, start, len).then_some(()).ok_or("anchor syntax introduced after macros") }

        rule anchor_macro_close()
        = start:position!() "]" check_anchor_macro_token(start, 1)

        rule inline_anchor() -> InlineNode<'input>
        = anchor_macro()
        / start:position!() double_open_square_bracket()
        // Whitespace is excluded - IDs must not contain spaces
        warn_anchor_id_with_whitespace()?
        id:$([^'\'' | ',' | ']' | '[' | ' ' | '\t' | '\n' | '\r']+)
        reftext:(
            comma() text_start:position!() reftext:anchor_reftext(start) {
                Some((text_start, reftext))
            } /
            {
                None
            }
        )
        double_close_square_bracket()
        {?
            let substituted_id = state.intern_cow(apply_attribute_substitutions(id, HEADER, &state.document_attributes));
            let source = reftext.map(|(start, text)| crate::grammar::reference_text::capture_inline(state, text, start + state.inline_ctx.offset, true));
            let xreflabel = source.map(|id| crate::grammar::reference_text::resolve(state, id)).transpose().map_err(|_| "reference label")?;
            Ok(InlineNode::Anchor(Anchor {
                id: substituted_id.into(),
                xreflabel,
                location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
                reftext_source: source,
                bibliography_label: None,
                bibliography: false,
            }))
        }

        rule inline_anchor_match() -> ()
        = anchor_macro_pattern() {}
        / start:position!() double_open_square_bracket() [^'\'' | ',' | ']' | '[' | ' ' | '\t' | '\n' | '\r']+ (comma() anchor_reftext(start))? double_close_square_bracket()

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
        / !bibliography_anchor_start(start) label:$((!"]]" [_])+) { label }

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
                    / (&['"' | '[' | '(' | '<' | 'a' | 'b' | 'f' | 'h' | 'i' | 'k' | 'l' | 'm' | 'p' | 's' | 'x'] check_macros() (&['[' | 'a'] inline_anchor_match() / &['(' | 'i'] (check_index_terms() index_term_match()) / &['<'] cross_reference_shorthand_match() / &['x'] cross_reference_macro_match() / &['f'] footnote_match() / &['i'] inline_image_match() / &['i'] inline_icon_match() / &['s' | 'a' | 'l'] inline_stem_match() / &['k'] inline_keyboard_match() / &['b'] inline_button_match() / &['m'] inline_menu_match() / &['"'] inline_implicit_menu_match() / &['m'] mailto_macro_match() / &['h' | 'f' | 'i'] url_macro_match(false) / &['p'] inline_pass_match() / &['l'] link_macro_match()))
                    / (&['l'] check_macros() literal_link_target_match())
                    / (autolink_ahead() check_macros() check_autolinks() inline_autolink_match(false))
                    / (&['*' | '_' | '`' | '#' | '^' | '~' | '"' | '\'' | '['] check_quotes() (bold_text_unconstrained_match() / bold_text_constrained_match() / italic_text_unconstrained_match() / italic_text_constrained_match() / monospace_text_unconstrained_match() / monospace_text_constrained_match() / highlight_text_unconstrained_match() / highlight_text_constrained_match() / superscript_text_match() / subscript_text_match() / curved_quotation_text_match() / curved_apostrophe_text_match() / standalone_curved_apostrophe_match()))
                ) [_]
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

        /// Parse optional attribute list for inline elements
        /// Returns (roles, id) extracted from attributes like [.role1.role2] or [#id.role]
        /// This is a simplified version of block attributes, used for inline formatting
        /// A bare first positional value is a role; only a leading . or # starts shorthand.
        /// In inline context, % is a literal character, not an option separator.
        rule inline_attributes() -> (Vec<&'input str>, Option<crate::ElementId<'input>>)
        = open_square_bracket() role:bare_inline_role() [^']']* close_square_bracket()
        { (vec![role], None) }
        / open_square_bracket() whitespace()* shorthands:inline_shorthand()+ [^']']* close_square_bracket()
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
        = role:$([^(',' | ']')]+) {?
            let role = role.trim();
            (!role.is_empty() && !role.starts_with(['.', '#']))
                .then_some(role).ok_or("bare inline role")
        }

        /// Role pattern for inline contexts - allows % as literal character
        rule inline_role() -> &'input str = $([^(',' | ']' | '#' | '.')]+)

        /// ID pattern for inline contexts - allows % as literal character
        rule inline_id() -> &'input str = $(anchor_id_start_char() inline_id_subsequent_char()*)
        rule inline_id_subsequent_char()
        = ['A'..='Z' | 'a'..='z' | '0'..='9' | '_' | '-' | ':' | '%'] / non_ascii_id_char()

        rule open_square_bracket() = "["
        rule close_square_bracket() = "]"
        rule double_open_square_bracket() = "[["
        rule double_close_square_bracket() = "]]"
        rule comma() = ","
        rule id() -> &'input str
            = id:$((['A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_'])+) { id }

        /// URL rule matches both web URLs (proto://) and mailto: URLs
        rule url() -> Cow<'input, str> =
        proto:$("https" / "http" / "ftp" / "irc") "://" path:url_path() { Cow::Owned(format!("{proto}://{path}")) }
        / "mailto:" email:email_address() { Cow::Owned(format!("mailto:{email}")) }

        rule media_url() -> Cow<'input, str> =
        proto:$("https" / "http" / "ftp" / "irc") "://" path:media_url_path() { Cow::Owned(format!("{proto}://{path}")) }
        / "mailto:" email:email_address() { Cow::Owned(format!("mailto:{email}")) }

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

        rule email_address() -> Cow<'input, str>
        = local:$(
            // Quoted local part: "Jane Doe"@example.com
            // Quotes allow spaces and special chars in the local part (RFC 5321).
            "\"" [^'"']+ "\""
            // Unquoted local part (no spaces allowed)
            / ['a'..='z' | 'A'..='Z' | '0'..='9' | '.' | '_' | '%' | '+' | '-']+
        )
        "@"
        // Format: alphanumeric+ (separator alphanumeric+)*
        // This ensures domain ends with alphanumeric (not . or -) and has proper structure.
        // e.g., `example.com.` -> matches `example.com`, trailing dot stays outside
        domain:$(
            ['a'..='z' | 'A'..='Z' | '0'..='9']+
            (['.' | '-'] ['a'..='z' | 'A'..='Z' | '0'..='9']+)*
        )
        {?
            // Require TLD - domain must contain at least one dot. This prevents `foo@bar`
            // from becoming a mailto link.
            if !domain.contains('.') {
                return Err("email domain must have TLD (contain a dot)");
            }

            Ok(Cow::Owned(format!("{local}@{domain}")))
        }

        /// URL target content following `://`.
        /// Supports query parameters, fragments, and percent escapes while excluding
        /// brackets that delimit the macro attributes.
        rule url_path() -> Cow<'input, str> = path:$(url_path_char()+)
        {?
            // Inline text was already processed; attribute values must not introduce passthroughs.
            let inline_state = InlinePreprocessorParserState::new(
                path,
                state.source_view(),
                state.arena,
                matches!(state.scope, ParserScope::Document),
                true,
            );
            let processed = inline_preprocessing::run(path, &state.document_attributes, &inline_state)
            .map_err(|_| {
                tracing::error!("could not preprocess url path");
                "could not preprocess url path"
            })?;
            for warning in inline_state.drain_warnings() {
                state.add_inline_preprocessor_warning(warning);
            }
            Ok(Cow::Owned(restore_url_path(processed)))
        }

        /// URL target content for an inline media macro.
        /// Spaces must be internal to the target.
        rule media_url_path() -> Cow<'input, str> = path:$(url_path_char() (url_path_char() / internal_url_path_spaces())*)
        {?
            let inline_state = InlinePreprocessorParserState::new(
                path,
                state.source_view(),
                state.arena,
                matches!(state.scope, ParserScope::Document),
                true,
            );
            let processed = inline_preprocessing::run(path, &state.document_attributes, &inline_state)
            .map_err(|_| {
                tracing::error!("could not preprocess media URL path");
                "could not preprocess media URL path"
            })?;
            for warning in inline_state.drain_warnings() {
                state.add_inline_preprocessor_warning(warning);
            }
            Ok(Cow::Owned(restore_url_path(processed)))
        }

        rule url_path_char() = passthrough_placeholder() / ['A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '.' | '_' | '~' | ':' | '/' | '?' | '#' | '@' | '!' | '$' | '&' | '\'' | '(' | ')' | '*' | '+' | ',' | ';' | '=' | '%' | '\\' ]
        rule internal_url_path_spaces() = [' ']+ &url_path_char()

        /// URL for bare autolinks — avoids capturing trailing sentence punctuation
        /// (., ;, !, etc.) by only consuming punctuation when more URL chars follow.
        rule bare_url(escaped: bool) -> Cow<'input, str> =
        check_url_opening(true, escaped) proto:$("https" / "http" / "ftp" / "irc") "://" path:bare_url_path()
        { Cow::Owned(format!("{proto}://{path}")) }

        /// URL path for bare autolinks. Like url_path() but:
        /// - Trailing punctuation (. , ; ! ? : ' *) only consumed when followed by more URL chars.
        /// - `)` only consumed as part of a balanced `(...)` group, preventing capture of
        ///   sentence-level parens like `(see http://example.com)`.
        rule bare_url_path() -> Cow<'input, str> = path:$(
            bare_url_safe_char()
            ( bare_url_safe_char()
            / bare_url_paren_group()
            / "("
            / bare_url_trailing_char() &bare_url_char()
            )*
        )
        {?
            let inline_state = InlinePreprocessorParserState::new(
                path,
                state.source_view(),
                state.arena,
                matches!(state.scope, ParserScope::Document),
                true,
            );
            let processed = inline_preprocessing::run(path, &state.document_attributes, &inline_state)
                .map_err(|_| {
                    tracing::error!("could not preprocess bare url path");
                    "could not preprocess bare url path"
                })?;
            for warning in inline_state.drain_warnings() {
                state.add_inline_preprocessor_warning(warning);
            }
            Ok(Cow::Owned(restore_url_path(processed)))
        }

        /// Balanced parenthesized group in a URL path.
        /// Handles nested parens: `http://example.com/wiki/Foo_(bar_(baz))`
        /// Only `)` consumed via this rule — unbalanced `)` is never captured.
        rule bare_url_paren_group()
        = "(" (bare_url_safe_char() / bare_url_trailing_char() / bare_url_paren_group() / "(")* ")"

        /// URL chars that are safe to end a bare URL — won't be confused with sentence punctuation.
        /// Excludes `(` and `)` which are handled separately via `bare_url_paren_group`.
        rule bare_url_safe_char() = passthrough_placeholder() / ['A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_' | '~'
            | '/' | '#' | '@' | '$' | '&'
            | '+' | '=' | '%' | '\\']

        /// URL chars that are valid mid-URL but should not end a bare URL.
        /// Excludes `)` which is only consumed via balanced `bare_url_paren_group`.
        rule bare_url_trailing_char() = ['.' | ',' | ';' | '!' | '?' | ':' | '\'' | '*']

        /// Any valid URL path char (for lookahead in trailing char rule).
        /// Includes `(` because it can start a paren group.
        /// Excludes `)` so that trailing chars before `)` aren't greedily consumed
        /// (e.g., `http://example.com.)` keeps both `.` and `)` outside).
        rule bare_url_char() = bare_url_safe_char() / bare_url_trailing_char() / "("

        // Xref targets are IDs or source paths, not media URLs. Keep their
        // punctuation intact until source syntax selects a local or external link.
        rule xref_target() -> &'input str
            = target:$((passthrough_placeholder() / path_char() / [':' | '#']) (!['[' | ' ' | '\t' | '\r' | '\n'] [_])*)
        { target }

        /// Fragment identifier for a `link:` macro.
        rule path_fragment() -> Cow<'input, str>
            = "#" fragment:$(['a'..='z' | 'A'..='Z' | '0'..='9' | '_' | '-']+)
        {
            Cow::Owned(format!("#{fragment}"))
        }

        /// Filesystem path accepted by inline macros.
        ///
        /// ASCII input uses a conservative filename set. Non-ASCII Unicode characters
        /// are accepted unchanged, and `{`/`}` permit `AsciiDoc` attribute substitution.
        rule path() -> Cow<'input, str> = path:$(path_char()+)
        {?
            let inline_state = InlinePreprocessorParserState::new_all_enabled(
                path,
                state.source_view(),
                state.arena,
            );
            let processed = inline_preprocessing::run(path, &state.document_attributes, &inline_state)
            .map_err(|_| {
                tracing::error!("could not preprocess path");
                "could not preprocess path"
            })?;
            for warning in inline_state.drain_warnings() {
                state.add_inline_preprocessor_warning(warning);
            }
            Ok(processed.text)
        }

        /// Filesystem path for an inline media target.
        /// Existing percent escapes and internal spaces are preserved.
        rule media_path() -> Cow<'input, str> = path:$((['A'..='Z' | 'a'..='z'] ":" &['/' | '\\'])? media_path_char() (media_path_char() / internal_media_path_spaces())*)
        {?
            let inline_state = InlinePreprocessorParserState::new_all_enabled(
                path,
                state.source_view(),
                state.arena,
            );
            let processed = inline_preprocessing::run(path, &state.document_attributes, &inline_state)
            .map_err(|_| {
                tracing::error!("could not preprocess media path");
                "could not preprocess media path"
            })?;
            for warning in inline_state.drain_warnings() {
                state.add_inline_preprocessor_warning(warning);
            }
            Ok(processed.text)
        }

        rule path_char() = ['A'..='Z' | 'a'..='z' | '0'..='9' | '{' | '}' | '_' | '-' | '.' | '/' | '\\' | '\u{80}'..='\u{10FFFF}' ]
        rule media_path_char() = path_char() / ['%' | '\'' | '"']
        rule internal_media_path_spaces() = [' ']+ &media_path_char()

        rule source() -> Source<'input>
            = source:
        (
            p:passthrough_placeholder() {
                Source::name(p)
            }
            / u:url() {?
                let interned = state.intern_cow(u);
                Source::from_str_borrowed(interned).map_err(|_| "failed to parse URL")
            }
            / p:path() {?
                let interned = state.intern_cow(p);
                Source::from_str_borrowed(interned).map_err(|_| "failed to parse path")
            }
        )
        { source }

        rule media_source() -> Source<'input>
            = source:
        (
            p:passthrough_placeholder() {
                Source::name(p)
            }
            / u:media_url() {?
                let interned = state.intern_cow(u);
                Source::from_str_borrowed(interned).map_err(|_| "failed to parse media URL")
            }
            / p:media_path() {?
                let interned = state.intern_cow(p);
                Source::from_str_borrowed(interned).map_err(|_| "failed to parse media path")
            }
        )
        { source }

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
