use crate::{
    CompatibilityMode,
    cursor::{Cursor, SyntaxError},
    document_attribute::{AttributeDeclaration, RawAttributeValue, starts_like_entry_name},
};

// As in asciidoctor, a value must be separated from `:name:` by
// whitespace, so `:name:text` is not an attribute entry. An unset
// entry (`:!name:` or `:name!:`) ignores its value. Names follow the
// document grammar, so both read the same entries.
pub(in crate::preprocessor::attribute) fn document_attribute(
    input: &str,
    mode: CompatibilityMode,
) -> Result<AttributeDeclaration<'_>, SyntaxError> {
    Cursor::parse(input, true, |reader| read_document_attribute(reader, mode))
}

fn read_document_attribute<'input>(
    reader: &mut Cursor<'input>,
    mode: CompatibilityMode,
) -> Option<AttributeDeclaration<'input>> {
    reader.literal(":")?;
    let entry = {
        let entry = reader
            .attempt(|reader| {
                reader.literal("!")?;
                let name = reader.capture(|reader| {
                    reader.until(1, "[^':' | '\\n']", |bytes| {
                        memchr::memchr2(b':', b'\n', bytes)
                    })
                })?;
                Some((name, false))
            })
            .or_else(|| {
                reader.attempt(|reader| {
                    let name = reader.capture(|reader| {
                        reader.until(1, "[^('!' | ':' | '\\n')]", |bytes| {
                            memchr::memchr3(b'!', b':', b'\n', bytes)
                        })
                    })?;
                    let unset = reader.attempt(|reader| reader.literal("!"));
                    Some((name, unset.is_none()))
                })
            })
            .or_else(|| {
                let name = reader.capture(|reader| {
                    reader.until(1, "[^':' | '\\n']", |bytes| {
                        memchr::memchr2(b':', b'\n', bytes)
                    })
                })?;
                Some((name, true))
            })?;
        reader.check({
            if mode == CompatibilityMode::Asciidoctor && !starts_like_entry_name(entry.0) {
                Err("attribute name starting with a word character")
            } else {
                Ok(entry)
            }
        })
    }?;
    reader.literal(":")?;
    let value = reader.attempt(|reader| {
        read_whitespace(reader)?;
        read_value(reader)
    });
    Some({
        let (name, set) = entry;
        let value = if set {
            value.map_or(RawAttributeValue::Set, |text| {
                RawAttributeValue::Text(text.into())
            })
        } else {
            RawAttributeValue::Unset
        };
        // The document grammar reports ignored unset text when it
        // applies the entry, so the preprocessor doesn't keep it.
        AttributeDeclaration {
            name,
            value,
            ignored_value: None,
        }
    })
}

fn read_value<'input>(reader: &mut Cursor<'input>) -> Option<&'input str> {
    reader.capture(|reader| reader.until(0, "[^'\\n']", |bytes| memchr::memchr(b'\n', bytes)))
}

fn read_whitespace(reader: &mut Cursor<'_>) -> Option<()> {
    reader.quiet(|reader| {
        reader.skip(1, usize::MAX, |reader| {
            reader.character(|c| matches!(c, ' ' | '\t'), "[' ' | '\\t']")
        })
    })
}
