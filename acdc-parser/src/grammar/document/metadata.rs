//! Block styles, attributes, anchors, and captions.

use crate::{
    Anchor, AttributeValue, Block, BlockMetadata, CompatibilityMode, Content, DocumentAttributes,
    Error, InlineNode, Location, TitleSlot, Warning, WarningKind,
    ast::BlockRef,
    document_attribute::{AttributeDeclaration, ruby_to_isize},
    grammar::{
        ParserState,
        attributes::{
            AttributeQuote, BlockAttributeMode, ResolvedContentAttribute, ScannedAttribute,
            ShorthandKind, block_attribute_entries, block_attribute_line,
            block_attribute_list_allowed, block_list_style, block_positional_style,
            block_shorthand, decode_anchor_shorthand_reftext, expand_attribute_list,
            scan_block_attribute_list,
        },
        helpers::{
            BlockParsingMetadata, RESERVED_NAMED_ATTRIBUTE_ID, RESERVED_NAMED_ATTRIBUTE_OPTIONS,
            RESERVED_NAMED_ATTRIBUTE_ROLE, RESERVED_NAMED_ATTRIBUTE_SUBS,
        },
        inline_preprocessor::{ProcessedKind, SourceMap},
        inline_processing::{heading_inlines, process_attribute_inlines, process_mapped_inlines},
        state::InlineRules,
    },
    model::{
        AttributePosition, Caption, CaptionKind, PositionalAttribute, SectionLevel, Substitution,
        substitution::{SubstitutionPlan, parse_subs_attribute},
    },
};
use std::{borrow::Cow, collections::BTreeMap, rc::Rc, sync::Arc};

use super::delimited::{DelimitedKind, DelimitedParams, build_delimited_block};

#[derive(Clone, Copy, Debug)]
pub(super) enum AttributeBlockForm<'a> {
    Delimited(DelimitedKind, Option<&'a str>),
    Paragraph,
    NonParagraph,
    Table,
}

/// A block metadata line recognized by the document grammar.
#[derive(Debug)]
pub(super) enum BlockMetadataLine<'input> {
    Anchor(Anchor<'input>),
    Attributes(RawAttributeList<'input>),
    Title {
        source: &'input str,
        start: usize,
        end: usize,
    },
    Comment(MetadataComment<'input>),
    DocumentAttribute(AttributeDeclaration<'input>, Location),
}

#[derive(Clone, Copy, Debug)]
pub(super) struct RawAttributeList<'a> {
    pub(super) source: &'a str,
    pub(super) start: usize,
}

#[derive(Clone, Debug)]
pub(super) enum TitleSource<'a> {
    Dot {
        source: &'a str,
        start: usize,
        end: usize,
    },
    Attribute(ResolvedContentAttribute<'a>),
}

/// Attribute sources stay here until block routing selects the displayed content.
#[derive(Debug, Default)]
pub(super) struct ParsedAttributeList<'a> {
    pub(super) metadata: BlockMetadata<'a>,
    pub(super) title: Option<TitleSource<'a>>,
    pub(super) clears_heading_style: bool,
    quote_sources: QuoteSources<'a>,
    caption_source: Option<ResolvedContentAttribute<'a>>,
}

#[derive(Debug, Default)]
struct QuoteSources<'a> {
    attribution: Option<ResolvedContentAttribute<'a>>,
    citetitle: Option<ResolvedContentAttribute<'a>>,
    // Match sources to the selected slots without duplicating their merge rules.
    positional: BTreeMap<AttributePosition, ResolvedContentAttribute<'a>>,
}

impl<'a> QuoteSources<'a> {
    fn capture_positional(
        &mut self,
        state: &ParserState<'a>,
        attribute: &ScannedAttribute,
        position: AttributePosition,
        location: Option<Location>,
        mode: BlockAttributeMode,
        source_map: &SourceMap,
    ) -> Result<PositionalAttribute<'a>, Error> {
        let value = state.intern_str(&attribute.value);
        if position.slot <= 2 && matches!(mode, BlockAttributeMode::Block) {
            self.positional.insert(
                position,
                attribute.resolve_content(
                    value,
                    source_map,
                    position.list_start,
                    Rc::clone(&state.document_attributes),
                )?,
            );
        }
        Ok(PositionalAttribute {
            position: Some(position),
            value,
            quoted_empty: value.is_empty() && attribute.quote != AttributeQuote::Unquoted,
            location,
        })
    }
}

impl<'a> ParsedAttributeList<'a> {
    /// A registered style chooses its output after the prefix has been parsed.
    /// Keep the authored alt input until we know whether it produced an image.
    pub(super) fn take_style_alt(
        &mut self,
        state: &ParserState<'a>,
        form: AttributeBlockForm<'_>,
    ) -> Option<Box<crate::model::content::PendingContentAttribute<'a>>> {
        self.metadata.alt_source.as_ref()?;
        let AttributeBlockForm::Delimited(kind, _) = form else {
            return None;
        };
        state
            .options
            .extensions
            .as_ref()?
            .raw_style(self.metadata.style.as_deref()?, kind.raw_context()?)?;
        self.metadata.alt_source.take()
    }

    pub(super) fn overlay_prepared(
        &mut self,
        metadata: BlockMetadata<'a>,
        mode: CompatibilityMode,
    ) {
        if metadata.caption.is_some() {
            self.caption_source = None;
        }
        if metadata.attribution.is_some() {
            self.quote_sources.attribution = None;
        }
        if metadata.citetitle.is_some() {
            self.quote_sources.citetitle = None;
        }
        let roles = (!metadata.roles.is_absent()).then(|| metadata.roles.clone());
        let options = (!metadata.options.is_absent()).then(|| metadata.options.clone());
        let context = metadata.source_context.clone();
        let reftext = metadata.reftext.clone();
        self.merge(Self::from_metadata(metadata), mode);
        if let Some(roles) = roles {
            self.metadata.roles = roles;
        }
        if let Some(options) = options {
            self.metadata.options = options;
        }
        if reftext.is_some() {
            self.metadata.reftext = reftext;
            self.metadata.reftext_source = None;
        }
        self.metadata.source_context = context;
    }

    pub(super) fn merge(&mut self, other: Self, mode: CompatibilityMode) {
        merge_attribute_metadata(&mut self.metadata, other.metadata, mode);
        if other.title.is_some() {
            self.title = other.title;
        }
        if other.caption_source.is_some() {
            self.caption_source = other.caption_source;
        }
        if other.quote_sources.attribution.is_some() {
            self.quote_sources.attribution = other.quote_sources.attribution;
        }
        if other.quote_sources.citetitle.is_some() {
            self.quote_sources.citetitle = other.quote_sources.citetitle;
        }
        self.quote_sources
            .positional
            .extend(other.quote_sources.positional);
        self.quote_sources.positional.retain(|position, _| {
            self.metadata
                .positional_attributes
                .iter()
                .any(|slot| slot.position == Some(*position))
        });
    }

    pub(super) fn from_metadata(metadata: BlockMetadata<'a>) -> Self {
        Self {
            metadata,
            ..Self::default()
        }
    }

    fn finish(
        mut self,
        state: &mut ParserState<'a>,
        mode: BlockAttributeMode,
    ) -> Result<Self, Error> {
        if state.options.compatibility_mode == CompatibilityMode::Draft {
            unique(&mut self.metadata.roles);
            unique(&mut self.metadata.options);
        }
        if matches!(mode, BlockAttributeMode::Macro) {
            resolve_quote_content(state, &mut self.metadata, &mut self.quote_sources, mode)?;
            resolve_caption_content(state, &mut self.metadata, &mut self.caption_source, mode)?;
        }
        Ok(self)
    }
}

