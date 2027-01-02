//! Inline preprocessing state and source mapping.

mod peg;
mod recognition;

use recognition::{constrained_passthrough_end, constrained_passthrough_start};

pub(crate) use peg::inline_preprocessing;
pub(super) use recognition::has_stem_substitution_list;

pub(super) fn unchanged(text: &str) -> bool {
    recognition::unprocessed_end(text, 0) == text.len()
}

/// Return the index text and byte length, even if the index overflows `usize`.
pub(super) fn passthrough_marker(text: &str) -> Option<(&str, usize)> {
    const FENCE: &str = "���";
    let tail = text.strip_prefix(FENCE)?;
    let digits = tail.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 || !tail[digits..].starts_with(FENCE) {
        return None;
    }
    Some((&tail[..digits], FENCE.len() * 2 + digits))
}

pub(crate) fn passthrough_markers(text: &str) -> impl Iterator<Item = (Range<usize>, usize)> + '_ {
    text.match_indices('�').filter_map(|(start, _)| {
        let (digits, len) = passthrough_marker(&text[start..])?;
        if digits != "0" && digits.starts_with('0') {
            return None;
        }
        Some((start..start + len, digits.parse().ok()?))
    })
}

use bumpalo::Bump;
use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    mem::take,
    ops::Range,
};

use crate::{
    DocumentAttributes, Error, InlinePassthrough, Location, PassthroughKind, Position,
    SourceLocation, Substitution, Warning, WarningKind,
    document_attribute::{AttributeMissingPolicy, reference_name_len},
    grammar::{source::SourceView, utf8_utils::RoundDirection},
    model::substitution::{
        SubstitutionPlan, parse_passthrough_substitutions, resolve_stem_passthrough,
    },
    warning::WarningCollection,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum PassthroughContext {
    Attribute,
    AttributeCode,
    AttributeStem,
    Stem,
}

impl PassthroughContext {
    fn is_stem(self) -> bool {
        matches!(self, Self::Stem | Self::AttributeStem)
    }
}

pub(crate) fn attribute_passthroughs<'a>(
    text: &'a str,
    substitutions: &[Substitution],
    attributes: &DocumentAttributes<'a>,
    arena: &'a Bump,
) -> Option<(ProcessedContent<'a>, Option<String>)> {
    if !substitutions.contains(&Substitution::Macros) {
        return None;
    }
    let may_have_stem = substitutions.contains(&Substitution::Attributes)
        && text.contains('{')
        && text.contains(":[");
    if !may_have_stem && !text.contains('+') && !text.contains("pass:") {
        return None;
    }
    let state =
        InlinePreprocessorParserState::new(text, SourceView::local(text), arena, true, false);
    let scanned = inline_preprocessing::passthrough_content(
        text,
        attributes,
        &state,
        PassthroughContext::Attribute,
    )
    .ok()?;
    let warnings = state.drain_warnings();
    let passthroughs = state.passthroughs.into_inner();
    // Escaping a single plus can change the text without leaving a marker.
    if passthroughs.is_empty() && scanned == text {
        return None;
    }
    // The local scan has no document coordinates. Report recovery once at
    // the declaration, after the document grammar accepts the assignment.
    let warning = warnings
        .into_iter()
        .map(|warning| warning.kind.to_string())
        .reduce(|mut messages, message| {
            messages.push('\n');
            messages.push_str(&message);
            messages
        });
    Some((
        ProcessedContent::new(scanned.into(), passthroughs, state.source_map.into_inner()),
        warning,
    ))
}

/// Parser state for the inline preprocessor.
///
/// Uses `Cell` for simple values and `RefCell` for collections to support
/// interior mutability within PEG action blocks.
///
/// Position tracking uses `LineMap` (immutable, O(log n) lookups) instead of
/// incremental `PositionTracker` - we only maintain the byte offset and compute
/// line/column on demand.
#[derive(Debug)]
pub(crate) struct InlinePreprocessorParserState<'a> {
    pass_found_count: Cell<usize>,
    pub(super) passthroughs: RefCell<Vec<InlinePassthrough<'a>>>,
    /// Current byte offset in the full document input.
    pub(crate) current_offset: Cell<usize>,
    /// Stable input and its local or document-wide coordinate context.
    source: SourceView<'a>,
    /// Arena for interning synthesized passthrough strings produced during
    /// preprocessing (character-replacement expansions, escape-stripped text).
    pub(crate) arena: &'a Bump,
    pub(super) source_map: RefCell<SourceMap>,
    /// The substring currently being parsed.
    pub(crate) input: RefCell<&'a str>,
    substring_start_offset: Cell<usize>,
    /// Warnings collected during PEG parsing for post-parse emission.
    /// Uses `RefCell` for interior mutability in PEG action blocks.
    pub(crate) warnings: RefCell<WarningCollection>,
    /// Whether macro substitutions are enabled for this block.
    /// When `false`, `pass:[]` macros are not extracted by the preprocessor.
    macros_enabled: bool,
    /// Whether attribute substitutions are enabled in the current context.
    /// When `false`, `{attribute}` references are not expanded by the preprocessor.
    pub(crate) attributes_enabled: Cell<bool>,
    pub(super) defer_monospace: bool,
    pub(super) attribute_value_ranges: Vec<Range<usize>>,
}

