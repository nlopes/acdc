#[cfg(test)]
use super::Content;
use std::{borrow::Cow, collections::HashMap, fmt::Display, sync::Arc};

use bumpalo::Bump;
use serde::ser::{Serialize, SerializeMap, Serializer};

use crate::{
    Block, BlockMetadata, ColumnStyle, DocumentAttributes, InlineNode, Location,
    MAX_SECTION_LEVELS, ReferenceTarget, TocEntry,
    model::{DocumentAttributeStatus, SectionOccurrence, SectionReference},
};

#[cfg(test)]
use super::metadata::guard::{DerivedFromMetadata, MetadataMut, SectionMetadataSync};
use super::title::TitleSlot;

/// A `SectionLevel` represents a section depth in a document.
pub(crate) type SectionLevel = u8;
const DEFAULT_NUMBERED_SECTION_LEVELS: SectionLevel = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SectionNumber(Arc<str>);

impl SectionNumber {
    fn new(number: String) -> Self {
        Self(number.into())
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SectionNumbering {
    enabled: bool,
    max_level: SectionLevel,
    number_all: bool,
    partnums: bool,
    number: Option<SectionNumber>,
}

impl SectionNumbering {
    pub(crate) fn from_attributes(attributes: &DocumentAttributes<'_>) -> Self {
        let numbering = match attributes.status("sectnums") {
            DocumentAttributeStatus::Absent => attributes.status("numbered"),
            status @ (DocumentAttributeStatus::Set(_) | DocumentAttributeStatus::Unset) => status,
        };
        let enabled = matches!(&numbering, DocumentAttributeStatus::Set(_));
        let max_level = attributes
            .text("sectnumlevels")
            .and_then(|value| value.parse().ok())
            .unwrap_or(DEFAULT_NUMBERED_SECTION_LEVELS)
            .min(MAX_SECTION_LEVELS);
        let number_all = matches!(
            &numbering,
            DocumentAttributeStatus::Set(value) if value.as_str() == Some("all")
        );
        let partnums = attributes.contains_key("partnums");
        Self {
            enabled,
            max_level,
            number_all,
            partnums,
            number: None,
        }
    }

    #[cfg(test)]
    const fn disabled() -> Self {
        Self {
            enabled: false,
            max_level: DEFAULT_NUMBERED_SECTION_LEVELS,
            number_all: false,
            partnums: false,
            number: None,
        }
    }

    #[cfg(test)]
    const fn explicitly_enabled() -> Self {
        Self {
            enabled: true,
            max_level: MAX_SECTION_LEVELS,
            number_all: true,
            partnums: true,
            number: None,
        }
    }
}

/// The structural category of a section.
///
/// `AsciiDoc` designates certain section styles as *special sections* — built-in
/// styles for specialized front matter and back matter (preface, glossary, …).
/// `SectionKind` captures that category, derived from the section's style;
/// `Normal` is any ordinary (non-special) section.
///
/// This is a structural classification. Section numbering uses it to apply the
/// special-section rules, and converters use it for presentation.
///
/// `#[non_exhaustive]` so further kinds (e.g. `partintro`, `acknowledgments`)
/// can be added without breaking downstream matches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum SectionKind {
    /// An ordinary section (the default).
    #[default]
    Normal,
    Preface,
    Abstract,
    Dedication,
    Colophon,
    Appendix,
    Glossary,
    Bibliography,
    Index,
}

impl SectionKind {
    /// Classify a section from its block style (e.g. `[preface]`). Unknown or
    /// absent styles are `Normal`.
    #[must_use]
    pub(crate) fn from_style(style: Option<&str>) -> Self {
        match style {
            Some("preface") => SectionKind::Preface,
            Some("abstract") => SectionKind::Abstract,
            Some("dedication") => SectionKind::Dedication,
            Some("colophon") => SectionKind::Colophon,
            Some("appendix") => SectionKind::Appendix,
            Some("glossary") => SectionKind::Glossary,
            Some("bibliography") => SectionKind::Bibliography,
            Some("index") => SectionKind::Index,
            _ => SectionKind::Normal,
        }
    }

    /// The block style string this kind corresponds to (e.g. `"preface"`), or
    /// `None` for `Normal`.
    #[must_use]
    pub fn as_style(self) -> Option<&'static str> {
        match self {
            SectionKind::Normal => None,
            SectionKind::Preface => Some("preface"),
            SectionKind::Abstract => Some("abstract"),
            SectionKind::Dedication => Some("dedication"),
            SectionKind::Colophon => Some("colophon"),
            SectionKind::Appendix => Some("appendix"),
            SectionKind::Glossary => Some("glossary"),
            SectionKind::Bibliography => Some("bibliography"),
            SectionKind::Index => Some("index"),
        }
    }

    /// Whether this is a special (front/back-matter) section. True for every
    /// kind except `Normal`. Structural only — implies nothing about rendering.
    #[must_use]
    pub fn is_special(self) -> bool {
        !matches!(self, SectionKind::Normal)
    }
}

/// The heading ID settings in effect where a section or discrete heading was parsed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SectionIdSettings<'a> {
    /// Whether headings without an explicit ID get a generated one (`sectids`).
    pub(crate) sectids: bool,
    prefix: &'a str,
    pub(crate) separator: Option<char>,
}