pub(super) fn resolve_title<'a>(
    state: &mut ParserState<'a>,
    source: TitleSource<'a>,
    offset: usize,
) -> Result<TitleSlot<'a>, Error> {
    let retained = retain_metadata_title(state, &source, offset);
    let (inlines, natural) = match source {
        TitleSource::Dot { source, start, end } => heading_inlines(
            state,
            &BlockParsingMetadata::new(state.options.compatibility_mode),
            start,
            end,
            offset,
            source,
        )?,
        TitleSource::Attribute(source)
            if state.options.compatibility_mode == CompatibilityMode::Draft
                && source.quote != AttributeQuote::Single =>
        {
            (literal_attribute_inlines(state, &source), source.text)
        }
        TitleSource::Attribute(source) => (process_attribute_inlines(state, &source)?, source.text),
    };
    Ok(TitleSlot::block(inlines, natural).with_source(retained))
}

fn retain_metadata_title<'a>(
    state: &ParserState<'a>,
    source: &TitleSource<'a>,
    offset: usize,
) -> Option<Arc<crate::extensions::TitleSource<'a>>> {
    state.options.extensions.as_ref()?;
    let (raw, location, substitutions, attributes) = match source {
        TitleSource::Dot { source, start, end } => (
            *source,
            state.create_block_location(*start, *end, offset),
            SubstitutionPlan::for_mode(state.options.compatibility_mode),
            state.document_attributes.as_ref(),
        ),
        TitleSource::Attribute(source) => {
            let substitutions = if state.options.compatibility_mode == CompatibilityMode::Draft
                && source.quote != AttributeQuote::Single
            {
                SubstitutionPlan::only(Substitution::SpecialChars)
            } else {
                SubstitutionPlan::for_attribute(state.options.compatibility_mode)
            };
            (
                state
                    .source_slice(source.source_range.clone())
                    .unwrap_or(source.text),
                state.create_block_location(source.source_range.start, source.source_range.end, 0),
                substitutions,
                source.attributes.as_ref(),
            )
        }
    };
    Some(Arc::new(crate::extensions::TitleSource {
        source: raw,
        substitutions: substitutions.stages(),
        attributes: attributes.clone(),
        location: state.create_error_source_location(location),
    }))
}

pub(super) fn retain_heading_title<'a>(
    state: &ParserState<'a>,
    source: &'a str,
    location: impl FnOnce() -> Location,
    substitutions: SubstitutionPlan,
) -> Option<Arc<crate::extensions::TitleSource<'a>>> {
    state.options.extensions.as_ref()?;
    Some(Arc::new(crate::extensions::TitleSource {
        source,
        substitutions: substitutions.stages(),
        attributes: state.document_attributes.as_ref().clone(),
        location: state.create_error_source_location(location()),
    }))
}

fn literal_attribute_inlines<'a>(
    state: &ParserState<'a>,
    source: &ResolvedContentAttribute<'a>,
) -> Vec<InlineNode<'a>> {
    if source.text.is_empty() {
        Vec::new()
    } else {
        vec![InlineNode::raw(crate::Raw {
            metadata: None,
            content: source.text.into(),
            location: state.create_block_location(
                source.source_range.start,
                source.source_range.end,
                0,
            ),
            subs: vec![Substitution::SpecialChars],
        })]
    }
}

fn unique(values: &mut crate::TokenAssignment<'_>) {
    if values.as_slice().len() < 2 {
        return;
    }
    let mut seen = std::collections::HashSet::new();
    values.retain(|value| seen.insert(value.clone()));
}

/// Metadata accepted where title and document-attribute lines are not allowed.
#[derive(Debug)]
pub(super) enum AttributeOrAnchorLine<'input> {
    Anchor(Anchor<'input>),
    Attributes(Box<ParsedAttributeList<'input>>),
}

/// Resolve the block caption after parsing its content. An attribute inside an
/// example can change that example's caption, as in asciidoctor. Caption numbers
/// are assigned after the document is complete.
pub(super) fn assign_block_caption<'input>(state: &ParserState<'input>, block: &mut Block<'input>) {
    if let Some(metadata) = block.metadata_mut().and_then(BlockMetadata::existing_mut) {
        metadata.alt_source = None;
    }
    let Some(kind) = CaptionKind::for_block(BlockRef::from(&*block)) else {
        return;
    };
    if let Some(metadata) = block.metadata_mut() {
        let caption = Caption::resolve(metadata, &state.document_attributes, kind);
        metadata.caption = Some(caption);
    }
}

