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

pub(crate) fn passthrough_markers(
    text: &str,
) -> impl DoubleEndedIterator<Item = (Range<usize>, usize)> + '_ {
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
    fmt::Write as _,
    iter::from_fn,
    mem::take,
    ops::Range,
};

use crate::{
    CharacterReference, CompatibilityMode, DocumentAttributes, Error, InlinePassthrough, Location,
    PassthroughKind, Position, SourceLocation, Substitution, Warning, WarningKind,
    document_attribute::{AttributeMissingPolicy, is_name_word_char, reference_name_len},
    grammar::{
        ParserState,
        attributes::scan_attribute_list,
        brackets::escaped_bracket_end,
        helpers::strip_url_backslash_escapes,
        inline_processing::plain_text,
        inlines::{EMAIL_LOCAL_PART_MAX, typography::has_replacement},
        passthrough_processing::{
            exposed_text, first_label_close, link_word_edges, plain_close, plain_quote_text,
            target_edges, target_substitutions,
        },
        source::SourceView,
        utf8_utils::RoundDirection,
    },
    model::{
        AttributeInlineFragment, AttributeProfile, AttributeTextFragment,
        substitution::{
            SubstitutionPlan, parse_passthrough_substitutions, resolve_stem_passthrough,
        },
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

#[derive(Clone, Copy, Debug)]
enum NamedTarget {
    Link,
    Mailto,
    Media { escaped: bool },
    Xref,
}

struct LabeledTarget {
    path_end: usize,
    label: Range<usize>,
    suffix_start: Option<usize>,
}

impl LabeledTarget {
    // A drive letter or URI can belong to the outer target. A macro
    // inside the declaration must retain its own arguments.
    fn is_outer_path(path: &str, macros: bool) -> bool {
        let Some((head, tail)) = path.split_once(':') else {
            return true;
        };
        let drive = head.len() == 1
            && head.starts_with(|c: char| c.is_ascii_alphabetic())
            && tail.starts_with('/');
        drive || tail.starts_with("//") && !macros
    }

    // Either bracket can come from the reference. Outside a label,
    // an unmatched close ends a bare URL but can be part of a filename.
    fn split(
        value: &str,
        in_label: bool,
        bare_url: bool,
        parts: &[AttributeInlineFragment],
        parser: Option<&ParserState<'_>>,
    ) -> Option<Self> {
        let path_end = if in_label {
            0
        } else if bare_url {
            let (end, bracket) = value.match_indices(['[', ']']).next()?;
            if bracket == "]" {
                return Some(Self {
                    path_end: end,
                    label: 0..0,
                    suffix_start: Some(end + 1),
                });
            }
            end
        } else {
            value.find('[')?
        };
        let start = path_end + usize::from(!in_label);
        // A literal opening bracket in a label can be paired with an
        // escaped close. The next unescaped close then ends the label.
        let close = escaped_bracket_end(value, start)
            .or_else(|| first_label_close(value, start, parts, parser));
        if in_label && close.is_none() {
            return None;
        }
        Some(Self {
            path_end,
            label: start..close.unwrap_or(value.len()),
            suffix_start: close.map(|end| end + 1),
        })
    }

    // Like cross_reference_macro_text, keep nested formatting intact
    // but do not balance an ordinary opening bracket in plain text.
    fn close_xref(
        &mut self,
        value: &str,
        parts: &[AttributeInlineFragment],
        parser: Option<&ParserState<'_>>,
    ) {
        if let Some(close) = plain_close(value, self.label.clone())
            && let Some(part) = parts.iter().find(|p| p.range.contains(&close))
            && let Some((_, prefix, _)) =
                target_edges(&part.profile, parser, Some(&value[part.range.clone()]))
            && close - part.range.start < prefix
        {
            self.label.end = close;
            self.suffix_start = Some(close + 1);
        }
    }

    // Both the brackets and the span or anchor must occur in the same
    // declaration. Formatting after the reference belongs to the paragraph.
    fn may_start_span(&self, fragment: &str, stages: &[Substitution]) -> bool {
        stages.contains(&Substitution::Macros) && fragment[self.path_end..].starts_with("[[")
            || stages.contains(&Substitution::Quotes)
                && self
                    .suffix_start
                    .and_then(|start| fragment.get(start..))
                    .is_some_and(|suffix| suffix.starts_with(['*', '_', '#', '`', '^', '~']))
    }
}

pub(super) fn formatted_target_bracket(
    state: &ParserState<'_>,
    value: &str,
    parts: &[AttributeInlineFragment],
) -> bool {
    let Some(target) = LabeledTarget::split(value, false, false, parts, Some(state)) else {
        return false;
    };
    let Some(part) = parts
        .iter()
        .find(|part| part.range.contains(&target.path_end))
    else {
        return false;
    };
    let AttributeProfile::Inline { substitutions, .. } = &part.profile else {
        return false;
    };
    let text = &value[part.range.clone()];
    let index = target.path_end - part.range.start;
    let nested_macro = substitutions.contains(&Substitution::Macros)
        && !LabeledTarget::is_outer_path(&value[..target.path_end], true);
    (nested_macro || target.may_start_span(&value[..part.range.end], substitutions))
        && target_edges(&part.profile, Some(state), Some(text)).is_some_and(
            |(_, prefix, suffix)| index >= prefix && index < text.len().saturating_sub(suffix),
        )
}

#[derive(Debug, Default)]
pub(super) struct TargetPrefix<'a> {
    prefix: Cell<(&'a str, Option<NamedTarget>)>,
    word: Cell<TargetWord>,
    in_label: Cell<bool>,
}

impl<'a> TargetPrefix<'a> {
    pub(super) fn in_url(&self) -> bool {
        self.word.get().url.is_some()
    }

    fn labeled_target(
        &self,
        value: &str,
        parts: &[AttributeInlineFragment],
        parser: Option<&ParserState<'_>>,
    ) -> Option<LabeledTarget> {
        let (before, named) = self.prefix.get();
        let bare_url = self.word.get().url == Some(UrlPrefix::Bare);
        let kind = named.or(bare_url.then_some(NamedTarget::Link))?;
        let mut target = LabeledTarget::split(value, self.in_label.get(), bare_url, parts, parser)?;
        let path = &value[..target.path_end];
        let filename = matches!(kind, NamedTarget::Media { .. } | NamedTarget::Xref);
        if path.contains(|c: char| c.is_whitespace() && !(filename && matches!(c, ' ' | '\t')))
            || before.ends_with(':') && path.starts_with([' ', '\t'])
            || matches!(kind, NamedTarget::Media { .. }) && path.ends_with([' ', '\t'])
            || path.contains(['<', '>', '\\'])
            || path.is_empty() && before.ends_with(':') && !matches!(kind, NamedTarget::Mailto)
        {
            return None;
        }
        let mut formatted = false;
        let mut path_macros = false;
        let open = !self.in_label.get() && value[target.path_end..].starts_with('[');
        for part in parts {
            let AttributeProfile::Inline { substitutions, .. } = &part.profile else {
                continue;
            };
            if substitutions.is_empty() {
                continue;
            }
            formatted = true;
            let bracket = open && part.range.contains(&target.path_end);
            if part.range.start < path.len() || bracket {
                let text = &path[part.range.start..part.range.end.min(path.len())];
                let probe =
                    bracket && target.may_start_span(&value[..part.range.end], substitutions);
                let (stages, prefix, _) = target_edges(
                    &part.profile,
                    parser,
                    probe.then(|| &value[part.range.clone()]),
                )?;
                if text.len() > prefix
                    || stages.contains(&Substitution::Quotes) && !plain_quote_text(text, parser?)
                {
                    return None;
                }
                if bracket && text.len() == prefix {
                    // A named macro needs a label. A bare URI can still
                    // use the path preceding the formatted span.
                    if !bare_url {
                        return None;
                    }
                    target.label = 0..0;
                    target.suffix_start = Some(target.path_end);
                    return Some(target);
                }
                path_macros |= stages.contains(&Substitution::Macros);
            }
        }
        if !formatted || !LabeledTarget::is_outer_path(path, path_macros) {
            return None;
        }
        if matches!(kind, NamedTarget::Xref) {
            target.close_xref(value, parts, parser);
        }
        // Only a positional label can contain formatted inline content.
        let mut range = take(&mut target.label);
        if matches!(kind, NamedTarget::Media { escaped: false }) {
            return Some(target);
        }
        let label = &value[range.clone()];
        let separator = if matches!(kind, NamedTarget::Mailto) {
            ','
        } else {
            '='
        };
        if label.contains(separator)
            && parser.is_some_and(|state| {
                !state
                    .options
                    .compatibility_mode
                    .legacy_controls_enabled(&state.document_attributes)
            })
        {
            let first = scan_attribute_list(label, &[]).into_iter().next()?;
            if first.name.is_some() {
                return Some(target);
            }
            range = range.start + first.value_start..range.start + first.value_end;
        }
        if matches!(kind, NamedTarget::Link | NamedTarget::Mailto)
            && let Some(text) = value[range.clone()].strip_suffix('^')
            && !text.contains('^')
        {
            range.end -= 1;
        }
        // A closing bracket is not the end of a line. Keep the plus
        // outside a value clipped to its label.
        if value[range.clone()].ends_with(" +")
            && parts
                .iter()
                .any(|part| part.range.start < range.end && range.end < part.range.end)
        {
            range.end -= 2;
        }
        target.label = range;
        Some(target)
    }

    // The source between references does not include brackets supplied
    // by the first value. The next reference can finish the same label.
    fn after_label(&self, suffix: Option<&str>) {
        let (before, named) = self.prefix.get();
        let open = suffix
            .is_none()
            .then_some(named.unwrap_or(NamedTarget::Link));
        self.in_label.set(open.is_some());
        self.prefix.set((before, open));
        self.word
            .set(TargetWord::default().with_text(suffix.unwrap_or_default()));
    }

    pub(super) fn is_recipient(before: &str, mut after: impl Iterator<Item = char>) -> bool {
        before.ends_with("mailto:") && matches!(after.next(), Some('[' | '?'))
    }

    // A target can contain several references. Only scan the intervening
    // text, unless a nested parse changed the input.
    pub(super) fn protects(&self, before: &'a str, value: &str, recipient: bool) -> bool {
        let (seen, named) = self.prefix.get();
        let same_input = seen.as_ptr() == before.as_ptr() && seen.len() <= before.len();
        let tail = if same_input {
            &before[seen.len()..]
        } else {
            before
        };
        let boundary = |c: char| !matches!(c, ':' | '[' | ']' | '\n' | '\r' | '\t');
        let last = tail.trim_end_matches(boundary);
        let opening = last.strip_suffix('[');
        let path = opening.unwrap_or(tail);
        let prefix = opening.map_or(last, |s| s.trim_end_matches(boundary));
        let continued_label = same_input && last.is_empty() && self.in_label.get();
        let mut target = if prefix.is_empty() && same_input {
            named
        } else if prefix.ends_with("link:") {
            Some(NamedTarget::Link)
        } else if prefix.ends_with("mailto:") {
            Some(NamedTarget::Mailto)
        } else if prefix.ends_with("image:")
            || prefix.ends_with("icon:")
            || prefix
                .strip_suffix(':')
                .and_then(|path| path.strip_suffix(|c: char| c.is_ascii_alphabetic()))
                .is_some_and(|path| path.ends_with("image:"))
        {
            Some(NamedTarget::Media {
                escaped: prefix.ends_with("\\image:") || prefix.ends_with("\\icon:"),
            })
        } else if prefix.ends_with(':') {
            // A drive letter, scheme or port can add another colon to
            // an xref. Only the current target can supply that context.
            let path = prefix
                .rsplit([' ', '[', ']', '\n', '\r', '\t'])
                .next()
                .unwrap_or_default();
            let inherited = path.len() == prefix.len()
                && same_input
                && matches!(named, Some(NamedTarget::Xref));
            (inherited || path.contains("xref:")).then_some(NamedTarget::Xref)
        } else {
            None
        };
        // Media paths accept spaces between references. An xref can
        // instead receive a filename with spaces from a single reference.
        if !continued_label
            && !matches!(target, Some(NamedTarget::Media { .. }))
            && path[prefix.len()..].contains(' ')
        {
            target = None;
        }
        let word = if same_input {
            self.word.get()
        } else {
            TargetWord::default()
        };
        // Spaces in an authored label can end the URL word before
        // a reference supplies its closing bracket.
        if opening.is_some()
            && target.is_none()
            && word.with_text(path).url == Some(UrlPrefix::Bare)
        {
            target = Some(NamedTarget::Link);
        }
        self.prefix.set((before, target));
        let word = word.with_text(tail);
        self.word.set(word);
        self.in_label.set(continued_label || opening.is_some());
        if self.in_label.get() {
            return false;
        }
        if word.script && word.url.is_none() && value.contains(char::is_whitespace) {
            return true;
        }
        if recipient {
            return !value.contains(char::is_whitespace) || value.starts_with('"');
        }
        match target {
            Some(NamedTarget::Link) => !value.bytes().any(|byte| byte.is_ascii_whitespace()),
            Some(NamedTarget::Media { .. }) => true,
            Some(NamedTarget::Xref) => value.contains(' '),
            Some(NamedTarget::Mailto) | None => false,
        }
    }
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
pub(crate) struct InlinePreprocessorParserState<'a, 'p> {
    pub(super) parser: Option<&'p ParserState<'a>>,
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
    target_prefix: TargetPrefix<'a>,
    domain_end: Cell<Option<usize>>,
    reference: Cell<(usize, ReferencePrefix)>,
    /// Warnings collected during PEG parsing for post-parse emission.
    /// Uses `RefCell` for interior mutability in PEG action blocks.
    pub(crate) warnings: RefCell<WarningCollection>,
    substitutions: SubstitutionPlan,
    /// Whether attribute substitutions are enabled in the current context.
    /// When `false`, `{attribute}` references are not expanded by the preprocessor.
    pub(crate) attributes_enabled: Cell<bool>,
    pub(super) attribute_value_ranges: Vec<Range<usize>>,
}

impl<'a> InlinePreprocessorParserState<'a, '_> {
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
        let mut plan = SubstitutionPlan::default();
        if !macros_enabled {
            plan = plan.without(Substitution::Macros);
        }
        if !attributes_enabled {
            plan = plan.without(Substitution::Attributes);
        }
        Self::with_substitutions(input, source, arena, plan)
    }

    pub(super) fn with_substitutions(
        input: &'a str,
        source: SourceView<'a>,
        arena: &'a Bump,
        substitutions: SubstitutionPlan,
    ) -> Self {
        Self {
            parser: None,
            pass_found_count: Cell::new(0),
            passthroughs: RefCell::new(Vec::new()),
            current_offset: Cell::new(0),
            source,
            arena,
            source_map: RefCell::new(SourceMap::default()),
            input: RefCell::new(input),
            substring_start_offset: Cell::new(0),
            target_prefix: TargetPrefix::default(),
            domain_end: Cell::new(None),
            reference: Cell::default(),
            warnings: RefCell::default(),
            substitutions,
            attributes_enabled: Cell::new(substitutions.enabled(Substitution::Attributes)),
            attribute_value_ranges: Vec::new(),
        }
    }

    /// Create a new state with all substitutions enabled (macros + attributes).
    pub(super) fn new_all_enabled(input: &'a str, source: SourceView<'a>, arena: &'a Bump) -> Self {
        Self::new(input, source, arena, true, true)
    }

    fn defer_monospace(&self) -> bool {
        !self.substitutions.enabled(Substitution::Attributes)
            || self
                .substitutions
                .precedes(Substitution::Quotes, Substitution::Attributes)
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
                    self.record_expansion(location.absolute_start, location.absolute_end, "");
                    return String::new();
                }
            }
            return format!("{{{attribute_name}}}");
        };

        let start = location.absolute_start;
        let end = location.absolute_end;
        if (is_builtin_replacement || !resolved.inline_fragments().is_empty())
            && let Some(value) = resolved.as_str()
            && let Some(marker) = self.expand_profiled_reference(
                value,
                resolved.inline_fragments(),
                location,
                document_attributes,
            )
        {
            self.record_expansion(start, end, &marker);
            return marker;
        }
        let mut value = String::new();
        let _ = resolved.write_text(&mut value);
        let profiled = !resolved.inline_fragments().is_empty();
        let fragments = if profiled {
            profiled_text(
                &value,
                resolved.inline_fragments(),
                self.parser,
                &[(0..value.len(), 0)],
            )
        } else {
            Box::from(resolved.text_fragments())
        };
        let document = document_attributes.is_document_value(attribute_name);
        let kind = if !document && fragments.is_empty() {
            ProcessedKind::Attribute
        } else {
            ProcessedKind::PreparedAttribute {
                document,
                profiled,
                fragments,
            }
        };
        self.source_map
            .borrow_mut()
            .add_replacement(start, end, value.len(), kind);
        self.record_expansion(start, end, &value);
        value
    }

    // Only scan the literal suffix after the previous reference. A closing
    // brace alone does not mean that the next value belongs to a domain.
    fn in_domain(&self, before: &str) -> bool {
        let prefix = before.trim_end_matches(domain_char);
        prefix.ends_with('@')
            || self.domain_end.get() == Some(self.substring_start_offset.get() + prefix.len())
    }

    fn reference_before(&self, before: &str) -> ReferencePrefix {
        if !self
            .substitutions
            .precedes(Substitution::Attributes, Substitution::Replacements)
        {
            return ReferencePrefix::default();
        }
        let (end, prefix) = self.reference.get();
        if let Some(start) = end.checked_sub(self.substring_start_offset.get())
            && let Some(literal) = before.get(start..)
        {
            prefix.with_text(literal, self.parser)
        } else {
            ReferencePrefix::default().with_text(before, self.parser)
        }
    }

    fn record_expansion(&self, start: usize, end: usize, value: &str) {
        let input = self.input.borrow();
        let before = input.get(..start.saturating_sub(self.substring_start_offset.get()));
        if self
            .substitutions
            .precedes(Substitution::Attributes, Substitution::Replacements)
            && let Some(before) = before
        {
            self.reference.set((
                end,
                self.reference_before(before).with_text(value, self.parser),
            ));
        }
        if !self
            .substitutions
            .precedes(Substitution::Attributes, Substitution::Macros)
        {
            return;
        }
        let open = if let Some((_, tail)) = value.rsplit_once('@') {
            domain_text(tail)
        } else {
            domain_text(value) && before.is_some_and(|before| self.in_domain(before))
        };
        self.domain_end.set(open.then_some(end));
    }

    // Skip only adjacent substitutions that emitted no text. The target
    // scanner still needs the full prefix to advance through the input once.
    fn mailto_recipient(
        &self,
        mut before: &str,
        after: &str,
        attributes: &DocumentAttributes<'_>,
    ) -> bool {
        if before.ends_with('}') {
            let base = self.substring_start_offset.get();
            for rep in self.source_map.borrow().replacements.iter().rev() {
                if rep.byte_len != 0
                    || rep.absolute_start < base
                    || rep.absolute_end != base + before.len()
                {
                    break;
                }
                before = &before[..rep.absolute_start - base];
            }
        }
        TargetPrefix::is_recipient(before, target_suffix(after, attributes))
    }

    fn expand_profiled_reference(
        &self,
        value: &str,
        parts: &[AttributeInlineFragment],
        location: Location,
        attributes: &DocumentAttributes<'_>,
    ) -> Option<String> {
        let input = *self.input.borrow();
        let base = self.substring_start_offset.get();
        let before = input
            .get(..location.absolute_start.saturating_sub(base))
            .unwrap_or_default();
        let after = input
            .get(location.absolute_end.saturating_sub(base)..)
            .unwrap_or_default();
        let macros = self.substitutions.enabled(Substitution::Macros);
        let recipient =
            macros && !value.is_empty() && self.mailto_recipient(before, after, attributes);
        let named = macros && self.target_prefix.protects(before, value, recipient);
        let context = TargetWord {
            domain: macros && self.in_domain(before),
            reference: self.reference_before(before),
            ..self.target_prefix.word.get()
        };
        let expand_targets = self
            .substitutions
            .precedes(Substitution::Attributes, Substitution::Macros);
        // Keep only the label under its own substitutions. The outer
        // macro must still see the brackets, options and media sizes.
        if expand_targets
            && let Some(target) = self.target_prefix.labeled_target(value, parts, self.parser)
        {
            return Some(self.record_labeled_target(value, target, parts, &location, attributes));
        }
        let mut fragments = parts.to_vec();
        let inline_target = !named && expand_targets;
        if inline_target {
            // Even an empty passthrough marker would terminate the mailbox.
            if context.domain && value.is_empty() {
                return None;
            }
            for fragment in &mut fragments {
                expose_link_words(value, fragment, after, context, attributes, self.parser);
            }
        }
        let after = if macros && value.contains('@') {
            next_domain_part(after, attributes).unwrap_or(after)
        } else {
            after
        };
        // A filename can contain punctuation that would be rejected
        // if it appeared directly in the path grammar.
        let mut core = if named {
            0..value.len()
        } else if let ([original], [retained]) = (parts, fragments.as_slice())
            && original.range == (0..value.len())
            && retained.range != original.range
        {
            // The edge words already belong to the surrounding link.
            // Keep the remaining text under its own substitution plan.
            retained.range.clone()
        } else if inline_target
            && !context.shorthand
            && (self.substitutions.enabled(Substitution::SpecialChars) || !before.ends_with('<'))
            && let Some(target) =
                extended_url(value, &mut fragments, after, attributes, self.parser)
        {
            target
        } else {
            protected_attribute_range(
                value,
                parts,
                &fragments,
                (before, after, attributes),
                self.substitutions,
                context,
                self.parser,
            )?
        };
        retain_reference_tail(value, &mut fragments, &core, attributes);
        if inline_target && (continues_target(after) || after.starts_with(['{', '@'])) {
            let suffix = target_suffix(after, attributes);
            split_trailing_mailbox(value, suffix, &mut fragments, &mut core, self.parser);
        }
        if !named
            && core.end == value.len()
            && self
                .substitutions
                .precedes(Substitution::Attributes, Substitution::Replacements)
            && let Some(start) = reference_start(
                value,
                target_suffix(after, attributes),
                &fragments,
                self.parser,
            )
        {
            core.end = start;
            trim_profiled_tail(&mut fragments, start, attributes);
            if let Some((text, adjusted)) = restored_reference(value, parts, start) {
                return Some(
                    self.record_profiled_reference(&text, &adjusted, core, fragments, location),
                );
            }
        } else if after.is_empty() || after.starts_with(['\n', '\r', '{']) || core.end < value.len()
        {
            // Keep spaces in superscripts and subscripts inside the reference.
            core.end = split_line_break(&value[..core.end], &mut fragments, attributes).len();
        }
        if !parts.is_empty() && fragments.is_empty() {
            return None;
        }
        Some(self.record_profiled_reference(value, parts, core, fragments, location))
    }

    fn record_labeled_target(
        &self,
        value: &str,
        target: LabeledTarget,
        parts: &[AttributeInlineFragment],
        location: &Location,
        attributes: &DocumentAttributes<'_>,
    ) -> String {
        let start = location.absolute_start;
        let end = location.absolute_end;
        let path = &value[..target.path_end];
        // Keep a declared filename under its own substitutions even when
        // the same reference supplies the brackets. Punctuation such as
        // '+' and '?' can end a literal path. The bare URL scanner
        // also needs a placeholder for a non-ASCII path.
        let mut output = String::with_capacity(value.len());
        let mut cursor = 0;
        let (before, named) = self.target_prefix.prefix.get();
        let file = matches!(named, Some(NamedTarget::Link | NamedTarget::Media { .. }))
            && !(before.ends_with(':') && path.contains("://"))
            && path
                .bytes()
                .any(|b| b.is_ascii_punctuation() && !b"-_./".contains(&b));
        let recipient = before.ends_with("mailto:")
            && (path.contains('@') || before.ends_with("\\mailto:"))
            && !path.contains('?');
        let protected_path = if path.contains('{')
            || path.contains([' ', '\t'])
            || file
            || recipient
            || self.target_prefix.in_url() && !path.is_ascii()
        {
            0..path.len()
        } else {
            0..0
        };
        self.target_prefix
            .after_label(target.suffix_start.map(|start| &value[start..]));
        let suffix = target.suffix_start.unwrap_or(value.len());
        // A formatted suffix still uses the declaration's substitutions.
        // Ordinary prose after the label can introduce another outer macro.
        for range in [protected_path, target.label, suffix..value.len()] {
            if range.is_empty() {
                continue;
            }
            let mut fragments: Vec<_> = parts
                .iter()
                .filter(|part| part.range.start < range.end && range.start < part.range.end)
                .cloned()
                .collect();
            fragments.retain_mut(|part| part.retain_slice(&range, 0, attributes));
            if fragments.is_empty()
                || range.start == suffix
                    && !fragments
                        .iter()
                        .any(|part| matches!(part.profile, AttributeProfile::Inline { .. }))
            {
                continue;
            }
            output.push_str(&value[cursor..range.start]);
            let index = self.push_profiled_text(&value[range.clone()], fragments, location.clone());
            let _ = write!(output, "���{index}���");
            cursor = range.end;
        }
        output.push_str(&value[cursor..]);
        self.source_map.borrow_mut().add_replacement(
            start,
            end,
            output.len(),
            ProcessedKind::PreparedAttribute {
                document: true,
                profiled: false,
                fragments: Box::default(),
            },
        );
        output
    }

    fn push_profiled_text(
        &self,
        text: &str,
        fragments: Vec<AttributeInlineFragment>,
        location: Location,
    ) -> usize {
        let index = self.pass_found_count.get();
        self.passthroughs.borrow_mut().push(InlinePassthrough {
            attribute_fragments: fragments.into_boxed_slice(),
            text: Some(Cow::Borrowed(self.arena.alloc_str(text))),
            substitutions: Vec::new(),
            location,
            kind: PassthroughKind::AttributeRef,
        });
        self.pass_found_count.set(index + 1);
        index
    }

    fn record_profiled_reference(
        &self,
        value: &str,
        parts: &[AttributeInlineFragment],
        core: Range<usize>,
        mut fragments: Vec<AttributeInlineFragment>,
        location: Location,
    ) -> String {
        let absolute_start = location.absolute_start;
        let absolute_end = location.absolute_end;
        let (placeholder, core) = if fragments.is_empty() && !parts.is_empty() {
            (value.to_owned(), 0..0)
        } else {
            let start = fragments
                .first()
                .map_or(core.start, |part| core.start.min(part.range.start));
            if start > 0 {
                for fragment in &mut fragments {
                    fragment.range.start -= start;
                    fragment.range.end -= start;
                }
            }
            let index = self.push_profiled_text(&value[start..core.end], fragments, location);
            let placeholder = format!(
                "{}���{index}���{}",
                &value[..core.start],
                &value[core.end..]
            );
            (placeholder, core)
        };
        let kind = if core.len() == value.len() {
            ProcessedKind::AttributePassthrough
        } else {
            let tail = placeholder.len() - (value.len() - core.end);
            let visible = profiled_text(
                value,
                parts,
                self.parser,
                &[(0..core.start, 0), (core.end..value.len(), tail)],
            );
            ProcessedKind::PreparedAttribute {
                document: true,
                profiled: !visible.is_empty(),
                fragments: visible,
            }
        };
        self.source_map.borrow_mut().add_replacement(
            absolute_start,
            absolute_end,
            placeholder.len(),
            kind,
        );
        placeholder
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

// A word can complete an outer link without exposing its underscores
// to a second quote pass. Keep the exposed bytes in output coordinates
// even when a placeholder replaces the middle of the value.
fn profiled_text(
    value: &str,
    parts: &[AttributeInlineFragment],
    parser: Option<&ParserState<'_>>,
    visible: &[(Range<usize>, usize)],
) -> Box<[AttributeTextFragment]> {
    let mut fragments = Vec::new();
    for (keep, offset) in visible {
        for part in parts {
            if matches!(part.profile, AttributeProfile::Inline { .. }) {
                exposed_text(
                    value,
                    part,
                    parser,
                    keep,
                    *offset,
                    |range, special_chars| {
                        fragments.push(AttributeTextFragment {
                            range,
                            special_chars,
                            passthrough: true,
                        });
                    },
                );
            }
        }
    }
    fragments.into_boxed_slice()
}

// An address after a prepared value can continue outside the reference.
// Let the surrounding grammar see its full domain, keeping the prefix
// and any complete address with its own substitutions intact.
fn split_trailing_mailbox(
    value: &str,
    after: impl Iterator<Item = char>,
    parts: &mut Vec<AttributeInlineFragment>,
    core: &mut Range<usize>,
    parser: Option<&ParserState<'_>>,
) {
    let Some((prefix, address)) = value.rsplit_once(['>', ' ', '\t']) else {
        return;
    };
    let start = prefix.len() + 1;
    let (local, host) = if let Some(mailbox) = address.split_once('@') {
        mailbox
    } else if leads_to_mail_domain(after) {
        (address, "")
    } else {
        return;
    };
    if start <= core.start
        || start >= core.end
        || local.is_empty()
        || !local.chars().all(local_part_char)
        || !domain_text(host)
    {
        return;
    }
    let split = parts.partition_point(|part| part.range.end <= start);
    if split == 0
        || !parts.iter().skip(split).all(|part| {
            part.range.start >= start
                && (part.range.is_empty() || plain_text(&value[part.range.clone()]))
                && target_substitutions(&value[part.range.clone()], &part.profile, parser).is_some()
        })
    {
        return;
    }
    parts.truncate(split);
    core.end = start;
}

// The attribute can supply just the start of a character reference.
// Keep its escape depth until the rest of the name is available.
fn reference_start(
    value: &str,
    after: impl Iterator<Item = char>,
    parts: &[AttributeInlineFragment],
    parser: Option<&ParserState<'_>>,
) -> Option<usize> {
    let last = parts.last()?;
    if last.range.end != value.len() {
        return None;
    }
    let text = &value[last.range.clone()];
    let (prefix, name) = text.rsplit_once('&')?;
    if prefix.ends_with('\\') && name.starts_with("amp;") {
        return None;
    }
    let name = name.trim_start_matches("amp;");
    let name_char = |c| reference_name_char(c, parser);
    let mut after = after.peekable();
    if name.is_empty() {
        after.next_if_eq(&'#');
    }
    if after.find(|&c| !name_char(c)) != Some(';')
        || !name
            .strip_prefix('#')
            .unwrap_or(name)
            .chars()
            .all(name_char)
    {
        return None;
    }
    let (_, _, suffix) = target_edges(&last.profile, parser, name.contains('_').then_some(text))?;
    let start = prefix.strip_suffix('\\').unwrap_or(prefix).len();
    (text.len() - start <= suffix).then_some(last.range.start + start)
}

// A declaration with replacements before escaping has already removed
// one amp; layer. Keep its scalar intact for later uses of the same name.
fn restored_reference(
    value: &str,
    parts: &[AttributeInlineFragment],
    start: usize,
) -> Option<(String, Vec<AttributeInlineFragment>)> {
    let AttributeProfile::Inline { substitutions, .. } = &parts.last()?.profile else {
        return None;
    };
    if !value[start..].starts_with("&amp;amp;")
        || !substitutions.contains(&Substitution::Replacements)
        || SubstitutionPlan::from_substitutions(substitutions)
            .precedes(Substitution::SpecialChars, Substitution::Replacements)
    {
        return None;
    }
    let mut adjusted = parts.to_vec();
    adjusted.last_mut()?.range.end -= "amp;".len();
    let mut text = value.to_owned();
    text.replace_range(start + 1..start + "&amp;".len(), "");
    Some((text, adjusted))
}

// The outer reference consumes the semicolon. Keep it as context while
// replaying the declaration so a following marker still sees punctuation.
fn retain_reference_tail(
    value: &str,
    parts: &mut Vec<AttributeInlineFragment>,
    core: &Range<usize>,
    attributes: &DocumentAttributes<'_>,
) {
    if parts
        .first()
        .is_none_or(|part| part.range.start >= core.start)
    {
        return;
    }
    let start = core.start - usize::from(value[..core.start].ends_with(';'));
    parts.retain_mut(|part| part.retain_slice(&(start..core.end), start, attributes));
    if let Some(first) = parts.first_mut() {
        first.after_reference = start < core.start && first.range.start == start;
    }
}

fn trim_profiled_tail(
    parts: &mut Vec<AttributeInlineFragment>,
    end: usize,
    attributes: &DocumentAttributes<'_>,
) {
    while parts.last().is_some_and(|part| part.range.start >= end) {
        parts.pop();
    }
    if let Some(last) = parts.last_mut() {
        last.retain_slice(&(0..end), 0, attributes);
    }
}

// A trailing " +" depends on the next character in the block. The
// outer line-break rule must see and consume a real newline exactly once.
fn split_line_break<'a>(
    value: &'a str,
    parts: &mut Vec<AttributeInlineFragment>,
    attributes: &DocumentAttributes<'_>,
) -> &'a str {
    let Some(prefix) = value.strip_suffix(" +") else {
        return value;
    };
    for part in parts
        .iter()
        .rev()
        .take_while(|part| part.range.end > prefix.len())
    {
        let AttributeProfile::Inline {
            substitutions,
            source,
        } = &part.profile
        else {
            return value;
        };
        if substitutions.is_empty()
            || source
                .as_ref()
                .is_none_or(|input| input.text.ends_with(" +"))
                && part.range.start <= prefix.len()
                && substitutions.contains(&Substitution::PostReplacements)
        {
            return value;
        }
    }
    trim_profiled_tail(parts, prefix.len(), attributes);
    prefix
}

