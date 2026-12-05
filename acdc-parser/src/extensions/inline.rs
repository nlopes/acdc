//! Owned specifications lowered through the host's checked construction path.

/// Declarative input for generated inline content.
///
/// Text is literal. Sequences preserve fragment order without adding spaces or
/// breaks. A sequence supplied as one list item remains one item, even when empty.
/// The document host allocates nodes and validates captured display requests
/// when applying an edit; creating a specification does not interpret markup.
///
/// ```
/// use acdc_parser::extensions::{BlockBuilder, InlineSpec};
///
/// let paragraph = BlockBuilder::paragraph_inlines([
///     InlineSpec::Text("Literal *markup*".into()),
///     InlineSpec::LineBreak,
///     InlineSpec::Sequence(vec!["Second ".into(), "line".into()]),
/// ]);
/// let text = BlockBuilder::paragraph_inlines(["Several ", "fragments"]);
/// let list = BlockBuilder::unordered_list([
///     InlineSpec::from(["One ".into(), "item".into()]),
///     InlineSpec::Sequence(Vec::new()),
/// ]);
/// ```
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum InlineSpec {
    /// Literal text, escaped by the ordinary converter pipeline.
    Text(String),
    /// An explicit hard break at the containing generated block's location.
    LineBreak,
    /// Transparent composition of zero or more inline specifications.
    Sequence(Vec<Self>),
}

impl From<String> for InlineSpec {
    fn from(text: String) -> Self {
        Self::Text(text)
    }
}

impl From<&str> for InlineSpec {
    fn from(text: &str) -> Self {
        Self::Text(text.to_owned())
    }
}

impl From<&String> for InlineSpec {
    fn from(text: &String) -> Self {
        Self::Text(text.clone())
    }
}

impl FromIterator<Self> for InlineSpec {
    fn from_iter<T: IntoIterator<Item = Self>>(content: T) -> Self {
        Self::Sequence(content.into_iter().collect())
    }
}

impl From<Vec<Self>> for InlineSpec {
    fn from(content: Vec<Self>) -> Self {
        Self::Sequence(content)
    }
}

impl<const N: usize> From<[Self; N]> for InlineSpec {
    fn from(content: [Self; N]) -> Self {
        content.into_iter().collect()
    }
}
