use super::{
    Autolink, BlockParsingMetadata, Cow, Cursor, InlineNode, InlineRules, Mailto, ParserState,
    ProcessedLinkContent, Source, Substitution, UrlMacro, catalog_escape_allowed,
    catalog_macro_allowed,
    hyperlinks::read_link_macro_content,
    macro_token_allowed, process_link_content, structural_token_allowed,
    tokens::{
        read_bare_url, read_email_address, read_email_at_sign_ahead, read_url, read_url_path_char,
    },
    url_opening_allowed,
};

// Parse URL macros with attribute handling.
//
// URL macros have the format: `https://example.com[text,attr1=value1,attr2=value2]`
//
// This is similar to link macros but the URL is directly specified rather than
// using the `link:` prefix.
pub(super) fn read_url_macro<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let span_start = reader.pos;
    read_check_url_opening(reader, state, false, false)?;
    let target = read_url(reader, state)?;
    reader.literal("[")?;
    let content_start = reader.pos;
    let content = read_link_macro_content(reader, state)?;
    reader.literal("]")?;
    let span_end = reader.pos;
    reader.check((|| {
        tracing::debug!("Found url macro");
        let bm = BlockParsingMetadata {
            substitutions: state.inline_ctx.substitutions,
            ..BlockParsingMetadata::default()
        };
        let ProcessedLinkContent {
            text,
            tooltip,
            metadata,
            macro_attributes,
            ..
        } = process_link_content(state, &bm, content_start, &content, false).map_err(|_| {
            tracing::error!("could not process link text");
            "could not process link text"
        })?;
        let interned_target = state.intern_cow(target);
        let target_source =
            Source::from_str_borrowed(interned_target).map_err(|_| "failed to parse URL target")?;
        Ok(InlineNode::UrlMacro(Box::new(UrlMacro {
            text: text.into(),
            tooltip,
            target: target_source,
            metadata,
            macro_attributes,
            location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
            hide_uri_scheme: state.document_attributes.contains_key("hide-uri-scheme"),
        })))
    })())
}

// Recognize URL macro syntax for escaping and inline lookahead.
pub(super) fn read_url_macro_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    escaped: bool,
) -> Option<()> {
    read_check_url_opening(reader, state, false, escaped)?;
    // A bare link needs no second path scan for a label that cannot be
    // present. Bound lookahead so a long line of links stays linear.
    let bytes = reader.rest().as_bytes();
    if bytes.len() <= 512 && memchr::memchr(b'[', bytes).is_none() {
        return None;
    }
    read_url_macro_syntax(reader)?;
    Some(())
}

// Explicit `link:` macros consume their own prefix and bypass URI boundaries.
pub(super) fn read_url_macro_syntax(reader: &mut Cursor<'_>) -> Option<()> {
    read_url_macro_target_match(reader)?;
    reader.literal("[")?;
    reader.skip(0, usize::MAX, |reader| {
        reader.literal("\\]").or_else(|| {
            reader.absent(|reader| reader.literal("]"))?;
            reader.any()?;
            Some(())
        })
    })?;
    reader.literal("]")?;
    Some(())
}

pub(super) fn read_check_url_opening<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    bare: bool,
    escaped: bool,
) -> Option<()> {
    let position = reader.pos;
    reader.check({
        url_opening_allowed(state, position, bare, escaped)
            .then_some(())
            .ok_or("URL opening boundary")
    })
}

pub(super) fn read_url_macro_target_match(reader: &mut Cursor<'_>) -> Option<()> {
    reader
        .literal("https")
        .or_else(|| reader.literal("http"))
        .or_else(|| reader.literal("ftp"))
        .or_else(|| reader.literal("irc"))?;
    reader.literal("://")?;
    reader.skip(1, usize::MAX, crate::grammar::url_character)?;
    Some(())
}

