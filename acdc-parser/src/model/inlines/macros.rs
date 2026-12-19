use std::{borrow::Cow, fmt, num::NonZeroUsize, sync::Arc};

use serde::Serialize;

use crate::{
    Content, ElementAttributes, InlineMetadata, InlineNode, Location, Source, StemNotation,
    Substitution,
    model::metadata::{InlineMetadataView, MacroAttributes},
};

/// An inline passthrough with its own substitution settings.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub(crate) struct InlinePassthrough<'a> {
    pub(crate) attribute_fragments: Box<[crate::model::AttributeInlineFragment]>,
    pub(crate) text: Option<Cow<'a, str>>,
    pub(crate) substitutions: Vec<Substitution>,
    pub(crate) location: Location,
    pub(crate) kind: PassthroughKind,
}

#[cfg(test)]
impl<'a> InlinePassthrough<'a> {
    /// Construct a passthrough without text or substitutions. Add them with
    /// [`Self::with_text`] and [`Self::with_substitutions`]; neither is processed.
    #[must_use]
    pub(crate) fn new(kind: PassthroughKind, location: Location) -> Self {
        Self {
            attribute_fragments: Box::default(),
            text: None,
            substitutions: Vec::new(),
            location,
            kind,
        }
    }

    /// Set the text without processing it. Empty text stays present.
    #[must_use]
    pub(crate) fn with_text(mut self, text: impl Into<Cow<'a, str>>) -> Self {
        self.text = Some(text.into());
        self
    }

    /// Set the ordered substitutions without processing the text.
    #[must_use]
    pub(crate) fn with_substitutions(mut self, substitutions: Vec<Substitution>) -> Self {
        self.substitutions = substitutions;
        self
    }

    /// Set the text without processing it or replaying earlier attribute values,
    /// returning the previous text like [`Option::replace`]. Empty text stays present.
    pub(crate) fn replace_text(&mut self, text: impl Into<Cow<'a, str>>) -> Option<Cow<'a, str>> {
        self.attribute_fragments = Box::default();
        self.text.replace(text.into())
    }

    /// The requested substitutions, in order. Repeated entries are significant.
    #[must_use]
    pub(crate) fn substitutions(&self) -> &[Substitution] {
        &self.substitutions
    }

    /// Edit the ordered substitutions in place without processing the text.
    /// Earlier attribute values are not reapplied.
    pub(crate) fn substitutions_mut(&mut self) -> &mut Vec<Substitution> {
        self.attribute_fragments = Box::default();
        &mut self.substitutions
    }

    /// Replace the passthrough form without interpreting text or reconstructing delimiters.
    pub(crate) fn set_kind(&mut self, kind: PassthroughKind) {
        self.attribute_fragments = Box::default();
        self.kind = kind;
    }

    /// Replace this node's recorded source span.
    pub(crate) fn set_location(&mut self, location: Location) {
        self.location = location;
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Default)]
pub enum PassthroughKind {
    #[default]
    Single,
    Double,
    Triple,
    Macro,
    /// Character replacement attribute expanded as passthrough (e.g., `{plus}` → `+`).
    /// The location spans the `{attr}` reference, not delimiters.
    AttributeRef,
}

/// A `Footnote` represents an inline footnote in a document.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub(crate) struct Footnote<'a> {
    /// Keep discarded named bodies available for conflict diagnostics.
    pub(crate) definition_source: Option<&'a str>,
    /// Capture the body before later substitutions; consumed after source mapping.
    pub(crate) registration_substitutions: Option<crate::model::substitution::SubstitutionPlan>,
    pub(crate) id: Option<Cow<'a, str>>,
    pub(crate) content: Option<Arc<Content<'a>>>,
    pub(crate) number: u32,
    pub(crate) location: Location,
}

#[cfg(test)]
impl<'a> Footnote<'a> {
    /// Construct an anonymous note with prepared content and an assigned number.
    /// This does not register or renumber notes in a document.
    #[must_use]
    pub(crate) fn new(content: impl Into<Content<'a>>, number: u32, location: Location) -> Self {
        let content = content.into();
        Self {
            definition_source: None,
            registration_substitutions: None,
            id: None,
            content: Some(Arc::new(content)),
            number,
            location,
        }
    }

    /// Construct an anonymous reference without a definition body. Name it with
    /// [`Self::with_id`]. The number and location are kept as given.
    #[must_use]
    pub(crate) fn reference(number: u32, location: Location) -> Self {
        Self {
            definition_source: None,
            registration_substitutions: None,
            id: None,
            content: None,
            number,
            location,
        }
    }

