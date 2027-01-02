mod peg;

use std::{
    mem::{replace, take},
    rc::Rc,
};

use bumpalo::Bump;
use peg::attribute_parser;

use crate::{
    Author, CompatibilityMode, DocumentAttributes, Error, Options,
    author_attributes::{build_author_full_name, set_author_attrs},
    document_attribute::{AttributeDeclaration, RawAttributeValue},
    grammar::{
        ParserState, authors_from_attribute, document_parser, helpers::atx_marker_width, setext,
    },
};

/// The reader evaluates conditionals before the document grammar runs.
/// Register implicit fields at their own line so a later entry sees the
/// same values, including any substitutions made in the byline itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) enum Header {
    #[default]
    Start,
    Leading,
    Underline(usize),
    Author,
    Byline {
        first: String,
        revision: bool,
    },
    // Whitespace emitted after normalization separates the byline from the
    // body. The original bytes stay in the output, including across includes.
    BylineBlank,
    Body,
}

impl Header {
    // A read-only include scan can advance through the header until a
    // metadata line needs to register attributes in the parent document.
    pub(super) fn skip_line(&mut self, line: &str, options: &Options) -> bool {
        if *self == Self::Body {
            return true;
        }
        let mode = options.compatibility_mode;
        if *self == Self::BylineBlank {
            if line.is_empty() || !super::trim_line_end(line, mode).is_empty() {
                *self = Self::Body;
            }
            return true;
        }
        if let Self::Underline(width) = *self {
            *self = if !line.is_empty()
                && line.bytes().all(|b| b == b'=')
                && setext::width_ok(width, line.len())
            {
                Self::Author
            } else {
                Self::Body
            };
            return true;
        }
        if super::is_line_comment(line) {
            return true;
        }
        if line.is_empty() {
            if matches!(self, Self::Author | Self::Byline { .. }) {
                return false;
            }
            if *self == Self::Leading && mode == CompatibilityMode::Draft {
                *self = Self::Body;
            }
            return true;
        }
        if is_declaration(line) {
            if *self == Self::Start {
                *self = Self::Leading;
            }
            return true;
        }
        if matches!(self, Self::Start | Self::Leading) {
            if atx_marker_width(line) == Some(1) {
                *self = Self::Author;
                return true;
            }
            if line.starts_with('[') {
                let arena = Bump::new();
                let mut state = ParserState::new(line, &arena, Rc::new(options.clone()));
                if document_parser::header_metadata_line_match(line, &mut state).is_ok() {
                    *self = Self::Leading;
                    return true;
                }
            }
            *self = if setext::is_enabled(mode) && setext::is_title(line) {
                Self::Underline(setext::title_width(line))
            } else {
                Self::Body
            };
            return true;
        }
        false
    }

    pub(super) fn observe(&mut self, line: &str, options: &mut Options) {
        if self.skip_line(line, options) {
            return;
        }
        if super::trim_line_end(line, options.compatibility_mode).is_empty() {
            self.finish(options);
            if !line.is_empty() {
                *self = Self::BylineBlank;
            }
            return;
        }
        if matches!(self, Self::Byline { revision: true, .. }) {
            self.finish(options);
            return;
        }
        let arena = Bump::new();
        let mut state = ParserState::new(line, &arena, Rc::new(options.clone()));
        if let Self::Byline { revision, .. } = self {
            if document_parser::revision_pre_substitution(line, &mut state).is_err() {
                self.finish(options);
                return;
            }
            *revision = true;
        } else if let Ok(authors) = document_parser::author_line(line, &mut state)
            && let Some(first) = authors.first()
        {
            omit_missing_surnames(&authors, Rc::make_mut(&mut state.document_attributes));
            *self = Self::Byline {
                first: build_author_full_name(first),
                revision: false,
            };
        } else {
            self.finish(options);
            return;
        }
        options.document_attributes = Rc::unwrap_or_clone(state.document_attributes).into_static();
    }

    fn finish(&mut self, options: &mut Options) {
        let header = replace(self, Self::Body);
        let attrs = &options.document_attributes;
        let Some(author) = attrs.text("author").filter(|name| !name.is_empty()) else {
            return;
        };
        // An unchanged first author must keep the rest of the byline intact.
        if matches!(header, Self::Byline { first, .. } if first == author) {
            return;
        }
        let arena = Bump::new();
        let authors = authors_from_attribute(
            &arena,
            author,
            attrs.text("email"),
            &Rc::new(options.clone()),
        );
        let mut attrs = take(&mut options.document_attributes);
        set_author_attrs(&authors, &mut attrs, true);
        omit_missing_surnames(&authors, &mut attrs);
        options.document_attributes = attrs.into_static();
    }
}

