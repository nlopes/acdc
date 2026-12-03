use std::borrow::Cow;

use serde::{
    Serialize,
    ser::{SerializeMap, Serializer},
};

use crate::{ElementId, Location, Substitution};

use crate::model::Content;

/// The form of an inline formatting element (how it was expressed in the source)
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum FormattingForm {
    Constrained,
    Unconstrained,
}

/// The semantic kind of an inline formatting span.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FormatKind {
    /// Strong text: `*text*` or `**text**`.
    Bold,
    /// Emphasized text: `_text_` or `__text__`.
    Italic,
    /// Code text: `` `text` `` or ``` ``text`` ```.
    Monospace,
    /// Marked text, or a generic span when it has an ID or role: `#text#` or `##text##`.
    Highlight,
    /// Subscript text: `~text~`.
    Subscript,
    /// Superscript text: `^text^`.
    Superscript,
    /// Text in typographic single quotation marks: `` '`text`' ``.
    SingleQuoted,
    /// Text in typographic double quotation marks: `` "`text`" ``.
    DoubleQuoted,
}

impl FormatKind {
    /// The `variant` value that native JSON uses for this kind.
    pub(crate) const fn json_variant(self) -> &'static str {
        match self {
            Self::Bold => "strong",
            Self::Italic => "emphasis",
            Self::Monospace => "code",
            Self::Highlight => "mark",
            Self::Subscript => "subscript",
            Self::Superscript => "superscript",
            Self::SingleQuoted => "curved_apostrophe",
            Self::DoubleQuoted => "curved_quotation",
        }
    }
}

/// An inline formatting span: bold, italic, monospace, highlight, subscript,
/// superscript, or typographic quotes. [`FormatKind`] says which.
///
/// ```compile_fail,E0616
/// use acdc_parser::{FormatKind, FormattingForm, Location, edit::Formatted};
/// let mut value = Formatted::new(
///     FormatKind::Bold,
///     FormattingForm::Constrained,
///     Vec::new(),
///     Location::default(),
/// );
/// value.content.clear();
/// ```
///
/// ```compile_fail,E0616
/// use acdc_parser::{FormatKind, FormattingForm, Location, edit::Formatted};
/// let mut value = Formatted::new(
///     FormatKind::Highlight,
///     FormattingForm::Constrained,
///     Vec::new(),
///     Location::default(),
/// );
/// value.role = Some("");
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct Formatted<'a> {
    pub(crate) kind: FormatKind,
    pub(crate) role: Option<Cow<'a, str>>,
    // Span IDs are rare; boxing keeps every inline node smaller.
    pub(crate) id: Option<Box<ElementId<'a>>>,
    pub(crate) form: FormattingForm,
    pub(crate) content: Content<'a>,
    pub(crate) location: Location,
}

impl<'a> Formatted<'a> {
    /// Construct a span from prepared inlines without parsing them.
    #[must_use]
    pub fn new(
        kind: FormatKind,
        form: FormattingForm,
        content: impl Into<Content<'a>>,
        location: Location,
    ) -> Self {
        let content = content.into();
        Self {
            kind,
            role: None,
            id: None,
            form,
            content,
            location,
        }
    }

    /// Which formatting this span applies.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn kind(&self) -> FormatKind {
        self.kind
    }

    /// Edit the content in place. Document registrations are not updated.
    pub fn content_mut(&mut self) -> &mut Content<'a> {
        &mut self.content
    }

    /// Set the retained role text, returning the previous value like
    /// [`Option::replace`]. An empty role stays present.
    pub fn replace_role(&mut self, role: impl Into<Cow<'a, str>>) -> Option<Cow<'a, str>> {
        self.role.replace(role.into())
    }

    /// Replace the span's ID without updating reference catalogs.
    #[cfg(all(test, feature = "asg"))]
    pub(crate) fn set_id(&mut self, id: Option<ElementId<'a>>) {
        self.id = id.map(Box::new);
    }

    /// Replace the span's source location, retaining separate child and ID locations.
    pub fn set_location(&mut self, location: Location) {
        self.location = location;
    }
}

