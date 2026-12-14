use std::borrow::Cow;

use serde::Serialize;

/// Whether `c` separates role or option tokens: a space, tab, or line break.
///
/// Other invisible characters, such as a no-break space, are ordinary text.
pub(crate) const fn is_token_separator(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r')
}

/// A substring of owned-tree text that keeps a borrowed value's source lifetime.
///
/// Parser passes split borrowed text without allocating; caller-supplied owned
/// text is copied.
pub(crate) fn sub_text<'a, R>(text: &Cow<'a, str>, range: R) -> Cow<'a, str>
where
    R: std::slice::SliceIndex<str, Output = str>,
{
    match text {
        Cow::Borrowed(text) => Cow::Borrowed(&text[range]),
        Cow::Owned(text) => Cow::Owned(text[range].to_owned()),
    }
}

/// Split role text into tokens. A run of separators counts as one.
pub(crate) fn split_tokens(text: &str) -> impl Iterator<Item = &str> {
    text.split(is_token_separator)
        .filter(|token| !token.is_empty())
}

/// An absent, explicitly empty, or populated role/option assignment.
///
/// Tokens retain their order, duplicates and spelling. Construction does not
/// split or interpret text. Read an owner's tokens through its typed AST view.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(transparent)]
#[expect(
    clippy::box_collection,
    reason = "Most nodes carry two absent assignments. Keep their combined cost to two pointers."
)]
pub(crate) struct TokenAssignment<'a>(Option<Box<Vec<Cow<'a, str>>>>);

impl<'a> TokenAssignment<'a> {
    /// Create a present assignment, including an explicitly empty one.
    #[must_use]
    pub(crate) fn new(tokens: Vec<Cow<'a, str>>) -> Self {
        Self(Some(Box::new(tokens)))
    }

    /// Whether no assignment is present.
    #[must_use]
    pub(crate) const fn is_absent(&self) -> bool {
        self.0.is_none()
    }

    /// Whether there are no tokens. Absence and explicit emptiness both qualify.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn is_empty(&self) -> bool {
        self.as_slice().is_empty()
    }

    /// Append one prepared token, making the assignment present.
    pub(crate) fn push(&mut self, token: impl Into<Cow<'a, str>>) {
        self.0
            .get_or_insert_with(Default::default)
            .push(token.into());
    }

    /// Clear the tokens while retaining an explicit empty assignment.
    pub(crate) fn clear(&mut self) {
        self.0.get_or_insert_with(Default::default).clear();
    }

    pub(crate) fn as_slice(&self) -> &[Cow<'a, str>] {
        self.0.as_deref().map_or(&[], Vec::as_slice)
    }

    pub(crate) fn iter(&self) -> std::slice::Iter<'_, Cow<'a, str>> {
        self.as_slice().iter()
    }

    pub(crate) fn contains(&self, token: &str) -> bool {
        self.as_slice().iter().any(|value| value == token)
    }

    pub(crate) fn retain(&mut self, keep: impl FnMut(&Cow<'a, str>) -> bool) {
        if let Some(tokens) = &mut self.0 {
            tokens.retain(keep);
        }
    }

    pub(crate) fn append(&mut self, other: Self) {
        if let Some(tokens) = other.0 {
            if let Some(current) = &mut self.0 {
                current.extend(*tokens);
            } else {
                self.0 = Some(tokens);
            }
        }
    }
}

impl<'a> From<Vec<&'a str>> for TokenAssignment<'a> {
    fn from(tokens: Vec<&'a str>) -> Self {
        Self::new(tokens.into_iter().map(Cow::Borrowed).collect())
    }
}

impl<'a, S: Into<Cow<'a, str>>> FromIterator<S> for TokenAssignment<'a> {
    fn from_iter<T: IntoIterator<Item = S>>(tokens: T) -> Self {
        Self::new(tokens.into_iter().map(Into::into).collect())
    }
}

impl<'a, S: Into<Cow<'a, str>>> Extend<S> for TokenAssignment<'a> {
    fn extend<T: IntoIterator<Item = S>>(&mut self, tokens: T) {
        self.0
            .get_or_insert_with(Default::default)
            .extend(tokens.into_iter().map(Into::into));
    }
}

impl<'a> IntoIterator for TokenAssignment<'a> {
    type Item = Cow<'a, str>;
    type IntoIter = std::vec::IntoIter<Self::Item>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.map(|tokens| *tokens).unwrap_or_default().into_iter()
    }
}

impl<'node, 'a> IntoIterator for &'node TokenAssignment<'a> {
    type Item = &'node Cow<'a, str>;
    type IntoIter = std::slice::Iter<'node, Cow<'a, str>>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::split_tokens;

    #[test]
    fn splits_on_spaces_tabs_and_line_breaks() {
        assert_eq!(
            split_tokens(" one  two\tthree\r\nfour\n").collect::<Vec<_>>(),
            ["one", "two", "three", "four"]
        );
    }

    #[test]
    fn keeps_other_invisible_characters_inside_tokens() {
        assert_eq!(
            split_tokens("one\u{a0}two \u{2003}\u{0b}\u{0c}").collect::<Vec<_>>(),
            ["one\u{a0}two", "\u{2003}\u{0b}\u{0c}"]
        );
    }

    #[test]
    fn separators_alone_have_no_tokens() {
        assert_eq!(split_tokens(" \t\r\n").next(), None);
        assert_eq!(split_tokens("").next(), None);
    }
}
