use super::{
    Audio, Block, BlockAttributeMode, BlockContext, BlockParsingMetadata, Cursor, Direct, Error,
    Image, PageBreak, ParserState, Source, TableOfContents, ThematicBreak, Video,
    attributes::{
        read_attribute_list_content, read_cached_macro_attributes, read_macro_attributes,
    },
    list_steps::read_list_with_continuation,
    merge_macro_metadata,
    prefixes::{read_block_macro_end, read_media_block_ahead_true, read_toc_block_ahead},
    route_media_attributes, style_overrides_block_form, thematic_break_anchors,
    tokens::{read_eol, read_source, read_whitespace},
};

pub(super) fn read_toc<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    start: usize,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
) -> Option<Result<Block<'input>, Error>> {
    reader.ahead(|reader| read_toc_block_ahead(reader, state))?;
    reader.literal("toc::")?;
    let attributes = read_macro_attributes(reader, state)?;
    let end = reader.pos;
    read_block_macro_end(reader)?;
    Some({
        let metadata_from_attributes = attributes.metadata;
        let mut metadata = block_metadata.metadata.clone();
        merge_macro_metadata(
            &mut metadata,
            &metadata_from_attributes,
            state.options.compatibility_mode,
        );
        metadata.move_positional_attributes_to_attributes();
        tracing::debug!("Found Table of Contents block");
        Ok(Block::TableOfContents(TableOfContents {
            metadata,
            location: state.create_location(start + offset, end + offset),
        }))
    })
}

pub(super) fn read_structural_block_boundaries<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    block_metadata: &BlockParsingMetadata<'input>,
) -> Option<()> {
    reader.check({
        if style_overrides_block_form(
            state.options.compatibility_mode,
            block_metadata.metadata.style.as_deref(),
        ) {
            Err("verbatim paragraph style")
        } else {
            Ok(())
        }
    })
}

// Select the media title before parsing macros in a preceding dot-title.
pub(super) fn read_media_block_ahead<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<bool> {
    reader
        .attempt(|reader| {
            reader.ahead(|reader| read_media_block_ahead_true(reader, state))?;
            Some(true)
        })
        .or(Some(false))
}

// Disabled extensions must not update the expected-token diagnostics.
fn read_extensions_enabled<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<()> {
    reader.scan(|_, position| {
        if state.options.extensions.is_some() {
            Some((position, ()))
        } else {
            None
        }
    })
}

fn read_registered_macro_name<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<&'input str> {
    read_extensions_enabled(reader, state)?;
    let name = reader.capture(|reader| {
        reader.character(|c: char| c.is_ascii_alphabetic(), "['a'..='z' | 'A'..='Z']")?;
        reader.skip(0, usize::MAX, |reader| {
            reader.character(
                |c| matches!(c,'a'..='z' | 'A'..='Z' | '0'..='9' | '_' | '-'),
                "['a'..='z' | 'A'..='Z' | '0'..='9' | '_' | '-']",
            )
        })?;
        Some(())
    })?;
    reader.literal("::")?;
    reader.check({
        let context = match state.block_context {
            BlockContext::Document => crate::extensions::MacroContext::Document,
            BlockContext::Compound => crate::extensions::MacroContext::Compound,
        };
        if state
            .options
            .extensions
            .as_ref()
            .and_then(|registry| registry.find(name))
            .is_some_and(|(_, descriptor)| descriptor.contexts.contains(&context))
        {
            Ok(name)
        } else {
            Err("registered block macro")
        }
    })
}

// Like asciidoctor, a target has no whitespace and the line ends at
// the closing bracket; anything else stays ordinary content.
pub(super) fn read_extension_macro_source<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
) -> Option<(&'input str, &'input str, &'input str, usize)> {
    let name = read_registered_macro_name(reader, state)?;
    let target = reader.capture(|reader| {
        reader.skip(0, usize::MAX, |reader| {
            reader.character(
                |c| !matches!(c, '[' | ' ' | '\t' | '\n' | '\r'),
                "[^'[' | ' ' | '\\t' | '\\n' | '\\r']",
            )
        })
    })?;
    reader.literal("[")?;
    let arguments = read_attribute_list_content(reader, state, BlockAttributeMode::Macro)?;
    let end = reader.pos;
    read_block_macro_end(reader)?;
    Some((name, target, arguments, end))
}

pub(super) fn read_extension_macro<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    start: usize,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
) -> Option<Result<Block<'input>, Error>> {
    let source = read_extension_macro_source(reader, state)?;
    Some({
        let (name, target, arguments, end) = source;
        crate::extensions::recognize(
            state,
            name,
            target,
            arguments,
            block_metadata.metadata.clone(),
            block_metadata.title.clone(),
            state.create_block_location(start, end, offset),
        )
    })
}