pub(crate) fn order_block_prefix_events(mut blocks: Vec<Block<'_>>) -> Vec<Block<'_>> {
    let mut has_rejected = false;
    let needs_ordering = blocks.iter().any(|block| {
        if let Block::Comment(comment) = block {
            return comment.prefix_events.is_some();
        }
        if let Block::DocumentAttribute(attribute) = block {
            has_rejected |= !attribute.is_accepted();
            return false;
        }
        block.metadata().is_some_and(BlockMetadata::needs_ordering)
    });
    if !needs_ordering {
        if has_rejected {
            blocks.retain(|block| {
                !matches!(block, Block::DocumentAttribute(attribute) if !attribute.is_accepted())
            });
        }
        // Only trim vectors that have grown beyond the initial small buffer.
        if blocks.capacity() > 4 {
            blocks.shrink_to_fit();
        }
        return blocks;
    }

    let mut ordered = Vec::with_capacity(blocks.len());
    for mut block in blocks {
        if matches!(&block, Block::DocumentAttribute(attribute) if !attribute.is_accepted()) {
            continue;
        }
        if let Block::Comment(comment) = &mut block {
            ordered.extend(
                comment
                    .prefix_events
                    .take()
                    .map_or_else(Vec::new, |events| events.into_blocks()),
            );
        }
        if let Some(metadata) = block.metadata_mut() {
            ordered.extend(metadata.take_prefix_events());
            if metadata.drop_line {
                continue;
            }
        }
        ordered.push(block);
    }
    ordered.shrink_to_fit();
    ordered
}

pub(super) fn push_metadata_anchor<'a>(
    state: &ParserState<'a>,
    metadata: &mut BlockMetadata<'a>,
    mut anchor: Anchor<'a>,
) -> Result<(), Error> {
    if let Some(source) = anchor.reftext_source {
        anchor.reftext_source = Some(crate::grammar::reference_text::refresh_block_anchor(
            state, source,
        )?);
    }
    // A later anchor label replaces named reftext; an ID alone does not.
    if anchor.reftext_source.is_some() && metadata.reftext_source.is_some() {
        metadata.reftext_source = anchor.reftext_source.take();
    } else if anchor.reftext_source.is_none() && metadata.reftext_source.is_none() {
        metadata.reftext_source = metadata
            .anchors
            .last_mut()
            .and_then(|previous| previous.reftext_source.take());
    }
    // A later block anchor overrides an earlier named ID.
    metadata.id = None;
    metadata.anchors.push(anchor);
    Ok(())
}

/// Thematic breaks keep the selected ID and reference text on one anchor.
pub(super) fn thematic_break_anchors<'a>(metadata: &BlockMetadata<'a>) -> Vec<Anchor<'a>> {
    let mut anchors = metadata.anchors.clone();
    anchors.extend(metadata.id.as_deref().cloned());
    if let Some(primary) = anchors.last_mut()
        && metadata.reftext.is_some()
    {
        primary.xreflabel.clone_from(&metadata.reftext);
        primary.reftext_source = metadata.reftext_source;
    }
    anchors
}

fn merge_attribute_metadata<'input>(
    metadata: &mut BlockMetadata<'input>,
    mut attribute_metadata: BlockMetadata<'input>,
    mode: CompatibilityMode,
) {
    // A single attribute list usually has no prior metadata to merge with.
    // Move its allocations intact. Keep the normal overlay for positional
    // holes (their meaning depends on the mode) and prepared metadata.
    if metadata.is_default()
        && !attribute_metadata.is_default()
        && attribute_metadata.retained_positional_attributes.is_none()
        && attribute_metadata
            .positional_attributes
            .iter()
            .all(|slot| !slot.value.is_empty())
        && attribute_metadata.source_context.is_none()
        && attribute_metadata.reftext.is_none()
        && attribute_metadata.location.is_none()
    {
        if mode == CompatibilityMode::Draft {
            unique(&mut attribute_metadata.roles);
            unique(&mut attribute_metadata.options);
        }
        attribute_metadata.positional_attributes.shrink_to_fit();
        *metadata = attribute_metadata;
        return;
    }
    metadata.overlay_positional_attributes(&attribute_metadata, mode);
    metadata.append_prefix_events(attribute_metadata.take_prefix_events());
    if mode == CompatibilityMode::Asciidoctor
        && attribute_metadata
            .attribute_positions
            .as_ref()
            .is_some_and(|positions| positions.named.contains_key("role"))
    {
        metadata.roles.clear();
    }
    if let Some(positions) = attribute_metadata.attribute_positions.take() {
        let target = metadata
            .attribute_positions
            .get_or_insert_with(Default::default);
        if positions.first.is_some() {
            target.first = positions.first;
        }
        target.named.extend(positions.named);
    }
    let attribute_metadata = attribute_metadata.into_fields();
    if let Some(extra) = attribute_metadata.extra {
        metadata.anchors.extend(extra.anchors);
        if extra.substitutions.is_some() {
            metadata.substitutions = extra.substitutions;
        }
        if extra.attribution.is_some() {
            metadata.attribution = extra.attribution;
        }
        if extra.citetitle.is_some() {
            metadata.citetitle = extra.citetitle;
        }
    }
    if attribute_metadata.reftext_source.is_some() {
        metadata.reftext_source = attribute_metadata.reftext_source;
        metadata.reftext = attribute_metadata.reftext;
    }
    if attribute_metadata.id.is_some() {
        metadata.id = attribute_metadata.id;
    }
    if attribute_metadata.style.is_some() {
        metadata.style = attribute_metadata.style;
    }
    metadata.roles.append(attribute_metadata.roles);
    metadata.options.append(attribute_metadata.options);
    if mode == CompatibilityMode::Draft {
        unique(&mut metadata.roles);
        unique(&mut metadata.options);
    }
    for (name, value) in attribute_metadata.attributes.iter() {
        metadata.attributes.set(name.clone(), value.clone());
    }
    if attribute_metadata.first_source.is_some() {
        metadata.first_source = attribute_metadata.first_source;
    }
    if attribute_metadata.alt_source.is_some() {
        metadata.alt_source = attribute_metadata.alt_source;
    }
    if attribute_metadata.caption.is_some() {
        metadata.caption = attribute_metadata.caption;
    }
}

pub(super) fn merge_macro_metadata<'a>(
    metadata: &mut BlockMetadata<'a>,
    attributes: &BlockMetadata<'a>,
    mode: CompatibilityMode,
) {
    merge_attribute_metadata(metadata, attributes.clone(), mode);
}

pub(super) fn media_attributes_ahead<'input>(
    state: &ParserState<'input>,
    line_start: usize,
    offset: usize,
) -> Option<RawAttributeList<'input>> {
    let line = state.source_tail(line_start + offset)?.lines().next()?;
    let start = line.find('[')? + 1;
    let end = line.rfind(']')?;
    let source = line.get(start..end)?;
    if !block_attribute_list_allowed(
        source,
        &state.document_attributes,
        state.options.compatibility_mode,
        BlockAttributeMode::Macro,
    ) {
        return None;
    }
    Some(RawAttributeList {
        source,
        start: line_start + start,
    })
}