impl<'a> InlinePreprocessorParserState<'a> {
    /// Create a new inline preprocessor state.
    ///
    /// # Arguments
    /// * `input` - The substring to parse
    /// * `source` - Stable input and its position context
    /// * `arena` - Arena for interning synthesized strings
    /// * `macros_enabled` - Whether macro substitutions are active
    /// * `attributes_enabled` - Whether attribute substitutions are active
    pub(super) fn new(
        input: &'a str,
        source: SourceView<'a>,
        arena: &'a Bump,
        macros_enabled: bool,
        attributes_enabled: bool,
    ) -> Self {
        Self {
            pass_found_count: Cell::new(0),
            passthroughs: RefCell::new(Vec::new()),
            current_offset: Cell::new(0),
            source,
            arena,
            source_map: RefCell::new(SourceMap::default()),
            input: RefCell::new(input),
            substring_start_offset: Cell::new(0),
            warnings: RefCell::default(),
            macros_enabled,
            attributes_enabled: Cell::new(attributes_enabled),
            defer_monospace: true,
            attribute_value_ranges: Vec::new(),
        }
    }

    /// Create a new state with all substitutions enabled (macros + attributes).
    pub(super) fn new_all_enabled(input: &'a str, source: SourceView<'a>, arena: &'a Bump) -> Self {
        Self::new(input, source, arena, true, true)
    }

    fn recover_stem_substitutions(&self, source: &'a str, start: Position) -> String {
        let location = self.calculate_location(start, source, 0);
        self.add_warning(Warning::new(
            WarningKind::ContentRecovery {
                message: "Inline STEM substitution lists are not supported. Source is preserved."
                    .into(),
            },
            Some(self.source_location_for(location.absolute_start, location.absolute_end)),
        ));
        let placeholder = format!("���{}���", self.pass_found_count.get());
        self.source_map.borrow_mut().add_replacement(
            location.absolute_start,
            location.absolute_end,
            placeholder.len(),
            ProcessedKind::Passthrough,
        );
        self.passthroughs.borrow_mut().push(InlinePassthrough {
            attribute_fragments: Box::default(),
            text: Some(source.into()),
            substitutions: vec![Substitution::SpecialChars],
            location,
            kind: PassthroughKind::Triple,
        });
        self.pass_found_count.set(self.pass_found_count.get() + 1);
        placeholder
    }