/// A `StandaloneCurvedApostrophe` represents a standalone curved apostrophe character.
#[derive(Clone, Debug, PartialEq)]
pub struct StandaloneCurvedApostrophe {
    pub(crate) location: Location,
}

impl StandaloneCurvedApostrophe {
    /// Construct a standalone typographic apostrophe.
    #[must_use]
    pub fn new(location: Location) -> Self {
        Self { location }
    }
}

/// A `LineBreak` represents a line break (inline).
#[derive(Clone, Debug, PartialEq)]
pub struct LineBreak {
    pub(crate) location: Location,
}

impl LineBreak {
    /// Construct an explicit line break.
    #[must_use]
    pub fn new(location: Location) -> Self {
        Self { location }
    }
}

impl Serialize for LineBreak {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut state = serializer.serialize_map(Some(3))?;
        state.serialize_entry("name", "break")?;
        state.serialize_entry("type", "inline")?;
        state.serialize_entry("location", &self.location)?;
        state.end()
    }
}

/// Ordinary inline text that inherits processing from its enclosing block.
///
/// Converters apply the enclosing block's substitutions and normal prose
/// whitespace rules. Use [`Raw`] for text whose passthrough defines its own
/// substitutions, or [`Verbatim`] for literal and listing content.
///
/// ```compile_fail,E0616
/// use acdc_parser::{Location, edit::Plain};
/// let mut plain = Plain::new("text", Location::default());
/// plain.content = "changed";
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct Plain<'a> {
    pub(crate) content: Cow<'a, str>,
    pub(crate) location: Location,
    /// Whether an escape prevented this text from being parsed as inline formatting.
    ///
    /// When set, quote substitution must not reinterpret the content.
    pub(crate) escaped: bool,
}

impl<'a> Plain<'a> {
    /// Construct prepared ordinary text without parsing inline syntax.
    #[must_use]
    pub fn new(content: impl Into<Cow<'a, str>>, location: Location) -> Self {
        let content = content.into();
        Self {
            content,
            location,
            escaped: false,
        }
    }

    /// Set whether quote substitution must keep this text literal.
    #[must_use]
    pub fn with_escaped(mut self, escaped: bool) -> Self {
        self.set_escaped(escaped);
        self
    }

    /// Set whether quote substitution must keep this text literal.
    pub(crate) fn set_escaped(&mut self, escaped: bool) {
        self.escaped = escaped;
    }

    /// Replace prepared text, retaining its escape decision and source span.
    pub fn replace_text(&mut self, content: impl Into<Cow<'a, str>>) -> Cow<'a, str> {
        let content = content.into();
        std::mem::replace(&mut self.content, content)
    }
}

impl Serialize for Plain<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut state = serializer.serialize_map(Some(4))?;
        state.serialize_entry("name", "text")?;
        state.serialize_entry("type", "string")?;
        state.serialize_entry("value", &self.content)?;
        state.serialize_entry("location", &self.location)?;
        state.end()
    }
}

/// Inline passthrough text with its own substitution policy.
///
/// Unlike [`Plain`], this text does not inherit substitutions from its enclosing
/// block. Unlike [`Verbatim`], it is not implicitly literal or code content. An
/// empty substitution sequence preserves the passthrough content using the backend's raw
/// output behavior.
///
/// ```compile_fail,E0616
/// use acdc_parser::{Location, edit::Raw};
/// let mut value = Raw::new("text", Vec::new(), Location::default());
/// value.content = "changed";
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct Raw<'a> {
    /// Identity on an attributed passthrough; absent on ordinary raw text.
    pub(crate) metadata: Option<Box<crate::InlineMetadata<'a>>>,
    pub(crate) content: Cow<'a, str>,
    pub(crate) location: Location,
    /// The passthrough substitutions that the converter applies to this text, in order.
    ///
    /// These replace, rather than extend, the enclosing block's substitutions.
    /// The parser resolves substitutions that create inline structure before it
    /// returns the AST, so parsed nodes normally retain only substitutions that
    /// require converter-specific rendering. Repeated entries remain significant. An
    /// empty list means no further substitutions, as with `+++text+++` and `pass:[text]`.
    pub(crate) subs: Vec<Substitution>,
}