pub(super) fn finish_block_parsing_metadata<'input>(
    state: &mut ParserState<'input>,
    attributes: ParsedAttributeList<'input>,
    title: TitleSlot<'input>,
    parent_section_level: Option<SectionLevel>,
) -> Result<BlockParsingMetadata<'input>, Error> {
    let ParsedAttributeList {
        mut metadata,
        mut quote_sources,
        mut caption_source,
        ..
    } = attributes;
    metadata.source_context = crate::extensions::SourceContext::capture(state);
    crate::grammar::reference_text::resolve_metadata(state, &mut metadata)?;
    let discrete = matches!(metadata.style.as_deref(), Some("discrete" | "float"));
    let substitutions = metadata.substitutions.as_ref().map_or_else(
        || SubstitutionPlan::for_mode(state.options.compatibility_mode),
        |spec| SubstitutionPlan::for_block_spec(spec, state.options.compatibility_mode),
    );
    let hardbreaks = substitutions.enabled(Substitution::PostReplacements)
        && (state.hardbreaks || metadata.options.contains("hardbreaks"));
    resolve_caption_content(
        state,
        &mut metadata,
        &mut caption_source,
        BlockAttributeMode::Block,
    )?;
    resolve_quote_content(
        state,
        &mut metadata,
        &mut quote_sources,
        BlockAttributeMode::Block,
    )?;
    Ok(BlockParsingMetadata {
        metadata,
        title,
        parent_section_level,
        substitutions,
        hardbreaks,
        discrete,
        media_attributes: None,
        image_alt: None,
    })
}

pub(super) fn select_heading_style<'a>(
    positional: Option<&'a str>,
    selected: Option<&'a str>,
    mode: CompatibilityMode,
) -> Option<&'a str> {
    // Asciidoctor uses the first positional value to classify headings; named
    // style attributes do not change section boundaries or discrete headings.
    match mode {
        CompatibilityMode::Asciidoctor => positional,
        CompatibilityMode::Draft => selected,
    }
}

/// Metadata that can change the parent of an upcoming heading.
pub(crate) enum HeadingMetadata<'a> {
    Attributes(&'a str),
    Entry(AttributeDeclaration<'a>),
    Other,
}

pub(super) struct HeadingPreview {
    pub(super) style: HeadingStyle,
    pub(super) offset: isize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct HeadingStyle {
    pub(super) discrete: bool,
    titled: bool,
}

impl HeadingStyle {
    pub(crate) fn starts_body(self) -> bool {
        self.discrete || self.titled
    }

    pub(crate) fn observe(
        &mut self,
        line: &str,
        attributes: &DocumentAttributes<'_>,
        mode: CompatibilityMode,
    ) {
        let Some(source) = block_attribute_line(line, attributes, mode) else {
            return;
        };
        if source.starts_with('[')
            && (mode == CompatibilityMode::Asciidoctor || source.starts_with("[["))
        {
            return;
        }
        let expanded = expand_attribute_list(source, attributes, mode);
        let attributes = scan_block_attribute_list(&expanded.text, mode, BlockAttributeMode::Block);
        self.titled |= attributes
            .iter()
            .any(|a| a.name.as_deref() == Some("title") && !a.is_ignored(mode));
        if clears_heading_style(&attributes, mode) {
            self.discrete = false;
        } else {
            let positional = attributes
                .first()
                .and_then(|a| block_positional_style(a, mode));
            if let Some(style) =
                select_heading_style(positional, block_list_style(&attributes, mode), mode)
            {
                self.discrete = matches!(style, "discrete" | "float");
            }
        }
    }
}

// Read assignments and styles in source order without registering any
// inline content. A later assignment must not change an earlier style.
pub(super) fn preview_heading<'a>(
    state: &mut ParserState<'a>,
    lines: &[HeadingMetadata<'a>],
    in_header: bool,
) -> HeadingPreview {
    let mode = state.options.compatibility_mode;
    let mut preview = DocumentAttributes::preview(&mut state.document_attributes);
    let mut style = HeadingStyle::default();
    // Asciidoctor offsets already come from the reader. Stop at the last
    // style or Draft offset that can depend on an earlier entry.
    let end = lines.iter().rposition(|line| match line {
        HeadingMetadata::Attributes(_) => true,
        HeadingMetadata::Entry(entry) => {
            mode == CompatibilityMode::Draft && entry.attribute_name() == "leveloffset"
        }
        HeadingMetadata::Other => false,
    });
    for line in lines.iter().take(end.map_or(0, |index| index + 1)) {
        match line {
            HeadingMetadata::Entry(entry) => {
                let key = entry.attribute_name();
                let locked = state
                    .nested_parent_attributes
                    .as_ref()
                    .is_some_and(|parent| parent.locks_nested_attribute(&key));
                let value = entry.resolve_value(&key, preview.attributes(), mode).0;
                preview.assign(key, value, in_header, locked);
            }
            HeadingMetadata::Attributes(raw) => {
                style.observe(raw, preview.attributes(), mode);
            }
            HeadingMetadata::Other => {}
        }
    }
    let offset = preview
        .attributes()
        .text("leveloffset")
        .map_or(0, ruby_to_isize);
    HeadingPreview { style, offset }
}

// In Asciidoctor mode [,foo] and [""] replace the first positional
// value. An empty list, a named attribute, or shorthand leaves it alone.
fn clears_heading_style(attributes: &[ScannedAttribute], mode: CompatibilityMode) -> bool {
    mode == CompatibilityMode::Asciidoctor
        && attributes.first().is_some_and(|first| {
            first.name.is_none()
                && first.value.is_empty()
                && (attributes.len() > 1 || !first.is_empty_slot())
        })
}

fn apply_block_style<'input>(
    state: &ParserState<'input>,
    metadata: &mut BlockMetadata<'input>,
    attribute: &ScannedAttribute,
    source_map: &SourceMap,
    content_start: usize,
    offset: usize,
) -> Result<(), Error> {
    let value = state.intern_str(&attribute.value);
    for part in block_shorthand(value, attribute.quote, state.options.compatibility_mode) {
        let text = &value[part.range.clone()];
        match part.kind {
            ShorthandKind::Style => metadata.style = Some(text.into()),
            ShorthandKind::Id => {
                let range = attribute.source_range(source_map, part.range)?;
                metadata.id = Some(Box::new(Anchor {
                    id: text.into(),
                    location: state.create_block_location(
                        content_start + range.start,
                        content_start + range.end,
                        offset,
                    ),
                    ..Anchor::default()
                }));
            }
            ShorthandKind::Role => metadata.roles.push(text),
            ShorthandKind::Option => metadata.options.push(text),
            ShorthandKind::Reftext => {
                let value = state.intern_str(&decode_anchor_shorthand_reftext(text));
                let source = attribute.resolve_content_range(
                    value,
                    part.range,
                    source_map,
                    content_start + offset,
                    Rc::clone(&state.document_attributes),
                )?;
                metadata.reftext_source =
                    Some(crate::grammar::reference_text::capture_block(state, source));
            }
        }
    }
    Ok(())
}

fn positional_wins(
    metadata: &BlockMetadata<'_>,
    position: Option<AttributePosition>,
    name: &str,
    mode: CompatibilityMode,
    media: bool,
) -> bool {
    // Asciidoctor rekeys ordinary blocks after named entries, but assigns macro
    // fields in source order. Draft uses source order for both.
    if mode == CompatibilityMode::Asciidoctor && !media {
        return true;
    }
    metadata
        .attribute_positions
        .as_ref()
        .and_then(|positions| positions.named.get(name))
        .is_none_or(|named| position.is_none_or(|position| position > *named))
}

pub(super) fn route_media_attributes<'a>(
    metadata: &mut BlockMetadata<'a>,
    attributes: &BlockMetadata<'a>,
    mode: CompatibilityMode,
    video: bool,
) {
    merge_macro_metadata(metadata, attributes, mode);
    route_media_positions(metadata, attributes, mode, video);
}

