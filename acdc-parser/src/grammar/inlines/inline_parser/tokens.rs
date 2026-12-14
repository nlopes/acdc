use super::{
    Cow, Cursor, InlinePreprocessorParserState, InlineRules, ParserState, PositionWithOffset,
    Source,
    anchors::{read_anchor_id_start_char, read_non_ascii_id_char},
    bare_url_path_end, has_at_sign_ahead, inline_preprocessing, links,
    urls::read_check_url_opening,
};

// ID pattern for inline contexts - allows % as literal character
pub(super) fn read_inline_id<'input>(reader: &mut Cursor<'input>) -> Option<&'input str> {
    reader.capture(|reader| {
        read_anchor_id_start_char(reader)?;
        reader.skip(0, usize::MAX, |reader| {
            read_inline_id_subsequent_char(reader)
        })?;
        Some(())
    })
}

fn read_inline_id_subsequent_char(reader: &mut Cursor<'_>) -> Option<()> {
    reader
        .character(
            |c| matches!(c,'A'..='Z' | 'a'..='z' | '0'..='9' | '_' | '-' | ':' | '%'),
            "['A'..='Z' | 'a'..='z' | '0'..='9' | '_' | '-' | ':' | '%']",
        )
        .map(|_| ())
        .or_else(|| read_non_ascii_id_char(reader))
}

pub(super) fn read_open_square_bracket(reader: &mut Cursor<'_>) -> Option<()> {
    reader.literal("[")
}

pub(super) fn read_close_square_bracket(reader: &mut Cursor<'_>) -> Option<()> {
    reader.literal("]")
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

pub(super) fn read_id<'input>(reader: &mut Cursor<'input>) -> Option<&'input str> {
    reader.capture(|reader| {
        reader.skip(1, usize::MAX, |reader| {
            reader.character(
                |c| matches!(c,'A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_'),
                "['A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_']",
            )
        })
    })
}

// URL rule matches both web URLs (proto://) and mailto: URLs
pub(super) fn read_url<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<Cow<'input, str>> {
    reader
        .attempt(|reader| {
            let span_start = reader.pos;
            let proto = reader.capture(|reader| {
                reader
                    .literal("https")
                    .or_else(|| reader.literal("http"))
                    .or_else(|| reader.literal("ftp"))
                    .or_else(|| reader.literal("irc"))
            })?;
            reader.literal("://")?;
            let path = read_url_path(reader, state)?;
            let span_end = reader.pos;
            Some(links::url_target(
                &state.input[span_start..span_end],
                proto,
                &path,
            ))
        })
        .or_else(|| {
            let address = reader.capture(|reader| {
                reader.literal("mailto:")?;
                read_email_address(reader)?;
                Some(())
            })?;
            Some(Cow::Borrowed(address))
        })
}

fn read_media_url<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<Cow<'input, str>> {
    reader
        .attempt(|reader| {
            let span_start = reader.pos;
            let proto = reader.capture(|reader| {
                reader
                    .literal("https")
                    .or_else(|| reader.literal("http"))
                    .or_else(|| reader.literal("ftp"))
                    .or_else(|| reader.literal("irc"))
            })?;
            reader.literal("://")?;
            let path = read_media_url_path(reader, state)?;
            let span_end = reader.pos;
            Some(links::url_target(
                &state.input[span_start..span_end],
                proto,
                &path,
            ))
        })
        .or_else(|| {
            let address = reader.capture(|reader| {
                reader.literal("mailto:")?;
                read_email_address(reader)?;
                Some(())
            })?;
            Some(Cow::Borrowed(address))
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
// Fast Rust-native guard: check if '@' appears within the next 64 bytes
// (RFC 5321 max local-part length). Prevents the expensive `email_address()`
// greedy scan at positions where no email can possibly start.
pub(super) fn read_email_at_sign_ahead<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    let pos = reader.pos;
    reader.check({
        if has_at_sign_ahead(state, pos) {
            Ok(())
        } else {
            Err("no @ sign ahead")
        }
    })
}

pub(super) fn read_email_address<'input>(reader: &mut Cursor<'input>) -> Option<Cow<'input, str>> {
    crate::grammar::email_address(reader).map(Cow::Borrowed)
}