// In `pass:q[guide _or_ jane]`, the words beside the emphasis can
// finish a URL path or start an address. Keep the saved declaration
// aligned with the words that stay inside the value.
fn expose_link_words(
    value: &str,
    part: &mut AttributeInlineFragment,
    after: &str,
    context: TargetWord,
    attributes: &DocumentAttributes<'_>,
    parser: Option<&ParserState<'_>>,
) {
    let mut range = part.range.clone();
    let text = &value[range.clone()];
    let Some((word, rest)) = text.split_once(char::is_whitespace) else {
        return;
    };
    let prefix = &value[..range.start];
    let url = context.with_text(prefix).url.is_some();
    let mailbox = leads_to_mail_domain(
        value[range.end..]
            .chars()
            .chain(target_suffix(after, attributes)),
    );
    if !context.domain && !url && !mailbox {
        return;
    }
    let Some((substitutions, left, right)) = link_word_edges(&part.profile, parser) else {
        return;
    };
    let domain =
        context.domain && prefix.is_empty() && starts_domain_part(word) && plain_text(word);
    let path_address = word
        .rsplit_once('/')
        .is_some_and(|(path, tail)| !path.contains(':') && tail.contains('@') && path.len() < left);
    if !rest.is_empty()
        && (domain && word.len() <= left
            || url
                && (word.len() <= left || path_address)
                && plain_path_word(word, rest, substitutions))
    {
        // Keep the separators with the saved text. Removing them could
        // change a spaced dash or make an internal plus end a line.
        range.start += word.trim_end_matches(['.', ',', ';', '!', '?', ':']).len();
    }
    if mailbox
        && let Some((_, word)) = text.rsplit_once(char::is_whitespace)
        && word.len() <= right
        && (plain_text(word)
            || (word.contains('_') && literal_underscores(text) && plain_identifier(word))
            || literal_mailbox_part(word, "", "@", substitutions))
    {
        range.end -= word.len();
    }
    if range != part.range {
        part.retain_slice(&range, range.start, attributes);
    }
}