impl Default for SectionIdSettings<'_> {
    fn default() -> Self {
        Self {
            sectids: true,
            prefix: "_",
            separator: Some('_'),
        }
    }
}

impl<'a> SectionIdSettings<'a> {
    pub(crate) fn from_attributes(arena: &'a Bump, attributes: &DocumentAttributes<'_>) -> Self {
        let prefix = match attributes
            .get("idprefix")
            .map(|value| value.as_str().unwrap_or(""))
        {
            None | Some("_") => "_",
            Some("") => "",
            Some(prefix) => arena.alloc_str(prefix),
        };
        let separator = attributes.get("idseparator").map_or(Some('_'), |value| {
            value.as_str().unwrap_or("").chars().next()
        });
        Self {
            sectids: attributes.contains_key("sectids"),
            prefix,
            separator,
        }
    }

    fn has_default_format(self) -> bool {
        self.prefix == "_" && self.separator == Some('_')
    }

    pub(crate) fn generate(
        self,
        arena: &'a Bump,
        metadata: &BlockMetadata<'a>,
        title: &[InlineNode<'a>],
    ) -> &'a str {
        if self.has_default_format() {
            return Section::generate_id(arena, metadata, title).as_arena_str(arena);
        }
        arena.alloc_str(&self.title_id(title))
    }

    /// Derive an ID from the title in this format, without collision checks.
    pub(crate) fn derive(self, metadata: &BlockMetadata<'a>, title: &[InlineNode<'a>]) -> String {
        if self.has_default_format() {
            Section::generate_id_string(metadata, title)
        } else {
            self.title_id(title)
        }
    }

    fn title_id(self, title: &[InlineNode<'a>]) -> String {
        let mut id = String::new();
        let mut previous_separator = false;
        let mut append = |ch| {
            if let Some(separator) = self.separator {
                if matches!(ch, ' ' | '.' | '-') || ch == separator {
                    if !previous_separator {
                        id.push(separator);
                    }
                    previous_separator = true;
                } else {
                    id.push(ch);
                    previous_separator = false;
                }
            } else if ch != ' ' {
                id.push(ch);
            }
        };
        for ch in self.prefix.chars() {
            append(ch);
        }
        Section::append_id_from_inlines(title, &mut |text| {
            for ch in text.chars().flat_map(char::to_lowercase) {
                if ch.is_whitespace() {
                    append(' ');
                } else if ch.is_alphanumeric() || matches!(ch, '_' | '-' | '.') {
                    append(ch);
                }
            }
        });
        if let Some(separator) = self.separator {
            if id.ends_with(separator) {
                id.pop();
            }
            if self.prefix.is_empty() && id.starts_with(separator) {
                id.drain(..separator.len_utf8());
            }
        }
        id
    }
}

/// A `Section` represents a section in a document.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub(crate) struct Section<'a> {
    pub(crate) record: SectionRecord<'a>,
    pub(crate) content: Vec<Block<'a>>,
    // Retained until the reference catalog assigns the section's ID.
    pub(crate) reference_text: Option<&'a str>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SectionRecord<'a> {
    pub(crate) heading_location: Location,
    pub(crate) location: Location,
    pub(crate) data: SectionData<'a>,
}

/// Shared by mutable sections and immutable rows, which encode locations separately.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SectionData<'a> {
    pub(crate) title: TitleSlot<'a>,
    pub(crate) metadata: BlockMetadata<'a>,
    details: Option<Box<SectionDetails<'a>>>,
    pub(crate) level: SectionLevel,
    /// The section's structural category (special-section style, or `Normal`).
    pub(crate) kind: SectionKind,
    numbering: SectionNumbering,
    pub(crate) id: Option<Cow<'a, str>>,
    // Retain the origin of the assigned ID across semantic edits.
    pub(crate) id_generated: bool,
}

// Parsed sections normally use the default ID policy. Occurrence
// identities are assigned only when repairing an edited document.
#[derive(Clone, Debug, Default, PartialEq)]
struct SectionDetails<'a> {
    occurrence: Option<SectionOccurrence>,
    settings: SectionIdSettings<'a>,
}

impl<'a> std::ops::Deref for SectionRecord<'a> {
    type Target = SectionData<'a>;

    fn deref(&self) -> &Self::Target {
        &self.data
    }
}

impl std::ops::DerefMut for SectionRecord<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.data
    }
}

impl<'a> std::ops::Deref for Section<'a> {
    type Target = SectionRecord<'a>;

    fn deref(&self) -> &Self::Target {
        &self.record
    }
}

impl std::ops::DerefMut for Section<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.record
    }
}

impl<'a> Section<'a> {
    pub(crate) fn parsed(
        metadata: BlockMetadata<'a>,
        title: TitleSlot<'a>,
        level: SectionLevel,
        content: Vec<Block<'a>>,
        kind: SectionKind,
        numbering: SectionNumbering,
        location: Location,
    ) -> Self {
        Self {
            record: SectionRecord {
                heading_location: location.clone(),
                data: SectionData {
                    title,
                    metadata,
                    details: None,
                    level,
                    kind,
                    numbering,
                    id: None,
                    id_generated: false,
                },
                location,
            },
            content,
            reference_text: None,
        }
    }

