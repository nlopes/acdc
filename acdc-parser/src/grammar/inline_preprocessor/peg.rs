//! Inline preprocessing rules.

use std::{borrow::Cow, cell::RefCell, mem::take};

use crate::{
    DocumentAttributes, InlinePassthrough, PassthroughKind, Position, Substitution, Warning,
    WarningKind,
    document_attribute::{continues_reference_name, starts_reference_name},
    grammar::{
        brackets::escaped_bracket_end, helpers::image_data_uri,
        inline_boundaries::check_constrained_opening_boundary,
    },
    model::substitution::parse_passthrough_substitutions,
};

use super::{
    InlinePreprocessorParserState, PassthroughContext, ProcessedContent, ProcessedKind,
    recognition::{
        constrained_passthrough_close, constrained_passthrough_end, constrained_passthrough_start,
        unprocessed_end,
    },
};

peg::parser! {
    pub(crate) grammar inline_preprocessing(document_attributes: &DocumentAttributes<'input>, state: &InlinePreprocessorParserState<'input>) for str {

        pub(in crate::grammar) rule run() -> ProcessedContent<'input>
            = content:processed_text() {
                let mut source_map = take(&mut *state.source_map.borrow_mut());
                // Mapping is not read during preprocessing, so sort once after all
                // actions finish.
                source_map
                    .replacements
                    .sort_by_key(|replacement| replacement.absolute_start);
                let mut content = content;
                source_map.drop_missing_lines(&state.input.borrow(), &mut content, state.substring_start_offset.get());
                ProcessedContent::new(
                    content,
                    take(&mut *state.passthroughs.borrow_mut()),
                    source_map,
                )
            }

        pub(in crate::grammar::inline_preprocessor) rule content() -> String
            = text:processed_text() { text.into_owned() }

        // Most references produce just one piece. Keep it as-is, and append
        // subsequent pieces in place instead of collecting strings to join.
        rule processed_text() -> Cow<'input, str>
            = output:(first:inlines() { RefCell::new(first) })
            (part:inlines() {
                let mut text = output.borrow_mut();
                if let Cow::Borrowed(first) = *text {
                    let mut joined = String::with_capacity(state.input.borrow().len());
                    joined.push_str(first);
                    *text = Cow::Owned(joined);
                }
                text.to_mut().push_str(&part);
            })* {
                let text = output.into_inner();
                let input = *state.input.borrow();
                if text == input { Cow::Borrowed(input) } else { text }
            }

        pub(in crate::grammar::inline_preprocessor) rule passthrough_content(context: PassthroughContext) -> String
            = parts:(
                span:passthrough_code(context) {?
                    let (source, width) = span;
                    if context != PassthroughContext::Attribute {
                        state.advance(source);
                        return Ok(Cow::Borrowed(source));
                    }
                    let marker = &source[..width];
                    let inner = &source[width..source.len() - width];
                    state.advance_by(width);
                    let content = state.preprocess_passthroughs(inner, PassthroughContext::AttributeCode, document_attributes)?;
                    state.advance_by(width);
                    Ok(Cow::Owned(format!("{marker}{content}{marker}")))
                }
                / source:$(attribute_stem(context)) {?
                    state.preprocess_passthroughs(source, PassthroughContext::AttributeStem, document_attributes).map(Cow::Owned)
                }
                / &"{" text:literal_reference(<stem_reference(context) {}>) { Cow::Owned(text) }
                / text:(escaped_single_plus() / stem_single_plus(context)) adjacent:adjacent_plus(context)? {
                    let mut text = text;
                    if adjacent.is_some() {
                        text.push('+');
                        state.advance_by(1);
                    }
                    Cow::Owned(text)
                }
                / text:$("\\+" !"+") { state.advance(text); Cow::Borrowed(text) }
                / text:escaped_passthrough() { Cow::Owned(text) }
                / text:attribute_macro_pass(context) { Cow::Owned(text) }
                / text:passthrough() { Cow::Owned(text) }
                / source:passthrough_text(context) { Cow::Borrowed(source) }
            )+ {
                let mut output = String::with_capacity(parts.iter().map(|part| part.len()).sum());
                for part in parts {
                    output.push_str(&part);
                }
                output
            }

        rule passthrough_code(context: PassthroughContext) -> (&'input str, usize)
            = &"`" ({? (!context.is_stem()).then_some(()).ok_or("literal formula") })
              span:monospace_pattern() { span }

        // The attribute stage runs after this scan. Keep formula arguments
        // literal through both declaration-time expansion and inline replay.
        rule attribute_stem(context: PassthroughContext)
            = &['l' | 'a' | 's'] ({? matches!(context, PassthroughContext::Attribute | PassthroughContext::AttributeCode)
                  .then_some(()).ok_or("outside an attribute") })
              unescaped_stem_pattern()

        rule stem_reference(context: PassthroughContext)
            = &"{" ({? (context == PassthroughContext::AttributeStem).then_some(()).ok_or("outside a formula") })
              "{" attribute_name_pattern() "\\"? "}"

        rule passthrough_text(context: PassthroughContext) -> &'input str
            = source:$((
                ordinary_text()
                / image_data_pattern()
                / !(attribute_stem(context) / stem_reference(context) / "\\+" / escaped_passthrough_pattern() / stem_plus_before_pass(context) / passthrough_pattern(false) / passthrough_code(context)) [_]
            )+) { state.advance(source); source }

        // A single-plus match consumes its closing boundary. The next
        // character cannot use that same boundary to start a second span.
        rule adjacent_plus(context: PassthroughContext) -> ()
            = "+" !"+" {? context.is_stem().then_some(()).ok_or("outside a formula") }

        rule stem_single_plus(context: PassthroughContext) -> String
            = &"+" !"++" ({? context.is_stem().then_some(()).ok_or("outside a formula") })
              value:single_plus_passthrough(<stem_plus_before_pass(context) / single_plus_pattern(false)>) { value }

        // A complete pass macro is already opaque when plus spans match.
        // Its opening counts as punctuation instead of the letter p.
        rule stem_plus_before_pass(context: PassthroughContext) -> &'input str
            = source:$(start:position!() "+" !['+' | ' ' | '\t'..='\r']
                ({? (context.is_stem() && constrained_passthrough_start(state.input.borrow()[..start].chars().next_back()))
                    .then_some(()).ok_or("single plus in formula") })
                escaped_plus_text() "+" &pass_macro_pattern()) { source }

        // A pass macro is opaque before single-plus processing. Its inner
        // pluses cannot close an escape, and its opening is a word boundary.
        rule escaped_single_plus() -> String
            = "\\" prefix:$("+" !['+' | ' ' | '\t'..='\r'] escaped_plus_text())
              parts:(call:$(pass_macro_pattern()) tail:$(escaped_plus_text()) { (call, tail) })*
              escaped_plus_close() {
                let mut output = state.expand_escaped_passthrough(prefix, document_attributes, false);
                for (call, tail) in parts {
                    output.push_str(&state.extract_pass_macro(call, state.get_position()));
                    output.push_str(tail);
                    state.advance(tail);
                }
                output.push('+');
                state.advance_by(1);
                output
            }

        rule escaped_plus_text()
            = ([^'p' | '+']+ / !(pass_macro_pattern() / escaped_plus_close()) [_])*

        rule escaped_plus_close()
            = end:position!() "+" before_pass:(&pass_macro_pattern() { true } / { false }) {?
                constrained_passthrough_close(&state.input.borrow(), end, before_pass)
                    .then_some(()).ok_or("end of escaped plus")
            }

        rule inlines() -> Cow<'input, str> = quiet!{
            text:(
                inherited_attribute()
                // Run each group only at a possible opening byte. Preserve
                // counter precedence and check escaped passthroughs first.
                / &['{'] value:(counter_reference() / attribute_reference() / escaped_attribute_reference()) { value }
                / &['\\'] value:(escaped_passthrough() / escaped_attribute_reference()) { value }
                / &['a' | 'l' | 's'] value:(unsupported_stem_macro() / stem_macro()) { value }
                / kbd_macro()
                / monospace()
                / passthrough()
            ) { Cow::Owned(text) }
            / source:$(image_data_pattern()) {
                let start = state.get_offset();
                state.advance(source);
                if source.contains('{') {
                    let mut output = String::with_capacity(source.len());
                    state.append_unprotected_text(&mut output, source, start, document_attributes);
                    Cow::Owned(output)
                } else {
                    Cow::Borrowed(source)
                }
            }
            / text:unprocessed_text() { Cow::Borrowed(text) }
        } / expected!("inlines parser failed")

        // Formatting and labels reparse expanded text. Copy inherited values
        // without expanding their references or extracting their passthroughs again.
        rule inherited_attribute() -> String
        = text:#{|input, pos| {
            let absolute = pos + state.substring_start_offset.get();
            // Inherited ranges can extend past trimmed labels; never match zero bytes at EOF.
            match state.attribute_value_ranges.iter().find(|range| pos < input.len() && range.contains(&absolute)) {
                Some(range) => {
                    let end = (range.end - state.substring_start_offset.get()).min(input.len());
                    peg::RuleResult::Matched(end, &input[pos..end])
                }
                None => peg::RuleResult::Failed,
            }
        }} {
            state.advance(text);
            text.into()
        }

        // Check code boundaries before deferring attributes to the nested parse.
        // Earlier attributes still expand before the final code boundary is checked.
        rule monospace() -> String
            = span:monospace_pattern() {?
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
                let result = inline_preprocessing::content(inner, document_attributes, state);
                state.input.replace(saved_input);
                state.substring_start_offset.set(saved_start);
                state.current_offset.set(end);
                result.map(|content| format!("{marker}{content}{marker}"))
                    .map_err(|_| "could not preprocess code content")
            }

        rule kbd_macro() -> String
            = source:$(kbd_macro_pattern()) {?
                state.preprocess_keyboard(source, document_attributes)
            }

        rule unsupported_stem_macro() -> String
            = &['l' | 'a' | 's'] start:position() source:$(unsupported_stem_macro_pattern()) {
                state.recover_stem_substitutions(source, start)
            }

        rule unsupported_stem_macro_pattern()
            = &['l' | 'a' | 's'] &("latexmath:" / "asciimath:" / "stem:") check_macros() (start:position!()
              {? (!state.input.borrow()[..start].ends_with('\\'))
                  .then_some(()).ok_or("escaped STEM macro") })
              ("latexmath" / "asciimath" / "stem") ":"
              ['a'..='z' | 'A'..='Z' | ',' | '+' | '-' | '_']+
              "[" balanced_bracket_content() "]"

        rule stem_macro() -> String
            = source:$(stem_macro_pattern()) {?
                state.preprocess_stem(source, document_attributes)
            }

        /// Recognize unsupported counter references, remove them, and return a warning.
        rule counter_reference() -> String
            = &counter_reference_pattern() start:position!() start_offset:byte_offset() "{"
              counter_type:$("counter2" / "counter") ":"
              name:$(['a'..='z' | 'A'..='Z' | '0'..='9' | '_' | '-']+)
              (":" ['a'..='z' | 'A'..='Z' | '0'..='9']+)?
              "}" end:position!()
            {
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
                    start_offset, end_offset, 0, ProcessedKind::Attribute,
                );
                state.advance_by(end - start);
                String::new()
            }

        rule escaped_attribute_reference() -> String
            = &['\\' | '{'] text:literal_reference(<escaped_attribute_reference_pattern() {}>) { text }

        rule literal_reference(pattern: rule<()>) -> String
            = start:position() source:$(pattern()) {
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
                    location.absolute_start, location.absolute_end, placeholder.len(), ProcessedKind::EscapedAttribute,
                );
                state.pass_found_count.set(index + 1);
                placeholder
            }

        // Escape recognition and the text lookahead must consume the same span.
        // Opening escapes also stay literal when attribute substitutions are disabled.
        rule escaped_attribute_reference_pattern()
            = "\\{" (counter_body_pattern() / attribute_name_pattern()) "}"
            / "\\"? "{" (counter_body_pattern() / attribute_name_pattern()) "\\}"
                {? state.attributes_enabled.get().then_some(()).ok_or("attribute substitutions disabled") }

        rule attribute_reference() -> String
            = &"{" start:position() "{" attribute_name:attribute_name() "}" {
                let location = state.calculate_location(start, attribute_name, 2);
                state.expand_attribute_reference(attribute_name, location, document_attributes)
            }

        rule attribute_name() -> &'input str
            = start:position() attribute_name:$(attribute_name_pattern()) {
                attribute_name
            }

        // Disabled passthroughs are ordinary text: neither extraction nor its
        // lookahead may hide references from the enclosing attribute stage.
        rule check_macros() = {? state.macros_enabled.then_some(()).ok_or("macros disabled") }

        rule escaped_passthrough() -> String
            = &"\\" check_macros() expanded:("\\" source:$(pass_macro_pattern()) {
                let start = state.get_offset();
                let expanded = state.extract_single_passthroughs(source, start + 1, document_attributes);
                state.current_offset.set(start + source.len() + 1);
                format!("\\{expanded}")
            }
            / "\\" source:$("+++" (!"+++" [_])+ "+++") {
                state.expand_escaped_passthrough(source, document_attributes, true)
            }
            / "\\" source:$("++" (!"++" [_])+ "++") {
                state.expand_escaped_passthrough(source, document_attributes, true)
            }
            / "\\" source:single_plus_pattern(true) {
                state.expand_escaped_passthrough(source, document_attributes, false)
            }) { expanded }

        rule passthrough() -> String = quiet!{
            &['+' | 'p'] &("+" / "pass:") check_macros() text:(triple_plus_passthrough() / double_plus_passthrough() / single_plus_passthrough(<single_plus_pattern(false)>) / pass_macro()) { text }
        } / expected!("passthrough parser failed")

        rule single_plus_passthrough(pattern: rule<&'input str>) -> String
        = start:position() source:pattern()
        {
            let content = &source[1..source.len() - 1];
            let location = state.calculate_location(start, content, 2);
            state.passthroughs.borrow_mut().push(InlinePassthrough {
                attribute_fragments: Box::default(),
                text: Some(content.into()),
                substitutions: vec![Substitution::SpecialChars],
                location: location.clone(),
                kind: PassthroughKind::Single,
            });
            let new_content = format!("\u{FFFD}\u{FFFD}\u{FFFD}{}\u{FFFD}\u{FFFD}\u{FFFD}", state.pass_found_count.get());
            state.source_map.borrow_mut().add_replacement(
                location.absolute_start,
                location.absolute_end,
                new_content.len(),
                ProcessedKind::Passthrough,
            );
            state.pass_found_count.set(state.pass_found_count.get() + 1);
            new_content
        }

        rule double_plus_passthrough() -> String
            = start:position() "++" content:$((!"++" [_])+) "++" {
                let location = state.calculate_location(start, content, 4);
                state.passthroughs.borrow_mut().push(InlinePassthrough {
                attribute_fragments: Box::default(),
                    text: Some(content.into()),
                    // Converters apply special-character substitution to single and double passthroughs.
                    substitutions: vec![Substitution::SpecialChars].into_iter().collect(),
                    location: location.clone(),
                    kind: PassthroughKind::Double,
                });
                let new_content = format!("\u{FFFD}\u{FFFD}\u{FFFD}{}\u{FFFD}\u{FFFD}\u{FFFD}", state.pass_found_count.get());
                let original_span = location.absolute_end - location.absolute_start;
                state.source_map.borrow_mut().add_replacement(
                    location.absolute_start,
                    location.absolute_end,
                    new_content.len(),
                    ProcessedKind::Passthrough,
                );
                state.pass_found_count.set(state.pass_found_count.get() + 1);
                new_content
            }

        rule triple_plus_passthrough() -> String
            = start:position() "+++" content:$((!"+++" [_])+) "+++" {
                let location = state.calculate_location(start, content, 6);
                state.passthroughs.borrow_mut().push(InlinePassthrough {
                attribute_fragments: Box::default(),
                    text: Some(content.into()),
                    substitutions: Vec::new(),
                    location: location.clone(),
                    kind: PassthroughKind::Triple,
                });
                let new_content = format!("\u{FFFD}\u{FFFD}\u{FFFD}{}\u{FFFD}\u{FFFD}\u{FFFD}", state.pass_found_count.get());
                let original_span = location.absolute_end - location.absolute_start;
                state.source_map.borrow_mut().add_replacement(
                    location.absolute_start,
                    location.absolute_end,
                    new_content.len(),
                    ProcessedKind::Passthrough,
                );
                state.pass_found_count.set(state.pass_found_count.get() + 1);
                new_content
            }

        // A macro with a target and a complete label owns its closing
        // bracket. Literal brackets and targetless macros keep the usual
        // passthrough boundary.
        rule attribute_macro_pass(context: PassthroughContext) -> String
            = &"pass:" ({? (context == PassthroughContext::Attribute).then_some(()).ok_or("outside an attribute") })
              start:position() full:$("pass:" names:$((substitution_value() ** ",")) "["
                ("link:" / "mailto:" / "image:" / "anchor:") [^'[' | ']' | ' ' | '\t' | '\r' | '\n']+
                "[" check_macro_profile(names) balanced_bracket_content() "]" "]") {
                state.extract_pass_macro(full, start)
            }

        rule check_macro_profile(names: &str)
            = {? parse_passthrough_substitutions(names, "inline passthrough")
                .is_ok_and(|stages| stages.contains(&Substitution::Macros))
                .then_some(()).ok_or("macros disabled") }

        rule pass_macro() -> String
        = start:position() full:$(pass_macro_pattern()) {
            state.extract_pass_macro(full, start)
            }

        // An escaped closing bracket belongs to the content, even after another
        // backslash. Share this boundary with extraction and its lookaheads.
        rule pass_macro_pattern()
            = "pass:" (substitution_value() ** ",") "[" ("\\]" / [^']'])* "]"

        rule substitution_value() -> &'input str
            = $(['a'..='z' | 'A'..='Z' | '0'..='9' | '_']+)

        rule ordinary_text()
            = #{|input, start| {
                let end = unprocessed_end(input, start);
                if end > start { peg::RuleResult::Matched(end, ()) } else { peg::RuleResult::Failed }
            }}

        rule unprocessed_text() -> &'input str
            = text:$((
                ordinary_text()
                / stem_literal_pattern()
                /
                !(image_data_pattern() / unsupported_stem_macro_pattern() / stem_macro_pattern() / escaped_passthrough_pattern() / escaped_attribute_reference_pattern() / passthrough_pattern(false) / counter_reference_pattern() / attribute_reference_pattern() / kbd_macro_pattern() / monospace_pattern()) [_]
            )+) {
                state.advance(text);
                text
            }

        // Plus signs in a base64 payload are data, even in pairs or triples.
        rule image_data_pattern() = "image:" check_macros() #{image_data_uri}

        // Copy simple formulas with the surrounding text to avoid extra allocations.
        // Formulas with passthroughs use the normal extraction rules instead.
        rule stem_literal_pattern()
            = source:$(stem_macro_pattern())
              {? (!source.contains(['+', '`']) && !source.contains("pass:"))
                  .then_some(()).ok_or("STEM content needs passthrough extraction") }

        rule stem_macro_pattern()
            = &['l' | 'a' | 's'] &("latexmath:[" / "asciimath:[" / "stem:[") (check_macros()
              {? state.attributes_enabled.get().then_some(()).ok_or("STEM attributes already protected") })
              unescaped_stem_pattern()

        rule unescaped_stem_pattern()
            = (start:position!()
              {? (!state.input.borrow()[..start].ends_with('\\'))
                  .then_some(()).ok_or("escaped STEM macro") })
              ("latexmath" / "asciimath" / "stem") ":["
              (escaped_passthrough_pattern() / stem_plus_before_pass(PassthroughContext::Stem) / passthrough_pattern(false)
                / "\\\\" / "\\" ['[' | ']'] / [^(']' | '\\' | '+' | 'p')]+ / "\\" / ['+' | 'p'])* "]"

        /// Pattern for counter references: {counter:name} or {counter:name:initial} or {counter2:...}
        rule counter_reference_pattern()
            = "{" counter_body_pattern() "}"
              {? state.attributes_enabled.get().then_some(()).ok_or("attribute substitutions disabled") }

        rule counter_body_pattern()
            = ("counter2" / "counter") ":" ['a'..='z' | 'A'..='Z' | '0'..='9' | '_' | '-']+
              (":" ['a'..='z' | 'A'..='Z' | '0'..='9']+)?

        rule attribute_reference_pattern() = "{" attribute_name_pattern() "}"

        // As in Asciidoctor, a name starts with a word character and continues
        // with word characters and `-`.
        rule attribute_name_pattern()
            = [c if starts_reference_name(c, document_attributes.reference_mode())]
              [c if continues_reference_name(c, document_attributes.reference_mode())]*

        rule kbd_macro_pattern() = "kbd:[" balanced_bracket_content() "]"

        rule balanced_bracket_content()
            = #{|input, start| match escaped_bracket_end(input, start) {
                Some(end) => peg::RuleResult::Matched(end, ()),
                None => peg::RuleResult::Failed,
            }}

        rule monospace_pattern() -> (&'input str, usize)
            = text:$(&"``" (attributes_before_quotes() / unescaped_code_start())
                "``" (!"``" [_])+ "``") { (text, 2) }
            / text:$(&"`" (attributes_before_quotes()
                "`" [^('`' | ' ' | '\t' | '\n')] [^'`']* "`"
              / unescaped_code_start()
                (start:position!() {? check_constrained_opening_boundary(start, state.input.borrow().as_bytes(), None, b'`')
                    .then_some(()).ok_or("code opening boundary") })
                "`" ![' ' | '\t'..='\r'] [_]
                (!monospace_close() [_])* monospace_close())) { (text, 1) }

        rule attributes_before_quotes()
            = {? (!state.defer_monospace).then_some(()).ok_or("attributes precede quotes") }

        rule unescaped_code_start()
            = start:position!() {? (!state.input.borrow()[..start].trim_end_matches('`').ends_with('\\'))
                .then_some(()).ok_or("escaped code delimiter") }

        // Skip invalid closing candidates so passthroughs stay inside the code
        // scope selected by the inline parser. Lookahead uses this same rule.
        rule monospace_close()
            = close:position!() "`" after:position!() {?
                let input = state.input.borrow();
                let trailing_space = input.as_bytes().get(close.saturating_sub(1))
                    .is_some_and(|byte| matches!(byte, b' ' | b'\t'..=b'\r'));
                let valid_follow = input[after..].chars().next()
                    .is_none_or(|ch| !ch.is_alphanumeric() && !matches!(ch, '_' | '`' | '\'' | '"'));
                (!trailing_space && valid_follow).then_some(()).ok_or("code closing boundary")
            }

        // Extraction and lookahead must reject the same candidates without advancing
        // source offsets, so invalid spans leave references and later pluses visible.
        rule single_plus_pattern(escaped: bool) -> &'input str
        = source:#{|input, position| {
            let previous = input[..position].chars().next_back();
            // An explicit escape bypasses the opening context, even after a word;
            // content edges and the closing boundary still determine its extent.
            if input.as_bytes().get(position) != Some(&b'+')
                || (!escaped && !constrained_passthrough_start(previous))
            {
                return peg::RuleResult::Failed;
            }
            match constrained_passthrough_end(input, position) {
                Some(end) => peg::RuleResult::Matched(end + 1, &input[position..=end]),
                None => peg::RuleResult::Failed,
            }
        }} { source }

        rule passthrough_pattern(escaped: bool) = &['+' | 'p'] &("+" / "pass:") check_macros() (
        "+++" (!("+++") [_])+ "+++" /
        "++" (!("++") [_])+ "++" /
        single_plus_pattern(escaped) /
        pass_macro_pattern())

        rule escaped_passthrough_pattern() = "\\" passthrough_pattern(true)

        rule ANY() = [_]

        rule position() -> Position = { state.get_position() }

        rule byte_offset() -> usize = { state.get_offset() }
    }
}
