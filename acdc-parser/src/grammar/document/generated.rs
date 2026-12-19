//! Attribute and inline preparation for declarative extension construction.

use std::rc::Rc;

use bumpalo::Bump;

use crate::{
    AttributeValue, BlockMetadata, Content, Error, FootnoteDefinition, Location, Options,
    SourceLocation, TitleSlot, Warning,
    extensions::{BlockBuilder, BuilderAttribute, ExtensionBlock, SourceContext},
    grammar::{
        BlockAttributeMode, ParserState,
        attributes::{ScannedAttribute, valid_attribute_name},
        inline_preprocessor::SourceMap,
    },
};

use super::{
    delimited::DelimitedKind,
    metadata::{self, AttributeBlockForm, ParsedAttributeList},
};

pub(crate) struct Context<'doc, 'a> {
    pub(crate) nesting_limits: crate::NestingLimits,
    pub(crate) source: &'doc SourceContext<'a>,
    pub(crate) footnotes: &'doc [FootnoteDefinition<'a>],
    pub(crate) next_footnote: u32,
}

impl<'a> Context<'_, 'a> {
    pub(crate) fn state(&self, input: &'a str, arena: &'a Bump) -> ParserState<'a> {
        let options = Options::builder()
            .with_compatibility_mode(self.source.mode)
            .with_nesting_limits(self.nesting_limits)
            // Retain generated titles without invoking the original processors.
            .with_extension_registry(crate::extensions::Registry::default())
            .build_with_document_attributes(self.source.attributes.clone());
        let state = ParserState::new(input, arena, Rc::new(options));
        state
            .footnote_tracker
            .borrow_mut()
            .seed(self.footnotes, self.next_footnote);
        state
    }
}

pub(crate) struct Prepared<'a> {
    pub(crate) metadata: BlockMetadata<'a>,
    pub(crate) title: TitleSlot<'a>,
    pub(crate) alt: Option<Content<'a>>,
    pub(crate) explicit_alt: bool,
    pub(crate) warnings: Vec<Warning>,
}

impl<'a> Prepared<'a> {
    fn inherited(metadata: BlockMetadata<'a>, title: TitleSlot<'a>) -> Self {
        Self {
            metadata,
            title,
            alt: None,
            explicit_alt: false,
            warnings: Vec::new(),
        }
    }
}

impl<'a> ParserState<'a> {
    pub(crate) fn prepare_block_output(
        &self,
        builder: &BlockBuilder,
        extension: &mut ExtensionBlock<'a>,
    ) -> Result<Prepared<'a>, Error> {
        let metadata = std::mem::take(&mut extension.metadata);
        let title = std::mem::take(&mut extension.title);
        // The invocation's metadata has already been interpreted in source order.
        let needs_alt = builder.is_image() && metadata.alt_source.is_some();
        if !builder.has_attribute_edits() && !needs_alt {
            return Ok(Prepared::inherited(metadata, title));
        }
        prepare(
            self.arena,
            builder,
            metadata,
            title,
            extension.invocation.location(),
            &extension.location,
            |input| Ok(Self::for_inline_parsing(input, self, self.inline_ctx)),
        )
    }
}