    /// Create a new section with the given title, level, content, and location.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn new(
        title: impl Into<Content<'a>>,
        level: SectionLevel,
        content: Vec<Block<'a>>,
        location: Location,
    ) -> Self {
        Self::parsed(
            BlockMetadata::default(),
            TitleSlot::from(Some(title.into())),
            level,
            content,
            SectionKind::Normal,
            SectionNumbering::disabled(),
            location,
        )
    }

    /// Attach metadata and classify the section from its prepared style.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn with_metadata(mut self, metadata: BlockMetadata<'a>) -> Self {
        *self.metadata_mut() = metadata;
        self
    }

    /// Edit the metadata in place. When the guard is dropped, the section is
    /// classified again from its style.
    ///
    /// Title and role edits keep the assigned ID. Changing or removing the
    /// selected authored ID clears its local assignment; an assigned generated
    /// ID is kept. Document catalogs are not repaired.
    #[cfg(test)]
    pub(crate) fn metadata_mut(&mut self) -> MetadataMut<'_, 'a> {
        let previous_id = Self::explicit_id(&self.record.data.metadata).cloned();
        MetadataMut::new(
            &mut self.record.data.metadata,
            DerivedFromMetadata::Section(SectionMetadataSync {
                kind: &mut self.record.data.kind,
                id: &mut self.record.data.id,
                id_generated: &mut self.record.data.id_generated,
                previous_id,
            }),
        )
    }

    /// Replace prepared title content without changing an assigned ID or catalogs.
    #[cfg(all(test, feature = "asg"))]
    pub(crate) fn set_title(&mut self, title: Option<Content<'a>>) {
        self.title = TitleSlot::from(title);
    }
}

impl<'a> SectionData<'a> {
    pub(crate) fn occurrence(&self) -> Option<&SectionOccurrence> {
        self.details.as_ref()?.occurrence.as_ref()
    }

    pub(crate) fn set_occurrence(&mut self, occurrence: SectionOccurrence) {
        self.details.get_or_insert_default().occurrence = Some(occurrence);
    }

    pub(crate) fn id_settings(&self) -> SectionIdSettings<'a> {
        self.details
            .as_ref()
            .map(|details| details.settings)
            .unwrap_or_default()
    }

    pub(crate) fn set_id_settings(&mut self, settings: SectionIdSettings<'a>) {
        if settings != SectionIdSettings::default() || self.details.is_some() {
            self.details.get_or_insert_default().settings = settings;
        }
    }

    /// Return the explicit or parser-assigned section ID.
    ///
    /// Parsed sections avoid collisions with preceding targets when generating IDs.
    /// Caller-created sections use the title-derived ID without collision checks.
    /// A section parsed while `sectids` was unset has no ID unless it has an
    /// explicit one; this still derives one from its title.
    #[must_use]
    pub(crate) fn id(&self) -> Cow<'a, str> {
        Section::explicit_id(&self.metadata)
            .or(self.id.as_ref())
            .map_or_else(
                || {
                    Cow::Owned(
                        self.id_settings()
                            .derive(&self.metadata, self.title.as_inlines()),
                    )
                },
                Cow::clone,
            )
    }

    /// Return the section ID, or `None` when the section has none.
    ///
    /// A section has no ID when it was parsed while `sectids` was unset and has
    /// no explicit ID.
    pub(crate) fn effective_id(&self) -> Option<Cow<'a, str>> {
        (Section::explicit_id(&self.metadata).is_some()
            || self.id.is_some()
            || self.id_settings().sectids)
            .then(|| self.id())
    }
}
impl SectionRecord<'_> {
    /// Span from the section's metadata through the end of the heading.
    pub(crate) fn definition_location(&self) -> Location {
        Location {
            absolute_start: self.location.absolute_start,
            absolute_end: self
                .heading_location
                .absolute_end
                .max(self.location.absolute_start),
            start: self.location.start.clone(),
            end: self.heading_location.end.clone(),
        }
    }
}
impl Section<'_> {
    /// Include or exclude this section from automatic numbering.
    ///
    /// [`Section::new`] disables numbering.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn with_numbering(mut self, enabled: bool) -> Self {
        self.set_numbering(enabled);
        self
    }

    /// Replace numbering policy and clear the assigned number.
    #[cfg(test)]
    pub(crate) fn set_numbering(&mut self, enabled: bool) {
        self.numbering = if enabled {
            SectionNumbering::explicitly_enabled()
        } else {
            SectionNumbering::disabled()
        };
    }

    #[cfg(feature = "asg")]
    pub(crate) fn numbering_is_disabled(&self) -> bool {
        !self.numbering.enabled && self.numbering.number.is_none()
    }
}
impl SectionData<'_> {
    pub(crate) fn preserve_toc_number(&self, entry: &mut TocEntry<'_>) {
        entry.set_number(self.numbering.number.clone());
    }

    /// Return the assigned number without presentation punctuation or a signifier.
    ///
    /// Examples are `1`, `1.2`, `IV`, and `A.1`.
    #[must_use]
    pub(crate) fn number(&self) -> Option<&str> {
        self.numbering.number.as_ref().map(SectionNumber::as_str)
    }
}

