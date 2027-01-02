//! Substitution types and application for `AsciiDoc` content.
//!
//! # Parser and converter responsibilities
//!
//! Substitution handling depends on the content context. The parser resolves
//! named groups and applies substitutions that create inline structure. It also
//! records substitutions that require output-specific rendering on the AST.
//!
//! Inline passthroughs are processed in their requested order before the parser
//! returns the AST. Ordinary blocks retain their substitution specification so
//! converters can apply the block's output-specific behavior.
//!
//! Converters handle the format-specific parts:
//!
//! - **`SpecialChars`** - HTML converter escapes `<`, `>`, `&` to entities.
//!   Other converters may handle differently (e.g., terminal needs no escaping).
//!
//! - **Replacements** - Typography transformations (em-dashes, arrows, ellipsis).
//!   Output varies by format (HTML entities vs Unicode characters).
//!
//! Formatting, macros, line breaks, and callouts become structured AST nodes
//! when their substitution is active. Each converter decides how those nodes
//! appear in its output.

use std::{borrow::Cow, convert::Infallible, mem::take, ops::Range, sync::Arc};

use bumpalo::Bump;
use serde::Serialize;

use super::{AttributeInlineFragment, AttributeProfile};
use crate::{
    CompatibilityMode, DocumentAttributeValue, DocumentAttributes, InlinePassthrough,
    PassthroughKind,
    document_attribute::{AttributeMissingPolicy, lookup_name, reference_name_len},
    grammar::{
        ProcessedContent, attribute_passthroughs, passthrough_markers,
        replace_passthrough_placeholders,
    },
};

const SUBSTITUTION_STAGE_COUNT: usize = 7;
const DISABLED_SUBSTITUTION: u8 = u8::MAX;
const DEFAULT_PARSER_SUBSTITUTIONS: &[Substitution] = &[
    Substitution::SpecialChars,
    Substitution::Quotes,
    Substitution::Attributes,
    Substitution::Replacements,
    Substitution::Macros,
    Substitution::PostReplacements,
    Substitution::Callouts,
];

const DRAFT_PARSER_SUBSTITUTIONS: &[Substitution] = &[
    Substitution::SpecialChars,
    Substitution::Attributes,
    Substitution::Quotes,
    Substitution::Replacements,
    Substitution::Macros,
    Substitution::PostReplacements,
    Substitution::Callouts,
];

/// The enabled structural substitutions and their effective source order.
///
/// A disabled stage has the maximum rank. This keeps all ordering decisions in
/// one value instead of adding a Boolean for every pair of stages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SubstitutionPlan {
    ranks: [u8; SUBSTITUTION_STAGE_COUNT],
}

impl SubstitutionPlan {
    // Default plans are constant inputs at many short inline parse sites.
    #[inline]
    pub(crate) fn from_substitutions(substitutions: &[Substitution]) -> Self {
        let mut ranks = [DISABLED_SUBSTITUTION; SUBSTITUTION_STAGE_COUNT];
        for (rank, &substitution) in substitutions.iter().enumerate() {
            if let Some(slot) =
                substitution_stage_index(substitution).and_then(|index| ranks.get_mut(index))
            {
                *slot = u8::try_from(rank).unwrap_or(u8::MAX - 1);
            }
        }
        Self { ranks }
    }

    pub(crate) fn only(substitution: Substitution) -> Self {
        Self::from_substitutions(&[substitution])
    }

    pub(crate) fn without(mut self, substitution: Substitution) -> Self {
        if let Some(rank) =
            substitution_stage_index(substitution).and_then(|index| self.ranks.get_mut(index))
        {
            *rank = DISABLED_SUBSTITUTION;
        }
        self
    }

    fn defaults(mode: CompatibilityMode) -> &'static [Substitution] {
        match mode {
            CompatibilityMode::Asciidoctor => DEFAULT_PARSER_SUBSTITUTIONS,
            CompatibilityMode::Draft => DRAFT_PARSER_SUBSTITUTIONS,
        }
    }

    pub(crate) fn for_mode(mode: CompatibilityMode) -> Self {
        Self::from_substitutions(Self::defaults(mode))
    }

    pub(crate) fn for_attribute(mode: CompatibilityMode) -> Self {
        let plan = Self::default();
        if mode == CompatibilityMode::Draft {
            plan.without(Substitution::Attributes)
        } else {
            plan
        }
    }

    pub(crate) fn for_block_spec(spec: &SubstitutionSpec, mode: CompatibilityMode) -> Self {
        // Parser defaults include callout discovery for verbatim blocks. Resolve once:
        // filling missing stages afterwards would restore removed group members.
        Self::from_substitutions(&spec.resolve(Self::defaults(mode)))
    }

    pub(crate) fn enabled(self, substitution: Substitution) -> bool {
        substitution_stage_index(substitution)
            .and_then(|index| self.ranks.get(index))
            .is_some_and(|rank| *rank != DISABLED_SUBSTITUTION)
    }

    pub(crate) fn precedes(self, first: Substitution, second: Substitution) -> bool {
        let (Some(first), Some(second)) = (
            substitution_stage_index(first),
            substitution_stage_index(second),
        ) else {
            return false;
        };
        let (Some(first), Some(second)) = (self.ranks.get(first), self.ranks.get(second)) else {
            return false;
        };
        *first != DISABLED_SUBSTITUTION && *second != DISABLED_SUBSTITUTION && first < second
    }

    pub(crate) fn through(mut self, substitution: Substitution) -> Self {
        if let Some(last) = substitution_stage_index(substitution)
            .and_then(|index| self.ranks.get(index))
            .copied()
        {
            for rank in &mut self.ranks {
                if *rank > last {
                    *rank = DISABLED_SUBSTITUTION;
                }
            }
        }
        self
    }

    pub(crate) fn after(self, substitution: Substitution) -> Vec<Substitution> {
        let mut stages: Vec<_> = DEFAULT_PARSER_SUBSTITUTIONS
            .iter()
            .copied()
            .filter(|&stage| self.precedes(substitution, stage))
            .collect();
        stages.sort_by_key(|&stage| {
            substitution_stage_index(stage)
                .and_then(|index| self.ranks.get(index))
                .copied()
        });
        stages
    }

    pub(crate) fn stages(self) -> Vec<Substitution> {
        let mut stages: Vec<_> = DEFAULT_PARSER_SUBSTITUTIONS
            .iter()
            .copied()
            .filter(|&stage| self.enabled(stage))
            .collect();
        stages
            .sort_by_key(|&stage| substitution_stage_index(stage).and_then(|i| self.ranks.get(i)));
        stages
    }
}

impl Default for SubstitutionPlan {
    fn default() -> Self {
        Self::from_substitutions(DEFAULT_PARSER_SUBSTITUTIONS)
    }
}

const fn substitution_stage_index(substitution: Substitution) -> Option<usize> {
    match substitution {
        Substitution::SpecialChars => Some(0),
        Substitution::Attributes => Some(1),
        Substitution::Replacements => Some(2),
        Substitution::Macros => Some(3),
        Substitution::PostReplacements => Some(4),
        Substitution::Quotes => Some(5),
        Substitution::Callouts => Some(6),
        Substitution::Normal | Substitution::Verbatim => None,
    }
}

/// An `AsciiDoc` substitution or named substitution group.
#[derive(Clone, Copy, Debug, Hash, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Substitution {
    SpecialChars,
    Attributes,
    Replacements,
    Macros,
    PostReplacements,
    Normal,
    Verbatim,
    Quotes,
    Callouts,
}

impl std::fmt::Display for Substitution {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = match self {
            Self::SpecialChars => "special_chars",
            Self::Attributes => "attributes",
            Self::Replacements => "replacements",
            Self::Macros => "macros",
            Self::PostReplacements => "post_replacements",
            Self::Normal => "normal",
            Self::Verbatim => "verbatim",
            Self::Quotes => "quotes",
            Self::Callouts => "callouts",
        };
        write!(f, "{name}")
    }
}

/// Parse a substitution name into a `Substitution` enum variant.
///
/// Returns `None` for unknown substitution names.
pub(crate) fn parse_substitution(value: &str) -> Option<Substitution> {
    let substitution = substitution_named(value);
    if substitution.is_none() {
        tracing::error!("unknown substitution type, ignoring - check for typos");
    }
    substitution
}

fn substitution_named(value: &str) -> Option<Substitution> {
    match value {
        "attributes" | "a" => Some(Substitution::Attributes),
        "replacements" | "r" => Some(Substitution::Replacements),
        "macros" | "m" => Some(Substitution::Macros),
        "post_replacements" | "p" => Some(Substitution::PostReplacements),
        "normal" | "n" => Some(Substitution::Normal),
        "verbatim" | "v" => Some(Substitution::Verbatim),
        "quotes" | "q" => Some(Substitution::Quotes),
        "callouts" => Some(Substitution::Callouts),
        "specialchars" | "specialcharacters" | "c" => Some(Substitution::SpecialChars),
        _ => None,
    }
}

impl Substitution {
    /// Default substitutions for header content.
    pub const HEADER: &'static [Self] = &[Self::SpecialChars, Self::Attributes];

    /// Default substitutions for normal content (paragraphs, etc).
    pub const NORMAL: &'static [Self] = &[
        Self::SpecialChars,
        Self::Quotes,
        Self::Attributes,
        Self::Replacements,
        Self::Macros,
        Self::PostReplacements,
    ];

    /// Default substitutions for verbatim blocks (listing, literal).
    pub const VERBATIM: &'static [Self] = &[Self::SpecialChars, Self::Callouts];
}

/// The inline `verbatim` group excludes block-only callout processing.
const PASSTHROUGH_VERBATIM: &[Substitution] = &[Substitution::SpecialChars];

#[derive(Clone, Copy)]
enum GroupContext {
    Block,
    Passthrough,
}

fn substitution_members(substitution: &Substitution, context: GroupContext) -> &[Substitution] {
    match (substitution, context) {
        (Substitution::Normal, _) => Substitution::NORMAL,
        (Substitution::Verbatim, GroupContext::Block) => Substitution::VERBATIM,
        (Substitution::Verbatim, GroupContext::Passthrough) => PASSTHROUGH_VERBATIM,
        (
            Substitution::SpecialChars
            | Substitution::Attributes
            | Substitution::Replacements
            | Substitution::Macros
            | Substitution::PostReplacements
            | Substitution::Quotes
            | Substitution::Callouts,
            _,
        ) => std::slice::from_ref(substitution),
    }
}

fn append_expanded_substitution(
    result: &mut Vec<Substitution>,
    substitution: Substitution,
    context: GroupContext,
) {
    for member in substitution_members(&substitution, context) {
        if !result.contains(member) {
            result.push(*member);
        }
    }
}

/// Resolve named groups for an inline passthrough while preserving source order.
pub(crate) fn resolve_passthrough_substitutions(
    substitutions: &[Substitution],
) -> Vec<Substitution> {
    let mut resolved = Vec::with_capacity(substitutions.len());
    for &substitution in substitutions {
        append_expanded_substitution(&mut resolved, substitution, GroupContext::Passthrough);
    }
    resolved
}

pub(crate) fn parse_passthrough_substitutions(
    names: &str,
    context: &str,
) -> Result<Vec<Substitution>, String> {
    let mut substitutions = Vec::new();
    for name in names
        .split(',')
        .filter(|name| !name.is_empty() && *name != "none")
    {
        let Some(stage) = substitution_named(name) else {
            return Err(format!(
                "unknown {context} substitution: {name}; value retained literally"
            ));
        };
        substitutions.push(stage);
    }
    let substitutions = resolve_passthrough_substitutions(&substitutions);
    let mut structural = false;
    for stage in &substitutions {
        if *stage == Substitution::Callouts {
            return Err(format!(
                "{context} callout substitution is unsupported; value retained literally"
            ));
        }
        if *stage == Substitution::SpecialChars && structural {
            return Err(format!(
                "{context} escaping after formatting or macros requires backend markup; value retained literally"
            ));
        }
        structural |= matches!(stage, Substitution::Quotes | Substitution::Macros);
    }
    Ok(substitutions)
}