// URL target content following `://`.
// Supports query parameters, fragments, and percent escapes while excluding
// brackets that delimit the macro attributes.
fn read_url_path<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<Cow<'input, str>> {
    let path =
        reader.capture(|reader| reader.skip(1, usize::MAX, |reader| read_url_path_char(reader)))?;
    reader.check(links::url_path(
        state,
        path,
        "could not preprocess url path",
    ))
}

// URL target content for an inline media macro.
// Spaces must be internal to the target.
fn read_media_url_path<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<Cow<'input, str>> {
    let path = reader.capture(|reader| {
        read_url_path_char(reader)?;
        reader.skip(0, usize::MAX, |reader| {
            reader
                .attempt(|reader| read_url_path_char(reader))
                .or_else(|| read_internal_url_path_spaces(reader))
        })?;
        Some(())
    })?;
    reader.check(links::url_path(
        state,
        path,
        "could not preprocess media URL path",
    ))
}

pub(super) fn read_url_path_char(reader: &mut Cursor<'_>) -> Option<()> {
    crate::grammar::url_character(reader)
        .or_else(|| reader.attempt(|reader| read_passthrough_placeholder(reader).map(|_| ())))
}

fn read_internal_url_path_spaces(reader: &mut Cursor<'_>) -> Option<()> {
    reader.skip(1, usize::MAX, |reader| {
        reader.character(|c| matches!(c, ' '), "[' ']")
    })?;
    reader.ahead(|reader| read_url_path_char(reader))?;
    Some(())
}

// URL for bare autolinks — avoids capturing trailing sentence punctuation
// (., ;, !, etc.) by only consuming punctuation when more URL chars follow.
pub(super) fn read_bare_url<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    escaped: bool,
) -> Option<Cow<'input, str>> {
    let span_start = reader.pos;
    read_check_url_opening(reader, state, true, escaped)?;
    let proto = reader.capture(|reader| {
        reader
            .literal("https")
            .or_else(|| reader.literal("http"))
            .or_else(|| reader.literal("ftp"))
            .or_else(|| reader.literal("irc"))
    })?;
    reader.literal("://")?;
    let path = read_bare_url_path(reader, state)?;
    let span_end = reader.pos;
    Some(links::url_target(
        &state.input[span_start..span_end],
        proto,
        &path,
    ))
}

// URL path for bare autolinks. Like url_path() but trailing punctuation
// (. , ; ! ? : ' *) stays only before more of the path, and `)` only when it
// closes an earlier `(`, so `(see http://example.com)` leaves its `)` outside.
fn read_bare_url_path<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<Cow<'input, str>> {
    let path = reader.capture(|reader| {
        read_bare_url_safe_char(reader)?;
        reader.scan(|input, start| Some((bare_url_path_end(input, start), ())))?;
        Some(())
    })?;
    reader.check(links::url_path(
        state,
        path,
        "could not preprocess bare url path",
    ))
}

// The first character of a bare URL path. `bare_url_path_end` scans the rest.
fn read_bare_url_safe_char(reader: &mut Cursor<'_>) -> Option<()> {
    const EXPECTED: &str = "['A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_' | '~'\n            | '/' | '#' | '@' | '$' | '&'\n            | '+' | '=' | '%' | '\\\\']";
    reader
        .attempt(|reader| read_passthrough_placeholder(reader).map(|_| ()))
        .or_else(|| {
            reader
                .character(
                    |c| {
                        c.is_ascii_alphanumeric()
                            || matches!(
                                c,
                                '-' | '_'
                                    | '~'
                                    | '/'
                                    | '#'
                                    | '@'
                                    | '$'
                                    | '&'
                                    | '+'
                                    | '='
                                    | '%'
                                    | '\\'
                            )
                    },
                    EXPECTED,
                )
                .map(|_| ())
        })
}