    fn preprocess_keyboard(
        &self,
        source: &'a str,
        document_attributes: &DocumentAttributes<'a>,
    ) -> Result<String, &'static str> {
        let body = source
            .get(5..source.len() - 1)
            .ok_or("invalid keyboard source")?;
        let end = self.get_offset() + source.len();
        self.advance_by(5);
        // Scope extraction to this body so literal plus keys cannot open a
        // passthrough across adjacent keyboard macros. Attributes still expand.
        let saved_input = self.input.replace(body);
        let saved_start = self.substring_start_offset.replace(self.get_offset());
        let result = if body.is_empty() {
            Ok(String::new())
        } else {
            inline_preprocessing::content(body, document_attributes, self)
        };
        self.input.replace(saved_input);
        self.substring_start_offset.set(saved_start);
        self.current_offset.set(end);
        result
            .map(|body| format!("kbd:[{body}]"))
            .map_err(|_| "could not preprocess keyboard content")
    }

    fn preprocess_stem(
        &self,
        source: &'a str,
        attributes: &DocumentAttributes<'a>,
    ) -> Result<String, &'static str> {
        let first = self.passthroughs.borrow().len();
        let text = self.preprocess_passthroughs(source, PassthroughContext::Stem, attributes)?;
        for pass in self.passthroughs.borrow_mut().iter_mut().skip(first) {
            resolve_stem_passthrough(pass, attributes);
        }
        Ok(text)
    }

    fn preprocess_passthroughs(
        &self,
        source: &'a str,
        context: PassthroughContext,
        document_attributes: &DocumentAttributes<'a>,
    ) -> Result<String, &'static str> {
        // Keep replacements local to the span and use the enclosing source map.
        let end = self.get_offset() + source.len();
        let saved_input = self.input.replace(source);
        let saved_start = self.substring_start_offset.replace(self.get_offset());
        let saved_attributes = self.attributes_enabled.replace(false);
        let result =
            inline_preprocessing::passthrough_content(source, document_attributes, self, context);
        self.attributes_enabled.set(saved_attributes);
        self.input.replace(saved_input);
        self.substring_start_offset.set(saved_start);
        self.current_offset.set(end);
        result.map_err(|_| "could not extract nested passthroughs")
    }

    /// Set the initial position for parsing a substring within the document.
    pub(super) fn set_initial_position(&self, absolute_offset: usize) {
        self.substring_start_offset.set(absolute_offset);
        self.current_offset.set(absolute_offset);
    }

    /// Get current position using `LineMap` lookup.
    fn get_position(&self) -> Position {
        self.source.position(self.current_offset.get())
    }

    /// Get current byte offset.
    fn get_offset(&self) -> usize {
        self.current_offset.get()
    }

    /// Advance offset by string length (bytes).
    fn advance(&self, s: &str) {
        self.current_offset.set(self.current_offset.get() + s.len());
    }

    /// Advance offset by a fixed byte count.
    fn advance_by(&self, n: usize) {
        self.current_offset.set(self.current_offset.get() + n);
    }

    /// Collect a warning for post-parse emission. Deduplicates by value.
    pub(crate) fn add_warning(&self, warning: Warning) {
        self.warnings.borrow_mut().push_unique_from(warning, 0);
    }

    /// Build an inclusive diagnostic span from a half-open source range.
    fn source_location_for(&self, start_offset: usize, end_offset: usize) -> SourceLocation {
        let end_offset = if start_offset < end_offset {
            self.source.step(end_offset, RoundDirection::Backward)
        } else {
            start_offset
        };
        let start = self.source.position(start_offset);
        let end = self.source.position(end_offset);
        SourceLocation {
            file: None,
            location: Location {
                absolute_start: start_offset,
                absolute_end: end_offset,
                start,
                end,
            },
        }
    }

    /// Drain collected warnings (for transfer to main `ParserState`).
    pub(super) fn drain_warnings(&self) -> Vec<Warning> {
        take(&mut *self.warnings.borrow_mut()).into_vec()
    }

    fn extract_pass_macro(&self, full: &'a str, start: Position) -> String {
        let subs_end = full[5..].find('[').unwrap_or(0);
        let subs_str = &full[5..5 + subs_end];
        let content = &full[5 + subs_end + 1..full.len() - 1];
        let location = self.calculate_location(start, full, 0);
        let (content, substitutions, kind) =
            match parse_passthrough_substitutions(subs_str, "inline passthrough") {
                Ok(substitutions) => (content, substitutions, PassthroughKind::Macro),
                Err(message) => {
                    self.add_warning(Warning::new(
                        WarningKind::ContentRecovery {
                            message: message.into(),
                        },
                        Some(
                            self.source_location_for(
                                location.absolute_start,
                                location.absolute_end,
                            ),
                        ),
                    ));
                    // Protect the complete source, including bracket escapes and nested macros.
                    (
                        full,
                        vec![Substitution::SpecialChars],
                        PassthroughKind::Triple,
                    )
                }
            };
        let placeholder = format!("���{}���", self.pass_found_count.get());
        self.source_map.borrow_mut().add_replacement(
            location.absolute_start,
            location.absolute_end,
            placeholder.len(),
            ProcessedKind::Passthrough,
        );
        self.passthroughs.borrow_mut().push(InlinePassthrough {
            attribute_fragments: Box::default(),
            text: Some(content.into()),
            substitutions,
            location,
            kind,
        });
        self.pass_found_count.set(self.pass_found_count.get() + 1);
        placeholder
    }

    fn expand_escaped_passthrough(
        &self,
        source: &'a str,
        document_attributes: &DocumentAttributes<'a>,
        extract_single_passthroughs: bool,
    ) -> String {
        let escape_start = self.get_offset();
        let source_start = escape_start + 1;
        // Escaping `++` or `+++` skips that match, but the remaining pluses still
        // enter the constrained single-plus passthrough pass.
        let expanded = if extract_single_passthroughs {
            self.extract_single_passthroughs(source, source_start, document_attributes)
        } else {
            let mut output = String::with_capacity(source.len());
            self.append_unprotected_text(&mut output, source, source_start, document_attributes);
            output
        };

        self.source_map.borrow_mut().add_replacement(
            escape_start,
            source_start,
            0,
            ProcessedKind::Escape,
        );
        self.advance_by(source.len() + 1);
        expanded
    }

    fn extract_single_passthroughs(
        &self,
        source: &'a str,
        source_start: usize,
        document_attributes: &DocumentAttributes<'a>,
    ) -> String {
        let mut output = String::with_capacity(source.len());
        let mut copied_until = 0;

        // Visit each `+` once; those inside an extracted passthrough are skipped.
        for (start, _) in source.match_indices('+') {
            if start < copied_until {
                continue;
            }
            let previous = if start == 0 {
                self.source.previous_char(source_start.saturating_sub(1))
            } else {
                source[..start].chars().next_back()
            };
            if !constrained_passthrough_start(previous) {
                continue;
            }

            let Some(end) = constrained_passthrough_end(source, start) else {
                continue;
            };

            self.append_unprotected_text(
                &mut output,
                &source[copied_until..start],
                source_start + copied_until,
                document_attributes,
            );

            let content = &source[start + 1..end];
            let location = self.location_from_offsets(source_start + start, source_start + end + 1);
            self.passthroughs.borrow_mut().push(InlinePassthrough {
                attribute_fragments: Box::default(),
                text: Some(content.into()),
                substitutions: vec![Substitution::SpecialChars],
                location: location.clone(),
                kind: PassthroughKind::Single,
            });
            let placeholder = format!(
                "\u{FFFD}\u{FFFD}\u{FFFD}{}\u{FFFD}\u{FFFD}\u{FFFD}",
                self.pass_found_count.get()
            );
            self.source_map.borrow_mut().add_replacement(
                location.absolute_start,
                location.absolute_end,
                placeholder.len(),
                ProcessedKind::Passthrough,
            );
            self.pass_found_count.set(self.pass_found_count.get() + 1);
            output.push_str(&placeholder);

            copied_until = end + 1;
        }

        self.append_unprotected_text(
            &mut output,
            &source[copied_until..],
            source_start + copied_until,
            document_attributes,
        );
        output
    }

    fn append_unprotected_text(
        &self,
        output: &mut String,
        source: &'a str,
        source_start: usize,
        document_attributes: &DocumentAttributes<'a>,
    ) {
        if !self.attributes_enabled.get() {
            output.push_str(source);
            return;
        }

        let mut copied_until = 0;
        // Visit each `{` once; those inside an expanded reference are skipped.
        for (start, _) in source.match_indices('{') {
            if start < copied_until {
                continue;
            }
            let name_len = reference_name_len(&source[start + 1..]);
            let end = start + name_len + 2;
            if name_len == 0 || source.as_bytes().get(end - 1) != Some(&b'}') {
                continue;
            }
            let name = &source[start + 1..end - 1];

            output.push_str(&source[copied_until..start]);
            let location = self.location_from_offsets(source_start + start, source_start + end);
            output.push_str(&self.expand_attribute_reference(name, location, document_attributes));
            copied_until = end;
        }
        output.push_str(&source[copied_until..]);
    }

    fn expand_attribute_reference(
        &self,
        attribute_name: &str,
        location: Location,
        document_attributes: &DocumentAttributes<'a>,
    ) -> String {
        if !self.attributes_enabled.get() {
            return format!("{{{attribute_name}}}");
        }

        // Built-in replacement values bypass inline parsing so `+` and `*` stay literal.
        // Explicit overrides follow the ordinary attribute substitution order.
        // https://docs.asciidoctor.org/asciidoc/latest/attributes/character-replacement-ref/
        let is_builtin_replacement = matches!(
            attribute_name,
            "lt" | "gt"
                | "amp"
                | "plus"
                | "pp"
                | "cpp"
                | "cxx"
                | "asterisk"
                | "backtick"
                | "caret"
                | "tilde"
                | "vbar"
                | "startsb"
                | "endsb"
                | "backslash"
                | "two-colons"
                | "two-semicolons"
                | "apos"
                | "quot"
        ) && !document_attributes.is_explicit(attribute_name);

        let Some(resolved) = document_attributes.get(attribute_name) else {
            let policy = AttributeMissingPolicy::from_attributes(document_attributes);
            match policy {
                AttributeMissingPolicy::Skip => {}
                AttributeMissingPolicy::Warn => self.add_warning(Warning::new(
                    WarningKind::MissingAttribute {
                        name: attribute_name.to_owned(),
                    },
                    Some(self.source_location_for(location.absolute_start, location.absolute_end)),
                )),
                AttributeMissingPolicy::Drop | AttributeMissingPolicy::DropLine => {
                    let kind = ProcessedKind::Missing(policy);
                    self.source_map.borrow_mut().add_replacement(
                        location.absolute_start,
                        location.absolute_end,
                        0,
                        kind,
                    );
                    return String::new();
                }
            }
            return format!("{{{attribute_name}}}");
        };

        if (is_builtin_replacement || !resolved.inline_fragments().is_empty())
            && let Some(value) = resolved.as_str()
        {
            let absolute_start = location.absolute_start;
            let absolute_end = location.absolute_end;
            self.passthroughs.borrow_mut().push(InlinePassthrough {
                attribute_fragments: resolved.inline_fragments().into(),
                text: Some(std::borrow::Cow::Borrowed(
                    self.arena.alloc_str(value.as_ref()),
                )),
                substitutions: Vec::new(),
                location,
                kind: PassthroughKind::AttributeRef,
            });
            let placeholder = format!(
                "\u{FFFD}\u{FFFD}\u{FFFD}{}\u{FFFD}\u{FFFD}\u{FFFD}",
                self.pass_found_count.get()
            );
            self.source_map.borrow_mut().add_replacement(
                absolute_start,
                absolute_end,
                placeholder.len(),
                ProcessedKind::AttributePassthrough,
            );
            self.pass_found_count.set(self.pass_found_count.get() + 1);
            return placeholder;
        }

        let mut value = String::new();
        let _ = resolved.write_text(&mut value);
        let raw = resolved.text_fragments();
        let kind = if document_attributes.is_document_value(attribute_name) {
            ProcessedKind::DocumentAttribute(raw.into())
        } else if raw.is_empty() {
            ProcessedKind::Attribute
        } else {
            ProcessedKind::RawAttribute(raw.into())
        };
        self.source_map.borrow_mut().add_replacement(
            location.absolute_start,
            location.absolute_end,
            value.len(),
            kind,
        );
        value
    }

    fn location_from_offsets(&self, absolute_start: usize, absolute_end: usize) -> Location {
        Location {
            absolute_start,
            absolute_end,
            start: self.source.position(absolute_start),
            end: self.source.position(absolute_end),
        }
    }

    /// Calculate location for a matched construct.
    ///
    /// Advances the offset by `content.len() + padding` and returns a Location
    /// spanning from the current position to the new position.
    fn calculate_location(&self, start: Position, content: &str, padding: usize) -> Location {
        let absolute_start = self.get_offset();
        self.advance(content);
        self.advance_by(padding);
        Location {
            absolute_start,
            absolute_end: self.get_offset(),
            start,
            end: self.get_position(),
        }
    }
}