    /// Set the named key without registering a definition or resolving references.
    #[must_use]
    pub(crate) fn with_id(mut self, id: impl Into<Cow<'a, str>>) -> Self {
        self.id = Some(id.into());
        self
    }

    /// Set the named key without registering a definition or resolving references,
    /// returning the previous key like [`Option::replace`].
    pub(crate) fn replace_id(&mut self, id: impl Into<Cow<'a, str>>) -> Option<Cow<'a, str>> {
        self.clear_registration_source();
        self.id.replace(id.into())
    }

    /// Edit the retained body in place without parsing it or updating registered
    /// definitions. A reference without a definition returns `None`.
    pub(crate) fn content_mut(&mut self) -> Option<&mut Content<'a>> {
        self.clear_registration_source();
        self.content.as_mut().map(Arc::make_mut)
    }

    /// Set the body, returning the previous one like [`Option::replace`]. A
    /// reference becomes a definition. Registered definitions are not updated.
    pub(crate) fn replace_content(
        &mut self,
        content: impl Into<Content<'a>>,
    ) -> Option<Content<'a>> {
        self.clear_registration_source();
        self.content
            .replace(Arc::new(content.into()))
            .map(Arc::unwrap_or_clone)
    }

    /// Transfer the retained body, leaving a reference without a definition.
    pub(crate) fn take_content(&mut self) -> Option<Content<'a>> {
        self.clear_registration_source();
        self.content.take().map(Arc::unwrap_or_clone)
    }

    fn clear_registration_source(&mut self) {
        self.definition_source = None;
        self.registration_substitutions = None;
    }
}

/// A registered footnote body, separate from its inline occurrences.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub(crate) struct FootnoteDefinition<'a> {
    pub(crate) registration_substitutions: Option<crate::model::substitution::SubstitutionPlan>,
    pub(crate) id: Option<Cow<'a, str>>,
    pub(crate) content: Arc<Content<'a>>,
    pub(crate) number: u32,
    pub(crate) location: Location,
}

#[cfg(all(test, feature = "asg"))]
impl<'a> FootnoteDefinition<'a> {
    /// Construct an anonymous registered body without adding any tree occurrences.
    #[must_use]
    pub(crate) fn new(content: impl Into<Content<'a>>, number: u32, location: Location) -> Self {
        let content = content.into();
        Self {
            registration_substitutions: None,
            id: None,
            content: Arc::new(content),
            number,
            location,
        }
    }

    /// Set the named key without changing tree occurrences, returning the previous
    /// key like [`Option::replace`].
    pub(crate) fn replace_id(&mut self, id: impl Into<Cow<'a, str>>) -> Option<Cow<'a, str>> {
        self.id.replace(id.into())
    }
}

/// A `Button` represents an inline button in a document.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub(crate) struct Button<'a> {
    pub(crate) label: Content<'a>,
    pub(crate) location: Location,
}

/// An inline menu navigation path.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub(crate) struct MenuPath<'a> {
    pub(crate) target: Content<'a>,
    pub(crate) items: Vec<Content<'a>>,
    pub(crate) location: Location,
}

/// An inline keyboard shortcut.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub(crate) struct KeyboardShortcut<'a> {
    pub(crate) keys: Vec<Key<'a>>,
    pub(crate) location: Location,
}

#[cfg(all(test, feature = "asg"))]
impl<'a> KeyboardShortcut<'a> {
    /// Creates a new `KeyboardShortcut` with the given keys.
    #[must_use]
    pub(crate) fn new(keys: Vec<Key<'a>>, location: Location) -> Self {
        Self { keys, location }
    }
}

#[cfg(all(test, feature = "asg"))]
impl<'a> Button<'a> {
    /// Construct a button from a prepared label, including an empty label.
    #[must_use]
    pub(crate) fn new(label: Content<'a>, location: Location) -> Self {
        Self { label, location }
    }
}

#[cfg(all(test, feature = "asg"))]
impl<'a> MenuPath<'a> {
    /// Construct a menu from a prepared target and ordered item labels.
    #[must_use]
    pub(crate) fn new(target: Content<'a>, items: Vec<Content<'a>>, location: Location) -> Self {
        Self {
            target,
            items,
            location,
        }
    }
}

/// One key label in a keyboard shortcut.
type Key<'a> = Content<'a>;