// Xref targets are IDs or source paths, not media URLs. Keep their
// punctuation intact until source syntax selects a local or external link.
pub(super) fn read_xref_target<'input>(reader: &mut Cursor<'input>) -> Option<&'input str> {
    reader.capture(|reader| {
        reader
            .attempt(|reader| read_passthrough_placeholder(reader).map(|_| ()))
            .or_else(|| reader.attempt(|reader| read_path_char(reader)))
            .or_else(|| {
                reader
                    .character(|c| matches!(c, ':' | '#'), "[':' | '#']")
                    .map(|_| ())
            })?;
        reader.skip(0, usize::MAX, |reader| {
            reader.absent(|reader| {
                reader.character(
                    |c| matches!(c, '[' | ' ' | '\t' | '\r' | '\n'),
                    "['[' | ' ' | '\\t' | '\\r' | '\\n']",
                )
            })?;
            reader.any()?;
            Some(())
        })?;
        Some(())
    })
}

// Fragment identifier for a `link:` macro.
pub(super) fn read_path_fragment<'input>(reader: &mut Cursor<'input>) -> Option<Cow<'input, str>> {
    let fragment = reader.capture(|reader| {
        reader.literal("#")?;
        reader.skip(1, usize::MAX, |reader| {
            reader.character(
                |c| matches!(c,'a'..='z' | 'A'..='Z' | '0'..='9' | '_' | '-'),
                "['a'..='z' | 'A'..='Z' | '0'..='9' | '_' | '-']",
            )
        })?;
        Some(())
    })?;
    Some(Cow::Borrowed(fragment))
}

// Filesystem path accepted by inline macros.
//
// ASCII input uses a conservative filename set. Non-ASCII Unicode characters
// are accepted unchanged, and `{`/`}` permit `AsciiDoc` attribute substitution.
fn read_path<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<Cow<'input, str>> {
    let path =
        reader.capture(|reader| reader.skip(1, usize::MAX, |reader| read_path_char(reader)))?;
    reader.check((|| {
        let inline_state =
            InlinePreprocessorParserState::new_all_enabled(path, state.source_view(), state.arena);
        let processed = inline_preprocessing::run(path, &state.document_attributes, &inline_state)
            .map_err(|_| {
                tracing::error!("could not preprocess path");
                "could not preprocess path"
            })?;
        for warning in inline_state.drain_warnings() {
            state.add_inline_preprocessor_warning(warning);
        }
        Ok(processed.text)
    })())
}

// Filesystem path for an inline media target.
// Existing percent escapes and internal spaces are preserved.
fn read_media_path<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<Cow<'input, str>> {
    let path = reader.capture(|reader| {
        reader.attempt(|reader| {
            reader.character(|c: char| c.is_ascii_alphabetic(), "['A'..='Z' | 'a'..='z']")?;
            reader.literal(":")?;
            reader
                .ahead(|reader| reader.character(|c| matches!(c, '/' | '\\'), "['/' | '\\\\']"))?;
            Some(())
        });
        read_media_path_char(reader)?;
        reader.skip(0, usize::MAX, |reader| {
            reader
                .attempt(|reader| read_media_path_char(reader))
                .or_else(|| read_internal_media_path_spaces(reader))
        })?;
        Some(())
    })?;
    reader.check((|| {
        let inline_state =
            InlinePreprocessorParserState::new_all_enabled(path, state.source_view(), state.arena);
        let processed = inline_preprocessing::run(path, &state.document_attributes, &inline_state)
            .map_err(|_| {
                tracing::error!("could not preprocess media path");
                "could not preprocess media path"
            })?;
        for warning in inline_state.drain_warnings() {
            state.add_inline_preprocessor_warning(warning);
        }
        Ok(processed.text)
    })())
}