#[derive(Debug)]
pub(crate) struct ProcessedContent<'a> {
    pub(crate) text: Cow<'a, str>,
    pub(crate) passthroughs: Vec<InlinePassthrough<'a>>,
    pub(super) source_map: SourceMap,
    pub(super) attribute_substitutions: SubstitutionPlan,
    pub(super) has_empty_passthrough: bool,
}

impl<'a> ProcessedContent<'a> {
    pub(super) fn new(
        text: Cow<'a, str>,
        passthroughs: Vec<InlinePassthrough<'a>>,
        source_map: SourceMap,
    ) -> Self {
        // All nested spans and labels share this typography decision.
        let has_empty_passthrough = passthroughs
            .iter()
            .any(|pass| pass.text.as_deref() == Some(""));
        Self {
            text,
            passthroughs,
            source_map,
            attribute_substitutions: SubstitutionPlan::default(),
            has_empty_passthrough,
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct Replacement {
    pub(in crate::grammar) absolute_start: usize,
    pub(in crate::grammar) absolute_end: usize,
    pub(in crate::grammar) byte_len: usize,
    processed_end: Option<i32>,
    pub(in crate::grammar) kind: ProcessedKind,
}

#[derive(Debug, Clone, Default)]
pub(super) struct SourceMap {
    pub(in crate::grammar) replacements: Vec<Replacement>,
    origin: Option<Box<SourceMapOrigin>>,
}

#[derive(Debug, Clone)]
struct SourceMapOrigin {
    map: SourceMap,
    offset: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ProcessedKind {
    Attribute,
    // Declaration values have a character-escaping stage before body expansion.
    DocumentAttribute(Box<[crate::model::AttributeTextFragment]>),
    RawAttribute(Box<[crate::model::AttributeTextFragment]>),
    AttributePassthrough,
    EscapedAttribute,
    Escape,
    /// Removed leading whitespace maps to the first retained byte.
    Indentation,
    /// Temporary marker consumed when the inline pass finishes.
    Missing(AttributeMissingPolicy),
    DroppedLine,
    Passthrough,
}

impl ProcessedKind {
    pub(super) const fn is_reference(&self) -> bool {
        self.is_attribute() || matches!(self, Self::AttributePassthrough | Self::EscapedAttribute)
    }

    pub(super) const fn is_attribute(&self) -> bool {
        matches!(
            self,
            Self::Attribute | Self::DocumentAttribute(_) | Self::RawAttribute(_)
        )
    }
}

/// Convert usize to i32, logging on overflow.
fn to_signed(value: usize, context: &str) -> Result<i32, Error> {
    i32::try_from(value).map_err(|e| {
        tracing::error!(value, context, error = %e, "position overflow");
        Error(crate::error::Detail::TryFromIntError(e))
    })
}

/// Convert i32 back to usize, logging on underflow.
fn to_unsigned(value: i32, context: &str) -> Result<usize, Error> {
    usize::try_from(value).map_err(|e| {
        tracing::error!(value, context, error = %e, "negative position");
        Error(crate::error::Detail::TryFromIntError(e))
    })
}

impl SourceMap {
    pub(in crate::grammar) fn dropped_line(&self) -> bool {
        self.replacements
            .iter()
            .any(|r| r.kind == ProcessedKind::DroppedLine)
    }

    // A formatted reference can produce several nodes. Record the cumulative
    // length change once so each node can locate its replacement directly.
    fn finish(&mut self, input: &str, text: &mut Cow<'_, str>, base: usize) {
        self.replacements.sort_by_key(|rep| rep.absolute_start);
        self.drop_missing_lines(input, text, base);

        let mut original = 0;
        let mut processed = 0;
        for rep in &mut self.replacements {
            // Only index the ordered, disjoint prefix. Any overlapping edits
            // still use the same forward walk as a map under construction.
            let Some(gap) = rep.absolute_start.checked_sub(original) else {
                break;
            };
            processed += gap + rep.byte_len;
            let Ok(end) = i32::try_from(processed) else {
                break;
            };
            rep.processed_end = Some(end);
            original = rep.absolute_end;
        }
    }

    /// Drop complete lines after passthrough recognition. Walk the sorted
    /// replacements once so earlier expansions still map to their source.
    fn drop_missing_lines(&mut self, input: &str, text: &mut Cow<'_, str>, base: usize) {
        if !self
            .replacements
            .iter()
            .any(|r| matches!(r.kind, ProcessedKind::Missing(_)))
        {
            return;
        }

        let mut output = String::new();
        let mut replacements = take(&mut self.replacements).into_iter().peekable();
        let mut original = base;
        let mut processed = 0;
        let mut lines = input.split_inclusive('\n');
        while let Some(line) = lines.next() {
            let mut end = original + line.len();
            let mut len = line.len();
            let first = self.replacements.len();
            let mut missing = None;
            while let Some(mut rep) = replacements.next_if(|r| r.absolute_start < end) {
                // A multiline passthrough is a single token in the processed text.
                while end < rep.absolute_end {
                    let Some(next) = lines.next() else { break };
                    end += next.len();
                    len += next.len();
                }
                len = len + rep.byte_len - (rep.absolute_end - rep.absolute_start);
                if let ProcessedKind::Missing(policy) = rep.kind {
                    missing = Some(policy);
                    rep.kind = ProcessedKind::Attribute;
                }
                self.replacements.push(rep);
            }
            let expanded = &text[processed..processed + len];
            if missing == Some(AttributeMissingPolicy::DropLine)
                || (missing.is_some() && matches!(expanded, "" | "\n"))
            {
                self.replacements.truncate(first);
                let kind = if missing == Some(AttributeMissingPolicy::DropLine) {
                    ProcessedKind::DroppedLine
                } else {
                    ProcessedKind::Indentation
                };
                self.add_replacement(original, end, 0, kind);
            } else {
                output.push_str(expanded);
            }
            processed += len;
            original = end;
        }
        if !input.ends_with('\n') && output.ends_with('\n') {
            output.pop();
        }
        *text = Cow::Owned(output);
    }

    pub(super) fn append_origin(&mut self, map: Self) {
        if let Some(origin) = &mut self.origin {
            origin.map.append_origin(map);
        } else {
            self.origin = Some(Box::new(SourceMapOrigin { map, offset: 0 }));
        }
    }

    /// Map through an earlier transformation after applying this map.
    pub(super) fn with_origin(mut self, map: Self, offset: usize) -> Self {
        self.origin = Some(Box::new(SourceMapOrigin { map, offset }));
        self
    }

    /// Record a substitution.
    /// - `absolute_start`: where in the original text the replaced span begins
    /// - `absolute_end`: where in the original text the replaced span ends
    /// - `replacement_length`: the byte length of the inserted replacement
    pub(super) fn add_replacement(
        &mut self,
        absolute_start: usize,
        absolute_end: usize,
        replacement_length: usize,
        kind: ProcessedKind,
    ) {
        self.replacements.push(Replacement {
            absolute_start,
            absolute_end,
            byte_len: replacement_length,
            processed_end: None,
            kind,
        });
    }

    /// Map a position in the processed text back to the original source.
    pub(super) fn map_position(&self, pos: usize) -> Result<usize, Error> {
        self.map_position_with_bias(pos, false)
    }

    fn replacements_from(&self, pos: usize) -> impl Iterator<Item = &Replacement> {
        let start = self
            .replacements
            .partition_point(|rep| rep.processed_end.is_some() && rep.absolute_end <= pos);
        self.replacements.iter().skip(start)
    }

    pub(super) fn attribute_at(&self, pos: usize) -> Option<&Replacement> {
        self.replacements_from(pos)
            .take_while(|rep| rep.processed_end.is_none() || rep.absolute_start <= pos)
            .find(|rep| {
                rep.kind.is_attribute() && (rep.absolute_start..rep.absolute_end).contains(&pos)
            })
    }

    /// Map a token start past empty attributes, retaining nonempty reference spans.
    pub(super) fn map_token_position(&self, pos: usize) -> Result<usize, Error> {
        let mut mapped = self.map_local_position(pos, false)?;
        for replacement in self.replacements_from(mapped) {
            if replacement.absolute_start > mapped {
                break;
            }
            if replacement.absolute_start == mapped
                && replacement.byte_len == 0
                && replacement.kind.is_attribute()
            {
                mapped = replacement.absolute_end;
            }
        }
        if let Some(origin) = &self.origin {
            origin.map.map_token_position(mapped + origin.offset)
        } else {
            Ok(mapped)
        }
    }

    /// Map an inclusive end position in the processed text back to the original source.
    pub(super) fn map_end_position(&self, pos: usize) -> Result<usize, Error> {
        self.map_position_with_bias(pos, true)
    }

    /// Find processed-text offsets where attributes expanded to an empty string.
    pub(super) fn empty_attribute_offsets(&self, original_start: usize) -> Vec<usize> {
        // Track the same point in the original and processed coordinate spaces.
        let mut original_cursor = original_start;
        let mut processed_cursor = 0;
        let mut offsets = Vec::new();

        for replacement in &self.replacements {
            // Ignore replacements before the processed substring.
            if replacement.absolute_start < original_cursor {
                continue;
            }

            // Unchanged source bytes have the same length in both texts.
            processed_cursor += replacement.absolute_start - original_cursor;
            if replacement.kind.is_attribute() && replacement.byte_len == 0 {
                // A removed attribute occupies this zero-width processed position.
                offsets.push(processed_cursor);
            }
            // Resume after the replacement in each coordinate space.
            processed_cursor += replacement.byte_len;
            original_cursor = replacement.absolute_end;
        }

        offsets
    }

    /// Return attribute-produced spans so nested parsing preserves substitution order.
    pub(super) fn attribute_value_ranges(&self, original_start: usize) -> Vec<Range<usize>> {
        let mut original_cursor = original_start;
        let mut processed_cursor = 0;
        let mut ranges = Vec::new();

        for replacement in &self.replacements {
            if replacement.absolute_start < original_cursor {
                continue;
            }

            processed_cursor += replacement.absolute_start - original_cursor;
            if replacement.kind.is_attribute() && replacement.byte_len != 0 {
                ranges.push(processed_cursor..processed_cursor + replacement.byte_len);
            }
            processed_cursor += replacement.byte_len;
            original_cursor = replacement.absolute_end;
        }

        ranges
    }

    pub(super) fn document_attribute_ranges(&self, original_start: usize) -> Vec<Range<usize>> {
        let mut original_cursor = original_start;
        let mut processed_cursor = 0;
        let mut ranges = Vec::new();
        for replacement in &self.replacements {
            if replacement.absolute_start < original_cursor {
                continue;
            }
            processed_cursor += replacement.absolute_start - original_cursor;
            if matches!(replacement.kind, ProcessedKind::DocumentAttribute(_)) {
                ranges.push(processed_cursor..processed_cursor + replacement.byte_len);
            }
            processed_cursor += replacement.byte_len;
            original_cursor = replacement.absolute_end;
        }
        ranges
    }

    pub(super) fn prepared_attribute_ranges(
        &self,
        original_start: usize,
    ) -> Vec<crate::model::AttributeTextFragment> {
        let mut original_cursor = original_start;
        let mut processed_cursor = 0;
        let mut ranges = Vec::new();
        for replacement in &self.replacements {
            if replacement.absolute_start < original_cursor {
                continue;
            }
            processed_cursor += replacement.absolute_start - original_cursor;
            if let ProcessedKind::RawAttribute(raw) | ProcessedKind::DocumentAttribute(raw) =
                &replacement.kind
            {
                ranges.extend(
                    raw.iter()
                        .map(|fragment| crate::model::AttributeTextFragment {
                            range: fragment.range.start + processed_cursor
                                ..fragment.range.end + processed_cursor,
                            special_chars: fragment.special_chars,
                        }),
                );
            }
            processed_cursor += replacement.byte_len;
            original_cursor = replacement.absolute_end;
        }
        ranges
    }

    fn map_position_with_bias(&self, pos: usize, end_bias: bool) -> Result<usize, Error> {
        let mapped = self.map_local_position(pos, end_bias)?;
        if let Some(origin) = &self.origin {
            origin
                .map
                .map_position_with_bias(mapped + origin.offset, end_bias)
        } else {
            Ok(mapped)
        }
    }

    fn map_local_position(&self, pos: usize, end_bias: bool) -> Result<usize, Error> {
        let signed_pos = to_signed(pos, "pos")?;

        // Keep replacements that end exactly here. Adjacent empty attributes,
        // dropped lines and indentation have different start and end biases.
        let first = self
            .replacements
            .partition_point(|rep| rep.processed_end.is_some_and(|end| end < signed_pos));
        let (before, remaining) = self.replacements.split_at(first);
        let mut adjustment = 0;
        if let Some(rep) = before.last()
            && let Some(end) = rep.processed_end
        {
            adjustment = end - to_signed(rep.absolute_end, "rep.absolute_end")?;
        }

        for rep in remaining {
            let rep_start = to_signed(rep.absolute_start, "rep.absolute_start")?;
            let rep_end = to_signed(rep.absolute_end, "rep.absolute_end")?;
            let replacement_length = to_signed(rep.byte_len, "rep.byte_len")?;
            let rep_processed_start = rep_start + adjustment;
            let rep_processed_end = rep_processed_start + replacement_length;

            // Position is before this replacement - done adjusting
            if signed_pos < rep_processed_start
                || (signed_pos == rep_processed_start
                    && !end_bias
                    && !matches!(
                        rep.kind,
                        ProcessedKind::Indentation | ProcessedKind::DroppedLine
                    ))
            {
                break;
            }

            // Position is within this replacement
            if signed_pos < rep_processed_end {
                if end_bias {
                    return Ok(rep.absolute_end.saturating_sub(1));
                }
                return match rep.kind {
                    ProcessedKind::Attribute
                    | ProcessedKind::DocumentAttribute(_)
                    | ProcessedKind::RawAttribute(_) => {
                        // All inserted characters map to the left-most original position
                        Ok(rep.absolute_start)
                    }
                    ProcessedKind::Escape
                    | ProcessedKind::EscapedAttribute
                    | ProcessedKind::Indentation
                    | ProcessedKind::DroppedLine
                    | ProcessedKind::Missing(_) => Ok(rep.absolute_start),
                    ProcessedKind::Passthrough | ProcessedKind::AttributePassthrough => {
                        let mapped_pos = signed_pos - adjustment;
                        if mapped_pos >= rep_end {
                            // The marker can be longer than the original passthrough.
                            Ok(rep.absolute_end - 1)
                        } else {
                            to_unsigned(mapped_pos, "within_passthrough")
                        }
                    }
                };
            }

            // Position is past this replacement - accumulate adjustment
            adjustment += replacement_length - (rep_end - rep_start);
        }

        // Not within any replacement - apply total adjustment
        to_unsigned(signed_pos - adjustment, "final_position")
    }
}

#[cfg(test)]
#[allow(
    clippy::panic,
    clippy::indexing_slicing,
    clippy::expect_used,
    clippy::unwrap_used
)]
mod tests;