// Parse `mailto:` macros with attribute handling.
//
// `mailto:` macros accept `[text,subject,body]`, followed by named attributes.
//
// This is similar to link macros but the `mailto:` is directly specified rather
// than using the `link:` prefix.
pub(super) fn read_mailto_macro<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let span_start = reader.pos;
    let target = reader.capture(|reader| {
        reader.literal("mailto:")?;
        read_email_address(reader)?;
        reader.attempt(|reader| {
            reader.literal("?")?;
            reader.skip(0, usize::MAX, |reader| read_url_path_char(reader))?;
            Some(())
        });
        Some(())
    })?;
    reader.literal("[")?;
    let content_start = reader.pos;
    let content = read_link_macro_content(reader, state)?;
    reader.literal("]")?;
    let span_end = reader.pos;
    reader.check((|| {
        tracing::debug!("Found mailto macro");
        let bm = BlockParsingMetadata {
            substitutions: state.inline_ctx.substitutions,
            ..BlockParsingMetadata::default()
        };
        let ProcessedLinkContent {
            text,
            tooltip,
            metadata,
            macro_attributes,
            subject,
            body,
        } = process_link_content(state, &bm, content_start, &content, true).map_err(|_| {
            tracing::error!("could not process link text");
            "could not process link text"
        })?;
        let target_source =
            Source::from_str_borrowed(target).map_err(|_| "failed to parse mailto target")?;
        Ok(InlineNode::Mailto(Box::new(Mailto {
            text: text.into(),
            tooltip,
            subject: subject.map(Into::into),
            body: body.map(Into::into),
            target: target_source,
            metadata,
            macro_attributes,
            location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
        })))
    })())
}

// Match mailto macro without consuming - for use in negative lookaheads.
// Inlines the url/email_address patterns to avoid action-block processing.
pub(super) fn read_mailto_macro_match(reader: &mut Cursor<'_>) -> Option<()> {
    reader.literal("mailto:")?;
    read_email_address(reader)?;
    reader.attempt(|reader| {
        reader.literal("?")?;
        reader.skip(0, usize::MAX, |reader| read_url_path_char(reader))?;
        Some(())
    });
    reader.literal("[")?;
    reader.skip(0, usize::MAX, |reader| {
        reader.literal("\\]").or_else(|| {
            reader.absent(|reader| reader.literal("]"))?;
            reader.any()?;
            Some(())
        })
    })?;
    reader.literal("]")?;
    Some(())
}

pub(super) fn read_check_autolinks<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader.check(if state.inline_ctx.rules.contains(InlineRules::AUTOLINKS) {
        Ok(())
    } else {
        Err("autolinks suppressed")
    })
}

pub(super) fn read_check_macros<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    let position = reader.pos;
    reader.check({
        if state.inline_ctx.substitutions.enabled(Substitution::Macros)
            && structural_token_allowed(state, Substitution::Macros, position, 1)
            && catalog_macro_allowed(state, position)
        {
            Ok(())
        } else {
            Err("macros disabled")
        }
    })
}

pub(super) fn read_check_index_terms<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    let position = reader.pos;
    reader.check({
        if state.inline_ctx.rules.contains(InlineRules::INDEX_TERMS)
            && state.inline_ctx.substitutions.enabled(Substitution::Macros)
            && structural_token_allowed(state, Substitution::Macros, position, 1)
        {
            Ok(())
        } else {
            Err("index terms suppressed")
        }
    })
}

pub(super) fn read_check_ui_macros<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader.check(
        if state
            .options
            .compatibility_mode
            .ui_macros_enabled(&state.document_attributes)
        {
            Ok(())
        } else {
            Err("UI macros require the experimental attribute in Asciidoctor mode")
        },
    )
}

pub(super) fn read_check_post_replacements<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader.check(
        if state
            .inline_ctx
            .substitutions
            .enabled(Substitution::PostReplacements)
        {
            Ok(())
        } else {
            Err("post_replacements disabled")
        },
    )
}

pub(super) fn read_check_replacements_before_post_replacements<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader.check({
        if state
            .inline_ctx
            .substitutions
            .precedes(Substitution::Replacements, Substitution::PostReplacements)
        {
            Ok(())
        } else {
            Err("replacements do not precede post_replacements")
        }
    })
}

pub(super) fn read_check_hardbreaks<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader.check(
        if state.inline_ctx.rules.contains(InlineRules::HARD_BREAKS) {
            Ok(())
        } else {
            Err("hard breaks disabled")
        },
    )
}