#[derive(Default)]
struct NumberingState {
    counters: [usize; MAX_SECTION_LEVELS as usize + 1],
    part_counter: usize,
    appendix_counter: usize,
    appendix_letter: Option<char>,
    base_level: Option<SectionLevel>,
}

impl NumberingState {
    fn nested_document() -> Self {
        Self {
            base_level: Some(0),
            ..Self::default()
        }
    }

    fn numbering_level(&mut self, source_level: SectionLevel, kind: SectionKind) -> SectionLevel {
        let level = effective_numbering_level(source_level, kind);
        let Some(base) = &mut self.base_level else {
            return level;
        };
        if *base == 0 {
            *base = level;
        }
        level.saturating_sub(*base).saturating_add(1)
    }

    fn next_part(&mut self) -> SectionNumber {
        self.part_counter = self.part_counter.saturating_add(1);
        SectionNumber::new(to_upper_roman(self.part_counter))
    }

    fn next_appendix(&mut self) -> SectionNumber {
        let index = self.appendix_counter;
        self.appendix_counter = self.appendix_counter.saturating_add(1);
        let letter = char::from(b'A' + u8::try_from(index).unwrap_or(25).min(25));
        self.appendix_letter = Some(letter);
        for counter in self.counters.iter_mut().skip(1) {
            *counter = 0;
        }
        SectionNumber::new(letter.to_string())
    }

    fn next_section(&mut self, level: SectionLevel) -> Option<SectionNumber> {
        if level == 0 || level > MAX_SECTION_LEVELS {
            return None;
        }
        if level == 1 {
            self.appendix_letter = None;
        }

        let level_index = usize::from(level - 1);
        let counter = self.counters.get_mut(level_index)?;
        *counter = counter.saturating_add(1);
        for counter in self.counters.iter_mut().skip(level_index + 1) {
            *counter = 0;
        }

        let mut number = String::new();
        if let Some(letter) = self.appendix_letter {
            number.push(letter);
            for component in self.counters.get(1..=level_index)? {
                use std::fmt::Write as _;
                let _ = write!(number, ".{component}");
            }
        } else {
            for (index, component) in self.counters.get(..=level_index)?.iter().enumerate() {
                use std::fmt::Write as _;
                if index > 0 {
                    number.push('.');
                }
                let _ = write!(number, "{component}");
            }
        }
        Some(SectionNumber::new(number))
    }
}

/// The two numbers a section can have.
///
/// They are the same number except past `sectnumlevels`, where Asciidoctor
/// prints the heading with no number but still numbers a cross-reference to
/// it: with `:sectnumlevels: 1`, a level-2 heading reads `Sub part` while
/// `<<sub>>` reads `Section 1.1`. Keeping them apart, and named, is what lets
/// the table of contents follow the heading and the reference catalog follow
/// Asciidoctor.
#[derive(Clone, Debug, Default)]
struct SectionNumbers {
    /// The number printed in the heading and the table of contents.
    shown: Option<SectionNumber>,
    /// The number a cross-reference to the section quotes.
    reference: Option<SectionNumber>,
}

/// The name Asciidoctor gives a section in a cross-reference: the special
/// section's style, or `part`, `chapter` or `section` by level. It selects the
/// `<name>-refsig` attribute and whether a `full` reference emphasizes the title.
pub(crate) fn reference_name(kind: SectionKind, level: u8, is_book: bool) -> &'static str {
    kind.as_style().unwrap_or(match level {
        0 => "part",
        1 if is_book => "chapter",
        _ => "section",
    })
}

fn update_section_reference(
    section: &Section<'_>,
    name: &'static str,
    numbers: &SectionNumbers,
    references: &mut HashMap<Cow<'_, str>, ReferenceTarget<'_>>,
) {
    if let Some(id) = section.effective_id()
        && let Some(reference) = references.get_mut(id.as_ref())
        && match (section.occurrence(), &reference.occurrence) {
            (Some(section), Some(reference)) => section == reference,
            (None, None) => {
                reference.location.absolute_start == section.location.absolute_start
                    && reference.location.start == section.location.start
            }
            _ => false,
        }
    {
        reference.section = Some(SectionReference {
            name,
            number: numbers.reference.clone(),
        });
    }
}

/// Capture reference numbers, including numbers hidden by `sectnumlevels`.
/// The caller must run this before its first structural edit.
pub(crate) fn extension_reference_numbers(
    blocks: &mut [Block<'_>],
    is_book: bool,
) -> Vec<SectionReference> {
    let mut references = Vec::new();
    let mut state = NumberingState::default();
    let mut record = |_: &mut Section<'_>, numbers: SectionNumbers, name, _: bool| {
        references.push(SectionReference {
            name,
            number: numbers.reference,
        });
    };
    renumber_blocks(blocks, &mut state, is_book, false, true, &mut record);
    references
}

