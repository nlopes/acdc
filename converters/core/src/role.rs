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
    use acdc_parser::{FormatKind, FormattingForm, Location, ast::FormattedRef, edit::Formatted};

    use super::*;

    fn role_of(role: Option<&str>) -> Option<String> {
        let mut span = Formatted::new(
            FormatKind::Bold,
            FormattingForm::Constrained,
            Vec::new(),
            Location::default(),
        );
        if let Some(role) = role {
            span.replace_role(role);
        }
        role_text(FormattedRef::from(&span).roles()).map(Cow::into_owned)
    }

    #[test]
    fn absent_and_empty_roles_stay_distinct() {
        assert_eq!(role_of(None), None);
        assert_eq!(role_of(Some("")), Some(String::new()));
        assert_eq!(role_of(Some(" \t")), Some(String::new()));
    }

    #[test]
    fn separator_runs_become_single_spaces() {
        assert_eq!(role_of(Some("one")).as_deref(), Some("one"));
        assert_eq!(
            role_of(Some(" one  two\tthree ")).as_deref(),
            Some("one two three")
        );
        assert_eq!(
            role_of(Some("one\u{a0}two three")).as_deref(),
            Some("one\u{a0}two three")
        );
    }
}