/// A substitution operation to apply to a default substitution list.
///
/// Used when the `subs` attribute contains modifier syntax (`+quotes`, `-callouts`, `quotes+`).
#[derive(Clone, Debug, Hash, Eq, PartialEq)]
pub enum SubstitutionOp {
    /// `+name` - append substitution to end of default list
    Append(Substitution),
    /// `name+` - prepend substitution to beginning of default list
    Prepend(Substitution),
    /// `-name` - remove substitution from default list
    Remove(Substitution),
}

impl std::fmt::Display for SubstitutionOp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Append(sub) => write!(f, "+{sub}"),
            Self::Prepend(sub) => write!(f, "{sub}+"),
            Self::Remove(sub) => write!(f, "-{sub}"),
        }
    }
}

/// Specification for substitutions to apply to a block.
///
/// Parsed documents use [`Self::Source`] to preserve
/// `subs` entries, including groups, aliases, duplicates and modifiers. Only whitespace
/// around each entry is trimmed. Attribute references in the list have already
/// been expanded by metadata parsing.
///
/// Standalone `none` and empty values use [`Self::Explicit`] with an empty list.
/// They disable substitutions, whereas absent metadata uses block defaults.
/// Mixed lists retain `none` because its position can select the starting list.
///
/// [`Self::resolve`] derives the effective stages without changing the stored
/// entries. A plain first entry starts an empty list; a modifier first entry
/// starts with the supplied block defaults. Later entries operate on that list.
/// [`Self::Explicit`] and [`Self::Modifiers`] also support typed construction.
///
/// ## Serialization
///
/// Serializes to a flat array. Source entries retain their spelling, for example
/// `["verbatim", "-macros"]`; typed entries use canonical names such as
/// `"special_chars"`.
#[derive(Clone, Debug, Hash, Eq, PartialEq)]
pub enum SubstitutionSpec {
    /// Authored entries, interpreted when resolving against block defaults.
    Source(Vec<String>),
    /// Explicit list of substitutions to apply (replaces all defaults)
    Explicit(Vec<Substitution>),
    /// Modifier operations to apply to block-type defaults
    Modifiers(Vec<SubstitutionOp>),
}

impl Serialize for SubstitutionSpec {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let strings: Vec<String> = match self {
            Self::Source(entries) => return entries.serialize(serializer),
            Self::Explicit(subs) => subs.iter().map(ToString::to_string).collect(),
            Self::Modifiers(ops) => ops.iter().map(ToString::to_string).collect(),
        };
        strings.serialize(serializer)
    }
}

impl SubstitutionSpec {
    pub(crate) fn unsupported_entries(&self) -> impl Iterator<Item = &str> {
        let entries = match self {
            Self::Source(entries) => entries.as_slice(),
            Self::Explicit(_) | Self::Modifiers(_) => &[],
        };
        entries.iter().filter_map(|entry| {
            let (name, _) = parse_subs_part(entry);
            (!name.is_empty() && name != "none" && substitution_named(name).is_none())
                .then_some(entry.as_str())
        })
    }

    #[cfg(any(test, feature = "asg"))]
    pub(crate) fn contains(&self, substitution: Substitution, defaults: &[Substitution]) -> bool {
        match self {
            Self::Source(entries) => entries
                .iter()
                .rev()
                .find_map(|entry| {
                    let (name, modifier) = parse_subs_part(entry.trim());
                    let affected = substitution_named(name)?;
                    substitution_members(&affected, GroupContext::Block)
                        .contains(&substitution)
                        .then_some(!matches!(modifier, Some(SubsModifier::Remove)))
                })
                .unwrap_or_else(|| {
                    entries
                        .first()
                        .is_some_and(|entry| parse_subs_part(entry.trim()).1.is_some())
                        && defaults.contains(&substitution)
                }),
            Self::Explicit(substitutions) => substitutions.contains(&substitution),
            // The last operation affecting a substitution determines its membership.
            Self::Modifiers(operations) => operations
                .iter()
                .rev()
                .find_map(|operation| {
                    let (affected, enabled) = match operation {
                        SubstitutionOp::Append(affected) | SubstitutionOp::Prepend(affected) => {
                            (affected, true)
                        }
                        SubstitutionOp::Remove(affected) => (affected, false),
                    };
                    substitution_members(affected, GroupContext::Block)
                        .contains(&substitution)
                        .then_some(enabled)
                })
                .unwrap_or_else(|| defaults.contains(&substitution)),
        }
    }

    /// Apply modifier operations to a default substitution list.
    ///
    /// This is used by converters to resolve modifiers with the appropriate baseline.
    #[must_use]
    pub fn apply_modifiers(ops: &[SubstitutionOp], default: &[Substitution]) -> Vec<Substitution> {
        let mut result = default.to_vec();
        for op in ops {
            match op {
                SubstitutionOp::Append(sub) => append_substitution(&mut result, *sub),
                SubstitutionOp::Prepend(sub) => prepend_substitution(&mut result, *sub),
                SubstitutionOp::Remove(sub) => remove_substitution(&mut result, *sub),
            }
        }
        result
    }

    /// Resolve the substitution spec to a concrete list of substitutions.
    ///
    /// - For `Source`, applies its entries in order, expanding named groups
    /// - For `Explicit`, returns the list directly
    /// - For `Modifiers`, applies the operations to the provided default
    #[must_use]
    pub fn resolve(&self, default: &[Substitution]) -> Vec<Substitution> {
        match self {
            SubstitutionSpec::Source(entries) => resolve_source_substitutions(entries, default),
            SubstitutionSpec::Explicit(subs) => subs.clone(),
            SubstitutionSpec::Modifiers(ops) => Self::apply_modifiers(ops, default),
        }
    }
}

/// Modifier for a substitution in the `subs` attribute (internal parsing helper).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SubsModifier {
    /// `+name` - append to end of default list
    Append,
    /// `name+` - prepend to beginning of default list
    Prepend,
    /// `-name` - remove from default list
    Remove,
}

/// Parse a single subs part into name and optional modifier.
fn parse_subs_part(part: &str) -> (&str, Option<SubsModifier>) {
    if let Some(name) = part.strip_prefix('+') {
        (name, Some(SubsModifier::Append))
    } else if let Some(name) = part.strip_suffix('+') {
        (name, Some(SubsModifier::Prepend))
    } else if let Some(name) = part.strip_prefix('-') {
        (name, Some(SubsModifier::Remove))
    } else {
        (part, None)
    }
}

/// Preserve authored `subs` entries for resolution and diagnostics.
#[must_use]
pub(crate) fn parse_subs_attribute(value: &str) -> SubstitutionSpec {
    let value = value.trim();
    if value.is_empty() || value == "none" {
        return SubstitutionSpec::Explicit(Vec::new());
    }
    let entries = value
        .split(',')
        .map(|entry| entry.trim().to_owned())
        .collect::<Vec<_>>();
    SubstitutionSpec::Source(entries)
}

fn resolve_source_substitutions(entries: &[String], default: &[Substitution]) -> Vec<Substitution> {
    let mut parts = entries
        .iter()
        .map(|entry| parse_subs_part(entry.trim()))
        .peekable();

    // The first entry selects the baseline, even if its name is empty or unknown.
    let uses_defaults = parts.peek().is_some_and(|(_, modifier)| modifier.is_some());
    let mut result = if uses_defaults {
        default.to_vec()
    } else {
        Vec::new()
    };
    for (name, modifier) in parts {
        // Invalid names remain in the AST; resolution must not repeat parse diagnostics.
        let Some(substitution) = substitution_named(name) else {
            continue;
        };
        match modifier {
            Some(SubsModifier::Prepend) => prepend_substitution(&mut result, substitution),
            Some(SubsModifier::Remove) => remove_substitution(&mut result, substitution),
            Some(SubsModifier::Append) | None => append_substitution(&mut result, substitution),
        }
    }
    result
}

/// Append a substitution (or group) to the end of the list.
fn append_substitution(result: &mut Vec<Substitution>, sub: Substitution) {
    append_expanded_substitution(result, sub, GroupContext::Block);
}

/// Move a substitution (or group) to the beginning, preserving group order.
fn prepend_substitution(result: &mut Vec<Substitution>, sub: Substitution) {
    // The prepended occurrence wins, including members already enabled by the baseline.
    remove_substitution(result, sub);
    let members = substitution_members(&sub, GroupContext::Block);
    result.splice(0..0, members.iter().copied());
}

/// Remove a substitution (or group) from the list.
fn remove_substitution(result: &mut Vec<Substitution>, sub: Substitution) {
    for s in substitution_members(&sub, GroupContext::Block) {
        result.retain(|x| x != s);
    }
}

#[cfg(test)]
mod group_tests {
    use super::*;

    #[test]
    fn normal_group_uses_reference_order() {
        assert_eq!(
            Substitution::NORMAL,
            &[
                Substitution::SpecialChars,
                Substitution::Quotes,
                Substitution::Attributes,
                Substitution::Replacements,
                Substitution::Macros,
                Substitution::PostReplacements,
            ]
        );
    }

    #[test]
    fn passthrough_groups_use_inline_policies() {
        assert_eq!(
            resolve_passthrough_substitutions(&[Substitution::Normal]),
            Substitution::NORMAL
        );
        assert_eq!(
            resolve_passthrough_substitutions(&[Substitution::Verbatim]),
            [Substitution::SpecialChars]
        );
    }