pub(super) fn route_media_positions<'a>(
    metadata: &mut BlockMetadata<'a>,
    attributes: &BlockMetadata<'a>,
    mode: CompatibilityMode,
    video: bool,
) {
    let selected = if mode == CompatibilityMode::Draft {
        &*metadata
    } else {
        attributes
    };
    let first = selected.first_source.clone();
    let first_position = selected
        .attribute_positions
        .as_ref()
        .and_then(|positions| positions.first);
    for (slot, name) in ["width", "height"].into_iter().enumerate() {
        let aggregated = metadata.take_next_positional_attribute();
        let attribute = if mode == CompatibilityMode::Draft {
            aggregated
        } else {
            attributes.positional_attributes.get(slot).cloned()
        };
        if let Some(attribute) = attribute.filter(|attribute| {
            !attribute.value.is_empty()
                || (mode == CompatibilityMode::Asciidoctor && attribute.quoted_empty)
        }) && positional_wins(metadata, attribute.position, name, mode, true)
        {
            metadata.attributes.set(name.into(), attribute.value.into());
        }
    }
    if video
        && let Some(first) = first
        && positional_wins(metadata, first_position, "poster", mode, true)
    {
        metadata
            .attributes
            .set("poster".into(), first.source.into());
    }
    metadata.style = None;
    metadata.first_source = None;
}

pub(super) fn route_block_positions<'a>(
    state: &ParserState<'a>,
    attributes: &mut ParsedAttributeList<'a>,
    form: AttributeBlockForm<'a>,
) {
    let metadata = &mut attributes.metadata;
    let (source, quote) = match form {
        AttributeBlockForm::Delimited(DelimitedKind::Listing, language) => {
            if let Some(language) = language {
                // A fence supplies its language without rekeying preceding positions.
                metadata.style = Some("source".into());
                extract_source_attributes(state, metadata, Some(language));
                return;
            } else if metadata.style.is_none() && metadata.positional_attribute(0).is_some() {
                metadata.style = Some("source".into());
            }
            (metadata.style.as_deref() == Some("source"), false)
        }
        AttributeBlockForm::Delimited(DelimitedKind::Literal, _) => {
            (metadata.style.as_deref() == Some("source"), false)
        }
        AttributeBlockForm::Delimited(DelimitedKind::Quote, _) => (false, true),
        AttributeBlockForm::Delimited(DelimitedKind::Open, _) | AttributeBlockForm::Paragraph => (
            metadata.style.as_deref() == Some("source"),
            matches!(metadata.style.as_deref(), Some("quote" | "verse")),
        ),
        AttributeBlockForm::NonParagraph => (
            metadata.style.as_deref() == Some("source"),
            metadata.style.as_deref() == Some("verse"),
        ),
        AttributeBlockForm::Delimited(_, _) | AttributeBlockForm::Table => (false, false),
    };
    if source {
        extract_source_attributes(state, metadata, None);
    }
    if quote {
        extract_quote_attributes(
            metadata,
            &mut attributes.quote_sources,
            state.options.compatibility_mode,
        );
    }
}

fn ensure_positional_slot(metadata: &mut BlockMetadata<'_>, slot: usize) {
    // The usual source block supplies just a language. Avoid keeping
    // three extra slots (each includes a location) for that one value.
    let slots = &mut metadata.positional_attributes;
    if slots.is_empty() {
        slots.reserve_exact(slot);
    }
    slots.resize(slot, PositionalAttribute::default());
}

fn extract_source_attributes<'a>(
    state: &ParserState<'a>,
    metadata: &mut BlockMetadata<'a>,
    fence_language: Option<&'a str>,
) {
    if metadata.style.as_deref() != Some("source") {
        return;
    }

    if let Some(language) = fence_language {
        metadata.attributes.set("language".into(), language.into());
    } else {
        for (slot, name) in [(0, "language"), (1, "linenums")] {
            if let Some(attribute) = metadata
                .positional_attributes
                .get(slot)
                .filter(|attribute| {
                    !attribute.value.is_empty()
                        || (state.options.compatibility_mode == CompatibilityMode::Asciidoctor
                            && attribute.quoted_empty)
                })
                && positional_wins(
                    metadata,
                    attribute.position,
                    name,
                    state.options.compatibility_mode,
                    false,
                )
            {
                let value = attribute.value;
                metadata.attributes.set(name.into(), value.into());
            }
        }
    }
    if !metadata.attributes.contains_key("linenums")
        && (metadata.options.contains("linenums")
            || state
                .document_attributes
                .contains_key("source-linenums-option"))
    {
        metadata
            .attributes
            .set("linenums".into(), AttributeValue::String(Cow::Borrowed("")));
    }
    if !metadata.options.contains("nowrap")
        && state.document_attributes.is_explicit("prewrap")
        && state.document_attributes.get("prewrap").is_none()
    {
        metadata.options.push("nowrap");
    }
}