pub(crate) fn prepare<'a>(
    arena: &'a Bump,
    builder: &BlockBuilder,
    mut inherited: BlockMetadata<'a>,
    title: TitleSlot<'a>,
    origin: &SourceLocation,
    location: &Location,
    make_state: impl FnOnce(&'a str) -> Result<ParserState<'a>, Error>,
) -> Result<Prepared<'a>, Error> {
    // A plain edit has no attributes to parse or route. The editor restores
    // the source context after preparation, just as for generated attributes.
    if !builder.has_attribute_edits()
        && !builder.is_image()
        && inherited.alt_source.is_none()
        && inherited.first_source.is_none()
        && inherited == BlockMetadata::default()
    {
        return Ok(Prepared::inherited(BlockMetadata::default(), title));
    }
    let sources: Vec<_> = builder
        .defaults
        .as_deref()
        .into_iter()
        .chain(builder.attributes.iter().map(BuilderAttribute::source))
        .collect();
    if sources.iter().any(|source| source.contains(['\n', '\r'])) {
        return Err(Error::extension(
            origin.clone(),
            "generated attribute lists must fit on one line".into(),
        ));
    }
    let input = arena.alloc_str(&sources.join("\n"));
    let mut state = make_state(input)?;
    let mode = if builder.is_image() {
        BlockAttributeMode::Macro
    } else {
        BlockAttributeMode::Block
    };
    let mut attributes = ParsedAttributeList::default();
    let mut offset = 0;
    if let Some(defaults) = &builder.defaults {
        let source = input.get(..defaults.len()).unwrap_or_default();
        attributes = metadata::parse_block_attribute_list(&mut state, source, 0, mode, 0)?;
        offset = defaults.len() + 1;
    }
    if title.is_present() {
        attributes.title = None;
    }
    if builder.is_image() && inherited.alt_source.is_some() {
        // An authored alt also overrides the first positional image default.
        attributes.metadata.first_source = None;
    }
    // Attribute positions and pending reftext belong to the parsed source.
    // Generated lists have their own input and positions.
    inherited.attribute_positions = None;
    inherited.positional_attributes.clear();
    inherited.reftext_source = None;
    let previous = inherited.clone();
    attributes.overlay_prepared(inherited, state.options.compatibility_mode);
    let mut explicit_alt = builder.unsets.iter().any(|name| name == "alt");
    for attribute in &builder.attributes {
        let source = input
            .get(offset..offset + attribute.source().len())
            .unwrap_or_default();
        let parsed = match attribute {
            BuilderAttribute::List(_) => {
                metadata::parse_block_attribute_list(&mut state, source, offset, mode, 0)?
            }
            BuilderAttribute::Named(name, value) => {
                named_attribute(&mut state, origin, name, value, offset, mode)?
            }
        };
        explicit_alt |=
            parsed.metadata.first_source.is_some() || parsed.metadata.alt_source.is_some();
        attributes.merge(parsed, state.options.compatibility_mode);
        offset += source.len() + 1;
    }
    let explicit_title = attributes.title.is_some();
    let mut prepared = finish(&mut state, builder, attributes, title)?;
    prepared.explicit_alt = explicit_alt;
    for name in &builder.unsets {
        unset(&mut prepared, name);
    }
    prepared.warnings = state.take_inline_warnings();
    for warning in &mut prepared.warnings {
        warning.location = Some(origin.clone());
    }
    if explicit_title && let Some(source) = prepared.title.source() {
        let mut source = source.clone();
        source.location = origin.clone();
        prepared.title =
            std::mem::take(&mut prepared.title).with_source(Some(std::sync::Arc::new(source)));
    }
    remap(&mut prepared, &previous, explicit_title, location, input);
    Ok(prepared)
}

fn named_attribute<'a>(
    state: &mut ParserState<'a>,
    origin: &SourceLocation,
    name: &str,
    value: &AttributeValue<'static>,
    offset: usize,
    mode: BlockAttributeMode,
) -> Result<ParsedAttributeList<'a>, Error> {
    if !valid_attribute_name(name) {
        return Err(Error::extension(
            origin.clone(),
            format!("invalid block attribute name '{name}'"),
        ));
    }
    let name = crate::model::canonical_attribute_name(name);
    if let AttributeValue::String(text) = value {
        return metadata::parse_scanned_attributes(
            state,
            &[ScannedAttribute::literal(name, text)],
            &SourceMap::default(),
            offset,
            mode,
            0,
        );
    }
    let mut parsed = ParsedAttributeList::default();
    parsed
        .metadata
        .attributes
        .set(state.intern_str(name).into(), value.clone());
    parsed.metadata.validate_attributes(&["alt"]).map_err(|_| {
        Error::extension(
            origin.clone(),
            format!("block attribute '{name}' requires text"),
        )
    })?;
    Ok(parsed)
}

fn finish<'a>(
    state: &mut ParserState<'a>,
    builder: &BlockBuilder,
    mut attributes: ParsedAttributeList<'a>,
    inherited_title: TitleSlot<'a>,
) -> Result<Prepared<'a>, Error> {
    if !builder.is_image() {
        let form = if builder.is_verbatim() {
            AttributeBlockForm::Delimited(
                if builder.is_listing() {
                    DelimitedKind::Listing
                } else {
                    DelimitedKind::Literal
                },
                None,
            )
        } else {
            AttributeBlockForm::Paragraph
        };
        metadata::route_block_positions(state, &mut attributes, form);
    }
    let media = builder.is_image().then(|| attributes.metadata.clone());
    let alt = metadata::resolve_block_content_attributes(
        state,
        &mut attributes,
        media.as_ref(),
        builder.is_image(),
    )?;
    let title = attributes
        .title
        .take()
        .map_or(Ok(inherited_title), |source| {
            metadata::resolve_title(state, source, 0)
        })?;
    let mut parsed = metadata::finish_block_parsing_metadata(state, attributes, title, None)?;
    if let Some(media) = media {
        metadata::route_media_positions(
            &mut parsed.metadata,
            &media,
            state.options.compatibility_mode,
            false,
        );
        parsed.metadata.attributes.remove("alt");
    }
    parsed.metadata.first_source = None;
    parsed.metadata.alt_source = None;
    parsed.metadata.move_positional_attributes_to_attributes();
    Ok(Prepared {
        metadata: parsed.metadata,
        title: parsed.title,
        alt,
        explicit_alt: false,
        warnings: Vec::new(),
    })
}