/// A `CrossReference` represents an inline cross-reference (xref) in a document.
///
/// Equality and debug output omit parser-only state.
#[derive(Clone)]
#[non_exhaustive]
pub(crate) struct CrossReference<'a> {
    pub(crate) generated_display: crate::extensions::XrefLabel<'a>,
    /// The effective link target. A resolved natural reference contains the
    /// matching ID; references to fully included sources contain the fragment ID.
    /// An empty local target addresses the document top. Unresolved references
    /// retain their reference text or fragment ID.
    pub(crate) target: Cow<'a, str>,
    /// Whether `target` addresses this document, even when its ID is missing.
    /// Set this together with `target` when changing a reference destination.
    pub(crate) target_is_local: bool,
    pub(crate) text: Content<'a>,
    pub(crate) location: Location,
    pub(crate) xrefstyle: XrefStyle,
    pub(crate) caption_label: XrefCaptionLabel<'a>,
    signifier: XrefSignifier<'a>,
    pub(crate) section_signifiers: Option<&'a [XrefSignifier<'a>; REFSIG_ATTRIBUTES.len()]>,
    pub(crate) metadata: InlineMetadata<'a>,
    pub(crate) macro_attributes: MacroAttributes<'a>,
    pub(crate) caption_label_snapshot_id: Option<NonZeroUsize>,
    pub(crate) document_reftext: Option<Arc<Content<'a>>>,
    pub(crate) resolve_natural_target: NaturalLookup,
    pub(crate) source_syntax: XrefSourceSyntax,
}

impl<'a> CrossReference<'a> {
    /// Creates a new `CrossReference` with the given target. Bare IDs default
    /// to local targets; paths with extensions or schemes default to external.
    /// Use `set_target_is_local` for an ID that resembles a filename.
    #[must_use]
    pub(crate) fn new(target: impl Into<Cow<'a, str>>, location: Location) -> Self {
        let target = target.into();
        let target_is_local = Self::is_local_target(&target);
        Self {
            target,
            target_is_local,
            text: Vec::new().into(),
            location,
            xrefstyle: XrefStyle::Default,
            caption_label: XrefCaptionLabel::AtTarget,
            signifier: XrefSignifier::Standard,
            section_signifiers: None,
            metadata: InlineMetadata::default(),
            macro_attributes: MacroAttributes::default(),
            caption_label_snapshot_id: None,
            document_reftext: None,
            resolve_natural_target: NaturalLookup::Disabled,
            source_syntax: XrefSourceSyntax::Literal,
            generated_display: crate::extensions::XrefLabel::Authored,
        }
    }

    /// Replace the document label captured at this reference's source position.
    /// `None` uses the target's header snapshot; empty content uses its title.
    /// This has no effect on explicit text or targets outside the document header.
    #[cfg(test)]
    pub(crate) fn set_document_reftext(&mut self, content: Option<Content<'a>>) {
        self.document_reftext = content.map(Arc::new);
    }

    /// Scalar controls and extensions, excluding identity, roles, options, and xref style.
    #[must_use]
    pub(crate) fn attributes(&self) -> &ElementAttributes<'a> {
        &self.macro_attributes.attributes
    }

    /// Option tokens in their retained order.
    #[must_use]
    pub(crate) fn options(&self) -> &crate::TokenAssignment<'a> {
        &self.macro_attributes.options
    }

    /// Replace the effective destination, keeping its local/external classification.
    /// Use `set_target_is_local` to change that classification explicitly.
    #[cfg(test)]
    pub(crate) fn replace_target(&mut self, target: impl Into<Cow<'a, str>>) -> Cow<'a, str> {
        let target = target.into();
        self.resolve_natural_target = NaturalLookup::Disabled;
        self.source_syntax = XrefSourceSyntax::Literal;
        std::mem::replace(&mut self.target, target)
    }

    /// Set destination classification without resolving or registering the target.
    #[cfg(test)]
    pub(crate) fn set_target_is_local(&mut self, local: bool) {
        self.target_is_local = local;
        self.resolve_natural_target = NaturalLookup::Disabled;
        self.source_syntax = XrefSourceSyntax::Literal;
    }

    /// Set the display style, keeping explicit text and declaration snapshots.
    #[cfg(all(test, feature = "asg"))]
    pub(crate) fn set_xrefstyle(&mut self, style: XrefStyle) {
        self.xrefstyle = style;
    }

    /// Set the caption label policy without replaying declaration attributes.
    #[cfg(test)]
    pub(crate) fn set_caption_label(&mut self, label: XrefCaptionLabel<'a>) {
        self.caption_label = label;
        self.caption_label_snapshot_id = None;
    }

    pub(in crate::model) fn metadata_view(&self) -> InlineMetadataView<'_, 'a> {
        InlineMetadataView {
            attributes: &self.macro_attributes.attributes,
            roles: &self.metadata.roles,
            options: &self.macro_attributes.options,
            id: self.metadata.id.as_deref(),
        }
    }

    pub(crate) fn external_source_stem(&self) -> Option<&str> {
        if self.target_is_local {
            return None;
        }
        self.source_syntax
            .source_target(&self.target)
            .map(|(stem, _)| stem)
    }

    pub(crate) fn is_local_target(target: &str) -> bool {
        match target.split_once('#') {
            Some((path, _)) => path.is_empty(),
            None => !target.contains(['.', ':']),
        }
    }

    /// Sets the cross-reference display text as inline nodes.
    #[must_use]
    pub(crate) fn with_text(mut self, text: impl Into<Content<'a>>) -> Self {
        self.text = text.into();
        self
    }

    /// The word before a section number, using the attributes at this reference's
    /// source position unless overridden by [`Self::set_signifier`].
    #[must_use]
    pub(crate) const fn signifier(&self) -> XrefSignifier<'a> {
        self.signifier
    }

    /// Override the section signifier.
    #[cfg(test)]
    pub(crate) fn set_signifier(&mut self, signifier: XrefSignifier<'a>) {
        self.signifier = signifier;
        self.section_signifiers = None;
    }

    pub(crate) fn refresh_signifier(&mut self, name: Option<&str>) {
        let Some(signifiers) = self.section_signifiers else {
            return;
        };
        self.signifier = name
            .and_then(|name| {
                REFSIG_ATTRIBUTES
                    .iter()
                    .position(|(candidate, _)| *candidate == name)
            })
            .and_then(|index| signifiers.get(index))
            .copied()
            .unwrap_or_default();
    }
}