fn plain_path_word(word: &str, rest: &str, substitutions: &[Substitution]) -> bool {
    if word.contains("://")
        || word.contains('&') && word.contains(';')
        || word.contains('@')
            && !word.contains('/')
            && substitutions.contains(&Substitution::Macros)
    {
        return false;
    }
    let replacements = substitutions.contains(&Substitution::Replacements);
    word.split(|ch| {
        matches!(
            ch,
            '/' | '#' | '_' | ':' | '=' | '%' | '&' | '@' | '+' | '*' | '~' | '^' | '`'
        ) || ch == '-' && !replacements
    })
    .all(|piece| piece.is_empty() || plain_text(piece))
        && !(substitutions.contains(&Substitution::Quotes)
            && ['#', '_', '*', '~', '^', '`'].iter().any(|&mark| {
                word.contains(mark)
                    && (!matches!(mark, '^' | '~') && rest.contains(mark)
                        || word.matches(mark).nth(1).is_some())
            }))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UrlPrefix {
    Bare,
    Angle,
}

#[derive(Clone, Copy, Debug, Default)]
struct TargetWord {
    url: Option<UrlPrefix>,
    script: bool,
    shorthand: bool,
    domain: bool,
    reference: ReferencePrefix,
}

impl TargetWord {
    fn adjacent_targets(
        self,
        value: &str,
        before: &str,
        after: &str,
        plan: SubstitutionPlan,
    ) -> (bool, bool) {
        if !plan.enabled(Substitution::Macros) {
            return (false, false);
        }
        let has_at = value.contains('@');
        let left = before.ends_with(['/', ':', '@', '#', '='])
            || self.domain && starts_domain_part(value)
            || before.ends_with('}') && value.starts_with('@')
            || has_at && before.ends_with(local_part_char);
        let right = continues_target(after)
            || after.starts_with(['@', ':', '&', '{', '='])
            || has_at && after.starts_with(char::is_alphanumeric);
        (left, right)
    }

    fn with_text(mut self, text: &str) -> Self {
        let word = if let Some((_, rest)) = text.rsplit_once(char::is_whitespace) {
            self = Self::default();
            rest
        } else {
            text
        };
        if let Some((_, rest)) = word.rsplit_once('[') {
            self.shorthand = rest.starts_with(['#', '.']) && !rest.contains(']');
        } else if word.contains(']') {
            self.shorthand = false;
        }
        let tail = if let Some((head, tail)) = word.rsplit_once("://") {
            self.url = Some(
                if head
                    .rsplit_once('<')
                    .is_some_and(|(_, scheme)| !scheme.contains('>'))
                {
                    UrlPrefix::Angle
                } else {
                    UrlPrefix::Bare
                },
            );
            tail.strip_prefix('[')
                .and_then(|host| host.split_once(']'))
                .filter(|(host, _)| host.contains(':'))
                .map_or(tail, |(_, rest)| rest)
        } else {
            word
        };
        if self.url.is_some() && tail.contains([']', '>']) {
            self.url = None;
        }
        self.script |= word.contains(['^', '~']);
        self
    }
}

// A complete autolink belongs to its own substitution list. A scheme,
// path or mailbox fragment can complete a link in the surrounding text.
pub(super) fn owns_autolink(text: &str, before: &str, after: &str, macros: bool) -> bool {
    if let Some((scheme, target)) = text.split_once("://") {
        return !scheme.is_empty()
            && !target.is_empty()
            && (macros || !continues_url(target, after.chars()));
    }
    let Some((local, domain)) = text.split_once('@') else {
        return false;
    };
    if local.is_empty()
        || !domain.as_bytes().windows(3).any(
            |s| matches!(s, [a, b'.', b] if a.is_ascii_alphanumeric() && b.is_ascii_alphanumeric()),
        )
    {
        return false;
    }
    // A closing underscore or hash can end a quoted span. Only a
    // domain character can extend a complete mailbox on the right.
    macros
        || !(starts_domain_part(after)
            || before.ends_with(local_part_char)
            || before.ends_with(['/', ':']))
}

fn starts_domain_part(text: &str) -> bool {
    text.strip_prefix(['.', '-'])
        .unwrap_or(text)
        .starts_with(|c: char| c.is_ascii_alphanumeric())
}

fn domain_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '.' | '-')
}