impl<'a> Raw<'a> {
    /// Construct prepared passthrough text with its remaining substitutions.
    #[must_use]
    pub fn new(
        content: impl Into<Cow<'a, str>>,
        substitutions: Vec<Substitution>,
        location: Location,
    ) -> Self {
        let content = content.into();
        Self {
            metadata: None,
            content,
            location,
            subs: substitutions,
        }
    }

    /// Replace prepared text, keeping its substitutions, identity and source span.
    pub fn replace_text(&mut self, content: impl Into<Cow<'a, str>>) -> Cow<'a, str> {
        let content = content.into();
        std::mem::replace(&mut self.content, content)
    }
}

/// Text from a literal, listing, or source context.
///
/// Verbatim text inherits substitutions from its enclosing block like [`Plain`],
/// but converters use literal or code presentation and preserve source whitespace
/// unless a requested substitution transforms it. Parsed callout markers are
/// represented by separate [`CalloutMarker`] nodes rather than remaining in this text.
#[derive(Clone, Debug, PartialEq)]
pub struct Verbatim<'a> {
    pub(crate) content: Cow<'a, str>,
    pub(crate) location: Location,
}

impl<'a> Verbatim<'a> {
    /// Construct prepared literal or code text without parsing inline syntax.
    #[must_use]
    pub fn new(content: impl Into<Cow<'a, str>>, location: Location) -> Self {
        let content = content.into();
        Self { content, location }
    }
}

impl Serialize for StandaloneCurvedApostrophe {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut state = serializer.serialize_map(Some(3))?;
        state.serialize_entry("name", "curved_apostrophe")?;
        state.serialize_entry("type", "string")?;
        state.serialize_entry("location", &self.location)?;
        state.end()
    }
}

/// The kind of callout reference marker (how it was expressed in the source).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CalloutMarkerKind {
    /// Explicit callout: `<1>`, `<2>`, etc. - the number was specified directly.
    Explicit,
    /// Auto-numbered callout: `<.>` - the number was resolved automatically.
    Auto,
}

/// A `CalloutMarker` represents a callout reference marker within verbatim content.
///
/// Callout references appear at the end of lines in source/listing blocks and
/// link to explanatory text in a subsequent callout list.
///
/// # Examples
///
/// ```asciidoc
/// [source,ruby]
/// ----
/// def main <1>
///   puts 'hello' <2>
/// end
/// ----
/// <1> Defines the main function
/// <2> Prints a greeting
/// ```
///
/// The `<1>` marker creates an explicit callout ref. Use `<.>` for automatic
/// numbering throughout a sequence.
///
/// ```compile_fail,E0616
/// use acdc_parser::{Location, edit::CalloutMarker};
/// let mut marker = CalloutMarker::explicit(1, Location::default());
/// marker.number = 2;
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalloutMarker {
    /// The kind of callout (explicit number vs auto-numbered).
    pub(crate) kind: CalloutMarkerKind,
    /// The assigned callout number.
    pub(crate) number: usize,
    /// Source location of this callout reference.
    pub(crate) location: Location,
}

impl CalloutMarker {
    /// Creates a new explicit callout reference with the given number.
    #[must_use]
    pub fn explicit(number: usize, location: Location) -> Self {
        Self {
            kind: CalloutMarkerKind::Explicit,
            number,
            location,
        }
    }

    /// Creates a new auto-numbered callout reference with the resolved number.
    #[must_use]
    pub(crate) fn auto(number: usize, location: Location) -> Self {
        Self {
            kind: CalloutMarkerKind::Auto,
            number,
            location,
        }
    }
}

impl Serialize for CalloutMarker {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut state = serializer.serialize_map(Some(5))?;
        state.serialize_entry("name", "callout_reference")?;
        state.serialize_entry("type", "inline")?;
        state.serialize_entry("variant", &self.kind)?;
        state.serialize_entry("number", &self.number)?;
        state.serialize_entry("location", &self.location)?;
        state.end()
    }
}
