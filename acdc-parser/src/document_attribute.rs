//! Internal document-attribute registry and assignment policy.
//!
//! Public document values use [`DocumentAttributeValue`]. This module owns the
//! private inputs needed to decide an assignment without coupling element
//! attributes to document policy.

use std::{
    borrow::Cow,
    cell::RefCell,
    path::Path,
    sync::{Arc, LazyLock},
};

use chrono::{DateTime, Local, TimeZone, Utc};
use rustc_hash::FxHashMap;

use crate::{
    AttributeValue, CompatibilityMode, DocumentAttributeAssignment, DocumentAttributeValue,
    DocumentAttributes, Error, OptionsError, SafeMode, SourceLocation, model::RawAttributes,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AttributeMissingPolicy {
    Drop,
    DropLine,
    Skip,
    Warn,
}

impl AttributeMissingPolicy {
    pub(crate) fn from_attributes(attributes: &DocumentAttributes<'_>) -> Self {
        match attributes.text("attribute-missing") {
            Some("drop") => Self::Drop,
            Some("drop-line") => Self::DropLine,
            Some("warn") => Self::Warn,
            Some(_) | None => Self::Skip,
        }
    }
}

pub(crate) fn parse_ruby_integer_magnitude(value: &str) -> usize {
    let value = value.trim_start_matches(|ch: char| ch.is_ascii_whitespace());
    let value = value
        .strip_prefix('-')
        .or_else(|| value.strip_prefix('+'))
        .unwrap_or(value);
    let mut digits = value.bytes().peekable();
    let mut number = 0usize;
    while let Some(digit) = digits.next() {
        if !digit.is_ascii_digit() {
            break;
        }
        number = number
            .saturating_mul(10)
            .saturating_add(usize::from(digit - b'0'));
        if digits.peek() == Some(&b'_') {
            digits.next();
        }
    }
    number
}

/// Emulate Ruby's `String#to_i` using leading ASCII whitespace and a signed
/// decimal prefix, including underscores between digits. Missing digits produce
/// zero and overflow saturates.
pub(crate) fn ruby_to_isize(value: &str) -> isize {
    let value = value.trim_start_matches(|ch: char| ch.is_ascii_whitespace());
    let magnitude = parse_ruby_integer_magnitude(value);
    if value.starts_with('-') {
        isize::try_from(magnitude).map_or(isize::MIN, isize::saturating_neg)
    } else {
        isize::try_from(magnitude).unwrap_or(isize::MAX)
    }
}

pub(crate) const DEFAULT_MAX_INCLUDE_DEPTH: i128 = 64;
pub(crate) const MAX_INCLUDE_DEPTH_ATTR: &str = "max-include-depth";
static DEFAULT_MAX_INCLUDE_DEPTH_VALUE: DocumentAttributeValue<'static> =
    DocumentAttributeValue::integer(DEFAULT_MAX_INCLUDE_DEPTH);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AttributeOrigin {
    Processor,
    /// Computed text, distinct from caller-supplied processor defaults.
    Derived,
    Caller,
    Document,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AttributeLock {
    Unlocked,
    Locked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AssignmentState {
    pub(crate) origin: AttributeOrigin,
    pub(crate) lock: AttributeLock,
}

impl AssignmentState {
    pub(crate) const PROCESSOR: Self = Self {
        origin: AttributeOrigin::Processor,
        lock: AttributeLock::Unlocked,
    };

    pub(crate) const DERIVED: Self = Self {
        origin: AttributeOrigin::Derived,
        lock: AttributeLock::Unlocked,
    };

    const PROCESSOR_LOCKED: Self = Self {
        lock: AttributeLock::Locked,
        ..Self::PROCESSOR
    };

    const CALLER_LOCKED: Self = Self {
        origin: AttributeOrigin::Caller,
        lock: AttributeLock::Locked,
    };

    pub(crate) const fn document() -> Self {
        Self {
            origin: AttributeOrigin::Document,
            lock: AttributeLock::Unlocked,
        }
    }
}

pub(crate) fn nested_attribute_is_inherited(name: &str) -> bool {
    !matches!(
        name,
        "doctype"
            | "toc"
            | "toc-placement"
            | "toc-position"
            | "notitle"
            | "showtitle"
            | "compat-mode"
    )
}

pub(crate) fn normalize_toc_attributes<'a>(
    attributes: &mut DocumentAttributes<'a>,
) -> Vec<(Cow<'a, str>, DocumentAttributeAssignment<'a>)> {
    let legacy = attributes.contains_key("toc2");
    let Some(toc) = legacy.then_some("left").or_else(|| {
        attributes
            .get("toc")
            .map(|value| value.text().unwrap_or_default())
    }) else {
        return Vec::new();
    };
    let placement = attributes
        .get("toc-placement")
        .map_or("macro", |value| value.text().unwrap_or_default());
    let explicit_position = if placement == "auto" {
        attributes.text("toc-position").unwrap_or_default()
    } else {
        placement
    };
    if toc.is_empty() && explicit_position.is_empty() {
        return Vec::new();
    }
    let position = if explicit_position.is_empty() {
        if toc.is_empty() { "left" } else { toc }
    } else {
        explicit_position
    };
    let (position, placement, sidebar) = match position {
        "left" | "<" | "&lt;" => (Some("left"), "auto", true),
        "right" | ">" | "&gt;" => (Some("right"), "auto", true),
        "top" | "^" => (Some("top"), "auto", true),
        "bottom" | "v" => (Some("bottom"), "auto", true),
        "macro" => (Some("content"), "macro", false),
        "preamble" => (Some("content"), "preamble", false),
        _ => (None, "auto", false),
    };
    let mut assignments: Vec<(Cow<'a, str>, DocumentAttributeAssignment<'a>)> = vec![
        (
            "toc".into(),
            DocumentAttributeAssignment::Set(DocumentAttributeValue::presence()),
        ),
        (
            "toc-placement".into(),
            DocumentAttributeAssignment::Set(placement.into()),
        ),
        (
            "toc-position".into(),
            position.map_or(DocumentAttributeAssignment::Unset, |value| {
                DocumentAttributeAssignment::Set(value.into())
            }),
        ),
    ];
    if legacy {
        assignments.push(("toc2".into(), DocumentAttributeAssignment::Unset));
    }
    if sidebar && !attributes.contains_key("toc-class") {
        assignments.push((
            "toc-class".into(),
            DocumentAttributeAssignment::Set("toc2".into()),
        ));
    }
    for (name, assignment) in &assignments {
        attributes.normalize_assignment(name.clone(), assignment.clone());
    }
    assignments
}

pub(crate) fn initialize_nested_attributes<'a>(
    attributes: &mut DocumentAttributes<'a>,
) -> Vec<(Cow<'a, str>, DocumentAttributeAssignment<'a>)> {
    let mut assignments = Vec::new();
    let placement = attributes.get("toc-placement").map_or_else(
        || DocumentAttributeValue::from("auto"),
        |value| value.clone().into_static(),
    );
    let compat = attributes
        .contains_key("compat-mode")
        .then(DocumentAttributeValue::presence);
    for (name, value) in [
        ("doctype", Some(DocumentAttributeValue::from("article"))),
        ("toc", None),
        ("toc-placement", Some(placement)),
        ("toc-position", None),
        ("notitle", Some(DocumentAttributeValue::presence())),
        ("showtitle", None),
        ("compat-mode", compat),
    ] {
        let assignment = value.map_or(
            DocumentAttributeAssignment::Unset,
            DocumentAttributeAssignment::Set,
        );
        if attributes.get(name) != assignment.value() {
            assignments.push((name.into(), assignment.clone()));
        }
        attributes.set_entry(name.into(), assignment, AssignmentState::PROCESSOR);
    }
    let mut old_flags = attributes
        .iter()
        .filter(|(name, _)| is_doctype_flag(name))
        .map(|(name, _)| name.to_owned())
        .collect::<Vec<_>>();
    old_flags.sort_unstable();
    let mut flags = vec!["doctype-article".to_owned()];
    for name in ["backend", "basebackend"] {
        if let Some(value) = attributes
            .get(name)
            .and_then(DocumentAttributeValue::as_str)
        {
            flags.push(format!("{name}-{value}-doctype-article"));
        }
    }
    for name in old_flags {
        if !flags.contains(&name) {
            attributes.set_entry(
                name.clone().into(),
                DocumentAttributeAssignment::Unset,
                AssignmentState::PROCESSOR,
            );
            assignments.push((name.into(), DocumentAttributeAssignment::Unset));
        }
    }
    for name in flags {
        let assignment = DocumentAttributeAssignment::Set(DocumentAttributeValue::presence());
        if !attributes.contains_key(&name) {
            assignments.push((name.clone().into(), assignment.clone()));
        }
        attributes.set_entry(name.into(), assignment, AssignmentState::PROCESSOR);
    }
    assignments
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AssignmentPolicy {
    Modifiable,
    SoftSetOnly,
    ApiOnly,
    ReadOnly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct AttributeSpec {
    pub(crate) default: Option<&'static DocumentAttributeValue<'static>>,
    assignment_policy: AssignmentPolicy,
    intrinsic: bool,
}

const TEXT_MODIFIABLE: AttributeSpec = AttributeSpec {
    default: None,
    assignment_policy: AssignmentPolicy::Modifiable,
    intrinsic: false,
};
const TEXT_API_ONLY: AttributeSpec = AttributeSpec {
    assignment_policy: AssignmentPolicy::ApiOnly,
    ..TEXT_MODIFIABLE
};
const TEXT_READ_ONLY: AttributeSpec = AttributeSpec {
    assignment_policy: AssignmentPolicy::ReadOnly,
    ..TEXT_MODIFIABLE
};
const INTRINSIC_API_ONLY: AttributeSpec = AttributeSpec {
    intrinsic: true,
    ..TEXT_API_ONLY
};
const INTRINSIC_MODIFIABLE: AttributeSpec = AttributeSpec {
    intrinsic: true,
    ..TEXT_MODIFIABLE
};
const INTRINSIC_READ_ONLY: AttributeSpec = AttributeSpec {
    intrinsic: true,
    ..TEXT_READ_ONLY
};
const POST_CONVERSION_READ_ONLY: AttributeSpec = INTRINSIC_READ_ONLY;
const MAX_INCLUDE_DEPTH: AttributeSpec = AttributeSpec {
    default: Some(&DEFAULT_MAX_INCLUDE_DEPTH_VALUE),
    assignment_policy: AssignmentPolicy::ApiOnly,
    intrinsic: false,
};

const READ_ONLY_EXACT: &[&str] = &["asciidoctor", "asciidoctor-version"];
const API_ONLY_EXACT: &[&str] = &[
    "allow-uri-read",
    "max-attribute-value-size",
    "skip-front-matter",
];
const INTRINSIC_HEADER_LISTED_EXACT: &[&str] = &[
    "backend",
    "docdate",
    "docdatetime",
    "doctime",
    "docyear",
    "localdate",
    "localdatetime",
    "localtime",
    "localyear",
    "outfilesuffix",
];
const READ_ONLY_PREFIXES: &[&str] = &[
    "backend-",
    "basebackend-",
    "doctype-",
    "filetype-",
    "safe-mode-",
];
/// Attributes that acdc's consumers read only from the end-of-header
/// snapshot, so a body entry doesn't change what they control: header-only
/// attributes from the language's attribute reference, and acdc's own `csp`, `dark-mode`,
/// `highlight-css`, and `highlight-style`. Body entries still apply in source
/// order for attribute references. Header-only attributes that acdc honors in
/// the body, such as `icons` and `stem`, and ones it doesn't implement are not
/// listed. Keep it sorted.
const HEADER_ONLY_EXACT: &[&str] = &[
    "author",
    "authorinitials",
    "authors",
    "copycss",
    "csp",
    "dark-mode",
    "description",
    "docinfo",
    "docinfodir",
    "docinfosubs",
    "doctitle",
    "doctype",
    "email",
    "eqnums",
    "firstname",
    "fragment",
    "highlight-css",
    "highlight-style",
    "keywords",
    "lang",
    "lastname",
    "linkcss",
    "man-linkstyle",
    "manmanual",
    "mansource",
    "mantitle",
    "manvolnum",
    "max-width",
    "middlename",
    "noheader",
    "nolang",
    "reproducible",
    "revdate",
    "revnumber",
    "revremark",
    "source-highlighter",
    "stylesdir",
    "stylesheet",
    "toc",
    "toc-class",
    "toc-title",
    "toclevels",
    "untitled-label",
    "version-label",
    "webfonts",
];

/// Whether a body entry for `name` leaves the feature it controls unchanged.
pub(crate) fn is_header_only(name: &str) -> bool {
    HEADER_ONLY_EXACT.binary_search(&name).is_ok()
}

/// Whether Asciidoctor reads `:name:` as an attribute entry: after any leading
/// `!`, the name must start with a letter, a digit, or `_`.
pub(crate) fn starts_like_entry_name(name: &str) -> bool {
    name.chars().next().is_some_and(is_name_word_char)
}

/// The name Asciidoctor gives an attribute entry: every character other than a
/// word character or `-` removed, and the rest lowercased.
pub(crate) fn normalized_entry_name(name: &str) -> Cow<'_, str> {
    if name.bytes().all(|byte| {
        byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-')
    }) {
        return Cow::Borrowed(name);
    }
    let normalized: String = name
        .chars()
        .filter(|&character| character == '-' || is_name_word_char(character))
        .flat_map(char::to_lowercase)
        .collect();
    if normalized == name {
        Cow::Borrowed(name)
    } else {
        Cow::Owned(normalized)
    }
}

/// A word character in an attribute name, as Ruby's `\p{Word}` reads it in
/// Asciidoctor: a letter, a mark, a decimal digit, or a connector such as `_`.
pub(crate) fn is_name_word_char(character: char) -> bool {
    if character.is_ascii() {
        character.is_ascii_alphanumeric() || character == '_'
    } else {
        // Unlike Ruby's `\p{Word}`, the Unicode `\w` that `regex_syntax`
        // implements includes the join controls.
        !is_join_control(character) && regex_syntax::is_word_character(character)
    }
}

/// The zero-width non-joiner (U+200C) and zero-width joiner (U+200D).
const fn is_join_control(character: char) -> bool {
    matches!(character, '\u{200C}' | '\u{200D}')
}

/// A word character in an attribute reference name: Draft mode also accepts the
/// join controls, which Asciidoctor mode, like Asciidoctor, doesn't.
fn is_reference_word_char(character: char, mode: CompatibilityMode) -> bool {
    is_name_word_char(character) || (mode == CompatibilityMode::Draft && is_join_control(character))
}

/// Whether `character` can continue an attribute reference name.
pub(crate) fn continues_reference_name(character: char, mode: CompatibilityMode) -> bool {
    character == '-' || is_reference_word_char(character, mode)
}

/// Whether `character` can start an attribute reference name.
pub(crate) fn starts_reference_name(character: char, mode: CompatibilityMode) -> bool {
    is_reference_word_char(character, mode)
}

/// The byte length of the attribute reference name that starts `text`, or 0.
/// As in Asciidoctor, the name starts with a word character and continues with
/// word characters and `-`.
pub(crate) fn reference_name_len(text: &str, mode: CompatibilityMode) -> usize {
    let mut characters = text.char_indices();
    if !characters
        .next()
        .is_some_and(|(_, character)| starts_reference_name(character, mode))
    {
        return 0;
    }
    characters
        .find(|&(_, character)| !continues_reference_name(character, mode))
        .map_or(text.len(), |(end, _)| end)
}

/// Whether `{name}` is an attribute reference in `mode`.
pub(crate) fn is_reference_name(name: &str, mode: CompatibilityMode) -> bool {
    !name.is_empty() && reference_name_len(name, mode) == name.len()
}

/// Join the lines of a wrapped attribute value. Every line but the last ends
/// with a wrap marker. A soft wrap (` \`) drops its backslash and joins the next
/// line after the space, and a hard wrap (` + \`) keeps its marker and a line
/// break, as Asciidoctor does.
pub(crate) fn join_wrapped_value(lines: &[&str]) -> String {
    // Each line keeps at most its own length plus a line break.
    let mut value = String::with_capacity(lines.iter().map(|line| line.len() + 1).sum());
    for line in lines {
        append_wrapped_line(&mut value, line);
    }
    value
}

/// The reader may receive the next line from a different input buffer.
pub(crate) fn append_wrapped_line(value: &mut String, line: &str) {
    if value.ends_with(" + \\") {
        value.push('\n');
    }
    if !line.ends_with(" + \\")
        && let Some(text) = line.strip_suffix(" \\")
    {
        value.push_str(text);
        value.push(' ');
    } else {
        value.push_str(line);
    }
}

fn assignment_policy(name: &str, mode: CompatibilityMode) -> AssignmentPolicy {
    // Asciidoctor locks the fallback home but lets the document replace
    // an explicit soft value. Draft keeps the intrinsic read-only.
    if name == "user-home" && mode == CompatibilityMode::Asciidoctor {
        AssignmentPolicy::SoftSetOnly
    } else {
        attribute_spec(name).assignment_policy
    }
}

/// Look up a static specification without allocating.
fn attribute_spec(name: &str) -> AttributeSpec {
    if let Some(spec) = default_spec(name) {
        spec
    } else if let Some(spec) = intrinsic_spec(name) {
        spec
    } else if READ_ONLY_EXACT.contains(&name) {
        TEXT_READ_ONLY
    } else if API_ONLY_EXACT.contains(&name) {
        TEXT_API_ONLY
    } else {
        // Unregistered user and converter attributes remain modifiable opaque text.
        debug_assert_ne!(name, "");
        TEXT_MODIFIABLE
    }
}

fn default_spec(name: &str) -> Option<AttributeSpec> {
    (name == MAX_INCLUDE_DEPTH_ATTR).then_some(MAX_INCLUDE_DEPTH)
}

fn intrinsic_spec(name: &str) -> Option<AttributeSpec> {
    if matches!(name, "outdir" | "outfile") {
        Some(POST_CONVERSION_READ_ONLY)
    } else if INTRINSIC_HEADER_LISTED_EXACT.contains(&name) {
        Some(INTRINSIC_MODIFIABLE)
    } else if matches!(
        name,
        "basebackend"
            | "embedded"
            | "htmlsyntax"
            | "safe-mode-level"
            | "safe-mode-name"
            | "user-home"
    ) || READ_ONLY_PREFIXES
        .iter()
        .any(|prefix| name.starts_with(prefix))
    {
        Some(INTRINSIC_READ_ONLY)
    } else if matches!(
        name,
        "docdir" | "docfile" | "docfilesuffix" | "docname" | "filetype"
    ) {
        Some(INTRINSIC_API_ONLY)
    } else {
        None
    }
}

pub(crate) fn default_value(name: &str) -> Option<&'static DocumentAttributeValue<'static>> {
    default_spec(name).and_then(|spec| spec.default)
}

pub(crate) fn is_intrinsic(name: &str) -> bool {
    attribute_spec(name).intrinsic
}

const BACKEND_FLAG_PREFIXES: [&str; 4] = ["backend-", "basebackend-", "doctype-", "filetype-"];

fn is_doctype_flag(name: &str) -> bool {
    name.starts_with("doctype-")
        || ((name.starts_with("backend-") || name.starts_with("basebackend-"))
            && name.contains("-doctype-"))
}

fn backend_owns_attribute(name: &str) -> bool {
    matches!(
        name,
        "backend" | "basebackend" | "filetype" | "htmlsyntax" | "embedded"
    ) || BACKEND_FLAG_PREFIXES
        .iter()
        .any(|prefix| name.starts_with(prefix))
}

fn initialize_convenience_attributes(defaults: &mut RawAttributes<'_>) {
    let doctype = defaults.get("doctype").and_then(|value| match value {
        AttributeValue::String(value) => Some(value.clone()),
        AttributeValue::Bool(_) | AttributeValue::None => None,
    });
    if defaults.contains_key("doctype") {
        defaults.retain(|name, _| !is_doctype_flag(name));
    }
    for name in ["backend", "basebackend", "filetype", "doctype"] {
        let Some(value) = defaults.get(name).cloned() else {
            continue;
        };
        let prefix = format!("{name}-");
        defaults.retain(|key, _| !key.starts_with(&prefix));
        if let AttributeValue::String(value) = value {
            defaults.insert(format!("{name}-{value}").into(), "".into());
            if matches!(name, "backend" | "basebackend")
                && let Some(doctype) = &doctype
            {
                defaults.insert(
                    format!("{name}-{value}-doctype-{doctype}").into(),
                    "".into(),
                );
            }
        }
    }
}

fn input_names(inputs: RawAttributes<'_>, mode: CompatibilityMode) -> RawAttributes<'_> {
    if mode == CompatibilityMode::Draft
        || !inputs.keys().any(|key| key.chars().any(char::is_uppercase))
    {
        return inputs;
    }
    inputs
        .into_iter()
        .map(|(name, value)| {
            let name = if name.chars().any(char::is_uppercase) {
                Cow::Owned(name.to_lowercase())
            } else {
                name
            };
            (name, value)
        })
        .collect()
}

/// Resolve caller precedence and processor-derived flags before parsing starts.
pub(crate) fn initialize_configuration<'a>(
    overrides: RawAttributes<'a>,
    defaults: RawAttributes<'a>,
    mode: CompatibilityMode,
) -> Result<DocumentAttributes<'a>, OptionsError> {
    let mut overrides = input_names(overrides, mode);
    let mut defaults = input_names(defaults, mode);
    if defaults.contains_key("backend") {
        overrides.retain(|name, _| !backend_owns_attribute(name));
    }
    initialize_convenience_attributes(&mut defaults);
    let mut attributes = DocumentAttributes::default();
    for (name, value) in overrides {
        attributes.apply_input(name, value, Some(AssignmentState::CALLER_LOCKED))?;
    }
    for (name, value) in defaults {
        let state = default_assignment_state(&name, attributes.is_explicit(&name), mode);
        attributes.apply_input(name, value, state)?;
    }
    Ok(attributes)
}

fn default_assignment_state(
    name: &str,
    has_override: bool,
    mode: CompatibilityMode,
) -> Option<AssignmentState> {
    if name == "backend" {
        Some(AssignmentState::PROCESSOR_LOCKED)
    } else if !has_override || assignment_policy(name, mode) == AssignmentPolicy::ReadOnly {
        Some(AssignmentState::PROCESSOR)
    } else {
        None
    }
}

/// A source declaration to set or unset a document attribute, before policy checks and validation.
#[derive(Debug)]
pub(crate) struct AttributeDeclaration<'a> {
    pub(crate) name: &'a str,
    pub(crate) value: RawAttributeValue<'a>,
    /// Text after the separator of an unset entry, which the entry ignores.
    pub(crate) ignored_value: Option<Cow<'a, str>>,
}