/// Assign numbers after parsing, matching ordered TOC entries by source location.
pub(crate) fn number_parsed_sections<'a>(
    blocks: &mut [Block<'a>],
    toc_entries: &mut [TocEntry<'a>],
    references: &mut HashMap<Cow<'a, str>, ReferenceTarget<'a>>,
    headings: &mut crate::storage::Headings<'a>,
    is_book: bool,
) {
    let mut state = NumberingState::default();
    let mut toc_index = 0;
    let mut record_number =
        |section: &mut Section<'a>, numbers: SectionNumbers, name, record_toc: bool| {
            section.numbering.number.clone_from(&numbers.shown);
            update_section_reference(section, name, &numbers, references);
            if !record_toc {
                return;
            }
            let Some(remaining_entries) = toc_entries.get(toc_index..) else {
                return;
            };
            let Some(relative_index) = remaining_entries
                .iter()
                .position(|entry| toc_entry_matches(section, entry))
            else {
                return;
            };
            toc_index += relative_index;
            if let Some(entry) = toc_entries.get_mut(toc_index) {
                entry.set_number(numbers.shown);
                if let Some(id) = &section.id {
                    entry.id.clone_from(id);
                    if let Some(heading) = headings.get_mut(id.as_ref())
                        && heading.index() == toc_index
                    {
                        heading.set_section(
                            SectionReference {
                                name,
                                number: numbers.reference,
                            },
                            entry,
                        );
                    }
                }
                entry.xreflabel = section
                    .metadata
                    .reftext
                    .as_ref()
                    .or_else(|| {
                        section
                            .metadata
                            .anchors
                            .last()
                            .and_then(|anchor| anchor.xreflabel.as_ref())
                    })
                    .cloned();
                toc_index += 1;
            }
        };
    renumber_blocks(blocks, &mut state, is_book, false, true, &mut record_number);
}

fn toc_entry_matches(section: &Section<'_>, entry: &TocEntry<'_>) -> bool {
    entry.level == section.level
        && entry.kind == section.kind
        && entry.title == section.title
        && section.location.absolute_start <= entry.location.absolute_start
        && section.location.absolute_end >= entry.location.absolute_end
}

fn renumber_blocks<'a, F>(
    blocks: &mut [Block<'a>],
    state: &mut NumberingState,
    mut is_book: bool,
    suppressed: bool,
    record_toc: bool,
    record_number: &mut F,
) where
    F: FnMut(&mut Section<'a>, SectionNumbers, &'static str, bool),
{
    // Every nested body is renumbered with the same walk state.
    macro_rules! recurse {
        ($blocks:expr) => {
            renumber_blocks(
                $blocks,
                state,
                is_book,
                suppressed,
                record_toc,
                record_number,
            )
        };
    }
    for block in blocks {
        match block {
            Block::Section(section) => {
                renumber_section(
                    section,
                    state,
                    is_book,
                    suppressed,
                    record_toc,
                    record_number,
                );
            }
            Block::Admonition(admonition) => recurse!(&mut admonition.blocks),
            Block::UnorderedList(list) => {
                for item in &mut list.items {
                    recurse!(&mut item.blocks);
                }
            }
            Block::OrderedList(list) => {
                for item in &mut list.items {
                    recurse!(&mut item.blocks);
                }
            }
            Block::CalloutList(list) => {
                for item in &mut list.items {
                    recurse!(&mut item.blocks);
                }
            }
            Block::DescriptionList(list) => {
                for item in &mut list.items {
                    if let Some(definition) = &mut item.definition {
                        recurse!(&mut definition.blocks);
                    }
                }
            }
            crate::model::compound_block!(delimited) => recurse!(&mut delimited.body),
            Block::DelimitedTable(crate::Table(delimited)) => renumber_table(
                &mut delimited.body,
                state,
                is_book,
                suppressed,
                record_toc,
                record_number,
            ),
            Block::DelimitedComment(_)
            | Block::DelimitedListing(_)
            | Block::DelimitedLiteral(_)
            | Block::DelimitedPassthrough(_)
            | Block::DelimitedStem(_)
            | Block::DelimitedVerse(_)
            | Block::Paragraph(_)
            | Block::DiscreteHeading(_)
            | Block::PageBreak(_)
            | Block::ThematicBreak(_)
            | Block::TableOfContents(_)
            | Block::Image(_)
            | Block::Audio(_)
            | Block::Video(_)
            | Block::Extension(_)
            | Block::Comment(_) => {}
            Block::DocumentAttribute(attribute) => {
                if attribute.is_accepted() && attribute.name == "doctype" {
                    is_book = attribute
                        .assignment()
                        .value()
                        .and_then(|value| value.as_str())
                        == Some("book");
                }
            }
        }
    }
}

fn renumber_section<'a, F>(
    section: &mut Section<'a>,
    state: &mut NumberingState,
    is_book: bool,
    suppressed: bool,
    record_toc: bool,
    record_number: &mut F,
) where
    F: FnMut(&mut Section<'a>, SectionNumbers, &'static str, bool),
{
    let level = state.numbering_level(section.level, section.kind);
    let participates = section_participates(section, is_book);
    let eligible = participates && !suppressed;
    let both = |number: SectionNumber| SectionNumbers {
        shown: Some(number.clone()),
        reference: Some(number),
    };
    let numbers = if !eligible {
        SectionNumbers::default()
    } else if section.kind == SectionKind::Appendix {
        both(state.next_appendix())
    } else if section.level == 0 && section.kind == SectionKind::Normal {
        both(state.next_part())
    } else {
        let number = state.next_section(level);
        // Past `sectnumlevels` the heading shows no number, but the counter
        // has advanced and a cross-reference still quotes it; see
        // `SectionNumbers`.
        SectionNumbers {
            shown: (level <= section.numbering.max_level)
                .then(|| number.clone())
                .flatten(),
            reference: number,
        }
    };
    record_number(
        section,
        numbers,
        reference_name(section.kind, section.level, is_book),
        record_toc,
    );

    let suppress_children = suppressed
        || (section.kind.is_special() && section.kind != SectionKind::Appendix && !participates);
    renumber_blocks(
        &mut section.content,
        state,
        is_book,
        suppress_children,
        record_toc,
        record_number,
    );
}

