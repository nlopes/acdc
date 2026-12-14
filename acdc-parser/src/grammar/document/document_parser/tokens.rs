use super::{
    AttributeDeclaration, CompatibilityMode, Cow, Cursor, InlinePreprocessorParserState,
    ParserState, PositionWithOffset, RawAttributeValue, Source, inline_preprocessing,
    join_wrapped_value, restore_url_path, starts_like_entry_name,
};

pub(super) fn read_last_close_square_bracket(reader: &mut Cursor<'_>) -> Option<()> {
    reader.ahead(|reader| {
        reader.literal("]")?;
        reader.until(0, "[^']' | '\\n' | '\\r']", |bytes| {
            memchr::memchr3(b']', b'\n', b'\r', bytes)
        })?;
        reader
            .attempt(|reader| read_eol(reader))
            .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
        Some(())
    })
}

pub(super) fn read_double_open_square_bracket(reader: &mut Cursor<'_>) -> Option<()> {
    reader.literal("[[")
}

pub(super) fn read_double_close_square_bracket(reader: &mut Cursor<'_>) -> Option<()> {
    reader.literal("]]")
}

pub(super) fn read_comma(reader: &mut Cursor<'_>) -> Option<()> {
    reader.literal(",")
}

pub(super) fn read_period(reader: &mut Cursor<'_>) -> Option<()> {
    reader.literal(".")
}

// URL rule matches both web URLs (proto://) and mailto: URLs
fn read_url<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<String> {
    reader
        .attempt(|reader| {
            let proto = reader.capture(|reader| {
                reader
                    .literal("https")
                    .or_else(|| reader.literal("http"))
                    .or_else(|| reader.literal("ftp"))
                    .or_else(|| reader.literal("irc"))
            })?;
            reader.literal("://")?;
            let path = read_url_path(reader, state)?;
            Some({ format!("{proto}://{path}") })
        })
        .or_else(|| {
            reader.literal("mailto:")?;
            let email = read_email_address(reader)?;
            Some(format!("mailto:{email}"))
        })
}

// Email address pattern (RFC 822 simplified)
//
// Local part: alphanumeric plus . _ % + -
// Domain: alphanumeric plus . - (must contain TLD, must end with alphanumeric)
//
// - Domain must contain at least one dot (e.g., `foo@bar` is not valid,
//   `foo@bar.com` is)
//
// - Domain must end with alphanumeric (prevents capturing trailing punctuation
//   like `user@example.com.` - the dot stays outside the email for sentence
//   endings)
fn read_email_address(reader: &mut Cursor<'_>) -> Option<String> {
    crate::grammar::email_address(reader).map(str::to_owned)
}

// URL target content following `://`.
// Supports query parameters, fragments, and percent escapes while excluding
// brackets that delimit the macro attributes.
// Spaces must be internal to the target.
fn read_url_path<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<String> {
    let path = reader.capture(|reader| read_url_path_match(reader))?;
    reader.check((|| {
        let inline_state =
            InlinePreprocessorParserState::new_all_enabled(path, state.source_view(), state.arena);
        let processed = inline_preprocessing::run(path, &state.document_attributes, &inline_state)
            .map_err(|_| {
                tracing::error!("could not preprocess url path");
                "could not preprocess url path"
            })?;
        let result = restore_url_path(processed);
        let warnings = inline_state.drain_warnings();
        drop(inline_state);
        for warning in warnings {
            state.add_inline_preprocessor_warning(warning);
        }
        Ok(result)
    })())
}

fn read_url_path_char(reader: &mut Cursor<'_>) -> Option<()> {
    crate::grammar::url_character(reader)
}

fn read_internal_url_path_spaces(reader: &mut Cursor<'_>) -> Option<()> {
    reader.skip(1, usize::MAX, |reader| {
        reader.character(|c| matches!(c, ' '), "[' ']")
    })?;
    reader.ahead(|reader| read_url_path_char(reader))?;
    Some(())
}

fn read_url_path_match(reader: &mut Cursor<'_>) -> Option<()> {
    read_url_path_char(reader)?;
    reader.skip(0, usize::MAX, |reader| {
        reader
            .attempt(|reader| read_url_path_char(reader))
            .or_else(|| read_internal_url_path_spaces(reader))
    })?;
    Some(())
}

// Filesystem path accepted by block macros.
//
// ASCII input uses a conservative filename set. Non-ASCII Unicode characters
// are accepted unchanged, and `{`/`}` permit `AsciiDoc` attribute substitution.
// Existing percent escapes and internal spaces are preserved.
fn read_path<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<String> {
    let path = reader.capture(|reader| read_path_match(reader))?;
    reader.check((|| {
        let inline_state =
            InlinePreprocessorParserState::new_all_enabled(path, state.source_view(), state.arena);
        let processed = inline_preprocessing::run(path, &state.document_attributes, &inline_state)
            .map_err(|_| {
                tracing::error!("could not preprocess path");
                "could not preprocess path"
            })?;
        let result = processed.text.into_owned();
        let warnings = inline_state.drain_warnings();
        drop(inline_state);
        for warning in warnings {
            state.add_inline_preprocessor_warning(warning);
        }
        Ok(result)
    })())
}