fn store_named_block_attribute<'input>(
    state: &mut ParserState<'input>,
    metadata: &mut BlockMetadata<'input>,
    name: &'input str,
    value: &'input str,
    location: Option<Location>,
) {
    match name {
        "title" => {}
        RESERVED_NAMED_ATTRIBUTE_ID => {
            metadata.id = Some(Box::new(Anchor {
                id: value.into(),
                location: location.unwrap_or_default(),
                ..Anchor::default()
            }));
        }
        RESERVED_NAMED_ATTRIBUTE_ROLE | "roles" => {
            if state.options.compatibility_mode == CompatibilityMode::Asciidoctor {
                metadata.roles.clear();
            }
            metadata.roles.extend(crate::model::split_tokens(value));
            if state.options.compatibility_mode == CompatibilityMode::Draft {
                unique(&mut metadata.roles);
            }
        }
        RESERVED_NAMED_ATTRIBUTE_OPTIONS | "options" => {
            if state.options.compatibility_mode == CompatibilityMode::Draft {
                metadata.options.extend(
                    value
                        .split(|c: char| c == ',' || crate::model::is_token_separator(c))
                        .filter(|value| !value.is_empty()),
                );
                unique(&mut metadata.options);
            } else {
                let value = if value.contains(',') && value.contains(' ') {
                    state.intern_str(&value.replace(' ', ""))
                } else {
                    value
                };
                metadata
                    .options
                    .extend(value.split(',').filter(|value| !value.is_empty()));
            }
        }
        "style" => metadata.style = Some(value.into()),
        RESERVED_NAMED_ATTRIBUTE_SUBS => {
            let spec = parse_subs_attribute(value);
            for entry in spec.unsupported_entries() {
                state.add_warning(Warning::new(
                    WarningKind::ContentRecovery {
                        message: format!("Unsupported block substitution '{entry}' in subs=. The entry is preserved, but its effect is ignored.").into(),
                    },
                    location.clone().map(|location| state.create_error_source_location(location)),
                ));
            }
            metadata.substitutions = Some(spec);
        }
        _ => {
            metadata.attributes.set(
                Cow::Borrowed(name),
                AttributeValue::String(Cow::Borrowed(value)),
            );
        }
    }
}

fn record_attribute_position<'a>(
    metadata: &mut BlockMetadata<'a>,
    name: Option<&'a str>,
    position: AttributePosition,
) {
    if let Some(name) = name {
        metadata
            .attribute_positions
            .get_or_insert_with(Default::default)
            .named
            .insert(name, position);
    } else if position.slot == 0 && metadata.first_source.is_some() {
        metadata
            .attribute_positions
            .get_or_insert_with(Default::default)
            .first = Some(position);
    }
}

pub(super) fn parse_block_attribute_list<'input>(
    state: &mut ParserState<'input>,
    source: &'input str,
    content_start: usize,
    mode: BlockAttributeMode,
    offset: usize,
) -> Result<ParsedAttributeList<'input>, Error> {
    let expanded = expand_attribute_list(
        source,
        &state.document_attributes,
        state.options.compatibility_mode,
    );
    let scanned = scan_block_attribute_list(&expanded.text, state.options.compatibility_mode, mode);
    parse_scanned_attributes(
        state,
        &scanned,
        &expanded.source_map,
        content_start,
        mode,
        offset,
    )
}

pub(super) fn parse_scanned_attributes<'input>(
    state: &mut ParserState<'input>,
    scanned: &[ScannedAttribute],
    source_map: &SourceMap,
    content_start: usize,
    mode: BlockAttributeMode,
    offset: usize,
) -> Result<ParsedAttributeList<'input>, Error> {
    let mut parsed = ParsedAttributeList {
        clears_heading_style: clears_heading_style(scanned, state.options.compatibility_mode),
        ..ParsedAttributeList::default()
    };
    for (slot, attribute) in
        block_attribute_entries(scanned, state.options.compatibility_mode, mode)
    {
        if attribute.is_ignored(state.options.compatibility_mode) {
            continue;
        }
        let name = attribute
            .canonical_name()
            .map(|name| state.intern_str(name));
        let position = AttributePosition {
            list_start: content_start + offset,
            slot,
        };
        let span = attribute.source_range(source_map, 0..attribute.value.len())?;
        let location = Some(state.create_block_location(
            content_start + span.start,
            content_start + span.end,
            offset,
        ));

        if name == Some("alt") {
            let value = state.intern_str(&attribute.value);
            record_attribute_position(&mut parsed.metadata, name, position);
            let value_source = attribute.resolve_content(
                value,
                source_map,
                content_start + offset,
                Rc::clone(&state.document_attributes),
            )?;
            let pending = capture_content_input(state, value_source, mode);
            parsed.metadata.attributes.set("alt".into(), value.into());
            parsed.metadata.alt_source = Some(Box::new(pending));
            continue;
        }
        if let Some(name @ ("title" | "attribution" | "citetitle" | "caption" | "reftext")) = name {
            let value = state.intern_str(&attribute.value);
            let source = attribute.resolve_content(
                value,
                source_map,
                content_start + offset,
                Rc::clone(&state.document_attributes),
            )?;
            match name {
                "attribution" => parsed.quote_sources.attribution = Some(source),
                "citetitle" => parsed.quote_sources.citetitle = Some(source),
                "caption" => parsed.caption_source = Some(source),
                "reftext" => {
                    parsed.metadata.reftext_source =
                        Some(crate::grammar::reference_text::capture_named(state, source));
                }
                _ => parsed.title = Some(TitleSource::Attribute(source)),
            }
        } else if let Some(name) = name {
            let value = state.intern_str(&attribute.value);
            store_named_block_attribute(state, &mut parsed.metadata, name, value, location);
        } else if slot == 0 {
            store_first_block_slot(
                state,
                &mut parsed.metadata,
                attribute,
                mode,
                content_start,
                offset,
                source_map,
            )?;
        } else {
            ensure_positional_slot(&mut parsed.metadata, slot);
            if let Some(positional) = parsed.metadata.positional_attributes.get_mut(slot - 1) {
                *positional = parsed
                    .quote_sources
                    .capture_positional(state, attribute, position, location, mode, source_map)?;
            }
        }
        record_attribute_position(&mut parsed.metadata, name, position);
    }

    parsed.finish(state, mode)
}