fn section_participates(section: &Section<'_>, is_book: bool) -> bool {
    if section.kind == SectionKind::Appendix {
        return true;
    }
    if section.level == 0 && section.kind == SectionKind::Normal {
        return is_book && section.numbering.partnums;
    }
    if !section.numbering.enabled {
        return false;
    }
    match section.kind {
        SectionKind::Normal | SectionKind::Appendix => true,
        SectionKind::Abstract if is_book => true,
        SectionKind::Preface
        | SectionKind::Abstract
        | SectionKind::Dedication
        | SectionKind::Colophon
        | SectionKind::Glossary
        | SectionKind::Bibliography
        | SectionKind::Index => section.numbering.number_all,
    }
}

fn renumber_table<'a, F>(
    table: &mut crate::model::TableContent<'a>,
    state: &mut NumberingState,
    is_book: bool,
    suppressed: bool,
    record_toc: bool,
    record_number: &mut F,
) where
    F: FnMut(&mut Section<'a>, SectionNumbers, &'static str, bool),
{
    for row in table
        .header
        .iter_mut()
        .chain(table.rows.iter_mut())
        .chain(table.footer.iter_mut())
    {
        for column in &mut row.columns {
            if column.style == Some(ColumnStyle::AsciiDoc) {
                let mut nested_state = NumberingState::nested_document();
                renumber_blocks(
                    column.content.explicit_blocks_mut(),
                    &mut nested_state,
                    // AsciiDoc cells start as articles, even inside a book.
                    false,
                    false,
                    false,
                    record_number,
                );
            } else {
                renumber_blocks(
                    column.content.explicit_blocks_mut(),
                    state,
                    is_book,
                    suppressed,
                    record_toc,
                    record_number,
                );
            }
        }
    }
}

fn effective_numbering_level(level: SectionLevel, kind: SectionKind) -> SectionLevel {
    if level == 0 && kind.is_special() {
        1
    } else {
        level
    }
}

fn to_upper_roman(mut number: usize) -> String {
    const NUMERALS: &[(usize, &str)] = &[
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut result = String::new();
    for &(value, numeral) in NUMERALS {
        for _ in 0..number / value {
            result.push_str(numeral);
        }
        number %= value;
    }
    result
}

/// A `SafeId` represents a sanitized ID.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
enum SafeId<'a> {
    Generated(String),
    Explicit(&'a str),
}

impl Display for SafeId<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            // An empty generated slug (a title with no id-able characters)
            // yields an empty id rather than a bare `_`, matching asciidoctor.
            SafeId::Generated(id) if id.is_empty() => Ok(()),
            SafeId::Generated(id) => write!(f, "_{id}"),
            SafeId::Explicit(id) => write!(f, "{id}"),
        }
    }
}