impl fmt::Debug for CrossReference<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CrossReference")
            .field("target", &self.target)
            .field("target_is_local", &self.target_is_local)
            .field("text", &self.text)
            .field("location", &self.location)
            .field("xrefstyle", &self.xrefstyle)
            .field("caption_label", &self.caption_label)
            .field("document_reftext", &self.document_reftext)
            .field("signifier", &self.signifier)
            .field("metadata", &self.metadata)
            .field("macro_attributes", &self.macro_attributes)
            .finish()
    }
}

impl PartialEq for CrossReference<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.target == other.target
            && self.generated_display == other.generated_display
            && self.target_is_local == other.target_is_local
            && self.external_source_stem() == other.external_source_stem()
            && self.text == other.text
            && self.location == other.location
            && self.xrefstyle == other.xrefstyle
            && self.caption_label == other.caption_label
            && self.document_reftext == other.document_reftext
            && self.signifier == other.signifier
            && self.metadata == other.metadata
            && self.macro_attributes == other.macro_attributes
    }
}

/// Natural lookup follows the substitutions at the reference's source position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NaturalLookup {
    Disabled,
    Source,
    WithQuotes,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum XrefSourceSyntax {
    Literal,
    Shorthand,
    Macro,
    /// The forced local reference already contains an ID, including punctuation.
    LocalFragment,
}

impl XrefSourceSyntax {
    pub(crate) fn source_target(self, target: &str) -> Option<(&str, &str)> {
        let Some((path, fragment)) = target.split_once('#') else {
            return match self {
                Self::Macro | Self::Literal => target.strip_suffix(".adoc").map(|stem| (stem, "")),
                Self::Shorthand | Self::LocalFragment => None,
            };
        };
        let stem = match self {
            Self::Macro => path.strip_suffix(".adoc"),
            Self::Shorthand | Self::Literal => [".adoc", ".asciidoc", ".asc", ".ad", ".txt"]
                .iter()
                .find_map(|suffix| path.strip_suffix(suffix)),
            Self::LocalFragment => return None,
        };
        let stem = stem.or_else(|| {
            let filename = path.rsplit('/').next().unwrap_or(path);
            (matches!(self, Self::Shorthand) || !filename.contains('.')).then_some(path)
        })?;
        Some((stem, fragment))
    }

    pub(crate) fn target_is_local(self, target: &str) -> bool {
        // Compatibility mode and forced fragments treat the entire target as an ID.
        // Otherwise a colon is ID punctuation; only a path before # or a macro
        // filename selects another document. Shorthand permits dots in local IDs.
        if matches!(self, Self::Literal | Self::LocalFragment) {
            return true;
        }
        match target.split_once('#') {
            Some((path, _)) => path.is_empty(),
            None => {
                matches!(self, Self::Shorthand)
                    || !target.rsplit('/').next().unwrap_or(target).contains('.')
            }
        }
    }
}