fn domain_text(text: &str) -> bool {
    text.chars().all(domain_char)
}

// Look ahead without consuming a reference. The attribute pass still
// emits the value and reports diagnostics at the original location.
fn target_reference<'a>(
    after: &mut &'a str,
    attributes: &'a DocumentAttributes<'_>,
) -> Option<&'a str> {
    let candidate = after.strip_prefix('{')?;
    let (name, rest) = candidate.split_at(reference_name_len(candidate));
    if name.is_empty() {
        return None;
    }
    *after = rest.strip_prefix('}')?;
    match attributes.get(name) {
        Some(value) if value.is_presence() => Some(""),
        Some(value) => value.text(),
        None if AttributeMissingPolicy::from_attributes(attributes)
            == AttributeMissingPolicy::Drop =>
        {
            Some("")
        }
        None => None,
    }
}

// Expose the scheme only when a label, port or path continues the URL.
// The path stays intact through the macro stage, including Unicode and
// punctuation. An isolated value keeps its own substitutions.
fn extended_url(
    value: &str,
    parts: &mut [AttributeInlineFragment],
    after: &str,
    attributes: &DocumentAttributes<'_>,
    parser: Option<&ParserState<'_>>,
) -> Option<Range<usize>> {
    let [part] = parts else { return None };
    let (scheme, path) = value.split_once("://")?;
    if part.range != (0..value.len()) {
        return None;
    }
    let substitutions = target_substitutions(value, &part.profile, parser)?;
    if substitutions.contains(&Substitution::Macros)
        || !matches!(scheme, "http" | "https" | "ftp" | "irc")
        || path.is_empty()
        || path.contains(char::is_whitespace)
        || path.contains(['[', ']', '{', '}', '<', '>', '\u{fffd}'])
        || substitutions.contains(&Substitution::Quotes)
            && (['*', '^', '`'].iter().any(|&marker| {
                path.split_once(marker)
                    .is_some_and(|(_, rest)| rest.chars().skip(1).any(|c| c == marker))
            }) || path.contains('_') && !literal_underscores(path))
        || !continues_url(path, target_suffix(after, attributes))
    {
        return None;
    }
    let range = value.len() - path.len()..value.len();
    part.retain_slice(&range, range.start, attributes);
    Some(range)
}

