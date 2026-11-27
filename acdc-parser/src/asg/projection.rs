mod blocks;
mod lists;
mod spans;
mod tables;

use std::{
    borrow::Cow,
    collections::{BTreeMap, VecDeque},
};

use serde_json::{Map, Value};

use crate::{
    Block, BlockMetadata, CalloutMarkerKind, Caption, ContentAttribute, DelimitedComment, Document,
    DocumentAttributeAssignment, Example, Header, InlineNode, Listing, Literal, Open, Passthrough,
    Quote, Section, SectionKind, Sidebar, StemBlock, Substitution, Table, Title, Verse,
};

use super::{
    ACDC_SCHEMA_ID, Error, Profile, attributes, diagnostics, images, metadata, pointer, references,
    unsupported,
};

type Node = Map<String, Value>;

fn node(name: &str, kind: &str) -> Node {
    Map::from_iter([("name".into(), name.into()), ("type".into(), kind.into())])
}

pub(super) fn inlines(
    values: &[InlineNode<'_>],
    path: &str,
    profile: Profile,
) -> Result<Value, Error> {
    project_inlines(values, path, InlineContext::normal(profile))
}

// Body text treatment follows spans and explicit reference labels.
// Content attributes and raw fragments select their own treatment.
#[derive(Clone, Copy)]
pub(super) struct InlineContext {
    pub(super) profile: Profile,
    literal: bool,
    escaping: bool,
}

impl InlineContext {
    pub(super) const fn normal(profile: Profile) -> Self {
        Self {
            profile,
            literal: false,
            escaping: true,
        }
    }

    fn text_name(self) -> &'static str {
        if self.escaping { "text" } else { "raw" }
    }
}

/// Whether an inline gives a label visible text, so blank text alone does not count.
fn is_visible_label_text(inline: &InlineNode<'_>) -> bool {
    match inline {
        InlineNode::Plain(text) => !text.content.trim().is_empty(),
        InlineNode::Raw(text) => !text.content.trim().is_empty(),
        InlineNode::Autolink(_)
        | InlineNode::Button(_)
        | InlineNode::CrossReference(_)
        | InlineNode::Footnote(_)
        | InlineNode::Icon(_)
        | InlineNode::Image(_)
        | InlineNode::IndexTerm(_)
        | InlineNode::KeyboardShortcut(_)
        | InlineNode::Link(_)
        | InlineNode::Mailto(_)
        | InlineNode::MenuPath(_)
        | InlineNode::Passthrough(_)
        | InlineNode::Stem(_)
        | InlineNode::UrlMacro(_)
        | InlineNode::Extension(_)
        | InlineNode::CharacterReference(_)
        | InlineNode::Symbol(_)
        | InlineNode::Verbatim(_)
        | InlineNode::Bold(_)
        | InlineNode::Italic(_)
        | InlineNode::Monospace(_)
        | InlineNode::Highlight(_)
        | InlineNode::Subscript(_)
        | InlineNode::Superscript(_)
        | InlineNode::DoubleQuotedSpan(_)
        | InlineNode::SingleQuotedSpan(_)
        | InlineNode::StandaloneCurvedApostrophe(_)
        | InlineNode::LineBreak(_)
        | InlineNode::Anchor(_)
        | InlineNode::Callout(_) => true,
    }
}