    #[test]
    fn passthrough_group_expansion_preserves_first_occurrence() {
        assert_eq!(
            resolve_passthrough_substitutions(&[
                Substitution::Attributes,
                Substitution::Normal,
                Substitution::Quotes,
            ]),
            [
                Substitution::Attributes,
                Substitution::SpecialChars,
                Substitution::Quotes,
                Substitution::Replacements,
                Substitution::Macros,
                Substitution::PostReplacements,
            ]
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AttributeValue;

    proptest::proptest! {
        #[test]
        fn membership_matches_resolved_modifier_order(
            operations in proptest::collection::vec((0_usize..9, 0_u8..3), 0..20),
        ) {
            let substitutions = [
                Substitution::SpecialChars, Substitution::Attributes,
                Substitution::Replacements, Substitution::Macros,
                Substitution::PostReplacements, Substitution::Quotes,
                Substitution::Callouts, Substitution::Normal, Substitution::Verbatim,
            ];
            let operations = operations.into_iter().filter_map(|(index, operation)| {
                substitutions.get(index).map(|substitution| match operation {
                    0 => SubstitutionOp::Append(*substitution),
                    1 => SubstitutionOp::Prepend(*substitution),
                    _ => SubstitutionOp::Remove(*substitution),
                })
            }).collect();
            let spec = SubstitutionSpec::Modifiers(operations);
            for defaults in [Substitution::NORMAL, Substitution::VERBATIM, &[]] {
                let resolved = spec.resolve(defaults);
                for substitution in &substitutions {
                    proptest::prop_assert_eq!(
                        spec.contains(*substitution, defaults),
                        resolved.contains(substitution),
                    );
                }
            }
        }

        #[test]
        fn membership_matches_resolved_source_order(
            operations in proptest::collection::vec((0_usize..15, 0_u8..4), 0..20),
        ) {
            let names = [
                "specialchars", "attributes", "replacements", "macros",
                "post_replacements", "quotes", "callouts", "normal", "verbatim",
                "a", "q", "c", "none", "unknown", "",
            ];
            let entries = operations.into_iter().filter_map(|(index, operation)| {
                names.get(index).map(|name| match operation {
                    0 => format!(" {name} "),
                    1 => format!(" +{name} "),
                    2 => format!(" {name}+ "),
                    _ => format!(" -{name} "),
                })
            }).collect();
            let spec = SubstitutionSpec::Source(entries);
            for defaults in [Substitution::NORMAL, Substitution::VERBATIM, &[]] {
                let resolved = spec.resolve(defaults);
                for substitution in [
                    Substitution::SpecialChars, Substitution::Attributes,
                    Substitution::Replacements, Substitution::Macros,
                    Substitution::PostReplacements, Substitution::Quotes,
                    Substitution::Callouts, Substitution::Normal, Substitution::Verbatim,
                ] {
                    proptest::prop_assert_eq!(
                        spec.contains(substitution, defaults),
                        resolved.contains(&substitution),
                    );
                }
            }
        }
    }

    fn explicit(spec: &SubstitutionSpec) -> Vec<Substitution> {
        spec.resolve(&[])
    }

    #[allow(clippy::panic)]
    fn source_entries(spec: &SubstitutionSpec) -> &[String] {
        match spec {
            SubstitutionSpec::Source(entries) => entries,
            SubstitutionSpec::Explicit(_) | SubstitutionSpec::Modifiers(_) => {
                panic!("expected source entries")
            }
        }
    }

    #[test]
    fn test_parse_subs_none() {
        let result = parse_subs_attribute("none");
        assert_eq!(result, SubstitutionSpec::Explicit(Vec::new()));
    }

    #[test]
    fn test_parse_subs_empty_string() {
        let result = parse_subs_attribute("");
        assert_eq!(result, SubstitutionSpec::Explicit(Vec::new()));
    }

    #[test]
    fn test_parse_subs_none_with_whitespace() {
        let result = parse_subs_attribute("  none  ");
        assert_eq!(result, SubstitutionSpec::Explicit(Vec::new()));
    }

    #[test]
    fn test_parse_subs_specialchars() {
        let result = parse_subs_attribute("specialchars");
        assert_eq!(explicit(&result), vec![Substitution::SpecialChars]);
    }

    #[test]
    fn test_parse_subs_specialchars_shorthand() {
        let result = parse_subs_attribute("c");
        assert_eq!(explicit(&result), vec![Substitution::SpecialChars]);
    }

    #[test]
    fn test_parse_subs_specialcharacters_alias() {
        let result = parse_subs_attribute("specialcharacters");
        assert_eq!(explicit(&result), vec![Substitution::SpecialChars]);
    }

    #[test]
    fn test_parse_subs_normal_expands() {
        let result = parse_subs_attribute("normal");
        assert_eq!(explicit(&result), Substitution::NORMAL.to_vec());
    }

    #[test]
    fn test_parse_subs_verbatim_expands() {
        let result = parse_subs_attribute("verbatim");
        assert_eq!(explicit(&result), Substitution::VERBATIM.to_vec());
    }

    #[test]
    fn test_parse_subs_append_modifier() {
        let result = parse_subs_attribute("+quotes");
        assert_eq!(source_entries(&result), ["+quotes"]);

        // Verify resolved result with Substitution::VERBATIM baseline
        let resolved = result.resolve(Substitution::VERBATIM);
        assert!(resolved.contains(&Substitution::SpecialChars));
        assert!(resolved.contains(&Substitution::Callouts));
        assert!(resolved.contains(&Substitution::Quotes));
        assert_eq!(resolved.last(), Some(&Substitution::Quotes));
    }

    #[test]
    fn test_parse_subs_prepend_modifier() {
        let result = parse_subs_attribute("quotes+");
        assert_eq!(source_entries(&result), ["quotes+"]);

        // Verify resolved result with Substitution::VERBATIM baseline
        let resolved = result.resolve(Substitution::VERBATIM);
        assert_eq!(resolved.first(), Some(&Substitution::Quotes));
        assert!(resolved.contains(&Substitution::SpecialChars));
        assert!(resolved.contains(&Substitution::Callouts));
    }

    #[test]
    fn prepend_modifiers_move_existing_stages_and_preserve_group_order() {
        for (spec, baseline, expected) in [
            (
                "attributes+",
                Substitution::NORMAL,
                "attributes,special_chars,quotes,replacements,macros,post_replacements",
            ),
            (
                "+attributes",
                Substitution::NORMAL,
                "special_chars,quotes,attributes,replacements,macros,post_replacements",
            ),
            (
                "attributes+,quotes+",
                Substitution::NORMAL,
                "quotes,attributes,special_chars,replacements,macros,post_replacements",
            ),
            (
                "quotes+,attributes+",
                Substitution::NORMAL,
                "attributes,quotes,special_chars,replacements,macros,post_replacements",
            ),
            (
                "attributes+,attributes+",
                Substitution::NORMAL,
                "attributes,special_chars,quotes,replacements,macros,post_replacements",
            ),
            (
                "attributes+,normal+",
                Substitution::NORMAL,
                "special_chars,quotes,attributes,replacements,macros,post_replacements",
            ),
            (
                "normal+,attributes+",
                Substitution::NORMAL,
                "attributes,special_chars,quotes,replacements,macros,post_replacements",
            ),
            (
                "verbatim+",
                Substitution::NORMAL,
                "special_chars,callouts,quotes,attributes,replacements,macros,post_replacements",
            ),
            (
                "normal+",
                Substitution::VERBATIM,
                "special_chars,quotes,attributes,replacements,macros,post_replacements,callouts",
            ),
            (
                "+normal",
                Substitution::VERBATIM,
                "special_chars,callouts,quotes,attributes,replacements,macros,post_replacements",
            ),
            (
                "normal+,verbatim+,normal+",
                Substitution::VERBATIM,
                "special_chars,quotes,attributes,replacements,macros,post_replacements,callouts",
            ),
            ("-normal,attributes+", Substitution::NORMAL, "attributes"),
            (
                "attributes+,-attributes",
                Substitution::NORMAL,
                "special_chars,quotes,replacements,macros,post_replacements",
            ),
            (
                "-attributes,+attributes",
                Substitution::NORMAL,
                "special_chars,quotes,replacements,macros,post_replacements,attributes",
            ),
            (
                "normal+,-quotes,quotes+",
                Substitution::VERBATIM,
                "quotes,special_chars,attributes,replacements,macros,post_replacements,callouts",
            ),
            (
                "verbatim+,-specialchars,+specialchars",
                Substitution::NORMAL,
                "callouts,quotes,attributes,replacements,macros,post_replacements,special_chars",
            ),
            (
                "+quotes,attributes+",
                &[] as &[Substitution],
                "attributes,quotes",
            ),
        ] {
            let actual = parse_subs_attribute(spec).resolve(baseline);
            assert_eq!(
                actual
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(","),
                expected,
                "{spec} with {baseline:?}"
            );
        }
    }

    #[test]
    fn test_parse_subs_remove_modifier() {
        let result = parse_subs_attribute("-specialchars");
        assert_eq!(source_entries(&result), ["-specialchars"]);

        // Verify resolved result with Substitution::VERBATIM baseline
        let resolved = result.resolve(Substitution::VERBATIM);
        assert!(!resolved.contains(&Substitution::SpecialChars));
        assert!(resolved.contains(&Substitution::Callouts));
    }

    #[test]
    fn test_parse_subs_remove_all_verbatim() {
        let result = parse_subs_attribute("-specialchars,-callouts");
        let ops = source_entries(&result);
        assert_eq!(ops.len(), 2);

        // Verify resolved result with Substitution::VERBATIM baseline
        let resolved = result.resolve(Substitution::VERBATIM);
        assert_eq!(resolved, []);
    }

    #[test]
    fn test_parse_subs_combined_modifiers() {
        let result = parse_subs_attribute("+quotes,-callouts");
        let ops = source_entries(&result);
        assert_eq!(ops.len(), 2);

        // Verify resolved result with Substitution::VERBATIM baseline
        let resolved = result.resolve(Substitution::VERBATIM);
        assert!(resolved.contains(&Substitution::SpecialChars)); // from default
        assert!(resolved.contains(&Substitution::Quotes)); // added
        assert!(!resolved.contains(&Substitution::Callouts)); // removed
    }

    #[test]
    fn test_parse_subs_ordering_preserved() {
        let result = parse_subs_attribute("quotes,attributes,specialchars");
        assert_eq!(
            explicit(&result),
            vec![
                Substitution::Quotes,
                Substitution::Attributes,
                Substitution::SpecialChars
            ]
        );
    }

    #[test]
    fn test_parse_subs_shorthand_list() {
        let result = parse_subs_attribute("q,a,c");
        assert_eq!(
            explicit(&result),
            vec![
                Substitution::Quotes,
                Substitution::Attributes,
                Substitution::SpecialChars
            ]
        );
    }

    #[test]
    fn test_parse_subs_with_spaces() {
        let result = parse_subs_attribute(" quotes , attributes ");
        assert_eq!(
            explicit(&result),
            vec![Substitution::Quotes, Substitution::Attributes]
        );
    }

    #[test]
    fn test_parse_subs_duplicates_ignored() {
        let result = parse_subs_attribute("quotes,quotes,quotes");
        assert_eq!(explicit(&result), vec![Substitution::Quotes]);
    }

    #[test]
    fn test_parse_subs_normal_in_list_expands() {
        let result = parse_subs_attribute("normal");
        let subs = explicit(&result);
        // Should expand to all Substitution::NORMAL substitutions
        assert_eq!(subs.len(), Substitution::NORMAL.len());
        for sub in Substitution::NORMAL {
            assert!(subs.contains(sub));
        }
    }

    #[test]
    fn test_parse_subs_append_normal_group() {
        let result = parse_subs_attribute("+normal");
        // This is modifier syntax, resolve with a baseline that has Callouts
        let resolved = result.resolve(&[Substitution::Callouts]);
        // Should have Callouts + all of Substitution::NORMAL
        assert!(resolved.contains(&Substitution::Callouts));
        for sub in Substitution::NORMAL {
            assert!(resolved.contains(sub));
        }
    }

    #[test]
    fn test_parse_subs_remove_normal_group() {
        let result = parse_subs_attribute("-normal");
        // This is modifier syntax, resolve with Substitution::NORMAL baseline
        let resolved = result.resolve(Substitution::NORMAL);
        // Removing normal group should leave empty
        assert_eq!(resolved, []);
    }

    #[test]
    fn test_parse_subs_unknown_is_skipped() {
        // Unknown substitution types are logged and skipped
        let result = parse_subs_attribute("unknown");
        assert_eq!(explicit(&result), []);
    }

    #[test]
    fn test_parse_subs_unknown_mixed_with_valid() {
        // Unknown substitution types are skipped, valid ones are kept
        let result = parse_subs_attribute("quotes,typo,attributes");
        assert_eq!(
            explicit(&result),
            vec![Substitution::Quotes, Substitution::Attributes]
        );
    }

    #[test]
    fn test_parse_subs_all_individual_types() {
        // Test each substitution type can be parsed
        assert_eq!(
            explicit(&parse_subs_attribute("attributes")),
            vec![Substitution::Attributes]
        );
        assert_eq!(
            explicit(&parse_subs_attribute("replacements")),
            vec![Substitution::Replacements]
        );
        assert_eq!(
            explicit(&parse_subs_attribute("macros")),
            vec![Substitution::Macros]
        );
        assert_eq!(
            explicit(&parse_subs_attribute("post_replacements")),
            vec![Substitution::PostReplacements]
        );
        assert_eq!(
            explicit(&parse_subs_attribute("quotes")),
            vec![Substitution::Quotes]
        );
        assert_eq!(
            explicit(&parse_subs_attribute("callouts")),
            vec![Substitution::Callouts]
        );
    }

    #[test]
    fn test_parse_subs_shorthand_types() {
        assert_eq!(
            explicit(&parse_subs_attribute("a")),
            vec![Substitution::Attributes]
        );
        assert_eq!(
            explicit(&parse_subs_attribute("r")),
            vec![Substitution::Replacements]
        );
        assert_eq!(
            explicit(&parse_subs_attribute("m")),
            vec![Substitution::Macros]
        );
        assert_eq!(
            explicit(&parse_subs_attribute("p")),
            vec![Substitution::PostReplacements]
        );
        assert_eq!(
            explicit(&parse_subs_attribute("q")),
            vec![Substitution::Quotes]
        );
        assert_eq!(
            explicit(&parse_subs_attribute("c")),
            vec![Substitution::SpecialChars]
        );
    }

    #[test]
    fn test_parse_subs_mixed_modifier_list() {
        let result = parse_subs_attribute("specialchars,+quotes");
        assert_eq!(
            explicit(&result),
            &[Substitution::SpecialChars, Substitution::Quotes]
        );
        assert_eq!(result.resolve(Substitution::VERBATIM), explicit(&result));
    }

    #[test]
    fn test_parse_subs_modifier_in_middle() {
        let result = parse_subs_attribute("attributes,+quotes,-callouts");
        assert_eq!(
            explicit(&result),
            &[Substitution::Attributes, Substitution::Quotes]
        );
        assert_eq!(result.resolve(Substitution::VERBATIM), explicit(&result));
    }

    #[test]
    fn test_parse_subs_asciidoctor_example() {
        // From asciidoctor docs: subs="attributes+,+replacements,-callouts"
        let result = parse_subs_attribute("attributes+,+replacements,-callouts");
        let ops = source_entries(&result);
        assert_eq!(ops.len(), 3);

        // Verify resolved result with Substitution::VERBATIM baseline
        let resolved = result.resolve(Substitution::VERBATIM);
        assert_eq!(resolved.first(), Some(&Substitution::Attributes)); // prepended
        assert!(resolved.contains(&Substitution::Replacements)); // appended
        assert!(!resolved.contains(&Substitution::Callouts)); // removed
    }

    #[test]
    fn test_parse_subs_modifier_only_at_end() {
        let result = parse_subs_attribute("quotes,-specialchars");
        assert_eq!(explicit(&result), &[Substitution::Quotes]);
        assert_eq!(result.resolve(Substitution::VERBATIM), explicit(&result));
    }

    #[test]
    fn plain_first_substitution_lists_ignore_all_block_baselines() -> Result<(), serde_json::Error>
    {
        for (spec, expected) in [
            ("quotes,+attributes", "quotes,attributes"),
            ("quotes,attributes+", "attributes,quotes"),
            ("quotes,-quotes", ""),
            ("quotes,-quotes,+quotes", "quotes"),
            ("none,+quotes", "quotes"),
            ("none,-quotes,+attributes", "attributes"),
            ("quotes,+none", "quotes"),
            ("quotes,none", "quotes"),
            (
                "none,normal,-macros",
                "special_chars,quotes,attributes,replacements,post_replacements",
            ),
            (
                "normal,-macros",
                "special_chars,quotes,attributes,replacements,post_replacements",
            ),
            ("verbatim,-callouts,+quotes", "special_chars,quotes"),
            (
                "verbatim,normal+",
                "special_chars,quotes,attributes,replacements,macros,post_replacements,callouts",
            ),
            (
                "normal,verbatim+",
                "special_chars,callouts,quotes,attributes,replacements,macros,post_replacements",
            ),
            ("none,+normal,-normal", ""),
            ("unknown,+quotes", "quotes"),
            ("none,unknown,+quotes", "quotes"),
            (",+quotes", "quotes"),
            (" , +quotes", "quotes"),
            (",,attributes+", "attributes"),
            ("quotes,,+attributes,", "quotes,attributes"),
            ("quotes,+attributes,-quotes,quotes+", "quotes,attributes"),
            ("quotes,attributes+,+quotes", "attributes,quotes"),
            ("attributes,+quotes,-callouts", "attributes,quotes"),
            ("quotes,-normal,+macros", "macros"),
            ("normal,-normal,+attributes", "attributes"),
            (
                "normal,+replacements",
                "special_chars,quotes,attributes,replacements,macros,post_replacements",
            ),
        ] {
            let parsed = parse_subs_attribute(spec);
            assert_eq!(
                source_entries(&parsed),
                spec.split(',').map(str::trim).collect::<Vec<_>>(),
                "{spec}"
            );
            for baseline in [Substitution::NORMAL, Substitution::VERBATIM, &[]] {
                let actual = parsed.resolve(baseline);
                assert_eq!(
                    actual
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join(","),
                    expected,
                    "{spec} with {baseline:?}"
                );
                assert_eq!(
                    serde_json::to_value(&parsed)?,
                    serde_json::to_value(spec.split(',').map(str::trim).collect::<Vec<_>>())?,
                    "{spec}"
                );
            }
        }
        Ok(())
    }

    #[test]
    fn modifier_first_substitution_lists_keep_block_baselines() {
        for spec in [
            "+quotes,attributes",
            "+none,quotes,attributes",
            "-unknown,quotes,attributes",
            "+quotes,,attributes",
        ] {
            let parsed = parse_subs_attribute(spec);
            assert_eq!(
                source_entries(&parsed),
                spec.split(',').map(str::trim).collect::<Vec<_>>(),
                "{spec}"
            );
            assert_eq!(
                parsed.resolve(Substitution::NORMAL),
                Substitution::NORMAL,
                "{spec}"
            );
            assert_eq!(
                parsed.resolve(Substitution::VERBATIM),
                [
                    Substitution::SpecialChars,
                    Substitution::Callouts,
                    Substitution::Quotes,
                    Substitution::Attributes
                ],
                "{spec}"
            );
        }
    }

    #[test]
    fn test_resolve_modifiers_with_normal_baseline() {
        // This is the key test for the bug fix:
        // -quotes on a paragraph should remove quotes from Substitution::NORMAL baseline
        let result = parse_subs_attribute("-quotes");
        let resolved = result.resolve(Substitution::NORMAL);

        // Should have all of Substitution::NORMAL except Quotes
        assert!(resolved.contains(&Substitution::SpecialChars));
        assert!(resolved.contains(&Substitution::Attributes));
        assert!(!resolved.contains(&Substitution::Quotes)); // removed
        assert!(resolved.contains(&Substitution::Replacements));
        assert!(resolved.contains(&Substitution::Macros));
        assert!(resolved.contains(&Substitution::PostReplacements));
    }

    #[test]
    fn test_resolve_modifiers_with_verbatim_baseline() {
        // -quotes on a listing block: Quotes wasn't in Substitution::VERBATIM, so no effect
        let result = parse_subs_attribute("-quotes");
        let resolved = result.resolve(Substitution::VERBATIM);

        // Should still have all of Substitution::VERBATIM (quotes wasn't there to remove)
        assert!(resolved.contains(&Substitution::SpecialChars));
        assert!(resolved.contains(&Substitution::Callouts));
        assert!(!resolved.contains(&Substitution::Quotes));
    }

    #[test]
    fn test_resolve_explicit_ignores_baseline() {
        // Explicit lists should ignore the baseline
        let result = parse_subs_attribute("quotes,attributes");
        let resolved_normal = result.resolve(Substitution::NORMAL);
        let resolved_verbatim = result.resolve(Substitution::VERBATIM);

        // Both should be the same
        assert_eq!(resolved_normal, resolved_verbatim);
        assert_eq!(
            resolved_normal,
            vec![Substitution::Quotes, Substitution::Attributes]
        );
    }

    #[test]
    fn test_resolve_attribute_references() {
        // These two are attributes we add to the attributes map.
        let attribute_weight: AttributeValue = "weight".into();
        let attribute_mass: AttributeValue = "mass".into();

        // This one is an attribute we do NOT add to the attributes map so it can never be
        // resolved.
        let attribute_volume_repeat = "value {attribute_volume}";

        let mut attributes = DocumentAttributes::default();
        assert!(
            attributes
                .insert("weight".into(), attribute_weight.clone())
                .is_ok()
        );
        assert!(
            attributes
                .insert("mass".into(), attribute_mass.clone())
                .is_ok()
        );

        // Resolve an attribute that is in the attributes map.
        let resolved = attributes.substitute_attributes("{weight}");
        assert_eq!(resolved, "weight");

        // Resolve two attributes that are in the attributes map.
        let resolved = attributes.substitute_attributes("{weight} {mass}");
        assert_eq!(resolved, "weight mass");

        // Resolve without attributes in the map
        let resolved = attributes.substitute_attributes("value {attribute_volume}");
        assert_eq!(resolved, attribute_volume_repeat);
    }

    #[test]
    fn test_resolve_typed_default_and_original_text() {
        let mut attributes = DocumentAttributes::default();
        assert_eq!(
            attributes.substitute_attributes("depth={max-include-depth}"),
            "depth=64"
        );

        assert!(
            attributes
                .set("max-include-depth".into(), "064".into())
                .is_ok()
        );
        assert_eq!(
            attributes.substitute_attributes("depth={max-include-depth}"),
            "depth=064"
        );

        assert!(
            attributes
                .set("present".into(), AttributeValue::Bool(true))
                .is_ok()
        );
        assert_eq!(
            attributes.substitute_attributes("before{present}after"),
            "beforeafter"
        );
    }

    #[test]
    fn test_substitute_single_pass_expansion() {
        let mut attributes = DocumentAttributes::default();
        assert!(attributes.insert("foo".into(), "{bar}".into()).is_ok());
        assert!(
            attributes
                .insert("bar".into(), "should-not-appear".into())
                .is_ok()
        );

        let resolved = attributes.substitute_attributes("{foo}");
        assert_eq!(resolved, "{bar}");
    }

    #[test]
    fn test_utf8_boundary_handling() {
        // Regression test for fuzzer-found bug: UTF-8 multi-byte characters
        // should not cause panics during attribute substitution
        let attributes = DocumentAttributes::default();

        let values = [
            // Input with UTF-8 multi-byte character (Ô = 0xc3 0x94)
            ":J::~\x01\x00\x00Ô",
            // Test with various UTF-8 characters and attribute-like patterns
            "{attr}Ô{missing}日本語",
            // Test with multi-byte chars inside attribute name
            "{attrÔ}test",
        ];
        for value in values {
            let resolved = attributes.substitute_attributes(value);
            assert_eq!(resolved, value);
        }
    }

    // One row per `subs=` attribute × substitution to inspect. Covers the four
    // forms accepted by `parse_subs_attribute` (explicit list, single short
    // alias, modifier list, the special `none` keyword) against each known
    // substitution. `expected = true` means the substitution is disabled by
    // that spec.
    #[rstest::rstest]
    // Explicit list — `specialchars` disables everything else.
    #[case::explicit_specialchars_disables_macros("specialchars", Substitution::Macros, true)]
    #[case::explicit_specialchars_disables_attributes(
        "specialchars",
        Substitution::Attributes,
        true
    )]
    #[case::explicit_specialchars_disables_post_replacements(
        "specialchars",
        Substitution::PostReplacements,
        true
    )]
    #[case::explicit_specialchars_disables_quotes("specialchars", Substitution::Quotes, true)]
    #[case::explicit_specialchars_disables_callouts("specialchars", Substitution::Callouts, true)]
    // Explicit single-name list — that one substitution is enabled.
    #[case::explicit_macros("macros", Substitution::Macros, false)]
    #[case::explicit_attributes("attributes", Substitution::Attributes, false)]
    #[case::explicit_post_replacements("post_replacements", Substitution::PostReplacements, false)]
    #[case::explicit_quotes("quotes", Substitution::Quotes, false)]
    #[case::explicit_callouts("callouts", Substitution::Callouts, false)]
    // Short aliases resolve to the same enabled state.
    #[case::short_alias_p_enables_post_replacements("p", Substitution::PostReplacements, false)]
    #[case::short_alias_q_enables_quotes("q", Substitution::Quotes, false)]
    // Baseline groups (`normal` / `verbatim`) include their members.
    #[case::baseline_normal_includes_macros("normal", Substitution::Macros, false)]
    #[case::baseline_normal_includes_attributes("normal", Substitution::Attributes, false)]
    #[case::baseline_normal_includes_post_replacements(
        "normal",
        Substitution::PostReplacements,
        false
    )]
    #[case::baseline_normal_includes_quotes("normal", Substitution::Quotes, false)]
    #[case::baseline_verbatim_includes_callouts("verbatim", Substitution::Callouts, false)]
    // Modifier remove `-X` disables only X.
    #[case::modifier_remove_macros("-macros", Substitution::Macros, true)]
    #[case::modifier_remove_attributes("-attributes", Substitution::Attributes, true)]
    #[case::modifier_remove_post_replacements(
        "-post_replacements",
        Substitution::PostReplacements,
        true
    )]
    #[case::modifier_remove_quotes("-quotes", Substitution::Quotes, true)]
    #[case::modifier_remove_callouts("-callouts", Substitution::Callouts, true)]
    // Later operations can restore individual stages or whole groups.
    #[case::modifier_add_macros("+macros", Substitution::Macros, false)]
    #[case::modifier_add_attributes("+attributes", Substitution::Attributes, false)]
    #[case::modifier_add_post_replacements(
        "+post_replacements",
        Substitution::PostReplacements,
        false
    )]
    #[case::modifier_add_quotes("+quotes", Substitution::Quotes, false)]
    #[case::modifier_add_callouts("+callouts", Substitution::Callouts, false)]
    #[case::remove_normal_disables_macros("-normal", Substitution::Macros, true)]
    #[case::remove_normal_disables_quotes("-normal", Substitution::Quotes, true)]
    #[case::remove_normal_disables_attributes("-normal", Substitution::Attributes, true)]
    #[case::remove_normal_disables_hardbreaks("-normal", Substitution::PostReplacements, true)]
    #[case::remove_normal_keeps_callouts("-normal", Substitution::Callouts, false)]
    #[case::remove_verbatim_disables_callouts("-verbatim", Substitution::Callouts, true)]
    #[case::remove_verbatim_disables_specialchars("-verbatim", Substitution::SpecialChars, true)]
    #[case::remove_verbatim_keeps_quotes("-verbatim", Substitution::Quotes, false)]
    #[case::restore_normal_macros("-normal,+normal", Substitution::Macros, false)]
    #[case::restore_normal_attributes("-normal,+normal", Substitution::Attributes, false)]
    #[case::restore_verbatim_callouts("-verbatim,+verbatim", Substitution::Callouts, false)]
    #[case::restore_only_callouts("-verbatim,+callouts", Substitution::SpecialChars, true)]
    #[case::restore_only_specialchars("-verbatim,+specialchars", Substitution::Callouts, true)]
    #[case::remove_restored_group("-normal,+normal,-normal", Substitution::Quotes, true)]
    #[case::restore_only_macros("-normal,+macros", Substitution::Attributes, true)]
    #[case::restore_only_attributes("-normal,attributes+", Substitution::Macros, true)]
    // `none` is the explicit empty list and disables everything.
    #[case::none_disables_macros("none", Substitution::Macros, true)]
    #[case::none_disables_attributes("none", Substitution::Attributes, true)]
    #[case::none_disables_post_replacements("none", Substitution::PostReplacements, true)]
    #[case::none_disables_quotes("none", Substitution::Quotes, true)]
    #[case::none_disables_callouts("none", Substitution::Callouts, true)]
    fn block_plan_disables_requested_stages(
        #[case] subs_attr: &str,
        #[case] sub: Substitution,
        #[case] expected: bool,
    ) {
        let spec = parse_subs_attribute(subs_attr);
        assert_eq!(
            !SubstitutionPlan::for_block_spec(&spec, CompatibilityMode::Asciidoctor).enabled(sub),
            expected,
            "spec={subs_attr:?} sub={sub:?}"
        );
    }

    #[test]
    fn removed_group_plans_keep_restored_stages_in_order() {
        for (spec, expected) in [
            ("-normal", "callouts"),
            ("-normal,attributes+", "attributes,callouts"),
            ("-normal,+attributes,+macros", "callouts,attributes,macros"),
            ("-normal,+macros,+attributes", "callouts,macros,attributes"),
            (
                "-normal,+normal",
                "callouts,specialchars,quotes,attributes,replacements,macros,post_replacements",
            ),
            (
                "-normal,normal+,attributes+",
                "attributes,specialchars,quotes,replacements,macros,post_replacements,callouts",
            ),
            (
                "-verbatim",
                "quotes,attributes,replacements,macros,post_replacements",
            ),
            (
                "-verbatim,+verbatim",
                "quotes,attributes,replacements,macros,post_replacements,specialchars,callouts",
            ),
            (
                "-verbatim,+callouts",
                "quotes,attributes,replacements,macros,post_replacements,callouts",
            ),
            ("-normal,-verbatim", "none"),
            ("-normal,+quotes,-normal", "callouts"),
        ] {
            assert_eq!(
                SubstitutionPlan::for_block_spec(
                    &parse_subs_attribute(spec),
                    CompatibilityMode::Asciidoctor
                ),
                SubstitutionPlan::from_substitutions(&parse_subs_attribute(expected).resolve(&[])),
                "{spec}"
            );
        }
    }
}