/// The word that introduces a section number in an automatic cross-reference.
///
/// Asciidoctor reads it from `<name>-refsig` where the reference is written,
/// so a change part-way through a document applies to the references after it.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum XrefSignifier<'a> {
    /// Use the standard word for the section's category. This is the default
    /// for references built outside the parser.
    #[default]
    Standard,
    /// Use this word before the number. Parsed references record `<name>-refsig`
    /// at their source position. An empty value still leaves a space before
    /// the number, as Asciidoctor does.
    AtReference(&'a str),
    /// Show the number alone. Parsed references select this when `<name>-refsig`
    /// was unset at their source position.
    Omitted,
}

// Capture every category before the target is known, and retain them so that
// renumbering can select a different category without losing source-position values.
pub(crate) const REFSIG_ATTRIBUTES: [(&str, &str); 11] = [
    ("part", "part-refsig"),
    ("chapter", "chapter-refsig"),
    ("section", "section-refsig"),
    ("appendix", "appendix-refsig"),
    ("preface", "preface-refsig"),
    ("abstract", "abstract-refsig"),
    ("dedication", "dedication-refsig"),
    ("colophon", "colophon-refsig"),
    ("glossary", "glossary-refsig"),
    ("bibliography", "bibliography-refsig"),
    ("index", "index-refsig"),
];

/// Selects the label used by an automatic cross-reference to a numbered caption.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum XrefCaptionLabel<'a> {
    /// Use the caption label recorded on the target.
    #[default]
    AtTarget,
    /// Use the caption label active at the reference position.
    AtReference(&'a str),
    /// Omit the label and show only the caption number.
    NumberOnly,
}

/// The display style for an automatic cross-reference.
///
/// Selected styles fall back to [`Self::Basic`] when the target has no number
/// or custom caption prefix. Explicit reference text takes precedence.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum XrefStyle {
    /// Use the target title as written, without automatic emphasis.
    #[default]
    Default,
    /// Use the target title, emphasizing chapter and appendix titles.
    Basic,
    /// Use only the target's caption label and number or custom prefix.
    Short,
    /// Use the caption prefix followed by the target title.
    Full,
}

impl XrefStyle {
    pub(crate) fn attribute_value(self) -> Option<&'static str> {
        match self {
            Self::Default => None,
            Self::Basic => Some("basic"),
            Self::Short => Some("short"),
            Self::Full => Some("full"),
        }
    }

    pub(crate) fn from_attribute(value: Option<&str>) -> Self {
        match value {
            None => Self::Default,
            Some("short") => Self::Short,
            Some("full") => Self::Full,
            _ => Self::Basic,
        }
    }
}

/// An `Autolink` represents an inline autolink in a document.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub(crate) struct Autolink<'a> {
    pub(crate) url: Source<'a>,
    /// Whether the autolink was written with angle brackets (e.g., `<user@example.com>`).
    /// Email autolinks retain these brackets in their visible text.
    pub(crate) bracketed: bool,
    pub(crate) location: Location,
    pub(crate) hide_uri_scheme: bool,
}

impl Autolink<'_> {
    /// Whether fallback display text omits the target's URI scheme.
    #[must_use]
    pub(crate) fn hides_uri_scheme(&self) -> bool {
        self.hide_uri_scheme
    }
}

/// A `Stem` represents an inline mathematical expression.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub(crate) struct Stem<'a> {
    pub(crate) content: Cow<'a, str>,
    pub(crate) notation: StemNotation,
    pub(crate) location: Location,
}

#[cfg(all(test, feature = "asg"))]
impl<'a> Stem<'a> {
    /// Construct a protected formula without interpreting its text.
    #[must_use]
    pub(crate) fn new(
        content: impl Into<Cow<'a, str>>,
        notation: StemNotation,
        location: Location,
    ) -> Self {
        let content = content.into();
        Self {
            content,
            notation,
            location,
        }
    }
}

/// The kind of index term, encoding both visibility and structure.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[non_exhaustive]
pub(crate) enum IndexTermKind<'a> {
    /// A single term that is visible in the document and included in the index.
    Flow(Content<'a>),
    /// Hidden from output, supports hierarchical entries.
    Concealed {
        /// The primary inline label.
        term: Content<'a>,
        /// The secondary inline label, if present.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        secondary: Option<Content<'a>>,
        /// The tertiary inline label, if present.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tertiary: Option<Content<'a>>,
    },
}

/// A relationship from an index entry to another index term.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
#[non_exhaustive]
pub(crate) enum IndexTermRelationship<'a> {
    /// Readers should use the target term instead of this entry.
    See {
        /// The replacement index term.
        target: Content<'a>,
    },
    /// Readers can also consult the related terms.
    SeeAlso {
        /// The related index terms.
        targets: Vec<Content<'a>>,
    },
}