fn body_inlines(
    values: &[InlineNode<'_>],
    value: &BlockMetadata<'_>,
    path: &str,
    literal: bool,
    profile: Profile,
) -> Result<Value, Error> {
    metadata::check_substitutions(value, path)?;
    // Normal and verbatim bodies share the escaping default. Structural stages
    // are resolved already; raw fragments retain their independent plan.
    let escaping = value
        .substitutions
        .as_ref()
        .is_none_or(|spec| spec.contains(&Substitution::SpecialChars, crate::NORMAL));
    project_inlines(
        values,
        &pointer(path, "inlines"),
        InlineContext {
            profile,
            literal,
            escaping,
        },
    )
}

pub(super) fn project_inlines(
    values: &[InlineNode<'_>],
    path: &str,
    settings: InlineContext,
) -> Result<Value, Error> {
    let mut result = Vec::new();
    for value in values {
        let bracketed_email = matches!(value, InlineNode::Autolink(link)
            if link.bracketed && references::mailto_address(&link.url.to_string()).is_some());
        if bracketed_email {
            result.push(Value::Object(literal("text", "<")));
        }
        let at = pointer(path, &result.len().to_string());
        let projected = if let InlineNode::Verbatim(text) = value
            && settings.literal
        {
            let mut result = literal(settings.text_name(), text.content);
            metadata::location(&mut result, &text.location, &at)
                .map_err(|error| error.with_context("verbatim text", &text.location))?;
            Value::Object(result)
        } else {
            inline(value, &at, settings)?
        };
        result.push(projected);
        if bracketed_email {
            result.push(Value::Object(literal("text", ">")));
        }
    }
    Ok(Value::Array(result))
}

fn inline(value: &InlineNode<'_>, path: &str, settings: InlineContext) -> Result<Value, Error> {
    inline_value(value, path, settings)
        .map_err(|error| error.with_context(diagnostics::inline_construct(value), value.location()))
}

fn inline_value(
    value: &InlineNode<'_>,
    path: &str,
    settings: InlineContext,
) -> Result<Value, Error> {
    let mut result = match value {
        InlineNode::Extension(_) => {
            return Err(unsupported(path, "inline macro requires conversion"));
        }
        InlineNode::Plain(text) => literal(settings.text_name(), text.content),
        InlineNode::Verbatim(_) => {
            return Err(unsupported(
                path,
                "verbatim presentation requires a supported literal or listing block mapping",
            ));
        }
        InlineNode::Symbol(symbol) => literal("text", symbol.kind.text()),
        InlineNode::CharacterReference(reference) => {
            if let crate::CharacterReferenceKind::Numeric(value) = reference.kind()
                && !matches!(value, 0x9 | 0xa | 0xd | 0x20..=0xd7ff | 0xe000..=0xfffd | 0x10000..=0x0010_ffff)
            {
                return Err(unsupported(
                    path,
                    "the numeric reference does not identify an XML character",
                ));
            }
            let mut result = node("charref", "string");
            result.insert("value".into(), Value::String(reference.kind().to_string()));
            result
        }
        InlineNode::StandaloneCurvedApostrophe(_) => literal("text", "\u{2019}"),
        InlineNode::Raw(raw) => raw_literal(raw, path)?,
        InlineNode::Bold(_)
        | InlineNode::Italic(_)
        | InlineNode::Monospace(_)
        | InlineNode::Highlight(_) => spans::project(value, path, settings)?,
        InlineNode::Subscript(_)
        | InlineNode::Superscript(_)
        | InlineNode::DoubleQuotedSpan(_)
        | InlineNode::SingleQuotedSpan(_)
            if settings.profile == Profile::Acdc =>
        {
            spans::project(value, path, settings)?
        }
        InlineNode::Image(image) if settings.profile == Profile::Acdc => {
            images::inline(image, path, settings.profile)?
        }
        InlineNode::Anchor(anchor) if settings.profile == Profile::Acdc => {
            super::identities::inline(anchor, path)?
        }
        InlineNode::Callout(value) if settings.profile == Profile::Acdc => {
            let mut result = node("callout", "inline");
            result.insert("number".into(), value.number.into());
            result.insert(
                "form".into(),
                match value.kind {
                    CalloutMarkerKind::Explicit => "explicit",
                    CalloutMarkerKind::Auto => "auto",
                }
                .into(),
            );
            result
        }
        InlineNode::LineBreak(_) if settings.profile == Profile::Acdc => node("break", "inline"),
        value @ (InlineNode::Autolink(_)
        | InlineNode::Button(_)
        | InlineNode::CrossReference(_)
        | InlineNode::Footnote(_)
        | InlineNode::Icon(_)
        | InlineNode::Image(_)
        | InlineNode::IndexTerm(_)
        | InlineNode::KeyboardShortcut(_)
        | InlineNode::Link(_)
        | InlineNode::Mailto(_)
        | InlineNode::MenuPath(_)
        | InlineNode::Passthrough(_)
        | InlineNode::Stem(_)
        | InlineNode::UrlMacro(_)) => references::project(value, path, settings)?,
        InlineNode::Subscript(_)
        | InlineNode::Superscript(_)
        | InlineNode::DoubleQuotedSpan(_)
        | InlineNode::SingleQuotedSpan(_)
        | InlineNode::LineBreak(_)
        | InlineNode::Anchor(_)
        | InlineNode::Callout(_) => {
            return Err(unsupported(
                path,
                "this inline form has no supported upstream mapping",
            ));
        }
    };
    metadata::location(&mut result, value.location(), path)?;
    Ok(Value::Object(result))
}

fn literal(name: &str, value: &str) -> Node {
    let mut result = node(name, "string");
    result.insert("value".into(), value.into());
    result
}

struct Target<'a, 'doc> {
    owner: Option<String>,
    title: Option<&'a Title<'doc>>,
    label: Option<&'a ContentAttribute<'doc>>,
    section: Option<&'a Section<'doc>>,
    caption: Option<&'a Caption<'doc>>,
}

struct Export<'a, 'doc> {
    profile: Profile,
    targets: BTreeMap<String, Target<'a, 'doc>>,
    // Sections without an ID, in export order. Each empty-ID TOC entry is
    // matched to the section whose heading it records.
    sections_without_id: VecDeque<&'a Section<'doc>>,
}

fn project_header(header: &Header<'_>, profile: Profile) -> Result<Value, Error> {
    if !header.title.is_present() {
        return Err(unsupported(
            "/header/title",
            "the upstream header requires a present title",
        ));
    }
    if profile == Profile::Upstream {
        metadata::header(&header.metadata)?;
    }
    if profile == Profile::Upstream && header.subtitle.is_some() {
        return Err(unsupported(
            "/header/subtitle",
            "the upstream header has no subtitle field",
        ));
    }
    let mut projected = Map::new();
    if profile == Profile::Acdc {
        metadata::apply_heading(profile, &mut projected, &header.metadata, "/header")?;
        if let Some(subtitle) = &header.subtitle {
            projected.insert(
                "subtitle".into(),
                inlines(subtitle.as_inlines(), "/header/subtitle", profile)?,
            );
        }
    }
    metadata::title(&mut projected, &header.title, "/header", profile)?;
    if !header.authors.is_empty() {
        projected.insert(
            "authors".into(),
            Value::Array(
                header
                    .authors
                    .iter()
                    .map(|author| {
                        let mut author_node = Map::from_iter([
                            ("firstname".into(), author.first_name.into()),
                            ("lastname".into(), author.last_name.into()),
                            ("initials".into(), author.initials.into()),
                        ]);
                        if let Some(middle) = author.middle_name {
                            author_node.insert("middlename".into(), middle.into());
                        }
                        if let Some(email) = author.email {
                            author_node.insert("address".into(), email.into());
                        }
                        Value::Object(author_node)
                    })
                    .collect(),
            ),
        );
    }
    metadata::location(&mut projected, &header.location, "/header")?;
    Ok(Value::Object(projected))
}

pub(super) fn document(value: &Document<'_>, profile: Profile) -> Result<Value, Error> {
    let notes = super::footnotes::definitions(value, profile)?;
    let mut result = node("document", "block");
    if profile == Profile::Acdc {
        result.insert("profile".into(), ACDC_SCHEMA_ID.into());
        if !notes.is_empty() {
            result.insert("footnotes".into(), Value::Array(notes));
        }
    }
    let mut attributes = Map::new();
    let mut assignments = value.attributes.assignments().collect::<Vec<_>>();
    assignments.sort_by_key(|(name, _)| *name);
    for (name, assignment) in assignments {
        let projected = match assignment {
            DocumentAttributeAssignment::Unset => Value::Null,
            DocumentAttributeAssignment::Set(attribute) => {
                attributes::value(attribute, &pointer("/attributes", name)).map_err(|error| {
                    error.with_context("document attribute", &crate::Location::default())
                })?
            }
        };
        attributes.insert(name.into(), projected);
    }
    if value.header.is_some() || !attributes.is_empty() {
        result.insert("attributes".into(), Value::Object(attributes));
    }
    if let Some(header) = &value.header {
        let projected = project_header(header, profile)
            .map_err(|error| error.with_context("header", &header.location))?;
        result.insert("header".into(), projected);
    }
    let header_target_title = value
        .header
        .as_ref()
        .filter(|header| {
            profile == Profile::Acdc
                && (metadata::anchor(&header.metadata).is_some()
                    || value.references.contains_key(""))
        })
        .map(crate::grammar::reference_walk::header_title);
    let mut export = Export {
        profile,
        targets: BTreeMap::new(),
        sections_without_id: VecDeque::new(),
    };
    if let (Some(header), Some(title)) = (&value.header, &header_target_title) {
        export.target(
            &header.metadata,
            Some(title),
            None,
            header.metadata.heading_anchor(),
            "/header",
        )?;
        if value.references.contains_key("") {
            export.insert_target(
                String::new(),
                Target {
                    owner: Some("/header".into()),
                    title: Some(title),
                    label: metadata::label(&header.metadata),
                    section: None,
                    caption: None,
                },
                "/header",
            )?;
        }
    }
    result.insert("blocks".into(), export.blocks(&value.blocks, "/blocks")?);
    if profile == Profile::Acdc {
        for field in crate::ast::DocumentRef::from(value).content_occurrences() {
            for inline in field.content().as_inlines() {
                if let Some(id) = crate::ast::InlineRef::from(inline).id() {
                    export.insert_target(
                        id.as_str().to_owned(),
                        Target {
                            owner: None,
                            title: None,
                            label: if let InlineNode::Anchor(anchor) = inline {
                                anchor.xreflabel.as_ref()
                            } else {
                                None
                            },
                            section: None,
                            caption: None,
                        },
                        "/references",
                    )?;
                }
            }
        }
    }
    export.document_top(value, &result)?;
    export.catalogs(value, &mut result)?;
    metadata::location(&mut result, &value.location, "")?;
    if profile == Profile::Acdc {
        super::footnotes::check_projected(&result)?;
    }
    Ok(Value::Object(result))
}

impl<'a, 'doc> Export<'a, 'doc> {
    fn document_top(&mut self, value: &'a Document<'doc>, projected: &Node) -> Result<(), Error> {
        if self.profile == Profile::Acdc
            && value.header.is_none()
            && value.references.contains_key("")
        {
            let title = value.blocks.iter().find_map(|block| {
                if let Block::Section(section) = block {
                    Some(&section.title)
                } else {
                    None
                }
            });
            let owner = projected
                .get("blocks")
                .and_then(Value::as_array)
                .and_then(|blocks| {
                    blocks.iter().position(|block| {
                        block.get("name").and_then(Value::as_str) == Some("section")
                    })
                })
                .map_or_else(String::new, |index| format!("/blocks/{index}"));
            self.insert_target(
                String::new(),
                Target {
                    owner: Some(owner),
                    title,
                    label: None,
                    section: None,
                    caption: None,
                },
                "",
            )?;
        }
        Ok(())
    }

    fn blocks(&mut self, values: &'a [Block<'doc>], path: &str) -> Result<Value, Error> {
        self.block_body(values, path, true)
    }

    fn nonsection_blocks(&mut self, values: &'a [Block<'doc>], path: &str) -> Result<Value, Error> {
        self.block_body(values, path, false)
    }

    fn block_body(
        &mut self,
        values: &'a [Block<'doc>],
        path: &str,
        allow_sections: bool,
    ) -> Result<Value, Error> {
        let mut result = Vec::new();
        for value in values {
            let at = pointer(path, &result.len().to_string());
            if !allow_sections && matches!(value, Block::Section(_)) {
                return Err(unsupported(&at, "this block body cannot contain a section")
                    .with_context("section", value.location()));
            }
            if let Some(projected) = self.block(value, &at).map_err(|error| {
                error.with_context(diagnostics::block_construct(value), value.location())
            })? {
                result.push(projected);
            }
        }
        Ok(Value::Array(result))
    }

    fn block(&mut self, value: &'a Block<'doc>, at: &str) -> Result<Option<Value>, Error> {
        let projected = match value {
            Block::Extension(_) => return Err(super::unsupported(at, "pending extension block")),
            Block::Paragraph(paragraph) => self.paragraph(paragraph, at, false)?,
            Block::Section(section) => self.section(section, at)?,
            Block::UnorderedList(list) => {
                let mut result = self.list(&list.items, list.marker, "unordered", at)?;
                self.block_metadata(&mut result, &list.metadata, Some(&list.title), at)?;
                result
            }
            Block::OrderedList(list) => {
                let mut result = self.list(&list.items, list.marker, "ordered", at)?;
                self.block_metadata(&mut result, &list.metadata, Some(&list.title), at)?;
                result
            }
            Block::CalloutList(list) => self.callout_list(list, at)?,
            Block::DescriptionList(list) => self.description_list(list, at)?,
            Block::Comment(comment) => return metadata::check_comment(comment, at).map(|()| None),
            Block::DelimitedComment(DelimitedComment(block)) => {
                if block.title.is_present() {
                    return Err(unsupported(
                        &pointer(at, "title"),
                        "a comment title cannot be omitted",
                    ));
                }
                metadata::empty(&block.metadata, at)?;
                return Ok(None);
            }
            Block::DelimitedListing(Listing(block)) => {
                self.delimited_inlines(block, "listing", true, at)?
            }
            Block::DelimitedLiteral(Literal(block)) => {
                self.delimited_inlines(block, "literal", true, at)?
            }
            Block::DelimitedVerse(Verse(block)) => {
                self.delimited_inlines(block, "verse", true, at)?
            }
            Block::DelimitedPassthrough(Passthrough(block)) => {
                self.delimited_inlines(block, "pass", false, at)?
            }
            Block::DelimitedOpen(Open(block)) => self.delimited_blocks(block, "open", false, at)?,
            Block::DelimitedExample(Example(block)) => {
                self.delimited_blocks(block, "example", false, at)?
            }
            Block::DelimitedSidebar(Sidebar(block)) => {
                self.delimited_blocks(block, "sidebar", false, at)?
            }
            Block::DelimitedQuote(Quote(block)) => {
                self.delimited_blocks(block, "quote", true, at)?
            }
            Block::DelimitedStem(StemBlock(block)) => {
                self.delimited_marker(block, false, at)?;
                self.stem(block, at)?
            }
            Block::DelimitedTable(Table(block)) => {
                self.delimited_marker(block, false, at)?;
                self.table(block, at)?
            }
            Block::Image(image) => self.image_block(image, at)?,
            Block::Audio(audio) => self.block_macro(
                "audio",
                Some(&audio.source),
                Some(&audio.title),
                &audio.metadata,
                at,
            )?,
            Block::Video(video) => self.block_macro(
                "video",
                Some(&video.source),
                Some(&video.title),
                &video.metadata,
                at,
            )?,
            Block::TableOfContents(toc) => {
                self.block_macro("toc", None, None, &toc.metadata, at)?
            }
            Block::DiscreteHeading(heading) => self.heading(heading, at)?,
            Block::PageBreak(page) => {
                let mut result = node("break", "block");
                result.insert("variant".into(), "page".into());
                self.block_metadata(&mut result, &page.metadata, Some(&page.title), at)?;
                result
            }
            Block::ThematicBreak(thematic) => self.thematic_break(thematic, at)?,
            Block::Admonition(value) => self.admonition(value, at)?,
            Block::DocumentAttribute(attribute) => attributes::block(attribute, at, self.profile)?,
        };
        let mut projected = projected;
        metadata::location(&mut projected, value.location(), at)?;
        Ok(Some(Value::Object(projected)))
    }

    fn section(&mut self, section: &'a Section<'doc>, at: &str) -> Result<Node, Error> {
        for (present, property) in [
            (section.kind != SectionKind::Normal, "kind"),
            (!section.numbering_is_disabled(), "numbering"),
        ] {
            if present {
                return Err(unsupported(
                    &pointer(at, property),
                    "section category or numbering requires a defined semantic mapping",
                ));
            }
        }
        if !section.title.is_present() {
            return Err(unsupported(
                &pointer(at, "title"),
                "the upstream section requires a present title",
            ));
        }
        let mut result = node("section", "block");
        metadata::apply_heading(self.profile, &mut result, &section.metadata, at)?;
        if let Some(id) = section.effective_id() {
            result.insert("id".into(), Value::String(id.into_owned()));
        } else {
            self.sections_without_id.push_back(section);
        }
        result.insert(
            "title".into(),
            inlines(
                section.title.as_inlines(),
                &pointer(at, "title"),
                self.profile,
            )?,
        );
        result.insert("level".into(), section.level.into());
        self.target(
            &section.metadata,
            Some(&section.title),
            Some(section),
            section.metadata.heading_anchor(),
            at,
        )?;
        result.insert(
            "blocks".into(),
            self.blocks(&section.content, &pointer(at, "blocks"))?,
        );
        Ok(result)
    }

    fn target(
        &mut self,
        metadata: &'a BlockMetadata<'doc>,
        title: Option<&'a Title<'doc>>,
        section: Option<&'a Section<'doc>>,
        primary: Option<&'a crate::Anchor<'doc>>,
        path: &str,
    ) -> Result<(), Error> {
        let id = section
            .and_then(Section::effective_id)
            .map(Cow::into_owned)
            .or_else(|| primary.map(|anchor| anchor.id.to_string()));
        if let Some(id) = id {
            let target = Target {
                owner: Some(path.into()),
                title: title.filter(|title| title.is_present()),
                label: metadata::label(metadata),
                section,
                caption: metadata.caption.as_ref(),
            };
            self.insert_target(id, target, path)?;
        }
        Ok(())
    }

    fn insert_target(
        &mut self,
        id: String,
        target: Target<'a, 'doc>,
        path: &str,
    ) -> Result<(), Error> {
        if self.targets.insert(id, target).is_some() {
            return Err(unsupported(
                &pointer(path, "id"),
                "duplicate target identity cannot preserve first-registration semantics",
            ));
        }
        Ok(())
    }

    fn catalogs(&self, value: &Document<'_>, projected: &mut Node) -> Result<(), Error> {
        let owners = if self.profile == Profile::Acdc {
            super::identities::owners(projected)?
        } else {
            BTreeMap::new()
        };
        let mut registrations = Map::new();
        let mut references = value.references.iter().collect::<Vec<_>>();
        references.sort_by_key(|(id, _)| *id);
        for (id, reference) in references {
            let at = pointer("/references", id);
            let target_id = if self.profile == Profile::Acdc {
                reference.target
            } else {
                *id
            };
            let target = self.targets.get(target_id).ok_or_else(|| {
                unsupported(&at, "reference data has no supported exported owner")
                    .with_context("reference", &reference.location)
            })?;
            let label = target
                .label
                .filter(|content| content.as_inlines().iter().any(is_visible_label_text));
            let independent_label = self.profile == Profile::Acdc
                && (reference.target != *id
                    || reference.document_label
                        == Some(crate::model::DocumentReferenceLabel::Attribute));
            if self.profile == Profile::Upstream && reference.target != *id
                || reference.title.as_ref().map(ContentAttribute::as_inlines)
                    != target.title.map(Title::as_inlines)
                || !independent_label && reference.xreflabel.as_ref() != label
                || reference.caption.as_ref() != target.caption
                || reference.is_bibliography()
                || reference.has_automatic_citation()
                || reference.section_number().is_some()
                || reference.section_category()
                    != target.section.map(|section| {
                        crate::model::section::reference_name(
                            section.kind,
                            section.level,
                            value
                                .attributes
                                .get("doctype")
                                .and_then(crate::DocumentAttributeValue::as_str)
                                == Some("book"),
                        )
                    })
            {
                return Err(unsupported(
                    &at,
                    "independent reference meaning cannot be reconstructed from exported owners",
                )
                .with_context("reference", &reference.location));
            }
            if self.profile == Profile::Acdc {
                let owner = target
                    .owner
                    .as_ref()
                    .or_else(|| owners.get(target_id))
                    .ok_or_else(|| unsupported(&at, "inline reference has no exported identity"))?;
                registrations.insert(
                    (*id).into(),
                    super::identities::registration(reference, owner, independent_label, &at)?,
                );
            }
        }
        if !registrations.is_empty() {
            projected.insert("references".into(), Value::Object(registrations));
        }
        self.check_toc(value)
    }

    fn check_toc(&self, value: &Document<'_>) -> Result<(), Error> {
        let mut sections_without_id = self.sections_without_id.clone();
        for (index, entry) in value.toc_entries.iter().enumerate() {
            let at = pointer("/toc_entries", &index.to_string());
            let target = self
                .targets
                .get(entry.id)
                .and_then(|target| target.section)
                .or_else(|| {
                    if !entry.id.is_empty() {
                        return None;
                    }
                    let index = sections_without_id.iter().position(|section| {
                        entry
                            .records_heading(section.occurrence.as_ref(), &section.heading_location)
                    })?;
                    sections_without_id.remove(index)
                })
                .ok_or_else(|| {
                    unsupported(
                        &at,
                        "table-of-contents data has no supported exported section",
                    )
                    .with_context("table of contents entry", &entry.location)
                })?;
            if entry.title != target.title
                || entry.level != target.level
                || entry.kind != target.kind
                || entry.number().is_some()
                || entry.xreflabel.as_ref() != metadata::label(&target.metadata)
            {
                return Err(unsupported(
                    &at,
                    "independent table-of-contents meaning cannot be reconstructed from exported sections",
                ).with_context("table of contents entry", &entry.location));
            }
        }
        Ok(())
    }
}