fn read_path_char(reader: &mut Cursor<'_>) -> Option<()> {
    const EXPECTED: &str = "['A'..='Z' | 'a'..='z' | '0'..='9' | '{' | '}' | '_' | '-' | '.' | '/' | '\\\\' | '%' | '\\'' | '\"' | '\\u{80}'..='\\u{10FFFF}']";
    reader
        .character(
            |c| {
                c.is_ascii_alphanumeric()
                    || matches!(
                        c,
                        '{' | '}' | '_' | '-' | '.' | '/' | '\\' | '%' | '\'' | '"' | '\u{80}'
                            ..='\u{10FFFF}'
                    )
            },
            EXPECTED,
        )
        .map(|_| ())
}

fn read_internal_path_spaces(reader: &mut Cursor<'_>) -> Option<()> {
    reader.skip(1, usize::MAX, |reader| {
        reader.character(|c| matches!(c, ' '), "[' ']")
    })?;
    reader.ahead(|reader| read_path_char(reader))?;
    Some(())
}

fn read_path_match(reader: &mut Cursor<'_>) -> Option<()> {
    reader.attempt(|reader| {
        reader.character(|c: char| c.is_ascii_alphabetic(), "['A'..='Z' | 'a'..='z']")?;
        reader.literal(":")?;
        reader.ahead(|reader| reader.character(|c| matches!(c, '/' | '\\'), "['/' | '\\\\']"))?;
        Some(())
    });
    read_path_char(reader)?;
    reader.skip(0, usize::MAX, |reader| {
        reader
            .attempt(|reader| read_path_char(reader))
            .or_else(|| read_internal_path_spaces(reader))
    })?;
    Some(())
}

pub(super) fn read_source<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<Source<'input>> {
    reader
        .attempt(|reader| {
            let u = read_url(reader, state)?;
            reader.check({
                let interned = state.intern_str(&u);
                Source::from_str_borrowed(interned).map_err(|_| "failed to parse URL")
            })
        })
        .or_else(|| {
            let p = read_path(reader, state)?;
            reader.check({
                let interned = state.intern_str(&p);
                Source::from_str_borrowed(interned).map_err(|_| "failed to parse path")
            })
        })
}

pub(super) fn read_digits(reader: &mut Cursor<'_>) -> Option<()> {
    reader.skip(1, usize::MAX, |reader| {
        reader.character(|c: char| c.is_ascii_digit(), "['0'..='9']")
    })
}

#[inline]
pub(super) fn read_whitespace(reader: &mut Cursor<'_>) -> Option<()> {
    reader.whitespace()
}

#[inline]
pub(super) fn read_eol(reader: &mut Cursor<'_>) -> Option<()> {
    reader.eol()
}

pub(super) fn read_comment_line(reader: &mut Cursor<'_>) -> Option<()> {
    reader.quiet(|reader| {
        read_comment(reader)?;
        reader
            .attempt(|reader| read_eol(reader))
            .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
        Some(())
    })
}

pub(super) fn read_comment(reader: &mut Cursor<'_>) -> Option<()> {
    reader.quiet(|reader| {
        reader.literal("//")?;
        reader.absent(|reader| reader.literal("/"))?;
        reader.until(0, "[^'\\n']", |bytes| memchr::memchr(b'\n', bytes))?;
        reader
            .attempt(|reader| reader.ahead(|reader| read_eol(reader)))
            .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
        Some(())
    })
}

// Separator whitespace belongs to the declaration, not its value.
fn read_document_attribute_value<'input>(reader: &mut Cursor<'input>) -> Option<Cow<'input, str>> {
    reader.skip(1, usize::MAX, |reader| read_whitespace(reader))?;
    reader
        .attempt(|reader| {
            let single_line = reader.capture(|reader| {
                reader.until(1, "[^'\\n']", |bytes| memchr::memchr(b'\n', bytes))
            })?;
            reader.check({
                if single_line.ends_with(" \\") {
                    Err("single-line attribute")
                } else {
                    Ok(Cow::Borrowed(single_line))
                }
            })
        })
        .or_else(|| {
            let lines = read_wrapped_value_lines(reader)?;
            Some(Cow::Owned(join_wrapped_value(&lines)))
        })
}