fn store_first_block_slot<'a>(
    state: &ParserState<'a>,
    metadata: &mut BlockMetadata<'a>,
    attribute: &ScannedAttribute,
    mode: BlockAttributeMode,
    content_start: usize,
    offset: usize,
    source_map: &SourceMap,
) -> Result<(), Error> {
    let value = state.intern_str(&attribute.value);
    match mode {
        BlockAttributeMode::Block => {
            apply_block_style(
                state,
                metadata,
                attribute,
                source_map,
                content_start,
                offset,
            )?;
            if let Some(part) =
                block_shorthand(value, attribute.quote, state.options.compatibility_mode)
                    .into_iter()
                    .find(|part| matches!(part.kind, ShorthandKind::Style))
            {
                let span = attribute.source_range(source_map, part.range.clone())?;
                let mut source = attribute.resolve_content(
                    value,
                    source_map,
                    content_start + offset,
                    Rc::clone(&state.document_attributes),
                )?;
                source.text = &value[part.range.clone()];
                source.source_map =
                    SourceMap::default().with_origin(source.source_map, part.range.start);
                source.source_range =
                    content_start + offset + span.start..content_start + offset + span.end;
                metadata.first_source = Some(Box::new(capture_content_input(state, source, mode)));
            }
            Ok(())
        }
        BlockAttributeMode::Macro
            if !value.is_empty() || attribute.quote != AttributeQuote::Unquoted =>
        {
            metadata.style = Some(value.into());
            let source = attribute.resolve_content(
                value,
                source_map,
                content_start + offset,
                Rc::clone(&state.document_attributes),
            )?;
            metadata.first_source = Some(Box::new(capture_content_input(state, source, mode)));
            Ok(())
        }
        BlockAttributeMode::Macro => Ok(()),
    }
}

fn extract_quote_attributes<'a>(
    metadata: &mut BlockMetadata<'a>,
    sources: &mut QuoteSources<'a>,
    mode: CompatibilityMode,
) {
    for name in ["attribution", "citetitle"] {
        if let Some(attribute) = metadata.take_next_positional_attribute().filter(|value| {
            (!value.value.is_empty()
                || (mode == CompatibilityMode::Asciidoctor && value.quoted_empty))
                && positional_wins(metadata, value.position, name, mode, false)
        }) {
            let source = attribute
                .position
                .and_then(|position| sources.positional.remove(&position));
            if name == "attribution" {
                sources.attribution = source;
            } else {
                sources.citetitle = source;
            }
        }
    }
}

fn resolve_quote_content<'a>(
    state: &mut ParserState<'a>,
    metadata: &mut BlockMetadata<'a>,
    sources: &mut QuoteSources<'a>,
    mode: BlockAttributeMode,
) -> Result<(), Error> {
    if let Some(source) = sources.attribution.take() {
        metadata.attribution = Some(resolve_quoted_content(state, &source, mode)?);
    }
    if let Some(source) = sources.citetitle.take() {
        metadata.citetitle = Some(resolve_quoted_content(state, &source, mode)?);
    }
    Ok(())
}

fn resolve_quoted_content<'a>(
    state: &mut ParserState<'a>,
    source: &ResolvedContentAttribute<'a>,
    mode: BlockAttributeMode,
) -> Result<Content<'a>, Error> {
    let inlines =
        if matches!(mode, BlockAttributeMode::Block) && source.quote == AttributeQuote::Single {
            process_attribute_inlines(state, source)?
        } else {
            literal_attribute_inlines(state, source)
        };
    Ok(Content::new(inlines))
}

fn capture_content_input<'a>(
    state: &ParserState<'a>,
    value: ResolvedContentAttribute<'a>,
    mode: BlockAttributeMode,
) -> crate::model::content::PendingContentAttribute<'a> {
    let source = value.text;
    let mut inputs = state.attribute_sources.borrow_mut();
    let input = inputs.len();
    inputs.push(value);
    crate::model::content::PendingContentAttribute {
        source,
        input,
        mode,
    }
}

fn resolve_image_alt<'a>(
    state: &mut ParserState<'a>,
    source: crate::model::content::PendingContentAttribute<'a>,
) -> Result<Content<'a>, Error> {
    let value = state
        .attribute_sources
        .borrow()
        .get(source.input)
        .cloned()
        .ok_or_else(|| {
            Error::syntax(
                state.create_error_source_location(state.create_location(0, 0)),
                "missing captured attribute input".into(),
            )
        })?;
    if state.options.compatibility_mode == CompatibilityMode::Draft {
        return Ok(Content::new(literal_attribute_inlines(state, &value)));
    }
    let formatted =
        matches!(source.mode, BlockAttributeMode::Block) && value.quote == AttributeQuote::Single;
    let mut value = value;
    if !formatted && value.text.contains("\\]") {
        let mut escapes = SourceMap::default();
        for (position, _) in value.text.match_indices("\\]") {
            escapes.add_replacement(position, position + 2, 1, ProcessedKind::Escape);
        }
        value.text = state.intern_str(&value.text.replace("\\]", "]"));
        value.source_map = escapes.with_origin(value.source_map, 0);
    }
    // Block macro alt receives replacements, but never formatting or macros.
    let substitutions = if formatted {
        SubstitutionPlan::default()
    } else {
        SubstitutionPlan::from_substitutions(&[
            Substitution::SpecialChars,
            Substitution::Replacements,
        ])
    };
    let nodes = process_mapped_inlines(
        state,
        value.text,
        &value.source_map,
        &BlockParsingMetadata {
            substitutions,
            ..BlockParsingMetadata::default()
        },
        &value.attributes,
        InlineRules::default() | InlineRules::ISOLATED_TEXT,
    )?;
    Ok(Content::new(nodes))
}

fn resolve_caption_content<'a>(
    state: &mut ParserState<'a>,
    metadata: &mut BlockMetadata<'a>,
    source: &mut Option<ResolvedContentAttribute<'a>>,
    mode: BlockAttributeMode,
) -> Result<(), Error> {
    if let Some(source) = source.take() {
        metadata.caption = Some(Caption::CustomContent(resolve_quoted_content(
            state, &source, mode,
        )?));
    }
    Ok(())
}