// A delimiter and its argument can come from different references.
// Read only the characters needed to decide the boundary. The normal
// attribute pass retains the source positions and substitution order.
fn target_suffix<'a>(
    mut after: &'a str,
    attributes: &'a DocumentAttributes<'_>,
) -> impl Iterator<Item = char> {
    let mut resolved = "".chars();
    from_fn(move || {
        while resolved.as_str().is_empty() && after.starts_with('{') {
            resolved = target_reference(&mut after, attributes)?.chars();
        }
        if let Some(c) = resolved.next() {
            return Some(c);
        }
        let mut literal = after.chars();
        let c = literal.next();
        after = literal.as_str();
        c
    })
}

fn continues_url(target: &str, mut after: impl Iterator<Item = char>) -> bool {
    let Some(c) = after.next() else { return false };
    match c {
        '/' | '[' | '-' | '%' | '+' | '&' | '=' | '$' | '@' => true,
        // A colon in a path or query need not introduce a numeric port.
        ':' => after.next().is_some_and(|c| {
            c.is_ascii_digit()
                || c == '['
                || target.contains(['/', '?', '#']) && c.is_alphanumeric()
        }),
        // A closing parenthesis normally belongs to the surrounding text.
        // An explicit label can make it part of the target instead.
        ')' => {
            after.find(|&c| !c.is_ascii_alphanumeric() && !matches!(c, ':' | '/' | '-' | '.'))
                == Some('[')
        }
        // A closing span marker or sentence punctuation does not turn a
        // complete, explicitly unlinked value into a new link.
        '#' | '_' | '?' | ';' | '.' | '!' | ',' | '(' | '~' | '\'' | '*' => after
            .find(|c| !matches!(c, '#' | '_' | '?'))
            .is_some_and(|c| c.is_alphanumeric() || matches!(c, '[' | '{' | '/' | '%' | '-' | '=')),
        _ => c.is_ascii_alphanumeric(),
    }
}