impl DocumentAttributes<'_> {
    pub(crate) fn substitute_attributes<'text>(&self, text: &'text str) -> Cow<'text, str> {
        substitute_attributes(text, |name| self.get(name))
    }
}

impl CompatibilityMode {
    /// Find unescaped attribute references in source order without expanding them.
    ///
    /// Each pair gives the half-open byte range including the braces and the
    /// borrowed name inside them. Both modes recognize Unicode word characters,
    /// including join controls. This scans plain text without parsing inline markup.
    ///
    /// ```
    /// use acdc_parser::CompatibilityMode;
    ///
    /// let text = r"π {name} \{literal} {-invalid}";
    /// let mut refs = CompatibilityMode::Draft.attribute_references(text);
    /// assert_eq!(refs.next(), Some((3..9, "name")));
    /// assert_eq!(refs.next(), None);
    /// ```
    pub fn attribute_references(
        self,
        text: &str,
    ) -> impl Iterator<Item = (Range<usize>, &str)> + Send + Sync {
        reference_spans(text)
            .filter_map(|(range, name, escaped)| (!escaped).then_some((range, name)))
    }

    /// Expand references once, resolving each name at the caller's current position.
    ///
    /// For an attribute snapshot, use
    /// [`DocumentAttributesRef::substitute_attributes`](crate::ast::DocumentAttributesRef::substitute_attributes).
    /// Use this method when a missing value must stop expansion. Escaped references
    /// lose their backslash and skip lookup. Inserted values are never rescanned.
    ///
    /// # Errors
    ///
    /// Returns the first error from `lookup` without visiting later names.
    pub fn try_substitute_attributes<'text, 'value, E>(
        self,
        text: &'text str,
        mut lookup: impl FnMut(&'text str) -> Result<&'value super::DocumentAttributeValue<'value>, E>,
    ) -> Result<Cow<'text, str>, E> {
        substitute_attributes_with_ranges(text, |name, _| lookup(name).map(Some), |_, _, _| {})
    }
}