fn unset(prepared: &mut Prepared<'_>, name: &str) {
    match name {
        "id" => {
            prepared.metadata.id = None;
            prepared.metadata.anchors.clear();
        }
        "role" | "roles" => prepared.metadata.roles = crate::TokenAssignment::default(),
        "opts" | "options" => prepared.metadata.options = crate::TokenAssignment::default(),
        "style" => prepared.metadata.style = None,
        "title" => prepared.title = TitleSlot::default(),
        "caption" => prepared.metadata.caption = None,
        "reftext" => prepared.metadata.reftext = None,
        "subs" => prepared.metadata.substitutions = None,
        "attribution" => prepared.metadata.attribution = None,
        "citetitle" => prepared.metadata.citetitle = None,
        "alt" => prepared.alt = None,
        name => {
            prepared.metadata.attributes.remove(name);
        }
    }
}

fn remap<'a>(
    prepared: &mut Prepared<'a>,
    previous: &BlockMetadata<'a>,
    explicit_title: bool,
    origin: &Location,
    input: &'a str,
) {
    let metadata = &mut *prepared.metadata;
    for anchor in metadata.id.as_deref_mut().into_iter().chain(
        metadata
            .extra
            .iter_mut()
            .flat_map(|extra| &mut extra.anchors),
    ) {
        if !previous
            .id
            .as_deref()
            .into_iter()
            .chain(&previous.anchors)
            .any(|old| old == anchor)
        {
            anchor
                .origin
                .remember(input.as_bytes(), anchor.location.absolute_start);
            anchor.location = origin.clone();
        }
    }
    if explicit_title {
        crate::grammar::location_walk::map_generated_locations(
            prepared.title.inlines_mut(),
            input,
            origin,
        );
    }
    let extra = metadata.extra.get_or_insert_with(Default::default);
    for (current, old) in [
        (&mut prepared.alt, &None),
        (&mut metadata.reftext, &previous.reftext),
        (&mut extra.attribution, &previous.attribution),
        (&mut extra.citetitle, &previous.citetitle),
    ] {
        if current != old
            && let Some(content) = current
        {
            crate::grammar::location_walk::map_generated_locations(
                content.inlines_mut(),
                input,
                origin,
            );
        }
    }
    if metadata.caption != previous.caption
        && let Some(crate::Caption::CustomContent(content)) = &mut metadata.caption
    {
        crate::grammar::location_walk::map_generated_locations(
            content.inlines_mut(),
            input,
            origin,
        );
    }
}

pub(crate) fn replace_source<'a>(
    arena: &'a Bump,
    block: &mut crate::Block<'a>,
    source: &'a str,
    context: &Context<'_, 'a>,
    origin: &SourceLocation,
) -> Result<Vec<Warning>, Error> {
    let metadata = block.metadata().cloned().unwrap_or_default();
    let mut state = context.state(source, arena);
    let substitutions = metadata.substitutions.as_ref().map_or_else(
        || crate::model::substitution::SubstitutionPlan::for_mode(context.source.mode),
        |spec| {
            crate::model::substitution::SubstitutionPlan::for_block_spec(spec, context.source.mode)
        },
    );
    let parsing = crate::grammar::helpers::BlockParsingMetadata {
        metadata,
        substitutions,
        ..Default::default()
    };
    let kind = if matches!(block, crate::Block::DelimitedLiteral(_)) {
        DelimitedKind::Literal
    } else {
        DelimitedKind::Listing
    };
    let nodes = if let crate::Block::Paragraph(paragraph) = block {
        paragraph.content =
            (crate::grammar::process_inlines(&mut state, &parsing, 0, source.len(), 0, source)?)
                .into();
        paragraph.source_text = Some(source);
        paragraph.content.inlines_mut()
    } else if let crate::Block::DelimitedListing(crate::Listing(delimited))
    | crate::Block::DelimitedLiteral(crate::Literal(delimited)) = block
    {
        let params = super::delimited::DelimitedParams {
            open_start: 0,
            source_text: source,
            start: 0,
            offset: 0,
            content_start: 0,
            content_end: source.len(),
            end: source.len(),
            open_delim: state.intern_text(&delimited.delimiter),
            close: None,
            content: source,
            kind,
        };
        delimited.body = (super::verbatim::verbatim_inlines(
            &mut state,
            &parsing,
            &mut delimited.metadata,
            &params,
        )?)
        .into();
        delimited.source_text = Some(source);
        delimited.body.inlines_mut()
    } else {
        return Err(Error::extension(
            origin.clone(),
            "source body is unsupported".into(),
        ));
    };
    crate::grammar::location_walk::map_generated_locations(nodes, source, &origin.location);
    let mut warnings = std::mem::take(&mut *state.warnings.borrow_mut()).into_vec();
    for warning in &mut warnings {
        warning.location = Some(origin.clone());
    }
    Ok(warnings)
}