// A value line that ends with ` \` continues on the next nonblank
// line. The value ends with the first line without that marker, or
// before a blank line. Continuation lines are trimmed.
fn read_wrapped_value_lines<'input>(reader: &mut Cursor<'input>) -> Option<Vec<&'input str>> {
    let first = reader.capture(|reader| {
        reader.skip(1, usize::MAX, |reader| {
            reader.absent(|reader| {
                reader.literal(" \\")?;
                reader
                    .attempt(|reader| read_eol(reader))
                    .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
                Some(())
            })?;
            reader.character(|c| !matches!(c, '\n'), "[^'\\n']")?;
            Some(())
        })?;
        reader.literal(" \\")?;
        Some(())
    })?;
    reader.ahead(|reader| {
        reader
            .attempt(|reader| read_eol(reader))
            .or_else(|| reader.absent(crate::cursor::Cursor::any))
    })?;
    let continued = reader.collect(0, usize::MAX, |reader| {
        read_eol(reader)?;
        read_continuing_value_line(reader)
    })?;
    let last = reader.attempt(|reader| {
        read_eol(reader)?;
        read_final_value_line(reader)
    });
    Some({
        let mut lines = Vec::with_capacity(continued.len() + 2);
        lines.push(first);
        lines.extend(continued);
        lines.extend(last);
        lines
    })
}

fn read_continuing_value_line<'input>(reader: &mut Cursor<'input>) -> Option<&'input str> {
    let line = reader
        .capture(|reader| reader.until(1, "[^'\\n']", |bytes| memchr::memchr(b'\n', bytes)))?;
    reader.check({
        let line = line.trim();
        line.ends_with(" \\")
            .then_some(line)
            .ok_or("value line without continuation")
    })
}

fn read_final_value_line<'input>(reader: &mut Cursor<'input>) -> Option<&'input str> {
    let line = reader
        .capture(|reader| reader.until(1, "[^'\\n']", |bytes| memchr::memchr(b'\n', bytes)))?;
    reader.check({
        let line = line.trim();
        (!line.is_empty()).then_some(line).ok_or("blank line")
    })
}

// Document attribute parsing
// Works identically in both header and block metadata contexts.
// As in asciidoctor, the closing `:` must be followed by whitespace or
// the end of the line, so `:name:text` is ordinary text.
pub(super) fn read_document_attribute_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<AttributeDeclaration<'input>> {
    reader
        .attempt(|reader| {
            reader.literal(":")?;
            let key_entry = {
                let entry = reader
                    .attempt(|reader| {
                        reader.literal("!")?;
                        let key = reader.capture(|reader| {
                            reader.until(1, "[^':' | '\\n']", |bytes| {
                                memchr::memchr2(b':', b'\n', bytes)
                            })
                        })?;
                        Some((false, key))
                    })
                    .or_else(|| {
                        reader.attempt(|reader| {
                            let key = reader.capture(|reader| {
                                reader.until(1, "[^('!' | ':' | '\\n')]", |bytes| {
                                    memchr::memchr3(b'!', b':', b'\n', bytes)
                                })
                            })?;
                            let unset = reader.attempt(|reader| reader.literal("!"));
                            Some((unset.is_none(), key))
                        })
                    })
                    .or_else(|| {
                        let key = reader.capture(|reader| {
                            reader.until(1, "[^':' | '\\n']", |bytes| {
                                memchr::memchr2(b':', b'\n', bytes)
                            })
                        })?;
                        Some((true, key))
                    })?;
                reader.check({
                    // Asciidoctor reads a line such as `:.name:` as text.
                    if state.options.compatibility_mode == CompatibilityMode::Asciidoctor
                        && !starts_like_entry_name(entry.1)
                    {
                        Err("attribute name starting with a word character")
                    } else {
                        Ok(entry)
                    }
                })
            }?;
            reader.literal(":")?;
            reader.ahead(|reader| {
                reader
                    .character(|c| matches!(c, ' ' | '\t' | '\n'), "[' ' | '\\t' | '\\n']")
                    .map(|_| ())
                    .or_else(|| reader.absent(crate::cursor::Cursor::any))
            })?;
            let value = reader.attempt(|reader| read_document_attribute_value(reader));
            Some({
                let (set, key) = key_entry;
                let (attr_value, ignored_value) = if !set {
                    (RawAttributeValue::Unset, value)
                } else if let Some(v) = value {
                    (RawAttributeValue::Text(v), None)
                } else {
                    (RawAttributeValue::Set, None)
                };
                AttributeDeclaration {
                    name: key,
                    value: attr_value,
                    ignored_value,
                }
            })
        })
        .or_else(|| reader.reject("document attribute key starting with ':'"))
}

pub(super) fn read_position<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> PositionWithOffset {
    let offset = reader.pos;

    PositionWithOffset {
        offset,
        position: state.source_position(offset),
    }
}
