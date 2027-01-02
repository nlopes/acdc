//! Derived author attributes share the source parser's name projection.

use std::borrow::Cow;

use crate::{Author, DocumentAttributes};

pub(crate) fn set_author_attrs<'a>(
    authors: &[Author<'a>],
    attrs: &mut DocumentAttributes<'a>,
    refresh: bool,
) {
    if authors.is_empty() {
        return;
    }
    // Source parsing derives the actual count even when an input supplied one.
    attrs.set_text("authorcount".into(), authors.len().to_string().into());
    write_author_attrs(authors, attrs, refresh);
}

pub(crate) fn build_author_full_name(author: &Author) -> String {
    let mut name = String::with_capacity(
        author.first_name.len()
            + author
                .middle_name
                .as_deref()
                .map_or(0, |middle| middle.len() + 1)
            + author.last_name.len()
            + 1,
    );
    name.push_str(&author.first_name);
    if let Some(middle) = &author.middle_name {
        name.push(' ');
        name.push_str(middle);
    }
    if !author.last_name.is_empty() {
        name.push(' ');
        name.push_str(&author.last_name);
    }
    name
}

fn write_author_attrs<'a>(
    authors: &[Author<'a>],
    attrs: &mut DocumentAttributes<'a>,
    refresh: bool,
) {
    if authors.is_empty() {
        return;
    }
    let all_names: Vec<String> = authors.iter().map(build_author_full_name).collect();
    // First registration retains existing defaults. Rebuilding an overridden
    // author refreshes derived name fields while preserving explicit fields.
    let mut assign = |name: Cow<'a, str>, value: Cow<'a, str>| {
        if refresh {
            attrs.set_derived_text(name, value);
        } else {
            attrs.insert_text(name, value);
        }
    };
    assign("authors".into(), all_names.join(", ").into());
    for (i, (author, full_name)) in authors.iter().zip(all_names).enumerate() {
        let field = |name: &'static str| -> Cow<'a, str> {
            if i == 0 {
                name.into()
            } else {
                format!("{name}_{}", i + 1).into()
            }
        };
        assign(field("author"), full_name.into());
        assign(field("firstname"), author.first_name.clone());
        if let Some(middle) = &author.middle_name {
            assign(field("middlename"), middle.clone());
        }
        assign(field("lastname"), author.last_name.clone());
        assign(field("authorinitials"), author.initials.clone());
        if let Some(email) = &author.email {
            assign(field("email"), email.clone());
        }
    }
}

// The document view exposes an empty last name for a one-word byline.
// Only an explicitly assigned empty surname is defined for the reader.
pub(crate) fn omit_missing_surnames(authors: &[Author<'_>], attrs: &mut DocumentAttributes<'_>) {
    let names = authors
        .iter()
        .enumerate()
        .filter(|(_, author)| author.last_name.is_empty())
        .map(|(index, _)| match index {
            0 => Cow::Borrowed("lastname"),
            _ => Cow::Owned(format!("lastname_{}", index + 1)),
        });
    attrs.remove_derived(names);
}