impl<'a> SafeId<'a> {
    /// Return the display-equivalent `&'a str` for this safe id without going
    /// through `format!`/`to_string()`. `Generated` variants are prepended
    /// with `_` into the arena; an empty generated slug stays empty; `Explicit`
    /// is returned unchanged.
    #[must_use]
    fn as_arena_str(&self, arena: &'a Bump) -> &'a str {
        match self {
            SafeId::Generated(id) if id.is_empty() => "",
            SafeId::Generated(id) => {
                let mut s = bumpalo::collections::String::with_capacity_in(id.len() + 1, arena);
                s.push('_');
                s.push_str(id);
                s.into_bump_str()
            }
            SafeId::Explicit(id) => id,
        }
    }
}

impl<'a> Section<'a> {
    fn id_from_title(title: &[InlineNode<'a>]) -> String {
        SectionIdSettings {
            sectids: true,
            prefix: "",
            separator: Some('_'),
        }
        .title_id(title)
    }

    fn append_id_from_inlines(inlines: &[InlineNode<'a>], append: &mut impl FnMut(&str)) {
        for node in inlines {
            match node {
                InlineNode::Extension(call) => append(&call.literal.content),
                InlineNode::Plain(text) => append(&text.content),
                InlineNode::Raw(text) => append(&text.content),
                InlineNode::Verbatim(text) => append(&text.content),
                InlineNode::Formatted(text) => {
                    Self::append_id_from_inlines(text.content.inlines(), append);
                }
                InlineNode::Symbol(symbol) => append(symbol.kind.text()),
                InlineNode::StandaloneCurvedApostrophe(_) => append("'"),
                InlineNode::LineBreak(_) => append(" "),
                InlineNode::Link(link) => {
                    if link.text.is_empty() {
                        append(&link.target.to_string());
                    } else {
                        Self::append_id_from_inlines(link.text.inlines(), append);
                    }
                }
                InlineNode::UrlMacro(url) => {
                    if url.text.is_empty() {
                        append(&url.target.to_string());
                    } else {
                        Self::append_id_from_inlines(url.text.inlines(), append);
                    }
                }
                InlineNode::Mailto(mailto) => {
                    if mailto.text.is_empty() {
                        append(&mailto.target.to_string());
                    } else {
                        Self::append_id_from_inlines(mailto.text.inlines(), append);
                    }
                }
                InlineNode::Autolink(autolink) => append(&autolink.url.to_string()),
                InlineNode::CrossReference(xref) => {
                    if xref.text.is_empty() {
                        append(&xref.target);
                    } else {
                        Self::append_id_from_inlines(xref.text.inlines(), append);
                    }
                }
                InlineNode::IndexTerm(index_term) if index_term.is_visible() => {
                    Self::append_id_from_inlines(index_term.term(), append);
                }
                InlineNode::Passthrough(pass) => append(pass.text.as_deref().unwrap_or_default()),
                InlineNode::KeyboardShortcut(keyboard) => {
                    for (index, key) in keyboard.keys.iter().enumerate() {
                        if index > 0 {
                            append("+");
                        }
                        Self::append_id_from_inlines(key.inlines(), append);
                    }
                }
                InlineNode::Button(button) => {
                    Self::append_id_from_inlines(button.label.inlines(), append);
                }
                InlineNode::MenuPath(menu) => {
                    for (index, item) in menu.items.iter().enumerate() {
                        if index > 0 {
                            append(" > ");
                        }
                        Self::append_id_from_inlines(item.inlines(), append);
                    }
                }
                // Visible index terms are handled by the guarded arm above.
                InlineNode::CharacterReference(_)
                | InlineNode::Anchor(_)
                | InlineNode::Image(_)
                | InlineNode::Footnote(_)
                | InlineNode::Stem(_)
                | InlineNode::Icon(_)
                | InlineNode::IndexTerm(_) => {}
                InlineNode::Callout(callout) => {
                    append(&format!("<{}>", callout.number));
                }
            }
        }
    }

    /// Pick the explicit id if metadata provides one, else None. Shared by
    /// the arena-returning and `String`-returning variants below.
    pub(crate) fn explicit_id<'m>(metadata: &'m BlockMetadata<'a>) -> Option<&'m Cow<'a, str>> {
        metadata.heading_anchor().map(|anchor| &anchor.id)
    }

    /// Generate a section ID based on its title and metadata.
    ///
    /// Checks in order: explicit `metadata.id` (e.g. `[id=foo]`), then the last entry in
    /// `metadata.anchors` (e.g. `[[foo]]`), otherwise auto-generates one from the title
    /// and keeps the slug temporary until its final prefix is known.
    #[must_use]
    fn generate_id(
        arena: &'a Bump,
        metadata: &BlockMetadata<'a>,
        title: &[InlineNode<'a>],
    ) -> SafeId<'a> {
        match Self::explicit_id(metadata) {
            Some(Cow::Borrowed(id)) => SafeId::Explicit(id),
            Some(Cow::Owned(id)) => SafeId::Explicit(arena.alloc_str(id)),
            None => SafeId::Generated(Self::id_from_title(title)),
        }
    }

    /// Generate a section ID based on its title and metadata, returning a `String`
    /// directly.
    ///
    /// Returns the `Display`-formatted form (prefixed with `_` for generated IDs)
    /// without checking for collisions. Use [`SectionData::id`] for parsed sections.
    #[must_use]
    pub(crate) fn generate_id_string(
        metadata: &BlockMetadata<'a>,
        title: &[InlineNode<'a>],
    ) -> String {
        if let Some(id) = Self::explicit_id(metadata) {
            return id.to_string();
        }
        let slug = Self::id_from_title(title);
        if slug.is_empty() {
            slug
        } else {
            format!("_{slug}")
        }
    }
}

impl Serialize for Section<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        self.serialize_content(
            serializer,
            &self.location,
            &self.title,
            (!self.content.is_empty()).then_some(&self.content),
        )
    }
}

impl SectionData<'_> {
    pub(crate) fn serialize_content<S: Serializer>(
        &self,
        serializer: S,
        location: &Location,
        title: &impl Serialize,
        content: Option<&impl Serialize>,
    ) -> Result<S::Ok, S::Error> {
        let mut state = serializer.serialize_map(None)?;
        state.serialize_entry("name", "section")?;
        state.serialize_entry("type", "block")?;
        state.serialize_entry("title", title)?;
        state.serialize_entry("level", &self.level)?;
        if !self.metadata.is_empty_for_serialization() {
            state.serialize_entry("metadata", &self.metadata)?;
        }
        if let Some(blocks) = content {
            state.serialize_entry("blocks", blocks)?;
        }
        state.serialize_entry("location", location)?;
        state.end()
    }
}

#[cfg(test)]
mod tests {
    use crate::{Anchor, Options, Plain, editable::parse};

    use super::*;