pub(super) fn resolve_block_content_attributes<'a>(
    state: &mut ParserState<'a>,
    attributes: &mut ParsedAttributeList<'a>,
    media: Option<&BlockMetadata<'a>>,
    image: bool,
) -> Result<Option<Content<'a>>, Error> {
    let metadata = &mut attributes.metadata;
    if let Some(media) = media
        && media.reftext_source.is_some()
    {
        metadata.reftext_source = media.reftext_source;
        metadata.reftext = None;
    }

    if let Some(caption) = media.and_then(|media| media.caption.as_ref()) {
        metadata.caption = Some(caption.clone());
        attributes.caption_source = None;
    }
    let (alt, alt_position) = if image {
        let mut selected = metadata.clone();
        if let Some(media) = media {
            merge_macro_metadata(&mut selected, media, state.options.compatibility_mode);
        }
        let position = selected
            .attribute_positions
            .as_ref()
            .and_then(|positions| positions.first);
        let macro_first = media
            .and_then(|media| media.first_source.as_ref())
            .is_some();
        let use_first = selected.first_source.is_some()
            && (selected.alt_source.is_none()
                || ((state.options.compatibility_mode == CompatibilityMode::Draft || macro_first)
                    && positional_wins(
                        &selected,
                        position,
                        "alt",
                        state.options.compatibility_mode,
                        true,
                    )));
        if use_first {
            (selected.first_source.take(), position)
        } else {
            let position = selected
                .attribute_positions
                .as_ref()
                .and_then(|positions| positions.named.get("alt"))
                .copied();
            (selected.alt_source.take(), position)
        }
    } else {
        (None, None)
    };
    let caption_position = metadata
        .attribute_positions
        .as_ref()
        .and_then(|positions| positions.named.get("caption"))
        .copied();
    // Expanded entries can share a source span; macro registration follows attribute order.
    let caption_first = match (caption_position, alt_position) {
        (Some(caption), Some(alt)) => caption < alt,
        _ => true,
    };
    if caption_first {
        resolve_caption_content(
            state,
            metadata,
            &mut attributes.caption_source,
            BlockAttributeMode::Block,
        )?;
    }
    let alt = alt
        .map(|source| resolve_image_alt(state, *source))
        .transpose()?;
    if !caption_first {
        resolve_caption_content(
            state,
            metadata,
            &mut attributes.caption_source,
            BlockAttributeMode::Block,
        )?;
    }
    metadata.alt_source = None;
    if image || media.is_none() {
        metadata.first_source = None;
    }
    Ok(alt)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merging_substitutions_distinguishes_absent_and_explicit_empty() {
        for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
            let mut metadata = BlockMetadata::default();
            metadata.substitutions = Some(crate::SubstitutionSpec::Explicit(vec![
                Substitution::Quotes,
            ]));
            let original = metadata.clone();
            merge_attribute_metadata(&mut metadata, BlockMetadata::default(), mode);
            assert_eq!(metadata, original);
            let mut empty = BlockMetadata::default();
            empty.substitutions = Some(crate::SubstitutionSpec::Explicit(Vec::new()));
            merge_attribute_metadata(&mut metadata, empty.clone(), mode);
            assert_eq!(metadata, empty);
        }
    }
    #[test]
    fn selected_entries_keep_their_order_across_expansion_and_stacked_lists()
    -> Result<(), Box<dyn std::error::Error>> {
        let source = ":entries: width=10,old,width=20\n\n[custom,{entries}]\nFirst.\n\n[custom,{entries}]\n[custom,,last]\nSecond.";
        for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
            let parsed = crate::parse(
                source,
                &crate::Options::builder()
                    .with_compatibility_mode(mode)
                    .build()?,
            )?;
            let first = parsed
                .document_storage()
                .blocks
                .editable_nodes()
                .first()
                .and_then(Block::metadata)
                .ok_or("missing first metadata")?;
            let positions = first
                .attribute_positions
                .as_ref()
                .ok_or("missing positions")?;
            let width = positions
                .named
                .get("width")
                .ok_or("missing named position")?;
            let positional = first
                .raw_positional_attributes()
                .get(1)
                .ok_or("missing second slot")?;
            let positional_order = positional.position.ok_or("missing positional order")?;
            let first_order = positions.first.ok_or("missing first slot order")?;
            assert_eq!(first_order.slot, 0);
            assert!(first_order < positional_order);
            assert_eq!(width.slot, 3);
            assert_eq!(positional_order.slot, 2);
            assert!(positional_order < *width);
            assert_eq!(positional.value, "old");
            let location = positional.location.as_ref().ok_or("missing location")?;
            assert_eq!(
                source.get(location.absolute_start..=location.absolute_end),
                Some("{entries}")
            );
            let second = parsed
                .document_storage()
                .blocks
                .editable_nodes()
                .last()
                .and_then(Block::metadata)
                .ok_or("missing second metadata")?;
            let width = second
                .attribute_positions
                .as_ref()
                .and_then(|positions| positions.named.get("width"))
                .ok_or("missing named order")?;
            let last = second
                .raw_positional_attributes()
                .get(1)
                .ok_or("missing last slot")?;
            assert_eq!(last.value, "last");
            assert!(last.position.ok_or("missing last order")? > *width);
        }
        Ok(())
    }
}

#[derive(Debug)]
pub(super) enum MetadataComment<'a> {
    Line(crate::Comment<'a>),
    Delimited(DelimitedParams<'a>),
}

pub(super) fn metadata_comment<'a>(
    state: &mut ParserState<'a>,
    comment: MetadataComment<'a>,
) -> Result<Block<'a>, Error> {
    match comment {
        MetadataComment::Line(comment) => Ok(Block::Comment(comment)),
        MetadataComment::Delimited(params) => build_delimited_block(
            state,
            BlockParsingMetadata::new(state.options.compatibility_mode),
            &params,
        ),
    }
}

/// Expand attributes in data URIs and video playlists without interpreting payloads as markup.
pub(super) fn expand_media_target<'a>(
    state: &ParserState<'a>,
    target: &'a str,
    offset: usize,
) -> Result<(crate::Source<'a>, bool), Error> {
    use crate::document_attribute::AttributeMissingPolicy;

    if !target.contains('{') {
        return Ok((crate::Source::from_str_borrowed(target)?, false));
    }
    if AttributeMissingPolicy::from_attributes(&state.document_attributes)
        == AttributeMissingPolicy::Skip
    {
        let target = state.document_attributes.substitute_attributes(target);
        return Ok((
            crate::Source::from_str_borrowed(state.intern_str(&target))?,
            false,
        ));
    }
    let inline_state = crate::grammar::inline_preprocessor::InlinePreprocessorParserState::new(
        target,
        state.source_view(),
        state.arena,
        false,
        true,
    );
    inline_state.set_initial_position(offset);
    let processed = crate::grammar::inline_preprocessing::run(
        target,
        &state.document_attributes,
        &inline_state,
    )
    .map_err(crate::error::Detail::ParseGrammar)?;
    for warning in inline_state.drain_warnings() {
        state.add_inline_preprocessor_warning(warning);
    }
    Ok((
        crate::Source::from_str_borrowed(state.intern_cow(processed.text))?,
        processed.source_map.dropped_line(),
    ))
}