/// Expand known attribute references once and keep unresolved references
/// unchanged. A backslash before a valid reference
/// is removed and protects that reference from lookup. Only valid, unescaped
/// references call `lookup`; inserted values are not scanned again. The result
/// borrows the input when no reference is replaced or escape removed.
pub(crate) fn substitute_attributes<'text, 'value>(
    text: &'text str,
    mut lookup: impl FnMut(&str) -> Option<&'value super::DocumentAttributeValue<'value>>,
) -> Cow<'text, str> {
    let Ok(result) = substitute_attributes_with_ranges(
        text,
        |name, _| Ok::<_, Infallible>(lookup(name)),
        |_, _, _| {},
    );
    result
}

/// Resolve attribute source and return a diagnostic for unsupported profiles.
pub(crate) fn resolve_attribute_entry_text<'text>(
    text: &'text str,
    attributes: &DocumentAttributes<'_>,
) -> (super::DocumentAttributeValue<'text>, Option<String>) {
    if let Some(profile) = attribute_inline_profile(text, attributes) {
        return match profile {
            Ok((inner, mut substitutions)) => {
                let (inner, source, warning) =
                    expand_inline_entry(inner, &substitutions, attributes);
                if source.is_none() {
                    substitutions.retain(|stage| *stage != Substitution::Attributes);
                }
                let fragment = AttributeInlineFragment::inline(
                    0..inner.len(),
                    substitutions.into_boxed_slice(),
                    source,
                );
                (
                    super::DocumentAttributeValue::with_inline_fragments(
                        inner,
                        Vec::new(),
                        vec![fragment],
                    ),
                    warning,
                )
            }
            Err(message) => (
                super::DocumentAttributeValue::with_inline_fragments(
                    Cow::Borrowed(text),
                    Vec::new(),
                    vec![AttributeInlineFragment::inline(
                        0..text.len(),
                        Box::new([Substitution::SpecialChars]),
                        None,
                    )],
                ),
                Some(message),
            ),
        };
    }
    if let Some((inner, substitutions)) = attribute_text_substitutions(text) {
        let mut inner = Cow::Borrowed(inner);
        if substitutions == [AttributeTextSubstitution::Attributes] {
            let value = resolve_attribute_references(&inner, attributes, true);
            if !value.inline_fragments().is_empty() {
                return (value.into_static(), None);
            }
        }
        let mut ranges = vec![super::AttributeTextFragment {
            range: 0..inner.len(),
            special_chars: 0,
            passthrough: true,
        }];
        for substitution in substitutions {
            match substitution {
                AttributeTextSubstitution::Attributes => {
                    let (expanded, fragments, _) =
                        expand_attribute_entry_references(&inner, &ranges, attributes, true);
                    inner = expanded.into();
                    ranges = fragments;
                }
                AttributeTextSubstitution::SpecialChars => {
                    for fragment in &mut ranges {
                        fragment.special_chars += 1;
                    }
                }
            }
        }
        ranges.retain(|fragment| !fragment.range.is_empty());
        return (
            super::DocumentAttributeValue::with_passthrough_ranges(inner, ranges),
            None,
        );
    }
    (resolve_attribute_references(text, attributes, false), None)
}

fn unescape_pass_brackets(body: &mut Cow<'_, str>) {
    if body.contains(r"\]") {
        *body = body.replace(r"\]", "]").into();
    }
}

// A formula holds text, so its nested passes do not go through inline
// rendering. Apply explicit attribute substitutions only inside each pass.
// In particular, drop-line must not remove the enclosing formula.
pub(crate) fn resolve_stem_passthrough(
    pass: &mut InlinePassthrough<'_>,
    attributes: &DocumentAttributes<'_>,
) {
    if pass.kind == PassthroughKind::Macro
        && let Some(body) = &mut pass.text
    {
        unescape_pass_brackets(body);
        if pass.substitutions.contains(&Substitution::Attributes) && body.contains('{') {
            let (expanded, _, _) = expand_attribute_entry_references(body, &[], attributes, false);
            *body = expanded.into();
        }
    }
}