impl<'a> AttributeDeclaration<'a> {
    /// The attribute the entry sets. Asciidoctor mode normalizes the name as
    /// written; Draft mode keeps it.
    pub(crate) fn attribute_name(&self, mode: CompatibilityMode) -> Cow<'a, str> {
        match mode {
            CompatibilityMode::Asciidoctor => normalized_entry_name(self.name),
            CompatibilityMode::Draft => Cow::Borrowed(self.name),
        }
    }

    pub(crate) fn resolve_value(
        &self,
        attributes: &DocumentAttributes<'_>,
        mode: CompatibilityMode,
    ) -> (RawAttributeValue<'a>, Option<String>) {
        let is_leveloffset = self.attribute_name(mode) == "leveloffset";
        // Asciidoctor resolves literal signed offsets before attribute substitutions.
        // A sign introduced by a reference therefore remains an absolute value.
        if is_leveloffset
            && mode == CompatibilityMode::Asciidoctor
            && let RawAttributeValue::Text(text) = &self.value
            && let Some(value) = resolve_relative_leveloffset(text, attributes, mode)
        {
            return (RawAttributeValue::Resolved(value.into()), None);
        }
        let (mut value, warning) = self.value.resolve_with_warning(attributes);
        if is_leveloffset
            && mode == CompatibilityMode::Draft
            && let RawAttributeValue::Resolved(resolved) = &value
            && let Some(text) = resolved.text()
            && let Some(offset) = resolve_relative_leveloffset(text, attributes, mode)
        {
            value = RawAttributeValue::Resolved(offset.into());
        }
        (value, warning)
    }
}