    #[test]
    fn test_id_from_title() {
        let inlines: &[InlineNode] = &[InlineNode::Plain(Plain {
            content: "This is a title.".into(),
            location: Location::default(),
            escaped: false,
        })];
        assert_eq!(
            Section::id_from_title(inlines),
            "this_is_a_title".to_string()
        );
        let inlines: &[InlineNode] = &[InlineNode::Plain(Plain {
            content: "This is a----title.".into(),
            location: Location::default(),
            escaped: false,
        })];
        assert_eq!(
            Section::id_from_title(inlines),
            "this_is_a_title".to_string()
        );
    }

    #[test]
    fn generated_ids_include_visible_index_terms_only() -> Result<(), Box<dyn std::error::Error>> {
        let parsed = parse(
            "== Visible ((Flow))\n\n== Hidden (((Concealed)))\n",
            &Options::default(),
        )?;
        let ids: Vec<_> = parsed
            .document_storage()
            .blocks
            .editable_nodes()
            .iter()
            .filter_map(|block| {
                if let Block::Section(section) = block {
                    Some(section.id())
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(ids, ["_visible_flow", "_hidden"]);
        Ok(())
    }

    #[test]
    fn test_id_from_title_strips_leading_separators() {
        // Leading non-alphanumerics must be squeezed away so the `_` prefix
        // added by `SafeId::Generated` does not produce a doubled `__`.
        let inlines: &[InlineNode] = &[InlineNode::Plain(Plain {
            content: "--  Specialized Environments".into(),
            location: Location::default(),
            escaped: false,
        })];
        assert_eq!(
            Section::id_from_title(inlines),
            "specialized_environments".to_string()
        );
        assert_eq!(
            Section::generate_id_string(&BlockMetadata::default(), inlines),
            "_specialized_environments".to_string()
        );
    }

    #[test]
    fn test_id_from_title_all_separators_is_empty() {
        // A title with no id-able characters yields an empty id (not a bare
        // `_`), matching asciidoctor.
        let arena = Bump::new();
        let inlines: &[InlineNode] = &[InlineNode::Plain(Plain {
            content: "---".into(),
            location: Location::default(),
            escaped: false,
        })];
        assert_eq!(Section::id_from_title(inlines), String::new());
        let metadata = BlockMetadata::default();
        assert_eq!(
            Section::generate_id_string(&metadata, inlines),
            String::new()
        );
        let safe_id = Section::generate_id(&arena, &metadata, inlines);
        assert_eq!(safe_id, SafeId::Generated(String::new()));
        assert_eq!(safe_id.to_string(), String::new());
        assert_eq!(safe_id.as_arena_str(&arena), "");
    }

    #[test]
    fn test_id_from_title_preserves_underscores() {
        let inlines: &[InlineNode] = &[InlineNode::Plain(Plain {
            content: "CHART_BOT".into(),
            location: Location::default(),
            escaped: false,
        })];
        assert_eq!(Section::id_from_title(inlines), "chart_bot".to_string());
        let inlines: &[InlineNode] = &[InlineNode::Plain(Plain {
            content: "haiku_robot".into(),
            location: Location::default(),
            escaped: false,
        })];
        assert_eq!(Section::id_from_title(inlines), "haiku_robot".to_string());
        let inlines: &[InlineNode] = &[InlineNode::Plain(Plain {
            content: "meme_transcriber".into(),
            location: Location::default(),
            escaped: false,
        })];
        assert_eq!(
            Section::id_from_title(inlines),
            "meme_transcriber".to_string()
        );
    }

    #[test]
    fn test_section_generate_id() {
        let arena = Bump::new();
        let inlines: &[InlineNode] = &[InlineNode::Plain(Plain {
            content: "This is a b__i__g title.".into(),
            location: Location::default(),
            escaped: false,
        })];
        // metadata has an empty id
        let metadata = BlockMetadata::default();
        assert_eq!(
            Section::generate_id(&arena, &metadata, inlines),
            SafeId::Generated("this_is_a_b_i_g_title".into())
        );

        // metadata has a specific id in metadata.id
        let mut metadata = BlockMetadata::default();
        metadata.id = Some(Box::new(Anchor::new("custom_id", Location::default())));
        assert_eq!(
            Section::generate_id(&arena, &metadata, inlines),
            SafeId::Explicit("custom_id")
        );

        // metadata has anchor in metadata.anchors (from [[id]] or [#id] syntax)
        let mut metadata = BlockMetadata::default();
        metadata.anchors = vec![Anchor::new("anchor_id", Location::default())];
        assert_eq!(
            Section::generate_id(&arena, &metadata, inlines),
            SafeId::Explicit("anchor_id")
        );

        // with multiple anchors, the last one is used (matches asciidoctor behavior)
        let mut metadata = BlockMetadata::default();
        metadata.anchors = vec![
            Anchor::new("first_anchor", Location::default()),
            Anchor::new("last_anchor", Location::default()),
        ];
        assert_eq!(
            Section::generate_id(&arena, &metadata, inlines),
            SafeId::Explicit("last_anchor")
        );

        // metadata.id takes precedence over metadata.anchors
        let mut metadata = BlockMetadata::default();
        metadata.id = Some(Box::new(Anchor::new("from_id", Location::default())));
        metadata.anchors = vec![Anchor::new("from_anchors", Location::default())];
        assert_eq!(
            Section::generate_id(&arena, &metadata, inlines),
            SafeId::Explicit("from_id")
        );
    }
}