fn expand_inline_entry<'text>(
    text: &'text str,
    substitutions: &[Substitution],
    attributes: &DocumentAttributes<'_>,
) -> (
    Cow<'text, str>,
    Option<Arc<super::AttributeInlineSource>>,
    Option<String>,
) {
    let arena = Bump::new();
    let (mut nested, warning) =
        attribute_passthroughs(text, substitutions, attributes, &arena).unzip();
    if let Some(entry) = &mut nested {
        for pass in &mut entry.passthroughs {
            if pass.kind != PassthroughKind::Macro {
                continue;
            }
            let Some(body) = &mut pass.text else { continue };
            // The outer pass macro owns the bracket escape. Its body can
            // contain a complete STEM macro only after that escape is removed.
            unescape_pass_brackets(body);
            let spans = attribute_passthroughs(body, &pass.substitutions, attributes, &arena)
                .map(|(entry, _)| entry);
            if spans.is_none()
                && !(body.contains('{') && pass.substitutions.contains(&Substitution::Attributes))
            {
                continue;
            }
            let (value, source) =
                expand_inline_body(body, &pass.substitutions, attributes, spans, true);
            if !value.is_empty() {
                pass.attribute_fragments = Box::new([AttributeInlineFragment::inline(
                    0..value.len(),
                    pass.substitutions.clone().into_boxed_slice(),
                    source,
                )]);
            }
            *body = value.into_owned().into();
        }
    }
    let (value, source) = expand_inline_body(text, substitutions, attributes, nested, false);
    (value, source, warning.flatten())
}

fn expand_inline_body<'text>(
    text: &'text str,
    substitutions: &[Substitution],
    attributes: &DocumentAttributes<'_>,
    nested: Option<ProcessedContent<'_>>,
    macro_body: bool,
) -> (Cow<'text, str>, Option<Arc<super::AttributeInlineSource>>) {
    let outer = nested.as_ref().map_or(text, |entry| entry.text.as_ref());
    let (value, kept) = if substitutions.contains(&Substitution::Attributes) && outer.contains('{')
    {
        let (value, _, kept) = expand_attribute_entry_references(outer, &[], attributes, false);
        (Some(value), kept)
    } else {
        (None, Vec::new())
    };
    let expanded = if let Some(entry) = &nested {
        Cow::Owned(replace_passthrough_placeholders(
            value.as_deref().unwrap_or(outer),
            entry,
        ))
    } else {
        value.map_or(Cow::Borrowed(text), Cow::Owned)
    };
    let mut source = ordered_attribute_source(
        outer,
        substitutions,
        attributes,
        macro_body || nested.is_some(),
    );
    if let Some(source) = &mut source {
        // At this stage a nested passthrough still occupies one outer line.
        if !kept.is_empty() {
            retain_source_lines(source, &kept, attributes, false);
        }
        if let Some(entry) = nested {
            source.passthroughs = entry
                .passthroughs
                .into_iter()
                .map(|pass| InlinePassthrough {
                    text: pass.text.map(|text| Cow::Owned(text.into_owned())),
                    ..pass
                })
                .collect();
        }
    }
    (expanded, source.map(Arc::new))
}

// A single reference can introduce several lines. Missing offsets are byte
// positions in the expanded value, so inserted text never needs a second scan.
fn retained_lines(text: &str, missing: &[usize], attributes: &DocumentAttributes<'_>) -> Vec<bool> {
    if missing.is_empty() {
        return Vec::new();
    }
    let drop_line =
        AttributeMissingPolicy::from_attributes(attributes) == AttributeMissingPolicy::DropLine;
    if !drop_line && !text.contains('\n') {
        return Vec::new();
    }
    let mut keep = Vec::new();
    let mut start = 0;
    let mut missing = missing.iter().copied().peekable();
    for line in text.split('\n') {
        let end = start + line.len();
        let affected = missing.peek().is_some_and(|&offset| offset <= end);
        while missing.next_if(|&offset| offset <= end).is_some() {}
        keep.push(!affected || (!drop_line && !line.is_empty()));
        start = end + 1;
    }
    if keep.iter().all(|&retain| retain) {
        keep.clear();
    }
    keep
}

fn select_lines(
    text: &str,
    keep: &[bool],
    attributes: &DocumentAttributes<'_>,
    ranges: &mut Vec<super::AttributeTextFragment>,
    fragments: &mut Vec<AttributeInlineFragment>,
    followed: bool,
) -> String {
    let mut output = String::new();
    let mut kept = Vec::new();
    let mut start = 0;
    let mut ends = Vec::new();
    for (line, &retain) in text.split('\n').zip(keep) {
        let end = start + line.len();
        if !fragments.is_empty() {
            ends.push(end);
        }
        if retain {
            if !kept.is_empty() {
                output.push('\n');
            }
            kept.push((start..end, output.len()));
            output.push_str(line);
        }
        start = end + 1;
    }
    // The separator between retained lines belongs to the first fragment,
    // even if the second line came from a different reference.
    if followed && keep.last() == Some(&false) && !kept.is_empty() {
        output.push('\n');
    } else if let Some((last, _)) = kept.last_mut()
        && last.end < text.len()
        && output.ends_with(" + \\")
    {
        last.end -= 2;
        output.truncate(output.len() - 2);
    }
    let map_offset = |offset: usize| {
        let index = kept.partition_point(|(line, _)| line.end < offset);
        kept.get(index).map_or(output.len(), |(line, dest)| {
            dest + offset.saturating_sub(line.start)
        })
    };
    ranges.retain_mut(|part| {
        part.range = map_offset(part.range.start)..map_offset(part.range.end);
        !part.range.is_empty()
    });
    fragments.retain_mut(|part| {
        let range = map_offset(part.range.start)..map_offset(part.range.end);
        if range.is_empty() {
            return false;
        }
        if range.len() != part.range.len()
            && let AttributeProfile::Inline {
                source: Some(source),
                ..
            } = &mut part.profile
        {
            let first = ends.partition_point(|&end| end < part.range.start);
            let last = ends.partition_point(|&end| end < part.range.end);
            if let Some(selection) = keep.get(first..=last) {
                let continues = followed || range.end < output.len();
                retain_source_lines(Arc::make_mut(source), selection, attributes, continues);
            }
        }
        part.range = range;
        true
    });
    output
}

enum Expansion<'a> {
    Reference(&'a str),
    Passthrough(usize),
}

impl AttributeInlineFragment {
    // Field boundaries and byte limits apply to the expanded value. The
    // retained source must still run each stage in its declared order.
    pub(crate) fn retain_slice(
        &mut self,
        keep: &Range<usize>,
        offset: usize,
        attributes: &DocumentAttributes<'_>,
    ) -> bool {
        let start = self.range.start.max(keep.start);
        let end = self.range.end.min(keep.end);
        if start >= end {
            return false;
        }
        if end - start != self.range.len()
            && let AttributeProfile::Inline {
                substitutions,
                source: Some(source),
            } = &mut self.profile
        {
            retain_source_slice(
                Arc::make_mut(source),
                start - self.range.start..end - self.range.start,
                attributes,
                substitutions.contains(&Substitution::Attributes),
            );
        }
        self.range = offset + (start - keep.start)..offset + (end - keep.start);
        true
    }
}

pub(super) fn retain_fragments(
    fragments: &mut Box<[AttributeInlineFragment]>,
    keep: &Range<usize>,
    attributes: &DocumentAttributes<'_>,
) {
    let mut retained = take(fragments).into_vec();
    retained.retain_mut(|fragment| fragment.retain_slice(keep, 0, attributes));
    *fragments = retained.into_boxed_slice();
}

// The byte budget counts expanded text. Only count escape characters that
// survive replay. A partial escaped reference no longer needs its backslash.
fn clipping_spans(text: &str, expand: bool) -> Vec<(Range<usize>, Option<Expansion<'_>>)> {
    let mut spans = Vec::new();
    if expand {
        spans.extend(entry_reference_spans(text).map(|(range, name, escaped)| {
            (range, (!escaped).then_some(Expansion::Reference(name)))
        }));
    }
    spans.extend(
        passthrough_markers(text)
            .map(|(range, index)| (range, Some(Expansion::Passthrough(index)))),
    );
    spans.sort_unstable_by_key(|(range, _)| range.start);
    spans
}