fn raw_literal(raw: &crate::Raw<'_>, path: &str) -> Result<Node, Error> {
    if let Some(metadata) = &raw.metadata {
        if metadata.id.is_some() {
            return Err(unsupported(
                &pointer(&pointer(path, "metadata"), "id"),
                "passthrough identity is not representable in this ASG profile",
            ));
        }
        if !metadata.roles.is_absent() {
            return Err(unsupported(
                &pointer(&pointer(path, "metadata"), "roles"),
                "passthrough roles are not representable in this ASG profile",
            ));
        }
    }
    Ok(match raw.subs.as_slice() {
        [] => literal("raw", raw.content),
        [Substitution::SpecialChars] => literal("text", raw.content),
        _ => {
            return Err(unsupported(
                &pointer(path, "substitutions"),
                "remaining passthrough operations are not resolved ASG content",
            ));
        }
    })
}

#[cfg(test)]
mod tests {
    use super::{Error, Profile, inlines};
    use crate::{CalloutMarker, InlineNode, InlinePassthrough, Location, PassthroughKind};

    #[test]
    fn pending_comment_events_are_rejected_instead_of_discarded() {
        let mut metadata = crate::BlockMetadata::default();
        metadata.push_prefix_event(crate::Block::DocumentAttribute(
            crate::DocumentAttribute::accepted(
                "later".into(),
                crate::DocumentAttributeAssignment::Set("value".into()),
                Location::default(),
            ),
        ));
        let mut comment =
            crate::Comment::new(crate::CommentKind::Paragraph, "hidden", Location::default());
        comment.prefix_events = metadata.prefix_events;
        let mut document = crate::Document::default();
        document.set_blocks([crate::Block::Comment(comment)]);
        assert!(
            matches!(crate::asg::export_document((&document).into()), Err(Error::Unsupported { path, .. }) if path == "/blocks/0/prefix_events")
        );
    }

    #[test]
    fn unresolved_macro_and_callout_owners_are_rejected() {
        let pass = InlineNode::Passthrough(InlinePassthrough {
            attribute_fragments: Box::default(),
            text: Some("literal"),
            substitutions: Vec::new(),
            location: Location::default(),
            kind: PassthroughKind::Macro,
        });
        for (node, owner) in [
            (pass, "passthrough"),
            (
                InlineNode::Callout(CalloutMarker::explicit(1, Location::default())),
                "callout",
            ),
        ] {
            assert!(
                matches!(inlines(&[node], "", Profile::Upstream), Err(Error::Unsupported {
                path, construct: Some(actual), ..
            }) if path == "/0" && actual == owner)
            );
        }
    }
}