fn resolve_relative_leveloffset(
    text: &str,
    attributes: &DocumentAttributes<'_>,
    mode: CompatibilityMode,
) -> Option<String> {
    let current = attributes.text("leveloffset").map_or(0, ruby_to_isize);
    let resolved = match mode {
        CompatibilityMode::Asciidoctor => {
            if let Some(value) = text.strip_prefix('+') {
                current.saturating_add(ruby_to_isize(value))
            } else {
                current.saturating_sub(ruby_to_isize(text.strip_prefix('-')?))
            }
        }
        CompatibilityMode::Draft if text.starts_with(['+', '-']) => {
            current.saturating_add(ruby_to_isize(text))
        }
        CompatibilityMode::Draft => return None,
    };
    Some(resolved.to_string())
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum RawAttributeValue<'a> {
    Text(Cow<'a, str>),
    Resolved(DocumentAttributeValue<'a>),
    Set,
    Unset,
}

impl RawAttributeValue<'_> {
    pub(crate) fn into_static(self) -> RawAttributeValue<'static> {
        match self {
            Self::Text(text) => RawAttributeValue::Text(Cow::Owned(text.into_owned())),
            Self::Resolved(value) => RawAttributeValue::Resolved(value.into_static()),
            Self::Set => RawAttributeValue::Set,
            Self::Unset => RawAttributeValue::Unset,
        }
    }

    pub(crate) fn resolve_with_warning(
        &self,
        attributes: &DocumentAttributes<'_>,
    ) -> (Self, Option<String>) {
        use crate::model::substitution::resolve_attribute_entry_text;
        match self {
            Self::Text(Cow::Borrowed(text)) => {
                let (value, warning) = resolve_attribute_entry_text(text, attributes);
                (Self::Resolved(value), warning)
            }
            Self::Text(Cow::Owned(text)) => {
                let (value, warning) = resolve_attribute_entry_text(text, attributes);
                (Self::Resolved(value.into_static()), warning)
            }
            Self::Resolved(value) => (Self::Resolved(value.clone()), None),
            Self::Set => (Self::Set, None),
            Self::Unset => (Self::Unset, None),
        }
    }
}