// Each use of a name can retain a different part of its value. Add the
// aliases together so lookup stays valid while we read the original source.
#[derive(Default)]
struct ClippedReferences(Vec<(Box<str>, Option<DocumentAttributeValue<'static>>)>);

impl ClippedReferences {
    fn append(
        &mut self,
        text: &mut String,
        source: &super::AttributeInlineSource,
        value: DocumentAttributeValue<'static>,
    ) {
        let mut alias = format!("retained-{}", self.0.len());
        while source.reference_index(&alias).is_some() {
            alias.push('_');
        }
        text.push('{');
        text.push_str(&alias);
        text.push('}');
        self.0.push((alias.into_boxed_str(), Some(value)));
    }

    fn finish(self, source: &mut super::AttributeInlineSource, text: String) {
        source.text = text.into();
        if !self.0.is_empty() {
            let mut references = take(&mut source.references).into_vec();
            references.extend(self.0);
            references.sort_by(|(a, _), (b, _)| a.cmp(b));
            source.references = references.into_boxed_slice();
        }
    }
}

fn retain_source_slice(
    source: &mut super::AttributeInlineSource,
    keep: Range<usize>,
    attributes: &DocumentAttributes<'_>,
    expand: bool,
) {
    let select = |position: &mut usize, len: usize| {
        let start = keep.start.saturating_sub(*position).min(len);
        let end = keep.end.saturating_sub(*position).min(len);
        *position += len;
        start..end
    };
    let original = take(&mut source.text);
    let mut retained = String::new();
    let mut position = 0;
    let mut cursor = 0;
    let mut added = ClippedReferences::default();
    for (range, expansion) in clipping_spans(&original, expand) {
        if range.start < cursor {
            continue;
        }
        let literal = &original[cursor..range.start];
        retained.push_str(&literal[select(&mut position, literal.len())]);
        if position >= keep.end {
            break;
        }
        let token = &original[range.clone()];
        cursor = range.end;
        match expansion {
            None => {
                let literal = token.replace('\\', "");
                let part = select(&mut position, literal.len());
                if part.len() == literal.len() {
                    retained.push_str(token);
                } else {
                    retained.push_str(&literal[part]);
                }
            }
            Some(Expansion::Passthrough(index)) => {
                let Some(pass) = source.passthroughs.get_mut(index) else {
                    retained.push_str(&token[select(&mut position, token.len())]);
                    continue;
                };
                let Some(body) = &mut pass.text else { continue };
                let part = select(&mut position, body.len());
                if part.is_empty() {
                    continue;
                }
                if part.len() != body.len() {
                    *body = body[part.clone()].to_owned().into();
                    retain_fragments(&mut pass.attribute_fragments, &part, attributes);
                }
                retained.push_str(token);
            }
            Some(Expansion::Reference(name)) => {
                let Some(value) = source.reference(&lookup_name(name)) else {
                    retained.push_str(&token[select(&mut position, token.len())]);
                    continue;
                };
                let mut formatted = String::new();
                let text = value.text().unwrap_or_else(|| {
                    let _ = value.write_text(&mut formatted);
                    &formatted
                });
                let part = select(&mut position, text.len());
                if part.len() == text.len() && position >= keep.start {
                    retained.push_str(token);
                } else if !part.is_empty() {
                    let mut clipped = if value.as_integer().is_some() {
                        DocumentAttributeValue::from(text.to_owned())
                    } else {
                        value.clone()
                    };
                    clipped.retain_text(part, attributes);
                    added.append(&mut retained, source, clipped);
                }
            }
        }
    }
    let tail = &original[cursor..];
    retained.push_str(&tail[select(&mut position, tail.len())]);
    added.finish(source, retained);
}

fn line_expansions(line: &str, mode: CompatibilityMode) -> Vec<(Range<usize>, Expansion<'_>)> {
    let mut expansions: Vec<_> = mode
        .attribute_references(line)
        .map(|(range, name)| (range, Expansion::Reference(name)))
        .collect();
    if line.contains('�') {
        expansions.extend(
            passthrough_markers(line).map(|(range, index)| (range, Expansion::Passthrough(index))),
        );
        expansions.sort_unstable_by_key(|(range, _)| range.start);
    }
    expansions
}

// Clip only the body. The placeholder still carries the entire substitution profile.
fn retain_passthrough_lines(
    pass: &mut InlinePassthrough<'_>,
    keep: &[bool],
    attributes: &DocumentAttributes<'_>,
    followed: bool,
) {
    if let Some(body) = &mut pass.text {
        let mut fragments = take(&mut pass.attribute_fragments).into_vec();
        *body = select_lines(
            body,
            keep,
            attributes,
            &mut Vec::new(),
            &mut fragments,
            followed,
        )
        .into();
        pass.attribute_fragments = fragments.into_boxed_slice();
    }
}

fn retain_reference_lines(
    value: &DocumentAttributeValue<'_>,
    text: &str,
    keep: &[bool],
    attributes: &DocumentAttributes<'_>,
    followed: bool,
) -> DocumentAttributeValue<'static> {
    let mut ranges = value.text_fragments().to_vec();
    let mut fragments = value.inline_fragments().to_vec();
    let text = select_lines(
        text,
        keep,
        attributes,
        &mut ranges,
        &mut fragments,
        followed,
    );
    DocumentAttributeValue::with_inline_fragments(Cow::Owned(text), ranges, fragments)
}

// Keep the authored references until their substitution stage. A reference
// can add line boundaries that do not appear in the source itself.
fn retain_source_lines(
    source: &mut super::AttributeInlineSource,
    keep: &[bool],
    attributes: &DocumentAttributes<'_>,
    followed: bool,
) {
    if source.text.split('\n').count() == keep.len() {
        source.text = select_lines(
            &source.text,
            keep,
            attributes,
            &mut Vec::new(),
            &mut Vec::new(),
            followed,
        )
        .into();
        return;
    }
    let mut retained = String::new();
    let mut added = ClippedReferences::default();
    let mut line_index = 0;
    let mut needs_separator = false;
    let last_kept = keep.iter().rposition(|&kept| kept);
    for line in source.text.split('\n') {
        let start = line_index;
        let mut cursor = 0;
        let mut content = String::new();
        for (range, expansion) in line_expansions(line, attributes.reference_mode()) {
            if range.start < cursor {
                continue;
            }
            let text = match expansion {
                Expansion::Reference(name) => source
                    .reference(&lookup_name(name))
                    .and_then(DocumentAttributeValue::as_str),
                Expansion::Passthrough(index) => source
                    .passthroughs
                    .get(index)
                    .and_then(|pass| pass.text.as_deref()),
            };
            let Some(text) = text.filter(|s| s.contains('\n')) else {
                continue;
            };
            let end = line_index + text.matches('\n').count();
            let Some(selection) = keep.get(line_index..=end) else {
                continue;
            };
            if selection.first() == Some(&true) {
                content.push_str(&line[cursor..range.start]);
            }
            if selection.iter().all(|&kept| kept) {
                content.push_str(&line[range.clone()]);
            } else if selection.iter().any(|&kept| kept) {
                let continues = followed || last_kept.is_some_and(|last| end < last);
                match expansion {
                    Expansion::Passthrough(index) => {
                        if let Some(pass) = source.passthroughs.get_mut(index) {
                            retain_passthrough_lines(pass, selection, attributes, continues);
                        }
                        content.push_str(&line[range.clone()]);
                    }
                    Expansion::Reference(name) => {
                        let Some(value) = source.reference(&lookup_name(name)) else {
                            continue;
                        };
                        let clipped =
                            retain_reference_lines(value, text, selection, attributes, continues);
                        added.append(&mut content, source, clipped);
                    }
                }
            }
            line_index = end;
            cursor = range.end;
        }
        if keep.get(line_index) == Some(&true) {
            content.push_str(&line[cursor..]);
        }
        if keep
            .get(start..=line_index)
            .is_some_and(|mask| mask.iter().any(|&v| v))
        {
            if needs_separator {
                retained.push('\n');
            }
            retained.push_str(&content);
            needs_separator = keep.get(line_index) == Some(&true);
        }
        line_index += 1;
    }
    if !followed && keep.last() == Some(&false) && retained.ends_with(" + \\") {
        retained.truncate(retained.len() - 2);
    }
    added.finish(source, retained);
}

fn entry_reference<'a>(
    attributes: &'a DocumentAttributes<'_>,
    name: &str,
    on_missing: impl FnOnce(),
) -> Option<&'a DocumentAttributeValue<'a>> {
    static EMPTY: DocumentAttributeValue<'static> = DocumentAttributeValue::presence();
    attributes.get(name).or_else(
        || match AttributeMissingPolicy::from_attributes(attributes) {
            AttributeMissingPolicy::Drop | AttributeMissingPolicy::DropLine => {
                on_missing();
                Some(&EMPTY)
            }
            AttributeMissingPolicy::Warn | AttributeMissingPolicy::Skip => None,
        },
    )
}

fn ordered_attribute_source(
    text: &str,
    substitutions: &[Substitution],
    attributes: &DocumentAttributes<'_>,
    nested: bool,
) -> Option<super::AttributeInlineSource> {
    if !nested {
        let position = substitutions
            .iter()
            .position(|stage| *stage == Substitution::Attributes)?;
        if !text.contains('{') {
            return None;
        }
        if !substitutions.iter().take(position).any(|stage| {
            matches!(
                stage,
                Substitution::Quotes
                    | Substitution::Macros
                    | Substitution::Replacements
                    | Substitution::PostReplacements
            )
        }) {
            let value = resolve_attribute_references(text, attributes, false);
            // A special character stage before expansion escapes the
            // surrounding text. After expansion it adds a second layer
            // to document text, which must keep its own escaping.
            let keep_escaping = value.text().is_some_and(|s| s.contains(['&', '<', '>']));
            if !keep_escaping
                && value.text_fragments().is_empty()
                && value.inline_fragments().is_empty()
            {
                return None;
            }
        }
    }
    Some(frozen_source(text, attributes))
}

fn frozen_source(text: &str, attributes: &DocumentAttributes<'_>) -> super::AttributeInlineSource {
    let mut references = rustc_hash::FxHashMap::default();
    for (_, name) in attributes.reference_mode().attribute_references(text) {
        references
            .entry(Box::<str>::from(lookup_name(name)))
            .or_insert_with(|| {
                let value = entry_reference(attributes, name, || {})?;
                if let Some(text) = value.text()
                    && let Some(part) = attributes.prepared_reference(name, text, 0)
                {
                    return Some(DocumentAttributeValue::with_passthrough_ranges(
                        Cow::Owned(text.to_owned()),
                        vec![part],
                    ));
                }
                Some(value.clone().into_static())
            });
    }
    let mut references: Vec<_> = references.into_iter().collect();
    references.sort_by(|(left, _), (right, _)| left.cmp(right));
    super::AttributeInlineSource {
        text: text.into(),
        passthroughs: Box::default(),
        references: references.into_boxed_slice(),
    }
}

fn resolve_attribute_references<'text>(
    text: &'text str,
    attributes: &DocumentAttributes<'_>,
    protect_gaps: bool,
) -> super::DocumentAttributeValue<'text> {
    let mut ranges = Vec::new();
    let mut fragments = Vec::new();
    let mut missing = Vec::new();
    let Ok(mut text) = substitute_attributes_with_ranges(
        text,
        |name, offset| {
            Ok::<_, Infallible>(entry_reference(attributes, name, || missing.push(offset)))
        },
        |name, value, offset| {
            if let Some(text) = value.text()
                && let Some(part) = attributes.prepared_reference(name, text, offset)
            {
                ranges.push(part);
                return;
            }
            fragments.extend(
                value
                    .inline_fragments()
                    .iter()
                    .cloned()
                    .map(|mut fragment| {
                        fragment.range = fragment.range.start + offset..fragment.range.end + offset;
                        fragment
                    }),
            );
            ranges.extend(value.text_fragments().iter().map(|fragment| {
                super::AttributeTextFragment {
                    range: fragment.range.start + offset..fragment.range.end + offset,
                    ..fragment.clone()
                }
            }));
        },
    );
    let keep = retained_lines(&text, &missing, attributes);
    if !keep.is_empty() {
        text = Cow::Owned(select_lines(
            &text,
            &keep,
            attributes,
            &mut ranges,
            &mut fragments,
            false,
        ));
    }
    if protect_gaps && !fragments.is_empty() {
        // An explicit `a` list imports referenced profiles but enables no
        // structural rules for the surrounding source.
        let mut gaps = Vec::new();
        let mut cursor = 0;
        for fragment in &fragments {
            if cursor < fragment.range.start {
                gaps.push(cursor..fragment.range.start);
            }
            cursor = fragment.range.end;
        }
        if cursor < text.len() {
            gaps.push(cursor..text.len());
        }
        fragments.extend(
            gaps.into_iter()
                .map(|range| AttributeInlineFragment::inline(range, Box::default(), None)),
        );
    }
    super::DocumentAttributeValue::with_inline_fragments(text, ranges, fragments)
}

/// Select retained source rules, rejecting lists that require converted markup.
fn attribute_inline_profile<'text>(
    text: &'text str,
    attributes: &DocumentAttributes<'_>,
) -> Option<Result<(&'text str, Vec<Substitution>), String>> {
    let (names, inner) = text.trim().strip_prefix("pass:")?.split_once('[')?;
    let inner = inner.strip_suffix(']')?;
    let substitutions = match parse_passthrough_substitutions(names, "attribute-value") {
        Ok(substitutions) => substitutions,
        Err(message) => return Some(Err(message)),
    };
    if !substitutions.iter().any(|stage| {
        matches!(
            stage,
            Substitution::Quotes
                | Substitution::Macros
                | Substitution::Replacements
                | Substitution::PostReplacements
        )
    }) {
        if substitutions.contains(&Substitution::Attributes)
            && substitutions.contains(&Substitution::SpecialChars)
            && !resolve_attribute_references(inner, attributes, false)
                .inline_fragments()
                .is_empty()
        {
            return Some(Err("attribute-value escaping combined with formatted references is unsupported; value retained literally".into()));
        }
        return None;
    }
    Some(Ok((inner, substitutions)))
}

#[derive(PartialEq, Eq)]
enum AttributeTextSubstitution {
    Attributes,
    SpecialChars,
}

fn attribute_text_substitutions(text: &str) -> Option<(&str, Vec<AttributeTextSubstitution>)> {
    let (names, inner) = text.trim().strip_prefix("pass:")?.split_once('[')?;
    let inner = inner.strip_suffix(']')?;
    Some((inner, attribute_text_substitution_names(names)?))
}

fn attribute_text_substitution_names(names: &str) -> Option<Vec<AttributeTextSubstitution>> {
    let mut substitutions = Vec::new();
    if !names.is_empty() {
        for name in names.split(',') {
            let substitution = match name {
                "none" => continue,
                "a" | "attributes" => AttributeTextSubstitution::Attributes,
                "c" | "specialchars" | "specialcharacters" | "v" | "verbatim" => {
                    AttributeTextSubstitution::SpecialChars
                }
                _ => return None,
            };
            if !substitutions.contains(&substitution) {
                substitutions.push(substitution);
            }
        }
    }
    Some(substitutions)
}

/// Find a reference-shaped token, including its existing `amp;` escaping.
pub(crate) fn character_reference_end(text: &str) -> Option<usize> {
    let component = |text: &str| {
        for (offset, character) in text.char_indices() {
            if character == ';' {
                return (offset > 0).then_some(offset + 1);
            }
            if character != '#' && !crate::CharacterReference::name_continue(character) {
                return None;
            }
        }
        None
    };
    let tail = text.strip_prefix('&')?;
    let mut end = 1 + component(tail)?;
    let mut remaining = tail;
    while let Some(rest) = remaining.strip_prefix("amp;") {
        let Some(length) = component(rest) else { break };
        end = text.len() - rest.len() + length;
        remaining = rest;
    }
    Some(end)
}