// Read just enough of a suffix to see whether it extends the domain.
// Empty entries can occur on either side of the dot or inside a label.
fn next_domain_part<'a>(
    mut after: &'a str,
    attributes: &'a DocumentAttributes<'_>,
) -> Option<&'a str> {
    let mut separated = false;
    while !after.is_empty() {
        let part = if after.starts_with('{') {
            target_reference(&mut after, attributes)?
        } else if after.starts_with(['.', '-']) {
            let (mark, rest) = after.split_at(1);
            after = rest;
            mark
        } else {
            // Empty references have no width. A literal can finish a
            // label directly, while an adjacent attribute needs a separator.
            return after
                .starts_with(|c: char| c.is_ascii_alphanumeric())
                .then_some(after);
        };
        if part.is_empty() {
            continue;
        }
        let label = if separated {
            part
        } else {
            separated = true;
            part.strip_prefix(['.', '-'])?
        };
        if !label.is_empty() {
            return label
                .starts_with(|c: char| c.is_ascii_alphanumeric())
                .then_some(label);
        }
    }
    None
}

fn continues_target(after: &str) -> bool {
    after.starts_with(|c: char| c.is_ascii_alphanumeric())
        || after.starts_with(['/', '?', '#', '[', '_', '-', '%', '+'])
        || after.strip_prefix('.').is_some_and(|s| {
            s.starts_with(|c: char| c.is_ascii_alphanumeric() || matches!(c, '{' | '@'))
        })
}

pub(super) fn path_before_mailbox(text: &str, after: &str) -> bool {
    after.starts_with('@')
        && text
            .trim_end_matches(local_part_char)
            .ends_with(['/', ':', '>'])
}

fn protected_formatting(
    value: &str,
    before: &str,
    after: &str,
    plan: SubstitutionPlan,
    continues_name: bool,
) -> bool {
    // Underscores can belong to a mailbox if macros run before quotes.
    // Otherwise a marker in the value cannot close an enclosing span.
    (!plan.enabled(Substitution::Macros)
        || plan.precedes(Substitution::Quotes, Substitution::Macros))
        && (before.ends_with("__") && after.starts_with("__")
            || ['_', '#', '~', '*', '`', '^'].iter().any(|&mark| {
                (before.ends_with(mark) || after.starts_with(mark))
                    && value.contains(mark)
                    && !(mark == '_' && (after.starts_with('@') || continues_name))
            }))
}

fn reference_name_char(c: char, parser: Option<&ParserState<'_>>) -> bool {
    c.is_alphanumeric()
        || parser.is_some_and(|state| state.options.compatibility_mode == CompatibilityMode::Draft)
            && CharacterReference::name_continue(c)
}

// An underscore can occur in an XML name or belong to an emphasis
// span that the declaration already parsed.
fn plain_reference_prefix(
    value: &str,
    end: usize,
    parts: &[AttributeInlineFragment],
    parser: Option<&ParserState<'_>>,
) -> bool {
    !value[..end].contains('_')
        || parts
            .iter()
            .take_while(|part| part.range.start < end)
            .all(|part| {
                let text = &value[part.range.clone()];
                let length = end.min(part.range.end) - part.range.start;
                !text[..length].contains('_')
                    || target_edges(&part.profile, parser, Some(text))
                        .is_none_or(|(_, prefix, _)| length <= prefix)
            })
}