pub(super) fn read_image<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    start: usize,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
) -> Option<Result<Block<'input>, Error>> {
    read_structural_block_boundaries(reader, state, block_metadata)?;
    reader.ahead(|reader| read_media_block_ahead_true(reader, state))?;
    reader.literal("image::")?;
    let source = read_source(reader, state)?;
    let attributes = read_cached_macro_attributes(reader, state, block_metadata)?;
    let end = reader.pos;
    read_block_macro_end(reader)?;
    Some({
        let metadata_from_attributes = attributes.metadata;
        let title = block_metadata.title.clone();
        let mut metadata = block_metadata.metadata.clone();
        route_media_attributes(
            &mut metadata,
            &metadata_from_attributes,
            state.options.compatibility_mode,
            false,
        );
        let alt = block_metadata.image_alt.clone();
        metadata.alt_source = None;
        metadata.attributes.remove("alt");
        metadata.move_positional_attributes_to_attributes();
        Ok(Block::Image(Box::new(Image {
            title,
            alt,
            source,
            metadata,
            location: state.create_block_location(start, end, offset),
        })))
    })
}

pub(super) fn read_audio<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    start: usize,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
) -> Option<Result<Block<'input>, Error>> {
    reader.ahead(|reader| read_media_block_ahead_true(reader, state))?;
    reader.literal("audio::")?;
    let source = read_source(reader, state)?;
    let attributes = read_cached_macro_attributes(reader, state, block_metadata)?;
    let end = reader.pos;
    read_block_macro_end(reader)?;
    Some({
        let metadata_from_attributes = attributes.metadata;
        let title = block_metadata.title.clone();
        let mut metadata = block_metadata.metadata.clone();
        merge_macro_metadata(
            &mut metadata,
            &metadata_from_attributes,
            state.options.compatibility_mode,
        );
        metadata.first_source = None;
        metadata.move_positional_attributes_to_attributes();
        Ok(Block::Audio(Box::new(Audio {
            title,
            source,
            metadata,
            location: state.create_block_location(start, end, offset),
        })))
    })
}

// Preserve commas until the converter interprets a provider's playlist syntax.
pub(super) fn read_video<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    start: usize,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
) -> Option<Result<Block<'input>, Error>> {
    reader.ahead(|reader| read_media_block_ahead_true(reader, state))?;
    reader.literal("video::")?;
    let target = reader.capture(|reader| {
        reader.until(1, "[^'[' | '\\n' | '\\r']", |bytes| {
            memchr::memchr3(b'[', b'\n', b'\r', bytes)
        })
    })?;
    let attributes = read_cached_macro_attributes(reader, state, block_metadata)?;
    let end = reader.pos;
    read_block_macro_end(reader)?;
    Some((|| {
        let target = state.document_attributes.substitute_attributes(target);
        let source = Source::from_str_borrowed(state.intern_str(&target))?;
        let metadata_from_attributes = attributes.metadata;
        let title = block_metadata.title.clone();
        let mut metadata = block_metadata.metadata.clone();
        route_media_attributes(
            &mut metadata,
            &metadata_from_attributes,
            state.options.compatibility_mode,
            true,
        );
        metadata.move_positional_attributes_to_attributes();
        Ok(Block::Video(Box::new(Video {
            title,
            source,
            metadata,
            location: state.create_block_location(start, end, offset),
        })))
    })())
}

pub(super) fn read_thematic_break_marker(reader: &mut Cursor<'_>) -> Option<()> {
    reader
        .literal("'''")
        .or_else(|| {
            reader.attempt(|reader| {
                // Below are the markdown-style thematic breaks
                reader.literal("---")
            })
        })
        .or_else(|| reader.literal("- - -"))
        .or_else(|| reader.literal("***"))
        .or_else(|| reader.literal("* * *"))
}

pub(super) fn read_thematic_break<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    start: usize,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
) -> Option<Result<Block<'input>, Error>> {
    read_thematic_break_marker(reader)?;
    let span_end = reader.pos;
    Some({
        tracing::debug!("Found thematic break block");
        Ok(Block::ThematicBreak(ThematicBreak {
            anchors: thematic_break_anchors(&block_metadata.metadata),
            title: block_metadata.title.clone(),
            location: state.create_block_location(start, span_end, offset),
        }))
    })
}

pub(super) fn read_page_break<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    start: usize,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
) -> Option<Result<Block<'input>, Error>> {
    reader.literal("<<<")?;
    reader.skip(0, usize::MAX, |reader| reader.literal("<"))?;
    reader.ahead(|reader| {
        reader.skip(0, usize::MAX, |reader| read_whitespace(reader))?;
        reader
            .attempt(|reader| read_eol(reader))
            .or_else(|| reader.absent(crate::cursor::Cursor::any))?;
        Some(())
    })?;
    let span_end = reader.pos;
    Some({
        tracing::debug!("Found page break block");
        let mut metadata = block_metadata.metadata.clone();
        metadata.move_positional_attributes_to_attributes();

        Ok(Block::PageBreak(PageBreak {
            title: block_metadata.title.clone(),
            metadata,
            location: state.create_block_location(start, span_end, offset),
        }))
    })
}

pub(super) fn read_list<'input>(
    reader: &mut Cursor<'input>,
    state: &mut ParserState<'input>,
    start: usize,
    offset: usize,
    block_metadata: &BlockParsingMetadata<'input>,
    direct: Option<&Direct<'input>>,
) -> Option<Result<Block<'input>, Error>> {
    read_list_with_continuation(reader, state, start, offset, block_metadata, true, direct)
}