// Copy text and its escaping state without converting either to output markup.
fn append_attribute_slice(
    output: &mut String,
    prepared: &mut Vec<super::AttributeTextFragment>,
    text: &str,
    slice: std::ops::Range<usize>,
    fragments: &[super::AttributeTextFragment],
    default_escaping: usize,
) {
    let mut cursor = slice.start;
    let mut append = |range: std::ops::Range<usize>, special_chars| {
        if range.is_empty() {
            return;
        }
        let start = output.len();
        output.push_str(&text[range]);
        prepared.push(super::AttributeTextFragment {
            range: start..output.len(),
            special_chars,
            passthrough: true,
        });
    };
    for fragment in fragments {
        let start = fragment.range.start.max(slice.start);
        let end = fragment.range.end.min(slice.end);
        if start >= end {
            continue;
        }
        if cursor < start {
            append(cursor..start, default_escaping);
        }
        append(start..end, fragment.special_chars);
        cursor = end;
    }
    if cursor < slice.end {
        append(cursor..slice.end, default_escaping);
    }
}

pub(crate) fn entry_reference_prefix(text: &str) -> Option<(&str, usize)> {
    let candidate = text.strip_prefix('{')?;
    let (name, rest) = candidate.split_at(reference_name_len(candidate));
    if name.is_empty() || !(rest.starts_with('}') || rest.starts_with(r"\}")) {
        return None;
    }
    Some((name, name.len() + 2 + usize::from(rest.starts_with('\\'))))
}

// Attribute entries allow the author to escape either brace. Include both
// escapes in the source range so expansion and byte limits use the same span.
fn entry_reference_spans(text: &str) -> impl Iterator<Item = (Range<usize>, &str, bool)> {
    text.match_indices('{').filter_map(move |(start, _)| {
        let (name, len) = entry_reference_prefix(&text[start..])?;
        let opening = text[..start].ends_with('\\');
        let closing = len > name.len() + 2;
        Some((
            start - usize::from(opening)..start + len,
            name,
            opening || closing,
        ))
    })
}

pub(crate) fn substitute_entry_scalar<'text, 'value>(
    text: &'text str,
    mut lookup: impl FnMut(&str) -> Option<&'value super::DocumentAttributeValue<'value>>,
) -> Cow<'text, str> {
    let Ok(result) = substitute_spans(
        text,
        entry_reference_spans(text),
        |name, _| Ok::<_, Infallible>(lookup(name)),
        |_, _, _| {},
    );
    result
}

fn expand_attribute_entry_references(
    text: &str,
    fragments: &[super::AttributeTextFragment],
    attributes: &DocumentAttributes<'_>,
    prepare_document_values: bool,
) -> (String, Vec<super::AttributeTextFragment>, Vec<bool>) {
    let mut output = String::with_capacity(text.len());
    let mut prepared = Vec::new();
    let mut missing = Vec::new();
    let mut cursor = 0;
    for (Range { start, end }, name, escaped) in entry_reference_spans(text) {
        if escaped {
            append_attribute_slice(
                &mut output,
                &mut prepared,
                text,
                cursor..start,
                fragments,
                0,
            );
            let literal = format!("{{{name}}}");
            let brace = start + usize::from(text[start..].starts_with('\\'));
            let escaping = fragments
                .iter()
                .find(|f| f.range.contains(&brace))
                .map_or(0, |f| f.special_chars);
            append_attribute_slice(
                &mut output,
                &mut prepared,
                &literal,
                0..literal.len(),
                &[],
                escaping,
            );
        } else if let Some(value) = entry_reference(attributes, name, || {
            missing.push(output.len() + (start - cursor));
        }) {
            append_attribute_slice(
                &mut output,
                &mut prepared,
                text,
                cursor..start,
                fragments,
                0,
            );
            let mut value_text = String::new();
            let _ = value.write_text(&mut value_text);
            append_attribute_slice(
                &mut output,
                &mut prepared,
                &value_text,
                0..value_text.len(),
                value.text_fragments(),
                usize::from(prepare_document_values && attributes.is_document_value(name)),
            );
        } else {
            append_attribute_slice(&mut output, &mut prepared, text, cursor..end, fragments, 0);
        }
        cursor = end;
    }
    append_attribute_slice(
        &mut output,
        &mut prepared,
        text,
        cursor..text.len(),
        fragments,
        0,
    );
    let keep = retained_lines(&output, &missing, attributes);
    if !keep.is_empty() {
        output = select_lines(
            &output,
            &keep,
            attributes,
            &mut prepared,
            &mut Vec::new(),
            false,
        );
    }
    (output, prepared, keep)
}

pub(crate) fn reference_spans(text: &str) -> impl Iterator<Item = (Range<usize>, &str, bool)> {
    text.match_indices('{').filter_map(move |(start, _)| {
        let candidate = &text[start + 1..];
        let (name, rest) = candidate.split_at(reference_name_len(candidate));
        if name.is_empty() || !rest.starts_with('}') {
            return None;
        }
        let escaped = text[..start].ends_with('\\');
        Some((start..start + name.len() + 2, name, escaped))
    })
}

fn substitute_attributes_with_ranges<'text, 'value, E>(
    text: &'text str,
    lookup: impl FnMut(
        &'text str,
        usize,
    ) -> Result<Option<&'value super::DocumentAttributeValue<'value>>, E>,
    substituted: impl FnMut(&str, &super::DocumentAttributeValue<'value>, usize),
) -> Result<Cow<'text, str>, E> {
    let spans = reference_spans(text).map(|(range, name, escaped)| {
        (range.start - usize::from(escaped)..range.end, name, escaped)
    });
    substitute_spans(text, spans, lookup, substituted)
}

fn substitute_spans<'text, 'value, E>(
    text: &'text str,
    spans: impl Iterator<Item = (Range<usize>, &'text str, bool)>,
    mut lookup: impl FnMut(
        &'text str,
        usize,
    ) -> Result<Option<&'value super::DocumentAttributeValue<'value>>, E>,
    mut substituted: impl FnMut(&str, &super::DocumentAttributeValue<'value>, usize),
) -> Result<Cow<'text, str>, E> {
    let mut cursor = 0;
    let mut output: Option<String> = None;
    for (range, name, escaped) in spans {
        if escaped {
            let output = output.get_or_insert_with(|| String::with_capacity(text.len()));
            output.push_str(&text[cursor..range.start]);
            output.push('{');
            output.push_str(name);
            output.push('}');
        } else if let Some(value) = lookup(
            name,
            output.as_ref().map_or(0, String::len) + (range.start - cursor),
        )? {
            let output = output.get_or_insert_with(|| String::with_capacity(text.len()));
            output.push_str(&text[cursor..range.start]);
            substituted(name, value, output.len());
            let _ = value.write_text(output);
        } else {
            continue;
        }
        cursor = range.end;
    }
    Ok(match output {
        Some(mut output) => {
            output.push_str(&text[cursor..]);
            Cow::Owned(output)
        }
        None => Cow::Borrowed(text),
    })
}

#[cfg(test)]
mod attribute_substitution_tests {
    use std::borrow::Cow;

    use super::substitute_attributes;
    use crate::{DocumentAttributeValue, Options};

    #[rstest::rstest]
    #[case(r"\{shell}", "{shell}")]
    #[case(r"\\{shell}", r"\{shell}")]
    #[case(r"\\\{missing}", r"\\{missing}")]
    fn escaped_references_do_not_call_lookup(#[case] input: &str, #[case] expected: &str) {
        let value = DocumentAttributeValue::from("unexpected");
        let mut names = Vec::new();
        let output = substitute_attributes(input, |name| {
            names.push(name.to_owned());
            Some(&value)
        });
        assert_eq!(output, expected);
        assert_eq!(names, [] as [String; 0]);
    }

    #[rstest::rstest]
    #[case("λ plain\r\ntext\n", &[])]
    #[case("{missing}", &["missing"])]
    #[case("{{missing}}", &["missing"])]
    #[case("{} {bad name} {name.part} {-x} {x²} {counter:n}", &[])]
    #[case("{café} {CAFÉ} {cafe\u{301}} {_x} {x-}", &["café", "CAFÉ", "cafe\u{301}", "_x", "x-"])]
    #[case("{a {b}", &["b"])]
    #[case(r"\{bad name} {shell\} ${shell:-fallback}", &[])]
    #[case("{unfinished", &[])]
    fn unchanged_text_stays_borrowed(#[case] input: &str, #[case] expected_names: &[&str]) {
        let mut names = Vec::new();
        let output = substitute_attributes(input, |name| {
            names.push(name.to_owned());
            None
        });
        assert!(matches!(output, Cow::Borrowed(value) if std::ptr::eq(value, input)));
        assert_eq!(names, expected_names);
    }

    #[test]
    fn adjacent_escaped_known_and_unknown_references_are_distinct() {
        let value = DocumentAttributeValue::from("zsh");
        let mut names = Vec::new();
        let output = substitute_attributes(r"{shell}\{shell}{missing}{shell}", |name| {
            names.push(name.to_owned());
            (name == "shell").then_some(&value)
        });
        assert_eq!(output, "zsh{shell}{missing}zsh");
        assert_eq!(names, ["shell", "missing", "shell"]);
    }

    #[rstest::rstest]
    #[case("{{shell}}", "{zsh}", 1)]
    #[case("{outer{shell}}", "{outerzsh}", 1)]
    #[case(r"\{{shell}}", r"\{zsh}", 1)]
    #[case(r"{\{shell}}", "{{shell}}", 0)]
    #[case(r"\{outer{shell}}", r"\{outerzsh}", 1)]
    #[case("{é{shell}}", "{ézsh}", 1)]
    fn valid_inner_references_expand_once(
        #[case] input: &str,
        #[case] expected: &str,
        #[case] calls: usize,
    ) {
        let value = DocumentAttributeValue::from("zsh");
        let mut names = Vec::new();
        let output = substitute_attributes(input, |name| {
            names.push(name.to_owned());
            Some(&value)
        });
        assert_eq!(output, expected);
        assert_eq!(names, vec!["shell"; calls]);
    }

    #[test]
    fn join_controls_are_word_characters() {
        let mut names = Vec::new();
        let _ = substitute_attributes("{a\u{200C}b}{\u{200D}}{ab}", |name| {
            names.push(name.to_owned());
            None
        });
        assert_eq!(names, ["a\u{200C}b", "\u{200D}", "ab"]);
    }

    #[test]
    fn names_follow_the_parser_reference_grammar() {
        let value = DocumentAttributeValue::from("x");
        let mut names = Vec::new();
        let output = substitute_attributes("{_}{-}{-a}{0}{A-b_2}{é-}", |name| {
            names.push(name.to_owned());
            Some(&value)
        });
        assert_eq!(output, "x{-}{-a}xxx");
        assert_eq!(names, ["_", "0", "A-b_2", "é-"]);
    }

    #[test]
    fn replacement_text_is_not_scanned_again() {
        let first = DocumentAttributeValue::from("{second}\\{third}\r\n");
        let second = DocumentAttributeValue::from("done");
        let mut names = Vec::new();
        let output = substitute_attributes("{first}/{second}", |name| {
            names.push(name.to_owned());
            match name {
                "first" => Some(&first),
                "second" => Some(&second),
                _ => None,
            }
        });
        assert_eq!(output, "{second}\\{third}\r\n/done");
        assert_eq!(names, ["first", "second"]);
    }

    #[test]
    fn values_keep_lexical_spelling_and_empty_values_are_present() -> Result<(), crate::Error> {
        let options = Options::builder()
            .with_attribute("max-include-depth", "003")
            .with_attribute("quoted", "\"word\"")
            .with_attribute("empty", "")
            .with_attribute("present", true)
            .build()?;
        let attributes = options.document_attributes();
        let output = substitute_attributes(
            "\r\n{max-include-depth}/{quoted}/{empty}/{present}\n",
            |name| attributes.get(name),
        );
        assert_eq!(output, "\r\n003/\"word\"//\n");
        Ok(())
    }
}
