//! Owned specifications lowered through the host's checked construction path.

use bumpalo::Bump;

use crate::{FormatKind, Formatted, FormattingForm, InlineNode, LineBreak, Location, Plain};

use super::DisplayRequest;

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
    Strong(String),
    Emphasis(String),
    LineBreak,
    /// A [captured reference](super::CapturedTarget::display) for tree edits only.
    Display(DisplayRequest),
    /// Transparent composition of zero or more inline specifications.
    Sequence(Vec<Self>),
}

impl InlineSpec {
    pub(super) fn has_displays(&self) -> bool {
        match self {
            Self::Text(_) | Self::Strong(_) | Self::Emphasis(_) | Self::LineBreak => false,
            Self::Display(_) => true,
            Self::Sequence(content) => content.iter().any(Self::has_displays),
        }
    }

    pub(super) fn build<'a, E>(
        self,
        arena: &'a Bump,
        location: &Location,
        mut display: impl FnMut(DisplayRequest, &mut Vec<InlineNode<'a>>) -> Result<(), E>,
    ) -> Result<Vec<InlineNode<'a>>, E> {
        // The usual single-node result stays alive until conversion ends.
        let mut nodes = Vec::with_capacity(match &self {
            Self::Sequence(content) => content.len(),
            Self::Text(_)
            | Self::Strong(_)
            | Self::Emphasis(_)
            | Self::LineBreak
            | Self::Display(_) => 1,
        });
        self.build_into(arena, location, &mut display, &mut nodes)?;
        Ok(nodes)
    }

    fn build_into<'a, E>(
        self,
        arena: &'a Bump,
        location: &Location,
        display: &mut impl FnMut(DisplayRequest, &mut Vec<InlineNode<'a>>) -> Result<(), E>,
        nodes: &mut Vec<InlineNode<'a>>,
    ) -> Result<(), E> {
        match self {
            Self::Text(text) => nodes.push(plain(arena.alloc_str(&text), location)),
            Self::Strong(text) => nodes.push(formatted(arena, FormatKind::Bold, &text, location)),
            Self::Emphasis(text) => {
                nodes.push(formatted(arena, FormatKind::Italic, &text, location));
            }
            Self::LineBreak => {
                nodes.push(InlineNode::LineBreak(LineBreak::new(location.clone())));
            }
            Self::Display(request) => display(request, nodes)?,
            Self::Sequence(content) => {
                for inline in content {
                    inline.build_into(arena, location, display, nodes)?;
                }
            }
        }
        Ok(())
    }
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

pub(super) fn plain<'a>(text: &'a str, location: &Location) -> InlineNode<'a> {
    InlineNode::Plain(Plain {
        content: text.into(),
        location: location.clone(),
        escaped: true,
    })
}

fn formatted<'a>(
    arena: &'a Bump,
    kind: FormatKind,
    text: &str,
    location: &Location,
) -> InlineNode<'a> {
    InlineNode::Formatted(Formatted::new(
        kind,
        FormattingForm::Constrained,
        vec![plain(arena.alloc_str(text), location)],
        location.clone(),
    ))
}