// The document view exposes an empty last name for a one-word byline.
// Only an explicitly assigned empty surname is defined for the reader.
fn omit_missing_surnames(authors: &[Author<'_>], attrs: &mut DocumentAttributes<'_>) {
    for (index, author) in authors.iter().enumerate() {
        if author.last_name.is_empty() {
            if index == 0 {
                attrs.remove_derived("lastname");
            } else {
                attrs.remove_derived(&format!("lastname_{}", index + 1));
            }
        }
    }
}

#[tracing::instrument(level = "trace", skip_all, fields(input_len = line.len()))]
pub(super) fn parse_line(options: &mut Options, line: &str) -> Result<(), Error> {
    match attribute_parser::document_attribute(line) {
        Ok(declaration) => apply_declaration(
            &declaration,
            &mut options.document_attributes,
            options.compatibility_mode,
        )?,
        Err(_) => {
            tracing::warn!("failed to parse attribute line");
        }
    }
    Ok(())
}

/// Resolve and apply document entries and include scope changes through one policy.
pub(super) fn apply_declaration(
    declaration: &AttributeDeclaration<'_>,
    attributes: &mut DocumentAttributes<'_>,
    mode: CompatibilityMode,
) -> Result<(), Error> {
    let name = declaration.attribute_name();
    let value = declaration
        .resolve_value(&name, attributes, mode)
        .0
        .into_static();
    let value = if matches!(&value, RawAttributeValue::Resolved(value) if value.text() == Some(""))
    {
        RawAttributeValue::Set
    } else {
        value
    };
    attributes.assign_document_value(name.into_owned().into(), value, true, false, None)?;
    Ok(())
}

pub(super) fn declaration(line: &str) -> Option<AttributeDeclaration<'_>> {
    if !line.starts_with(':') {
        return None;
    }
    attribute_parser::document_attribute(line).ok()
}

pub(super) fn is_declaration(line: &str) -> bool {
    declaration(line).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options() -> Options {
        Options::default().prepare_for_parse(crate::document_attribute::InputKind::String)
    }

    #[test]
    fn test_parse_simple_attribute() -> Result<(), Error> {
        let mut options = options();
        parse_line(&mut options, ":name: value")?;
        assert_eq!(options.document_attributes.text("name"), Some("value"));
        Ok(())
    }

    #[test]
    fn test_parse_unset_attribute() -> Result<(), Error> {
        let mut options = options();
        parse_line(&mut options, ":!name:")?;
        assert!(options.document_attributes.is_explicit("name"));
        assert_eq!(options.document_attributes.get("name"), None);
        Ok(())
    }

    #[test]
    fn test_parse_empty_value() -> Result<(), Error> {
        let mut options = options();
        parse_line(&mut options, ":name:")?;
        assert!(
            options
                .document_attributes
                .get("name")
                .is_some_and(crate::DocumentAttributeValue::is_presence)
        );
        Ok(())
    }

    #[test]
    fn value_without_separator_is_not_a_declaration() -> Result<(), Error> {
        let mut options = options();
        for line in [
            ":name:value",
            ":name:value \\",
            ":!name:value",
            ":name!:value",
        ] {
            assert!(!is_declaration(line), "{line}");
            parse_line(&mut options, line)?;
        }
        assert!(!options.document_attributes.is_explicit("name"));
        for line in [
            ":name:",
            ":name: value",
            ":name:\tvalue",
            ":!name:",
            ":name!:",
            ":!name: value",
            ":name!:\tvalue",
        ] {
            assert!(is_declaration(line), "{line}");
        }
        Ok(())
    }

    #[test]
    fn unset_ignores_value() -> Result<(), Error> {
        for line in [":!name: ignored", ":name!: ignored"] {
            let mut options = options();
            parse_line(&mut options, ":name: set")?;
            parse_line(&mut options, line)?;
            assert!(options.document_attributes.is_explicit("name"), "{line}");
            assert_eq!(options.document_attributes.get("name"), None, "{line}");
        }
        Ok(())
    }

    #[test]
    fn empty_expansion_becomes_presence_during_preprocessing() -> Result<(), Error> {
        let mut options = options();
        parse_line(&mut options, ":source:")?;
        parse_line(&mut options, ":expanded: {source}")?;
        assert!(
            options
                .document_attributes
                .get("expanded")
                .is_some_and(crate::DocumentAttributeValue::is_presence)
        );
        Ok(())
    }

    #[test]
    fn test_parse_complex_name() -> Result<(), Error> {
        let mut options = options();
        parse_line(&mut options, ":complex-name_123: value")?;
        assert_eq!(
            options.document_attributes.text("complex-name_123"),
            Some("value")
        );
        Ok(())
    }

    #[test]
    fn test_definition_time_attribute_expansion() -> Result<(), Error> {
        // When bar is defined before foo, {bar} in foo's value should be expanded
        let mut options = options();
        parse_line(&mut options, ":bar: resolved-bar")?;
        parse_line(&mut options, ":foo: {bar}")?;

        // foo should have bar's value expanded at definition time
        assert_eq!(
            options.document_attributes.text("foo"),
            Some("resolved-bar")
        );
        Ok(())
    }

    #[test]
    fn test_undefined_attribute_kept_literal() -> Result<(), Error> {
        // When bar is NOT defined when foo is parsed, {bar} should stay literal
        let mut options = options();
        parse_line(&mut options, ":foo: {bar}")?;

        // foo should keep {bar} as literal since bar wasn't defined
        assert_eq!(options.document_attributes.text("foo"), Some("{bar}"));
        Ok(())
    }
}
