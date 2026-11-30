use acdc_parser::{FormatKind, FormattingForm, Location, ast::FormattedRef, edit::Formatted};

const KINDS: [FormatKind; 8] = [
    FormatKind::Bold,
    FormatKind::Italic,
    FormatKind::Monospace,
    FormatKind::Highlight,
    FormatKind::Subscript,
    FormatKind::Superscript,
    FormatKind::DoubleQuoted,
    FormatKind::SingleQuoted,
];

#[test]
fn span_roles_read_as_tokens_with_optional_presence() {
    for (role, expected) in [
        (None, &[][..]),
        (Some(""), &[]),
        (Some(" \t\u{2003}"), &["\u{2003}"]),
        (Some("one\ttwo\u{2003}one"), &["one", "two\u{2003}one"]),
        (Some("\"one\" &amp; <two>"), &["\"one\"", "&amp;", "<two>"]),
    ] {
        for kind in KINDS {
            let mut owner = Formatted::new(
                kind,
                FormattingForm::Constrained,
                Vec::new(),
                Location::default(),
            );
            if let Some(role) = role {
                owner.replace_role(role);
            }
            let span = FormattedRef::from(&owner);
            assert_eq!(span.kind(), kind);
            assert_eq!(span.roles().iter().collect::<Vec<_>>(), expected);
            assert_eq!(span.roles().is_present(), role.is_some());
            assert_eq!(span.attributes().contains("role"), role.is_some());
            owner.replace_role("updated\trole");
            assert_eq!(
                FormattedRef::from(&owner)
                    .roles()
                    .iter()
                    .collect::<Vec<_>>(),
                ["updated", "role"]
            );
        }
    }
}

#[test]
fn role_tokens_borrow_the_owner_source_after_the_handle_is_dropped() {
    let text = String::from("one\ttwo\u{2003}one");
    let owner = {
        let mut span = Formatted::new(
            FormatKind::Bold,
            FormattingForm::Constrained,
            Vec::new(),
            Location::default(),
        );
        span.replace_role(text.as_str());
        span
    };
    let tokens = {
        let span = FormattedRef::from(&owner);
        span.roles().iter().collect::<Vec<_>>()
    };
    assert_eq!(tokens, ["one", "two\u{2003}one"]);
    assert_eq!(
        tokens.first().map(|token| token.as_ptr()),
        Some(text.as_ptr())
    );
}
