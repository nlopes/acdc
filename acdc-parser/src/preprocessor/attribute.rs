mod peg;

use peg::attribute_parser;

use crate::{
    CompatibilityMode, DocumentAttributes, Error, Options,
    document_attribute::{AttributeDeclaration, RawAttributeValue},
};

#[tracing::instrument(level = "trace", skip_all, fields(input_len = line.len()))]
pub(super) fn parse_line(options: &mut Options, line: &str) -> Result<(), Error> {
    if let Some(declaration) = declaration(line, options.compatibility_mode) {
        apply_declaration(
            &declaration,
            &mut options.document_attributes,
            options.compatibility_mode,
        )?;
    }
    Ok(())
}

pub(super) fn declaration(line: &str, mode: CompatibilityMode) -> Option<AttributeDeclaration<'_>> {
    attribute_parser::document_attribute(line, mode)
        .inspect_err(|_| tracing::warn!("failed to parse attribute line"))
        .ok()
}

/// Resolve and apply document entries and include scope changes through one policy.
pub(super) fn apply_declaration(
    declaration: &AttributeDeclaration<'_>,
    attributes: &mut DocumentAttributes<'_>,
    mode: CompatibilityMode,
) -> Result<(), Error> {
    let value = declaration.resolve_value(attributes, mode).0.into_static();
    let value = if matches!(&value, RawAttributeValue::Resolved(value) if value.text() == Some(""))
    {
        RawAttributeValue::Set
    } else {
        value
    };
    attributes.assign_document_value(
        declaration.attribute_name(mode).into_owned().into(),
        value,
        true,
        false,
        None,
    )?;
    Ok(())
}

pub(super) fn is_declaration(line: &str, mode: CompatibilityMode) -> bool {
    line.starts_with(':') && attribute_parser::document_attribute(line, mode).is_ok()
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
            assert!(
                !is_declaration(line, CompatibilityMode::Asciidoctor),
                "{line}"
            );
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
            assert!(
                is_declaration(line, CompatibilityMode::Asciidoctor),
                "{line}"
            );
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