impl<'a> From<AttributeValue<'a>> for RawAttributeValue<'a> {
    fn from(value: AttributeValue<'a>) -> Self {
        match value {
            AttributeValue::String(value) => Self::Text(value),
            AttributeValue::Bool(true) => Self::Set,
            AttributeValue::Bool(false) | AttributeValue::None => Self::Unset,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct InvalidAttributeValue {
    pub(crate) value: String,
    pub(crate) expected: &'static str,
}

impl InvalidAttributeValue {
    pub(crate) fn into_error(self, name: &str, source_location: Option<SourceLocation>) -> Error {
        Error(crate::error::Detail::InvalidDocumentAttribute {
            name: name.to_string(),
            value: self.value,
            expected: self.expected,
            location: source_location.map(Box::new),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AssignmentDecision {
    Apply,
    Reject,
}

#[derive(Debug)]
pub(crate) struct AssignmentRequest<'a> {
    pub(crate) mode: CompatibilityMode,
    pub(crate) raw: RawAttributeValue<'a>,
    pub(crate) state: AssignmentState,
    pub(crate) in_header: bool,
    pub(crate) force_locked: bool,
    pub(crate) source_location: Option<SourceLocation>,
}

fn current_lock_rejects(
    name: &str,
    current: Option<(AssignmentState, bool)>,
    request: &AssignmentRequest<'_>,
) -> bool {
    if request.state.origin != AttributeOrigin::Document {
        return false;
    }
    if request.force_locked {
        return true;
    }
    let Some((current, current_is_set)) = current else {
        return false;
    };
    if current.lock == AttributeLock::Unlocked {
        return false;
    }

    // Asciidoctor lets a caller-set `sectnums` value become flexible after the
    // header, but a caller-requested unset remains locked.
    !(name == "sectnums" && !request.in_header && current_is_set)
}

pub(crate) fn assignment_decision(
    name: &str,
    current: Option<(AssignmentState, bool)>,
    request: &AssignmentRequest<'_>,
) -> AssignmentDecision {
    if matches!(name, "outdir" | "outfile") {
        return AssignmentDecision::Reject;
    }
    if current_lock_rejects(name, current, request) {
        return AssignmentDecision::Reject;
    }
    if request.state.origin == AttributeOrigin::Document {
        match assignment_policy(name, request.mode) {
            AssignmentPolicy::Modifiable => {}
            // Caller unsets have already restored the locked fallback.
            // A document unset must still permit subsequent assignments.
            AssignmentPolicy::SoftSetOnly if current.is_some() => {}
            AssignmentPolicy::SoftSetOnly
            | AssignmentPolicy::ApiOnly
            | AssignmentPolicy::ReadOnly => {
                return AssignmentDecision::Reject;
            }
        }
    }
    AssignmentDecision::Apply
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InputKind<'a> {
    String,
    Reader,
    File(&'a Path),
}

fn source_date_epoch() -> Option<DateTime<Utc>> {
    static SOURCE_DATE_EPOCH: LazyLock<Option<i64>> =
        LazyLock::new(|| std::env::var("SOURCE_DATE_EPOCH").ok()?.parse::<i64>().ok());
    let seconds = (*SOURCE_DATE_EPOCH)?;
    Utc.timestamp_opt(seconds, 0).single()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TimestampKey {
    seconds: i64,
    utc: bool,
}

struct CachedBaseAttributes {
    timestamp: TimestampKey,
    values: Arc<FxHashMap<Cow<'static, str>, DocumentAttributeValue<'static>>>,
}

thread_local! {
    static CACHED_BASE_ATTRIBUTES: RefCell<[Option<CachedBaseAttributes>; 4]> =
        const { RefCell::new([None, None, None, None]) };
}

const fn safe_mode_index(safe_mode: SafeMode) -> usize {
    match safe_mode {
        SafeMode::Unsafe => 0,
        SafeMode::Safe => 1,
        SafeMode::Server => 2,
        SafeMode::Secure => 3,
    }
}

fn build_cached_base_attributes(
    safe_mode: SafeMode,
    timestamp: DateTime<Utc>,
    utc: bool,
) -> Arc<FxHashMap<Cow<'static, str>, DocumentAttributeValue<'static>>> {
    let mut values = (*crate::model::default_document_attribute_values()).clone();
    let level = match safe_mode {
        SafeMode::Unsafe => "0",
        SafeMode::Safe => "1",
        SafeMode::Server => "10",
        SafeMode::Secure => "20",
    };
    values.insert("safe-mode-level".into(), level.into());
    values.insert("safe-mode-name".into(), safe_mode.to_string().into());
    let convenience = format!("safe-mode-{safe_mode}");
    values.insert(convenience.into(), "".into());
    let user_home = if safe_mode >= SafeMode::Server {
        Cow::Borrowed(".")
    } else {
        std::env::var("HOME").map_or(Cow::Borrowed("."), Cow::Owned)
    };
    values.insert("user-home".into(), DocumentAttributeValue::from(user_home));

    let timestamp = timestamp_values(timestamp, utc);
    for names in [
        LOCAL_TIMESTAMP_ATTRIBUTE_NAMES,
        DOC_TIMESTAMP_ATTRIBUTE_NAMES,
    ] {
        for (name, value) in names.into_iter().zip(timestamp.iter()) {
            values.insert(name.into(), value.clone().into());
        }
    }
    Arc::new(values)
}

fn cached_base_attributes(
    safe_mode: SafeMode,
) -> Arc<FxHashMap<Cow<'static, str>, DocumentAttributeValue<'static>>> {
    let epoch = source_date_epoch();
    let utc = epoch.is_some();
    let timestamp = epoch.unwrap_or_else(Utc::now);
    let key = TimestampKey {
        seconds: timestamp.timestamp(),
        utc,
    };
    CACHED_BASE_ATTRIBUTES.with(|cache| {
        let index = safe_mode_index(safe_mode);
        let mut cache = cache.borrow_mut();
        let Some(slot) = cache.get_mut(index) else {
            return build_cached_base_attributes(safe_mode, timestamp, utc);
        };
        if let Some(cached) = slot
            && cached.timestamp == key
        {
            return Arc::clone(&cached.values);
        }
        let values = build_cached_base_attributes(safe_mode, timestamp, utc);
        *slot = Some(CachedBaseAttributes {
            timestamp: key,
            values: Arc::clone(&values),
        });
        values
    })
}

fn timestamp_values(time: DateTime<Utc>, utc: bool) -> [String; 4] {
    if utc {
        [
            time.format("%Y-%m-%d").to_string(),
            time.format("%Y-%m-%d %H:%M:%S UTC").to_string(),
            time.format("%H:%M:%S UTC").to_string(),
            time.format("%Y").to_string(),
        ]
    } else {
        let time = time.with_timezone(&Local);
        [
            time.format("%Y-%m-%d").to_string(),
            time.format("%Y-%m-%d %H:%M:%S %z").to_string(),
            time.format("%H:%M:%S %z").to_string(),
            time.format("%Y").to_string(),
        ]
    }
}

fn set_source_timestamp(attributes: &mut DocumentAttributes<'_>, time: DateTime<Utc>, utc: bool) {
    for (name, value) in DOC_TIMESTAMP_ATTRIBUTE_NAMES
        .into_iter()
        .zip(timestamp_values(time, utc))
    {
        attributes.set_base_intrinsic(name.into(), value.into());
    }
}

const DOC_TIMESTAMP_ATTRIBUTE_NAMES: [&str; 4] = ["docdate", "docdatetime", "doctime", "docyear"];
const LOCAL_TIMESTAMP_ATTRIBUTE_NAMES: [&str; 4] =
    ["localdate", "localdatetime", "localtime", "localyear"];

fn initialize_safe_mode(attributes: &mut DocumentAttributes<'_>, safe_mode: SafeMode) {
    attributes.remove_explicit_with_prefix("safe-mode-");
    // An explicit unset masks the safe-mode default. Clear only that marker.
    if matches!(
        attributes.assignment("user-home"),
        Some(DocumentAttributeAssignment::Unset)
    ) {
        attributes.remove_explicit("user-home");
    }
    attributes.set_base_map(cached_base_attributes(safe_mode));
}

fn initialize_source_metadata(
    attributes: &mut DocumentAttributes<'_>,
    path: &Path,
    conceal_paths: bool,
) {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let parent = absolute.parent().unwrap_or(Path::new(""));
    let file_name = absolute
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    let docfile = if conceal_paths {
        file_name.to_string()
    } else {
        absolute.to_string_lossy().into_owned()
    };
    let docdir = if conceal_paths {
        String::new()
    } else {
        parent.to_string_lossy().into_owned()
    };
    attributes.set_intrinsic("docdir".into(), docdir.into());
    attributes.set_intrinsic("docfile".into(), docfile.into());
    attributes.set_intrinsic(
        "docfilesuffix".into(),
        path.extension()
            .and_then(|extension| extension.to_str())
            .map_or_else(String::new, |extension| format!(".{extension}"))
            .into(),
    );
    attributes.set_intrinsic(
        "docname".into(),
        path.file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("")
            .to_string()
            .into(),
    );

    let epoch = source_date_epoch();
    let source_time = epoch.or_else(|| {
        std::fs::metadata(path)
            .and_then(|metadata| metadata.modified())
            .ok()
            .map(DateTime::<Utc>::from)
    });
    if let Some(source_time) = source_time {
        set_source_timestamp(attributes, source_time, epoch.is_some());
    }
}

fn initialize_filetype(attributes: &mut DocumentAttributes<'_>, input_kind: InputKind<'_>) {
    let filetype = if input_kind == InputKind::String {
        attributes.text("filetype").map(str::to_owned)
    } else {
        attributes.processor_convenience_value("filetype-")
    };
    attributes.remove_explicit_with_prefix("filetype-");

    if input_kind != InputKind::String {
        attributes.remove("filetype");
        if let Some(filetype) = &filetype {
            attributes.set_intrinsic("filetype".into(), filetype.clone().into());
        }
    }
    if let Some(filetype) = filetype {
        attributes.set_intrinsic(format!("filetype-{filetype}").into(), "".into());
    }
}

pub(crate) fn initialize_intrinsics(
    attributes: &mut DocumentAttributes<'_>,
    safe_mode: SafeMode,
    input_kind: InputKind<'_>,
    conceal_paths: bool,
) {
    initialize_safe_mode(attributes, safe_mode);
    if conceal_paths && safe_mode < SafeMode::Server && !attributes.is_explicit("user-home") {
        attributes.set_intrinsic("user-home".into(), ".".into());
    }
    initialize_filetype(attributes, input_kind);

    match input_kind {
        InputKind::String => {}
        InputKind::Reader => {
            for name in ["docdir", "docfile", "docfilesuffix", "docname"] {
                attributes.remove(name);
            }
        }
        InputKind::File(path) => {
            initialize_source_metadata(attributes, path, conceal_paths);
        }
    }
}

fn complete_non_negative_integer(value: &str) -> Option<i128> {
    let value = value.trim();
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some(value.bytes().fold(0_i128, |number, digit| {
        number
            .saturating_mul(10)
            .saturating_add(i128::from(digit - b'0'))
    }))
}

pub(crate) fn validate_assignment_value<'a>(
    name: &str,
    raw: RawAttributeValue<'a>,
) -> Result<DocumentAttributeAssignment<'a>, InvalidAttributeValue> {
    let mut original_source_text = None;
    let assignment = match raw {
        RawAttributeValue::Unset => DocumentAttributeAssignment::Unset,
        RawAttributeValue::Resolved(value) if name != MAX_INCLUDE_DEPTH_ATTR => {
            DocumentAttributeAssignment::Set(value)
        }
        RawAttributeValue::Resolved(value) => {
            return validate_assignment_value(
                name,
                RawAttributeValue::Text(value.text().unwrap_or_default().to_owned().into()),
            );
        }
        RawAttributeValue::Text(value) if name != MAX_INCLUDE_DEPTH_ATTR => {
            DocumentAttributeAssignment::Set(DocumentAttributeValue::from(value))
        }
        RawAttributeValue::Set if name != MAX_INCLUDE_DEPTH_ATTR => {
            DocumentAttributeAssignment::Set(DocumentAttributeValue::presence())
        }
        RawAttributeValue::Set => {
            original_source_text = Some(Cow::Borrowed(""));
            DocumentAttributeAssignment::Set(DocumentAttributeValue::integer(0))
        }
        RawAttributeValue::Text(text) => {
            let Some(value) = complete_non_negative_integer(&text) else {
                return Err(InvalidAttributeValue {
                    value: text.into_owned(),
                    expected: "a complete non-negative integer",
                });
            };
            original_source_text = Some(text);
            DocumentAttributeAssignment::Set(DocumentAttributeValue::integer(value))
        }
    };
    Ok(DocumentAttributeAssignment::new(
        assignment,
        original_source_text,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_matches_exact_and_generated_names() {
        assert_eq!(
            attribute_spec(MAX_INCLUDE_DEPTH_ATTR),
            AttributeSpec {
                default: Some(&DEFAULT_MAX_INCLUDE_DEPTH_VALUE),
                assignment_policy: AssignmentPolicy::ApiOnly,
                intrinsic: false,
            }
        );
        assert_eq!(
            attribute_spec("safe-mode-probe").assignment_policy,
            AssignmentPolicy::ReadOnly
        );
        assert_eq!(
            attribute_spec("converter-local").assignment_policy,
            AssignmentPolicy::Modifiable
        );
        assert_eq!(
            attribute_spec("outfile").assignment_policy,
            AssignmentPolicy::ReadOnly
        );
    }

    #[test]
    fn intrinsic_inventory_recognizes_processor_attributes() {
        let names = [
            "backend",
            "backend-html5",
            "basebackend",
            "basebackend-html",
            "doctype-article",
            "filetype",
            "filetype-html",
            "htmlsyntax",
            "outfilesuffix",
            "docdate",
            "docdatetime",
            "doctime",
            "docyear",
            "docdir",
            "docfile",
            "docfilesuffix",
            "docname",
            "localdate",
            "localdatetime",
            "localtime",
            "localyear",
            "embedded",
            "outdir",
            "outfile",
            "safe-mode-level",
            "safe-mode-name",
            "safe-mode-unsafe",
            "safe-mode-safe",
            "safe-mode-server",
            "safe-mode-secure",
            "user-home",
        ];

        assert_eq!(names.len(), 31);
        assert!(names.into_iter().all(is_intrinsic));
    }

    #[test]
    fn complete_non_negative_integer_rejects_the_full_invalid_value() {
        assert_eq!(complete_non_negative_integer(" 42 "), Some(42));
        assert_eq!(complete_non_negative_integer("42junk"), None);
        assert_eq!(complete_non_negative_integer("-1"), None);
        assert_eq!(complete_non_negative_integer(""), None);
    }

    #[test]
    fn assignment_state_equality_includes_origin_and_lock() {
        assert_ne!(AssignmentState::PROCESSOR, AssignmentState::document());
        assert_ne!(AssignmentState::PROCESSOR, AssignmentState::CALLER_LOCKED);
        assert!(format!("{:?}", AssignmentState::document()).contains("Document"));
    }

    #[test]
    fn header_only_list_is_sorted_and_excludes_body_attributes() {
        assert!(
            HEADER_ONLY_EXACT
                .windows(2)
                .all(|pair| matches!(pair, [first, second] if first < second)),
            "HEADER_ONLY_EXACT must stay sorted and unique for binary search"
        );
        for name in [
            "doctype",
            "toc",
            "source-highlighter",
            "author",
            "mansource",
            "dark-mode",
        ] {
            assert!(is_header_only(name), "{name}");
        }
        for name in [
            "icons",
            "stem",
            "sectnums",
            "nofooter",
            "imagesdir",
            "custom",
        ] {
            assert!(!is_header_only(name), "{name}");
        }
    }

    #[test]
    fn policy_uses_origin_header_state_and_lock_as_separate_inputs() {
        let request = |state, in_header, force_locked| AssignmentRequest {
            mode: CompatibilityMode::Asciidoctor,
            raw: RawAttributeValue::Text("value".into()),
            state,
            in_header,
            force_locked,
            source_location: None,
        };
        let document_header = request(AssignmentState::document(), true, false);
        let document_body = request(AssignmentState::document(), false, false);

        assert_eq!(
            assignment_decision("safe-mode-name", None, &document_header),
            AssignmentDecision::Reject
        );
        assert_eq!(
            assignment_decision("ordinary", None, &document_header),
            AssignmentDecision::Apply
        );
        let processor = request(AssignmentState::PROCESSOR, true, false);
        assert_eq!(
            assignment_decision("safe-mode-name", None, &processor),
            AssignmentDecision::Apply
        );
        let caller = AssignmentRequest {
            state: AssignmentState {
                origin: AttributeOrigin::Caller,
                lock: AttributeLock::Locked,
            },
            ..processor
        };
        assert_eq!(
            assignment_decision("safe-mode-name", None, &caller),
            AssignmentDecision::Apply
        );
        assert_eq!(
            assignment_decision(
                "ordinary",
                Some((
                    AssignmentState {
                        origin: AttributeOrigin::Caller,
                        lock: AttributeLock::Locked,
                    },
                    true,
                )),
                &document_body,
            ),
            AssignmentDecision::Reject
        );
        let nested = request(AssignmentState::document(), false, true);
        assert_eq!(
            assignment_decision("ordinary", None, &nested),
            AssignmentDecision::Reject
        );
        assert_eq!(
            assignment_decision(
                "sectnums",
                Some((
                    AssignmentState {
                        origin: AttributeOrigin::Caller,
                        lock: AttributeLock::Locked,
                    },
                    true,
                )),
                &document_body,
            ),
            AssignmentDecision::Apply
        );
        assert_eq!(
            assignment_decision(
                "sectnums",
                Some((
                    AssignmentState {
                        origin: AttributeOrigin::Caller,
                        lock: AttributeLock::Locked,
                    },
                    false,
                )),
                &document_body,
            ),
            AssignmentDecision::Reject
        );
    }

    #[test]
    fn max_depth_validation_keeps_numeric_semantics_separate() -> Result<(), String> {
        let request = AssignmentRequest {
            mode: CompatibilityMode::Asciidoctor,
            raw: RawAttributeValue::Text("064".into()),
            state: AssignmentState::PROCESSOR,
            in_header: true,
            force_locked: false,
            source_location: None,
        };
        let value = validate_assignment_value(MAX_INCLUDE_DEPTH_ATTR, request.raw)
            .map_err(|invalid| invalid.value)?;

        assert_eq!(
            value.value().and_then(DocumentAttributeValue::as_integer),
            Some(64)
        );
        assert_eq!(
            value.value().and_then(DocumentAttributeValue::text),
            Some("064")
        );
        Ok(())
    }
}