// When a reference spans declarations, only an amp; component can
// precede another name. Keep the unmatched suffix across boundaries.
#[derive(Clone, Copy, Debug, Default)]
struct ReferencePrefix(Option<&'static str>);

impl ReferencePrefix {
    fn advance(self, c: char, parser: Option<&ParserState<'_>>) -> Self {
        match (self.0, c) {
            (_, '&') | (Some(";"), ';') => Self(Some("amp;")),
            (Some(rest), c) if c == '#' || reference_name_char(c, parser) => {
                Self(Some(rest.strip_prefix(c).unwrap_or_default()))
            }
            _ => Self(None),
        }
    }

    fn with_text(self, text: &str, parser: Option<&ParserState<'_>>) -> Self {
        let (prefix, tail) = text
            .rsplit_once('&')
            .map_or((self, text), |(_, tail)| (Self(Some("amp;")), tail));
        if prefix.0.is_none() {
            return prefix;
        }
        tail.chars()
            .fold(prefix, |prefix, c| prefix.advance(c, parser))
    }

    fn visible_prefix(
        mut self,
        value: &str,
        before: &str,
        after: &str,
        parser: Option<&ParserState<'_>>,
    ) -> Option<usize> {
        // Plain words between adjacent references have no separate markup
        // to replay. Keep the chain in one run of text.
        if before.ends_with('}')
            && after.starts_with('{')
            && !value.is_empty()
            && value.chars().all(char::is_alphanumeric)
        {
            return Some(value.len());
        }
        self.0?;
        // An empty value cannot interrupt an unfinished character reference.
        if value.is_empty() {
            return Some(0);
        }
        let mut end = None;
        for (i, c) in value.char_indices() {
            if c == '&' {
                return end;
            }
            if c == ';' {
                end = Some(i + 1);
            }
            self = self.advance(c, parser);
            if self.0.is_none() {
                return end;
            }
        }
        if after.starts_with([';', '{']) || after.starts_with(char::is_alphanumeric) {
            return Some(value.len());
        }
        end
    }
}

// Keep explicit substitutions in one marker. Only expose the edges
// that can complete a link or replacement in the surrounding text.
fn protected_attribute_range(
    value: &str,
    original: &[AttributeInlineFragment],
    parts: &[AttributeInlineFragment],
    (before, after, attributes): (&str, &str, &DocumentAttributes<'_>),
    plan: SubstitutionPlan,
    context: TargetWord,
    parser: Option<&ParserState<'_>>,
) -> Option<Range<usize>> {
    let macros = plan.enabled(Substitution::Macros);
    if value.is_empty() && !macros && plan.precedes(Substitution::Attributes, Substitution::Quotes)
    {
        return None;
    }
    let full = Some(0..value.len());
    let (Some(first), Some(last)) = (parts.first(), parts.last()) else {
        return full;
    };
    let continues_name = continues_mailbox_name(value, before, after, attributes, plan);
    if value.contains("���")
        || (context.url.is_none() || !value[..first.range.start].ends_with(char::is_whitespace))
            && protected_formatting(value, before, after, plan, continues_name)
    {
        return full;
    }
    let reference = context.reference;
    if plan.precedes(Substitution::Attributes, Substitution::Replacements)
        && let Some(prefix) = reference.visible_prefix(value, before, after, parser)
        && plain_reference_prefix(value, prefix, parts, parser)
    {
        return (prefix < value.len()).then_some(prefix..value.len());
    }
    // A reference expanded after the macro stage cannot add arguments
    // or change the end of a target that the macro has already read.
    let role = plan.enabled(Substitution::Quotes) && (context.shorthand || before.ends_with("[."));
    if plan.precedes(Substitution::Macros, Substitution::Attributes) && !role {
        return full;
    }
    // The surrounding grammar splits plain values at commas in xrefs and
    // dots in roles. Explicitly formatted spans stay inside the value.
    let bracketed = role
        || plan.precedes(Substitution::Attributes, Substitution::Macros)
            && (before.ends_with(['[', '<'])
                || after.starts_with([']', ','])
                || after.starts_with(">>"));
    let (left, right) = context.adjacent_targets(value, before, after, plan);
    let prefix = &value[..first.range.start];
    let suffix = &value[last.range.end..];
    let complete = parts.len() == 1 && prefix.is_empty() && suffix.is_empty();
    if complete && !role && context.url.is_none() && owns_autolink(value, before, after, false) {
        return full;
    }
    let url = macros && TargetWord::default().with_text(value).url.is_some();
    let target = TargetSyntax {
        before,
        after,
        prefix: context.url,
        url,
        bracketed,
        plan,
    };
    if (bracketed
        || left
        || right
        || continues_name
        || macros && context.url.is_some()
        || url
        || macros && parts.len() > 1 && value.contains('@') && !value.contains(char::is_whitespace)
        || value == "+" && before.ends_with(' ')
        || after.starts_with(char::is_alphanumeric) && value.ends_with('\''))
        && !value.contains(['[', ']', '{', '}'])
        && (url || !value.contains('\\'))
        && parts
            .iter()
            .all(|part| simple_target_fragment(value, part, &target, parser))
    {
        if (value.is_ascii() || context.url.is_none() && !url && plain_identifier(value))
            && !value.contains('\\')
            && !value.contains("...")
        {
            return None;
        }
        if parts.len() == 1 && !value.contains(char::is_whitespace) {
            return Some(first.range.clone());
        }
    }
    if complete {
        return full;
    }
    // The exposed words already keep their own punctuation literal.
    // Check only the surrounding text for unrelated markup.
    let original = original.first()?.range.start..original.last()?.range.end;
    let start = if matches!(first.profile, AttributeProfile::Inline { .. })
        && plain_edge(&value[..original.start])
        && (left || prefix.starts_with(['-', '\'', '.', '=']))
        && (prefix.ends_with(char::is_whitespace)
            || plain_text(prefix)
            || original.start < first.range.start)
    {
        first.range.start
    } else {
        replacement_prefix(prefix, before)
    };
    let end = if matches!(last.profile, AttributeProfile::Inline { .. })
        && plain_edge(&value[original.end..])
        && (right && (suffix.starts_with(char::is_whitespace) || original.end > last.range.end)
            || !url && begins_replacement(suffix))
    {
        last.range.end
    } else {
        last.range.end + replacement_suffix(suffix, after)
    };
    Some(start..end)
}

fn begins_replacement(text: &str) -> bool {
    text.ends_with(['-', '\'', '.', '='])
        || text
            .rsplit_once('(')
            .is_some_and(|(_, tail)| matches!(tail, "" | "C" | "R" | "T" | "TM"))
}

fn plain_edge(text: &str) -> bool {
    !text.contains([
        '[', ']', '<', '>', '&', '*', '_', '`', '#', '~', '^', '\\', '"', '{', '}',
    ])
}

// Only the edge of an authored token can join a replacement across a
// reference. Keep whitespace and unrelated markup in their own context.
fn replacement_prefix(prefix: &str, before: &str) -> usize {
    if before.is_empty() || before.ends_with(char::is_whitespace) {
        return 0;
    }
    let token = prefix
        .split_once(char::is_whitespace)
        .map_or(prefix, |(word, _)| word);
    if token.contains([';', ')', '>'])
        && token.chars().all(|c| {
            c.is_alphanumeric() || matches!(c, '-' | '_' | '#' | '.' | ';' | ')' | '>' | '=')
        })
    {
        token.len()
    } else {
        0
    }
}

fn replacement_suffix(suffix: &str, after: &str) -> usize {
    let Some((head, tail)) = suffix.rsplit_once(['<', '&', '\\']) else {
        return suffix.len();
    };
    if !tail.contains([';', ' ', '\t', '\n'])
        && (tail.is_empty()
            || after.starts_with([';', '-', '=', ')'])
            || after.starts_with(char::is_alphanumeric))
    {
        head.trim_end_matches('\\').len()
    } else {
        suffix.len()
    }
}

fn plain_identifier(text: &str) -> bool {
    text.chars()
        .all(|c| is_name_word_char(c) || matches!(c, '-' | '.' | ':'))
        && !text.contains("...")
        && !text.contains("--")
        && literal_underscores(text)
}

// An underscore between letters belongs to the name. A pair of
// double underscores or two word boundaries can still delimit emphasis.
fn literal_underscores(text: &str) -> bool {
    if text.matches("__").nth(1).is_some() {
        return false;
    }
    let mut can_open = false;
    for (i, _) in text.match_indices('_') {
        if can_open && !text[i + 1..].starts_with(is_name_word_char) {
            return false;
        }
        can_open |= !text[..i].ends_with(is_name_word_char);
    }
    true
}

pub(super) fn local_part_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '%' | '+' | '-')
}

