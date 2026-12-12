//! Role text for output attributes.

use std::borrow::Cow;

use acdc_parser::ast::TokensRef;

/// Join role tokens with single spaces, as in an HTML `class` attribute.
///
/// Returns `None` when no role was assigned and an empty string when the
/// assignment has no tokens. A single token is borrowed from the document.
#[must_use]
pub fn role_text(roles: TokensRef<'_>) -> Option<Cow<'_, str>> {
    if !roles.is_present() {
        return None;
    }
    let mut tokens = roles.iter();
    let Some(first) = tokens.next() else {
        return Some(Cow::Borrowed(""));
    };
    let Some(second) = tokens.next() else {
        return Some(Cow::Borrowed(first));
    };
    let mut joined = String::from(first);
    for token in std::iter::once(second).chain(tokens) {
        joined.push(' ');
        joined.push_str(token);
    }
    Some(Cow::Owned(joined))
}

#[cfg(test)]
mod tests {
    use acdc_parser::{Options, ast::BlockKind, parse};

    use super::*;

    type Error = Box<dyn std::error::Error>;

    /// The role text of a paragraph with the given attribute list.
    fn role_of(attributes: &str) -> Result<Option<String>, Error> {
        let source = format!("{attributes}\nParagraph.\n");
        let parsed = parse(&source, &Options::default())?;
        let block = parsed
            .document()
            .blocks()
            .next()
            .ok_or("missing paragraph")?;
        let BlockKind::Paragraph(paragraph) = block.kind() else {
            return Err(format!("expected a paragraph: {source}").into());
        };
        Ok(role_text(paragraph.metadata().roles()).map(Cow::into_owned))
    }

    #[test]
    fn absent_and_empty_roles_stay_distinct() -> Result<(), Error> {
        assert_eq!(role_of("")?, None);
        assert_eq!(role_of("[role=\"\"]")?, Some(String::new()));
        assert_eq!(role_of("[role=\" \t\"]")?, Some(String::new()));
        Ok(())
    }

    #[test]
    fn separator_runs_become_single_spaces() -> Result<(), Error> {
        assert_eq!(role_of("[.one]")?.as_deref(), Some("one"));
        assert_eq!(
            role_of("[role=\" one  two\tthree \"]")?.as_deref(),
            Some("one two three")
        );
        assert_eq!(
            role_of("[role=\"one\u{a0}two three\"]")?.as_deref(),
            Some("one\u{a0}two three")
        );
        Ok(())
    }
}