/// An `IndexTerm` represents an index term in a document.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub(crate) struct IndexTerm<'a> {
    /// The kind and content of this index term.
    pub(crate) kind: IndexTermKind<'a>,
    /// The relationship from this entry to other index terms.
    pub(crate) relationship: Option<IndexTermRelationship<'a>>,
    /// Resolved catalog labels at registration, before later substitutions.
    pub(crate) catalog: Option<Box<IndexTerm<'a>>>,
    /// Substitutions selected when the term is registered.
    pub(crate) catalog_substitutions: Option<crate::model::substitution::SubstitutionPlan>,
    pub(crate) metadata: InlineMetadata<'a>,
    pub(crate) macro_attributes: MacroAttributes<'a>,
    pub(crate) location: Location,
}

impl<'a> IndexTerm<'a> {
    /// Construct an occurrence from prepared labels, which also supply its initial
    /// catalog entry. No parsing or substitutions are applied.
    #[must_use]
    pub(crate) fn new(kind: IndexTermKind<'a>, location: Location) -> Self {
        Self {
            kind,
            relationship: None,
            catalog: None,
            catalog_substitutions: None,
            metadata: InlineMetadata::default(),
            macro_attributes: MacroAttributes::default(),
            location,
        }
    }

    /// Scalar controls and extensions, excluding identity, roles, options, and labels.
    #[must_use]
    pub(crate) fn attributes(&self) -> &ElementAttributes<'a> {
        &self.macro_attributes.attributes
    }

    /// Option tokens in their retained order.
    #[must_use]
    pub(crate) fn options(&self) -> &crate::TokenAssignment<'a> {
        &self.macro_attributes.options
    }

    /// Replace prepared visible or hierarchical content, retaining registered labels.
    #[cfg(test)]
    pub(crate) fn replace_kind(&mut self, kind: IndexTermKind<'a>) -> IndexTermKind<'a> {
        if self.kind != kind {
            self.preserve_catalog();
        }
        let previous = std::mem::replace(&mut self.kind, kind);
        self.discard_redundant_catalog();
        previous
    }

    /// Replace the occurrence relationship, keeping its registration snapshot.
    #[cfg(test)]
    pub(crate) fn replace_relationship(
        &mut self,
        relationship: Option<IndexTermRelationship<'a>>,
    ) -> Option<IndexTermRelationship<'a>> {
        if self.relationship != relationship {
            self.preserve_catalog();
        }
        let previous = std::mem::replace(&mut self.relationship, relationship);
        self.discard_redundant_catalog();
        previous
    }

    #[cfg(test)]
    fn preserve_catalog(&mut self) {
        if self.catalog.is_none() {
            self.catalog = Some(Box::new(self.clone()));
        }
    }

    #[cfg(test)]
    fn discard_redundant_catalog(&mut self) {
        // Pending source substitutions can still make equal labels diverge.
        if self.catalog_substitutions.is_none()
            && self.catalog.as_ref().is_some_and(|catalog| {
                catalog.kind == self.kind
                    && catalog.relationship == self.relationship
                    && catalog.location == self.location
            })
        {
            self.catalog = None;
        }
    }

    pub(in crate::model) fn metadata_view(&self) -> InlineMetadataView<'_, 'a> {
        InlineMetadataView {
            attributes: &self.macro_attributes.attributes,
            roles: &self.metadata.roles,
            options: &self.macro_attributes.options,
            id: self.metadata.id.as_deref(),
        }
    }

    pub(crate) fn for_each_label_mut(&mut self, mut visit: impl FnMut(&mut Vec<InlineNode<'a>>)) {
        self.try_for_each_label_mut(|nodes| {
            visit(nodes);
            Ok(())
        })
        .unwrap_or_else(|never: std::convert::Infallible| match never {});
    }

    pub(crate) fn try_for_each_label_mut<E>(
        &mut self,
        mut visit: impl FnMut(&mut Vec<InlineNode<'a>>) -> Result<(), E>,
    ) -> Result<(), E> {
        match &mut self.kind {
            IndexTermKind::Flow(term) => visit(term.inlines_mut())?,
            IndexTermKind::Concealed {
                term,
                secondary,
                tertiary,
            } => {
                visit(term.inlines_mut())?;
                if let Some(secondary) = secondary {
                    visit(secondary.inlines_mut())?;
                }
                if let Some(tertiary) = tertiary {
                    visit(tertiary.inlines_mut())?;
                }
            }
        }
        match &mut self.relationship {
            Some(IndexTermRelationship::See { target }) => visit(target.inlines_mut())?,
            Some(IndexTermRelationship::SeeAlso { targets }) => {
                for target in targets {
                    visit(target.inlines_mut())?;
                }
            }
            None => {}
        }
        Ok(())
    }

    /// Returns the labels registered in the index catalog.
    ///
    /// These can differ from the displayed term when substitutions run after
    /// index registration. The returned entry is not another occurrence.
    #[must_use]
    pub(crate) fn catalog_entry(&self) -> &Self {
        self.catalog.as_deref().unwrap_or(self)
    }

    /// Returns the primary term.
    #[must_use]
    pub(crate) fn term(&self) -> &[InlineNode<'a>] {
        match &self.kind {
            IndexTermKind::Flow(term) | IndexTermKind::Concealed { term, .. } => term.inlines(),
        }
    }

    /// Returns the secondary term, if any.
    #[must_use]
    pub(crate) fn secondary(&self) -> Option<&[InlineNode<'a>]> {
        match &self.kind {
            IndexTermKind::Flow(_) => None,
            IndexTermKind::Concealed { secondary, .. } => secondary.as_ref().map(Content::inlines),
        }
    }

    /// Returns the tertiary term, if any.
    #[must_use]
    pub(crate) fn tertiary(&self) -> Option<&[InlineNode<'a>]> {
        match &self.kind {
            IndexTermKind::Flow(_) => None,
            IndexTermKind::Concealed { tertiary, .. } => tertiary.as_ref().map(Content::inlines),
        }
    }

    /// Returns whether this term is visible in the output.
    #[must_use]
    pub(crate) fn is_visible(&self) -> bool {
        matches!(self.kind, IndexTermKind::Flow(_))
    }
}

#[cfg(test)]
mod tests {
    use crate::{Document, Options, editable::parse, grammar::walk_document_inline_nodes_mut};

    use super::*;

    #[test]
    fn signifier_snapshots_are_not_part_of_the_value_contract()
    -> Result<(), Box<dyn std::error::Error>> {
        let parsed = parse(
            include_str!("../../../fixtures/tests/xref_signifier_renumber.adoc"),
            &Options::default(),
        )?;
        let mut document = Document {
            blocks: crate::storage::Body::Nodes(
                parsed.document_storage().blocks.editable_nodes().to_vec(),
            ),
            ..Document::default()
        };
        let mut xrefs = Vec::new();
        walk_document_inline_nodes_mut(&mut document, &mut |inline| {
            if let InlineNode::CrossReference(xref) = inline {
                xrefs.push(xref.clone());
            }
        });
        assert_ne!(xrefs, []);
        for original in xrefs {
            assert!(original.section_signifiers.is_some());
            let mut explicit = original.clone();
            explicit.set_signifier(original.signifier());
            assert!(explicit.section_signifiers.is_none());
            assert_eq!(original, explicit);
            assert_eq!(format!("{original:?}"), format!("{explicit:?}"));
            assert_eq!(
                serde_json::to_value(&original)?,
                serde_json::to_value(&explicit)?
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod passthrough_edit_tests {
    use super::*;
    use crate::model::AttributeInlineFragment;

    fn expanded() -> InlinePassthrough<'static> {
        InlinePassthrough {
            attribute_fragments: vec![AttributeInlineFragment {
                range: 0..4,
                substitutions: vec![Substitution::Quotes].into(),
                source: None,
            }]
            .into(),
            text: Some("text".into()),
            substitutions: vec![Substitution::Attributes],
            location: Location::default(),
            kind: PassthroughKind::AttributeRef,
        }
    }

    #[test]
    fn selected_copy_and_span_edits_keep_declaration_fragments() {
        let original = expanded();
        let mut copy = original.clone();
        assert_eq!(copy.attribute_fragments, original.attribute_fragments);
        copy.set_location(Location::point(crate::Position::new(3, 4)));
        assert_eq!(copy.attribute_fragments, original.attribute_fragments);
        assert_eq!(copy.text, original.text);
        assert_eq!(copy.substitutions, original.substitutions);
        assert_eq!(copy.kind, original.kind);
    }

    #[test]
    fn replacing_text_does_not_reuse_ranges_into_the_old_text() {
        let mut pass = expanded();
        assert_eq!(pass.replace_text("λ"), Some("text".into()));
        assert!(pass.attribute_fragments.is_empty());
        assert_eq!(pass.text, Some("λ".into()));
        assert_eq!(pass.substitutions, [Substitution::Attributes]);
    }

    #[test]
    fn explicit_interpretation_edits_do_not_replay_declaration_profiles() {
        let mut pass = expanded();
        pass.substitutions_mut().push(Substitution::SpecialChars);
        assert!(pass.attribute_fragments.is_empty());
        assert_eq!(pass.text, Some("text".into()));
        assert_eq!(
            pass.substitutions(),
            [Substitution::Attributes, Substitution::SpecialChars]
        );
        let mut pass = expanded();
        pass.set_kind(PassthroughKind::Macro);
        assert!(pass.attribute_fragments.is_empty());
        assert_eq!(pass.text, Some("text".into()));
    }
}

#[cfg(test)]
mod prepared_note_tests {
    use super::Footnote;
    use crate::{InlineNode, Location, Plain, model::substitution::SubstitutionPlan};

    fn pending() -> Footnote<'static> {
        let mut note = Footnote::new(Vec::new(), 1, Location::default());
        note.definition_source = Some("old body");
        note.registration_substitutions = Some(SubstitutionPlan::default());
        note
    }

    #[test]
    fn selected_note_copies_retain_pending_registration_snapshots() {
        let note = pending();
        let copied = note.clone();
        assert_eq!(copied, note);
        assert_eq!(copied.definition_source, Some("old body"));
        assert!(copied.registration_substitutions.is_some());
    }

    #[test]
    fn prepared_note_edits_discard_old_registration_sources() {
        let mut note = pending();
        note.replace_content(Vec::<InlineNode<'_>>::new());
        assert!(note.definition_source.is_none());
        assert!(note.registration_substitutions.is_none());
        let mut note = pending();
        note.take_content();
        assert!(note.definition_source.is_none());
        assert!(note.registration_substitutions.is_none());
        let mut note = pending();
        if let Some(content) = note.content_mut() {
            content
                .inlines_mut()
                .push(InlineNode::Plain(Plain::new("new", Location::default())));
        }
        assert!(note.definition_source.is_none());
        assert!(note.registration_substitutions.is_none());
        let mut note = pending();
        note.replace_id("new");
        assert!(note.definition_source.is_none());
        assert!(note.registration_substitutions.is_none());
    }
}

#[cfg(test)]
mod ownership_tests {
    use super::*;
    use crate::{Plain, Substitution, model::substitution::SubstitutionPlan};

    #[test]
    fn explicit_xref_edits_discard_pending_parser_hints() {
        let mut node = CrossReference::new("target", Location::default());
        node.resolve_natural_target = NaturalLookup::WithQuotes;
        node.source_syntax = XrefSourceSyntax::Macro;
        node.caption_label_snapshot_id = NonZeroUsize::new(1);
        let mut copied = node.clone();
        assert_eq!(copied.resolve_natural_target, NaturalLookup::WithQuotes);
        assert!(matches!(copied.source_syntax, XrefSourceSyntax::Macro));
        assert_eq!(copied.caption_label_snapshot_id, NonZeroUsize::new(1));
        copied.replace_target("new");
        assert_eq!(copied.resolve_natural_target, NaturalLookup::Disabled);
        assert!(matches!(copied.source_syntax, XrefSourceSyntax::Literal));
        copied.set_caption_label(XrefCaptionLabel::NumberOnly);
        assert!(copied.caption_label_snapshot_id.is_none());
        assert_eq!(node.resolve_natural_target, NaturalLookup::WithQuotes);
        assert_eq!(node.caption_label_snapshot_id, NonZeroUsize::new(1));
        node.set_target_is_local(false);
        assert_eq!(node.resolve_natural_target, NaturalLookup::Disabled);
        assert!(matches!(node.source_syntax, XrefSourceSyntax::Literal));
    }

    #[test]
    fn prepared_index_edits_keep_registration_plan_and_labels() {
        let kind = |text| {
            IndexTermKind::Flow(
                vec![InlineNode::Plain(Plain::new(text, Location::default()))].into(),
            )
        };
        let mut node = IndexTerm::new(kind("Displayed"), Location::default());
        node.catalog = Some(Box::new(IndexTerm::new(
            kind("Registered"),
            Location::default(),
        )));
        let plan =
            SubstitutionPlan::from_substitutions(&[Substitution::Macros, Substitution::Attributes]);
        node.catalog_substitutions = Some(plan);
        let mut copied = node.clone();
        assert_eq!(copied.catalog, node.catalog);
        assert_eq!(copied.catalog_substitutions, Some(plan));
        copied.replace_kind(kind("Edited"));
        copied.replace_relationship(Some(IndexTermRelationship::See {
            target: Vec::new().into(),
        }));
        assert_eq!(copied.catalog, node.catalog);
        assert_eq!(copied.catalog_substitutions, Some(plan));
        copied.replace_relationship(None);
        copied.replace_kind(kind("Registered"));
        assert_eq!(copied.catalog, node.catalog);
        assert_eq!(copied.catalog_substitutions, Some(plan));
    }
}