// A reference can supply just the middle of the name in
// _{user}a@example.org. Check the rest before treating '_' as markup.
fn continues_mailbox_name(
    value: &str,
    before: &str,
    after: &str,
    attributes: &DocumentAttributes<'_>,
    plan: SubstitutionPlan,
) -> bool {
    (after.starts_with(['.', '_']) || before.ends_with('_') && value.contains('_'))
        && plan.precedes(Substitution::Attributes, Substitution::Macros)
        && leads_to_mail_domain(target_suffix(after, attributes))
}

fn leads_to_mail_domain(after: impl Iterator<Item = char>) -> bool {
    after
        .take(EMAIL_LOCAL_PART_MAX)
        .find(|&c| !local_part_char(c))
        == Some('@')
}

// In bugs+{flag}@example.org the local part starts before the value.
// A dash can be literal there even if it starts the expanded fragment.
pub(super) fn literal_mailbox_part(
    text: &str,
    before: &str,
    after: &str,
    substitutions: &[Substitution],
) -> bool {
    if !text.contains('_') && !text.contains("--")
        || !text.chars().all(local_part_char)
        || !leads_to_mail_domain(after.chars())
        || text.contains('_') && substitutions.contains(&Substitution::Quotes)
        || text.contains("...")
    {
        return false;
    }
    if text.starts_with('-')
        && !(before.ends_with(local_part_char)
            || before.ends_with('}')
            || before.ends_with("mailto:"))
    {
        return false;
    }
    !substitutions.contains(&Substitution::Replacements)
        || !(text
            .strip_prefix("--")
            .is_some_and(|tail| tail.starts_with(is_name_word_char))
            && before.ends_with(is_name_word_char)
            || has_replacement(text, substitutions))
}

struct TargetSyntax<'a> {
    before: &'a str,
    after: &'a str,
    prefix: Option<UrlPrefix>,
    url: bool,
    bracketed: bool,
    plan: SubstitutionPlan,
}

fn simple_target_fragment(
    value: &str,
    part: &AttributeInlineFragment,
    target: &TargetSyntax<'_>,
    parser: Option<&ParserState<'_>>,
) -> bool {
    let text = &value[part.range.clone()];
    let Some(substitutions) = target_substitutions(text, &part.profile, parser) else {
        return false;
    };
    let s = strip_url_backslash_escapes(text);
    let s = s.as_ref();
    let tail = if part.range.end == value.len() {
        target.after
    } else {
        &value[part.range.end..]
    };
    let head = if part.range.start == 0 {
        target.before
    } else {
        &value[..part.range.start]
    };
    if s.ends_with(" +") && substitutions.contains(&Substitution::PostReplacements)
        || head.ends_with('>') && owns_autolink(s, head, tail, false)
        || !target.url && path_before_mailbox(s, tail)
        || substitutions.contains(&Substitution::Macros) && owns_autolink(s, "", "", true)
        || s.contains('&') && s.contains(';')
    {
        return false;
    }
    // A closing parenthesis at the end of a path can belong to the
    // sentence. The URL grammar balances it with any preceding opener.
    let s = if target.prefix.is_some() {
        s.trim_end_matches(')')
    } else {
        s
    };
    if plain_text(s) || plain_identifier(s) {
        return true;
    }
    // A closing angle is syntax only when the URL has an opening
    // angle and the closer is escaped at the macro stage.
    let closes_url = target.prefix == Some(UrlPrefix::Angle)
        && s.contains('>')
        && (substitutions.contains(&Substitution::SpecialChars)
            || target
                .plan
                .precedes(Substitution::Attributes, Substitution::SpecialChars)
                && target
                    .plan
                    .precedes(Substitution::SpecialChars, Substitution::Macros));
    let quoted_argument = target.bracketed && s.contains(',');
    let mailbox = tail.starts_with('@');
    if literal_mailbox_part(s, head, tail, substitutions) {
        return true;
    }
    if s.starts_with('_') && (!mailbox || s.starts_with("__")) {
        return s.trim_start_matches('_').chars().all(char::is_alphanumeric);
    }
    !s.contains("://")
        && (target.url
            || !s.contains("...") && (mailbox && !s.starts_with('-') || !s.contains("--")))
        && !s.starts_with(['#', '~'])
        && s.matches(['_', '~', '#']).nth(1).is_none()
        && s.chars().all(|c| {
            c.is_alphanumeric()
                || target.bracketed && matches!(c, ' ' | ',')
                || quoted_argument && c == '"'
                || closes_url && matches!(c, '>' | '(' | ')' | '!' | ',')
                || matches!(
                    c,
                    '_' | '.'
                        | '-'
                        | '+'
                        | '%'
                        | '@'
                        | '#'
                        | '~'
                        | '&'
                        | '/'
                        | '?'
                        | ':'
                        | '='
                        | ';'
                )
        })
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

/// One expanded value in processed coordinates. Fragment offsets are relative
/// to the start of this value.
pub(super) struct AttributeSpan<'a> {
    pub(super) range: Range<usize>,
    pub(super) escaping: usize,
    pub(super) profiled: bool,
    pub(super) prepared: &'a [AttributeTextFragment],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ProcessedKind {
    Attribute,
    // Declaration values have a character-escaping stage before body expansion.
    PreparedAttribute {
        document: bool,
        profiled: bool,
        fragments: Box<[AttributeTextFragment]>,
    },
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
        matches!(self, Self::Attribute | Self::PreparedAttribute { .. })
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
        self.attribute_values(original_start)
            .map(|value| value.range)
            .collect()
    }

    pub(super) fn attribute_values(
        &self,
        original_start: usize,
    ) -> impl Iterator<Item = AttributeSpan<'_>> {
        self.attribute_values_in(original_start, 0..usize::MAX)
    }

    // A paragraph can contain a separate plain node for every reference.
    // Use the same cumulative offsets as location mapping, and keep the
    // sequential path for overlapping edits and nested slices.
    pub(super) fn attribute_values_in(
        &self,
        original_start: usize,
        range: Range<usize>,
    ) -> impl Iterator<Item = AttributeSpan<'_>> {
        let indexed = self
            .replacements
            .first()
            .is_some_and(|rep| rep.absolute_start >= original_start);
        let end = move |rep: &Replacement| {
            if !indexed {
                return None;
            }
            usize::try_from(rep.processed_end?)
                .ok()?
                .checked_sub(original_start)
        };
        let first = if range.start == 0 {
            0
        } else {
            self.replacements
                .partition_point(|rep| end(rep).is_some_and(|pos| pos <= range.start))
        };
        let (skipped, remaining) = self.replacements.split_at(first);
        let (mut original_cursor, mut processed_cursor) = skipped
            .last()
            .and_then(|rep| Some((rep.absolute_end, end(rep)?)))
            .unwrap_or((original_start, 0));
        let empty = range.is_empty();
        remaining
            .iter()
            .take_while(move |rep| {
                !empty && end(rep).is_none_or(|pos| pos.saturating_sub(rep.byte_len) < range.end)
            })
            .filter_map(move |replacement| {
                if replacement.absolute_start < original_cursor {
                    return None;
                }
                let start = processed_cursor + (replacement.absolute_start - original_cursor);
                processed_cursor = start + replacement.byte_len;
                original_cursor = replacement.absolute_end;
                let (escaping, profiled, prepared): (_, _, &[AttributeTextFragment]) =
                    match &replacement.kind {
                        ProcessedKind::PreparedAttribute {
                            document,
                            profiled,
                            fragments,
                        } => (usize::from(*document), *profiled, fragments),
                        ProcessedKind::Attribute => (0, false, &[]),
                        ProcessedKind::AttributePassthrough
                        | ProcessedKind::EscapedAttribute
                        | ProcessedKind::Escape
                        | ProcessedKind::Indentation
                        | ProcessedKind::Missing(_)
                        | ProcessedKind::DroppedLine
                        | ProcessedKind::Passthrough => return None,
                    };
                (start < processed_cursor && processed_cursor > range.start && start < range.end)
                    .then_some(AttributeSpan {
                        range: start..processed_cursor,
                        escaping,
                        profiled,
                        prepared,
                    })
            })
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
                    ProcessedKind::Attribute | ProcessedKind::PreparedAttribute { .. } => {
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