fn read_path_char(reader: &mut Cursor<'_>) -> Option<()> {
    const EXPECTED: &str = "['A'..='Z' | 'a'..='z' | '0'..='9' | '{' | '}' | '_' | '-' | '.' | '/' | '\\\\' | '\\u{80}'..='\\u{10FFFF}']";
    reader
        .character(
            |c| {
                c.is_ascii_alphanumeric()
                    || matches!(
                        c,
                        '{' | '}' | '_' | '-' | '.' | '/' | '\\' | '\u{80}'..='\u{10FFFF}'
                    )
            },
            EXPECTED,
        )
        .map(|_| ())
}

fn read_media_path_char(reader: &mut Cursor<'_>) -> Option<()> {
    reader.attempt(|reader| read_path_char(reader)).or_else(|| {
        reader
            .character(|c| matches!(c, '%' | '\'' | '"'), "['%' | '\\'' | '\"']")
            .map(|_| ())
    })
}

fn read_internal_media_path_spaces(reader: &mut Cursor<'_>) -> Option<()> {
    reader.skip(1, usize::MAX, |reader| {
        reader.character(|c| matches!(c, ' '), "[' ']")
    })?;
    reader.ahead(|reader| read_media_path_char(reader))?;
    Some(())
}

pub(super) fn read_source<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<Source<'input>> {
    reader
        .attempt(|reader| {
            let p = read_passthrough_placeholder(reader)?;
            Some(Source::name(p))
        })
        .or_else(|| {
            reader.attempt(|reader| {
                let u = read_url(reader, state)?;
                reader.check({
                    let interned = state.intern_cow(u);
                    Source::from_str_borrowed(interned).map_err(|_| "failed to parse URL")
                })
            })
        })
        .or_else(|| {
            let p = read_path(reader, state)?;
            reader.check({
                let interned = state.intern_cow(p);
                Source::from_str_borrowed(interned).map_err(|_| "failed to parse path")
            })
        })
}

pub(super) fn read_media_source<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<Source<'input>> {
    reader
        .attempt(|reader| {
            let p = read_passthrough_placeholder(reader)?;
            Some(Source::name(p))
        })
        .or_else(|| {
            reader.attempt(|reader| {
                let u = read_media_url(reader, state)?;
                reader.check({
                    let interned = state.intern_cow(u);
                    Source::from_str_borrowed(interned).map_err(|_| "failed to parse media URL")
                })
            })
        })
        .or_else(|| {
            let p = read_media_path(reader, state)?;
            reader.check({
                let interned = state.intern_cow(p);
                Source::from_str_borrowed(interned).map_err(|_| "failed to parse media path")
            })
        })
}

fn read_passthrough_placeholder<'input>(reader: &mut Cursor<'input>) -> Option<&'input str> {
    reader.capture(|reader| {
        reader.literal("\u{FFFD}\u{FFFD}\u{FFFD}")?;
        read_digits(reader)?;
        reader.literal("\u{FFFD}\u{FFFD}\u{FFFD}")?;
        Some(())
    })
}

pub(super) fn read_digits(reader: &mut Cursor<'_>) -> Option<()> {
    reader.skip(1, usize::MAX, |reader| {
        reader.character(|c: char| c.is_ascii_digit(), "['0'..='9']")
    })
}

// Verse stanzas share one inline body; an empty line is not a block boundary.
pub(super) fn read_paragraph_break<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader.skip(2, usize::MAX, |reader| read_eol(reader))?;
    reader.check({
        if state
            .inline_ctx
            .rules
            .contains(InlineRules::PRESERVE_BLANK_LINES)
        {
            Err("verse preserves empty lines")
        } else {
            Ok(())
        }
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

pub(super) fn read_position<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> PositionWithOffset {
    let offset = reader.pos;

    PositionWithOffset {
        offset,
        position: state.line_map.offset_to_position(offset, state.input),
    }
}