pub(super) fn read_check_quotes<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader.check(
        if state.inline_ctx.substitutions.enabled(Substitution::Quotes) {
            Ok(())
        } else {
            Err("quotes disabled")
        },
    )
}

// A later empty expansion leaves a valid quote body, unlike literal
// adjacent delimiters. Callers also check for their closing delimiter.
pub(super) fn read_empty_quote_content<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    let position = reader.pos;
    reader.check({
        (state
            .inline_ctx
            .substitutions
            .precedes(Substitution::Quotes, Substitution::Attributes)
            && state
                .empty_attribute_offsets
                .binary_search(&position)
                .is_ok())
        .then_some(())
        .ok_or("quote content was already empty")
    })
}

pub(super) fn read_check_catalog_escape<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    let position = reader.pos;
    reader.check(
        catalog_escape_allowed(state, position)
            .then_some(())
            .ok_or("escape belongs to a later substitution"),
    )
}

// This position follows the backslash. An attribute expanded after
// macros cannot introduce an escape for that earlier substitution.
pub(super) fn read_check_macro_escape<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    let position = reader.pos;
    reader.check({
        macro_token_allowed(state, position.saturating_sub(1), 1)
            .then_some(())
            .ok_or("escape introduced after macros")
    })
}

pub(super) fn read_check_quote_markers<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    open: (usize, usize),
    close: (usize, usize),
) -> Option<()> {
    reader.check({
        if structural_token_allowed(state, Substitution::Quotes, open.0, open.1)
            && structural_token_allowed(state, Substitution::Quotes, close.0, close.1)
        {
            Ok(())
        } else {
            Err("formatting markers were introduced after quote substitution")
        }
    })
}

pub(super) fn read_inline_autolink<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<InlineNode<'input>> {
    let span_start = reader.pos;
    let url_info = reader
        .attempt(|reader| {
            reader.literal("<")?;
            let url = read_url(reader, state)?;
            reader.literal(">")?;
            Some((url, true))
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.literal("<")?;
                let url = read_email_address(reader)?;
                reader.literal(">")?;
                Some((Cow::Owned(format!("mailto:{url}")), true))
            })
        })
        .or_else(|| {
            reader.attempt(|reader| {
                let url = read_bare_url(reader, state, false)?;
                Some((url, false))
            })
        })
        .or_else(|| {
            read_email_at_sign_ahead(reader, state)?;
            let url = read_email_address(reader)?;
            Some((Cow::Owned(format!("mailto:{url}")), false))
        })?;
    let span_end = reader.pos;
    reader.check((|| {
        let (url, bracketed) = url_info;
        tracing::debug!("Found autolink inline");
        let interned_url = state.intern_cow(url);
        let url_source =
            Source::from_str_borrowed(interned_url).map_err(|_| "failed to parse autolink URL")?;
        Ok(InlineNode::Autolink(Box::new(Autolink {
            url: url_source,
            bracketed,
            location: state.create_block_location(span_start, span_end, state.inline_ctx.offset),
            hide_uri_scheme: state.document_attributes.contains_key("hide-uri-scheme"),
        })))
    })())
}

// Match inline autolink without consuming - for use in negative lookaheads.
// Uses existing sub-rules (url, bare_url, email_address) for correctness;
// avoids Source::from_str_borrowed and Autolink struct allocation.
pub(super) fn read_inline_autolink_match<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    escaped: bool,
) -> Option<()> {
    reader
        .attempt(|reader| {
            reader.literal("<")?;
            read_url(reader, state)?;
            reader.literal(">")?;
            Some(())
        })
        .or_else(|| {
            reader.attempt(|reader| {
                reader.literal("<")?;
                read_email_address(reader)?;
                reader.literal(">")?;
                Some(())
            })
        })
        .or_else(|| reader.attempt(|reader| read_bare_url(reader, state, escaped).map(|_| ())))
        .or_else(|| {
            read_email_at_sign_ahead(reader, state)?;
            read_email_address(reader)?;
            Some(())
        })
}
