use std::{
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
};

use acdc_pdf_typst::Writer;

#[derive(Debug, Default)]
pub(crate) struct IndexCatalog {
    terms: BTreeMap<TermKey, IndexEntry>,
    next_anchor: usize,
    next_catalog: usize,
    suspended: bool,
    /// Captured markup also determines the sort order and definition label.
    pub(super) capturing_term: bool,
}

#[derive(Debug, Eq, PartialEq)]
struct TermKey {
    folded: String,
    plain: String,
    markup: String,
}

impl TermKey {
    fn new(term: CatalogTerm) -> Self {
        Self {
            folded: term.plain.to_ascii_lowercase(),
            plain: term.plain,
            markup: term.markup,
        }
    }
}

impl Ord for TermKey {
    fn cmp(&self, other: &Self) -> Ordering {
        self.folded
            .cmp(&other.folded)
            .then_with(|| self.plain.cmp(&other.plain))
            .then_with(|| self.markup.cmp(&other.markup))
    }
}

impl PartialOrd for TermKey {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Debug, Default)]
struct IndexEntry {
    anchors: Vec<usize>,
    children: BTreeMap<TermKey, IndexEntry>,
    relationship: Option<IndexRelationship>,
}

#[derive(Debug)]
pub(crate) struct CatalogTerm {
    pub(crate) plain: String,
    pub(crate) markup: String,
}

pub(crate) struct CatalogEntry {
    pub(crate) primary: CatalogTerm,
    pub(crate) secondary: Option<CatalogTerm>,
    pub(crate) tertiary: Option<CatalogTerm>,
    pub(crate) relationship: CatalogRelationship,
}

pub(crate) enum CatalogRelationship {
    None,
    See(CatalogTerm),
    SeeAlso(Vec<CatalogTerm>),
}

#[derive(Debug)]
enum IndexRelationship {
    See(TermKey),
    SeeAlso(BTreeSet<TermKey>),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PageSequenceStyle {
    Term,
    Page,
    Range,
    Print,
}

impl PageSequenceStyle {
    pub(crate) fn from_attributes(value: Option<&str>, media: Option<&str>) -> Self {
        if media.is_some_and(|media| media != "screen") {
            return Self::Print;
        }
        match value {
            Some("page") => Self::Page,
            Some("range") => Self::Range,
            _ => Self::Term,
        }
    }

    const fn typst(self) -> &'static str {
        match self {
            Self::Term => "term",
            Self::Page => "page",
            Self::Range => "range",
            Self::Print => "print",
        }
    }
}

impl IndexCatalog {
    pub(crate) fn set_suspended(&mut self, suspended: bool) -> bool {
        std::mem::replace(&mut self.suspended, suspended)
    }

    pub(crate) const fn is_suspended(&self) -> bool {
        self.suspended || self.capturing_term
    }

    pub(crate) fn add(&mut self, entry: CatalogEntry) -> Option<usize> {
        if self.is_suspended() {
            return None;
        }
        self.next_anchor += 1;
        let anchor = self.next_anchor;
        self.insert(entry, Some(anchor));
        Some(anchor)
    }

    pub(crate) fn register(&mut self, entry: CatalogEntry) {
        self.insert(entry, None);
    }

    fn insert(&mut self, entry: CatalogEntry, anchor: Option<usize>) {
        let primary = self.terms.entry(TermKey::new(entry.primary)).or_default();
        let target = match (entry.secondary, entry.tertiary) {
            (Some(secondary), Some(tertiary)) => primary
                .children
                .entry(TermKey::new(secondary))
                .or_default()
                .children
                .entry(TermKey::new(tertiary))
                .or_default(),
            (Some(secondary), None) => primary.children.entry(TermKey::new(secondary)).or_default(),
            (None, _) => primary,
        };
        if let Some(anchor) = anchor {
            target.anchors.push(anchor);
        }
        target.merge_relationship(entry.relationship);
    }

    pub(crate) fn write(
        &mut self,
        writer: &mut Writer,
        sequence_style: PageSequenceStyle,
        columns: usize,
        column_gap_pt: f64,
    ) {
        writer.write_raw_markup(if sequence_style == PageSequenceStyle::Print {
            INDEX_PRINT_PAGE_HELPER
        } else {
            INDEX_PAGE_HELPER
        });
        if columns > 1 {
            let _ = writeln!(writer, "#columns({columns}, gutter: {column_gap_pt}pt)[");
        }
        self.next_catalog += 1;
        let catalog = self.next_catalog;
        let definitions = definition_labels(&self.terms, catalog);

        let mut categories: BTreeMap<String, Vec<(&TermKey, &IndexEntry)>> = BTreeMap::new();
        for (term, entry) in &self.terms {
            categories
                .entry(category_for(&term.plain))
                .or_default()
                .push((term, entry));
        }

        for (category_index, (category, terms)) in categories.iter().enumerate() {
            if category_index > 0 {
                writer.write_raw_markup("#v(0.75em)\n");
            }
            writer.write_raw_markup("#text(weight: \"bold\")[#");
            writer.write_string_literal(category);
            writer.write_raw_markup("]\n#v(0.25em)\n");
            for (term, entry) in terms {
                write_entry(
                    writer,
                    term,
                    entry,
                    0,
                    sequence_style,
                    &definitions,
                    catalog,
                );
            }
        }
        if columns > 1 {
            writer.write_raw_markup("]\n");
        }
    }
}

impl IndexEntry {
    fn merge_relationship(&mut self, relationship: CatalogRelationship) {
        match relationship {
            CatalogRelationship::None => {}
            CatalogRelationship::See(target) => {
                if !matches!(self.relationship, Some(IndexRelationship::See(_))) {
                    self.relationship = Some(IndexRelationship::See(TermKey::new(target)));
                }
            }
            CatalogRelationship::SeeAlso(targets) => match &mut self.relationship {
                Some(IndexRelationship::See(_)) => {}
                Some(IndexRelationship::SeeAlso(existing)) => {
                    existing.extend(targets.into_iter().map(TermKey::new));
                }
                None => {
                    self.relationship = Some(IndexRelationship::SeeAlso(
                        targets.into_iter().map(TermKey::new).collect(),
                    ));
                }
            },
        }
    }
}

fn category_for(term: &str) -> String {
    term.chars().next().map_or_else(
        || "@".to_owned(),
        |first| {
            if first.is_alphabetic() {
                first.to_uppercase().collect()
            } else {
                "@".to_owned()
            }
        },
    )
}

fn write_entry(
    writer: &mut Writer,
    term: &TermKey,
    entry: &IndexEntry,
    depth: usize,
    sequence_style: PageSequenceStyle,
    definitions: &BTreeMap<String, String>,
    catalog: usize,
) {
    let definition = (depth == 0).then(|| definitions.get(&term.plain)).flatten();
    if let Some(definition) = definition
        && *definition == definition_label(term, catalog)
    {
        writer.write_raw_markup("#metadata(none) <");
        writer.write_raw_markup(definition);
        writer.write_raw_markup(">\n");
    }
    if depth > 0 {
        let _ = write!(writer, "#pad(left: {depth} * 1.25em)[");
    }
    writer.write_raw_markup("#par(hanging-indent: 1em)[");
    writer.write_raw_markup(&term.markup);
    if !matches!(entry.relationship, Some(IndexRelationship::See(_))) && !entry.anchors.is_empty() {
        writer.write_raw_markup("#_acdc_index_pages((");
        for anchor in &entry.anchors {
            let _ = write!(writer, "<__indexterm-{anchor}>,");
        }
        let _ = write!(writer, "), \"{}\")", sequence_style.typst());
    }
    if let Some(IndexRelationship::See(target)) = &entry.relationship {
        writer.write_raw_markup(" (see ");
        write_relationship_target(writer, target, sequence_style, definitions);
        writer.write_raw_markup(")");
    }
    writer.write_raw_markup("]");
    if depth > 0 {
        writer.write_raw_markup("]");
    }
    writer.write_raw_markup("\n");

    if let Some(IndexRelationship::SeeAlso(targets)) = &entry.relationship {
        for target in targets {
            write_see_also(writer, target, depth + 1, sequence_style, definitions);
        }
    }

    for (child, child_entry) in &entry.children {
        write_entry(
            writer,
            child,
            child_entry,
            depth + 1,
            sequence_style,
            definitions,
            catalog,
        );
    }
}

fn write_see_also(
    writer: &mut Writer,
    target: &TermKey,
    depth: usize,
    sequence_style: PageSequenceStyle,
    definitions: &BTreeMap<String, String>,
) {
    let _ = write!(
        writer,
        "#pad(left: {depth} * 1.25em)[#par(hanging-indent: 1em)[(see also "
    );
    write_relationship_target(writer, target, sequence_style, definitions);
    writer.write_raw_markup(")]]\n");
}

fn write_relationship_target(
    writer: &mut Writer,
    target: &TermKey,
    sequence_style: PageSequenceStyle,
    definitions: &BTreeMap<String, String>,
) {
    if sequence_style != PageSequenceStyle::Print
        && let Some(definition) = definitions.get(&target.plain)
    {
        writer.write_raw_markup("#link(<");
        writer.write_raw_markup(definition);
        writer.write_raw_markup(">)[");
        writer.write_raw_markup(&target.markup);
        writer.write_raw_markup("]");
    } else {
        writer.write_raw_markup(&target.markup);
    }
}

fn definition_labels(
    terms: &BTreeMap<TermKey, IndexEntry>,
    catalog: usize,
) -> BTreeMap<String, String> {
    let mut targets = BTreeSet::new();
    collect_relationship_targets(terms.values(), &mut targets);
    targets
        .into_iter()
        .filter_map(|target| {
            terms
                .keys()
                .find(|term| term.plain == target)
                .map(|term| (target, definition_label(term, catalog)))
        })
        .collect()
}

fn collect_relationship_targets<'a>(
    entries: impl Iterator<Item = &'a IndexEntry>,
    targets: &mut BTreeSet<String>,
) {
    for entry in entries {
        match &entry.relationship {
            Some(IndexRelationship::See(target)) => {
                targets.insert(target.plain.clone());
            }
            Some(IndexRelationship::SeeAlso(related)) => {
                targets.extend(related.iter().map(|target| target.plain.clone()));
            }
            None => {}
        }
        collect_relationship_targets(entry.children.values(), targets);
    }
}

fn definition_label(term: &TermKey, catalog: usize) -> String {
    let mut label = if catalog == 1 {
        String::from("__indextermdef-")
    } else {
        format!("__indextermdef-{catalog}-")
    };
    for byte in term.plain.bytes().chain([0]).chain(term.markup.bytes()) {
        let _ = write!(label, "{byte:02x}");
    }
    label
}

const INDEX_PAGE_HELPER: &str = r#"#let _acdc_index_pages(targets, sequence) = context {
  let occurrences = targets
    .map(target => {
      let location = query(target).last().location()
      (location, counter(page).at(location).first())
    })
    .sorted(key: occurrence => occurrence.first().page())
  if sequence == "page" or sequence == "range" {
    occurrences = occurrences.dedup(key: occurrence => occurrence.last())
  }
  let linked = occurrence => link(
    occurrence.first(),
    counter(page).display(at: occurrence.first()),
  )
  let pages = if sequence == "range" {
    let ranges = ()
    for occurrence in occurrences {
      if ranges.len() > 0 and occurrence.last() == ranges.last().last().last() + 1 {
        let previous = ranges.pop()
        ranges.push((previous.first(), occurrence))
      } else {
        ranges.push((occurrence, occurrence))
      }
    }
    ranges.map(range => if range.first().last() == range.last().last() {
      linked(range.first())
    } else {
      linked(range.first()) + [-] + linked(range.last())
    })
  } else {
    occurrences.map(linked)
  }
  if pages.len() > 0 {
    [, ] + pages.join[, ]
  }
}
"#;

const INDEX_PRINT_PAGE_HELPER: &str = r#"#let _acdc_index_pages(targets, sequence) = context {
  let occurrences = targets
    .map(target => {
      let location = query(target).last().location()
      let page = counter(page).at(location).first()
      let physical = location.page()
      let arabic = location.page-numbering() == "1" or (
        _acdc_arabic_page_start != none and physical >= _acdc_arabic_page_start
      )
      let sequence-page = if arabic or (
        _acdc_arabic_page_start != none and physical + 1 == _acdc_arabic_page_start
      ) { physical } else { 0 }
      (location, page, sequence-page)
    })
    .sorted(key: occurrence => occurrence.first().page())
    .dedup(key: occurrence => (occurrence.at(1), occurrence.last()))
  let ranges = ()
  for occurrence in occurrences {
    if ranges.len() > 0 and occurrence.last() == ranges.last().last().last() + 1 {
      let previous = ranges.pop()
      ranges.push((previous.first(), occurrence))
    } else {
      ranges.push((occurrence, occurrence))
    }
  }
  let displayed = occurrence => counter(page).display(at: occurrence.first())
  let pages = ranges.map(range => if range.first().last() == range.last().last() {
    displayed(range.first())
  } else {
    displayed(range.first()) + [-] + displayed(range.last())
  })
  if pages.len() > 0 {
    [, ] + pages.join[, ]
  }
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sequence_style_defaults_to_each_term_occurrence() {
        assert_eq!(
            PageSequenceStyle::from_attributes(None, None),
            PageSequenceStyle::Term
        );
        assert_eq!(
            PageSequenceStyle::from_attributes(Some("unknown"), Some("screen")),
            PageSequenceStyle::Term
        );
        assert_eq!(
            PageSequenceStyle::from_attributes(Some("page"), None),
            PageSequenceStyle::Page
        );
        assert_eq!(
            PageSequenceStyle::from_attributes(Some("range"), Some("screen")),
            PageSequenceStyle::Range
        );
        assert_eq!(
            PageSequenceStyle::from_attributes(Some("page"), Some("print")),
            PageSequenceStyle::Print
        );
        assert_eq!(
            PageSequenceStyle::from_attributes(Some("term"), Some("prepress")),
            PageSequenceStyle::Print
        );
    }

    #[test]
    fn term_keys_sort_case_insensitively_then_by_original_text() {
        let term = |plain: &str| {
            TermKey::new(CatalogTerm {
                plain: plain.to_owned(),
                markup: plain.to_owned(),
            })
        };
        let mut terms = [
            term("apple"),
            term("Zebra"),
            term("Apple"),
            term("animal"),
            term("Animal"),
        ];
        terms.sort();

        assert_eq!(
            terms.map(|term| term.plain),
            ["Animal", "animal", "Apple", "apple", "Zebra"]
        );
    }

    #[test]
    fn categories_use_unicode_letters_and_group_other_terms_under_at() {
        assert_eq!(category_for("éclair"), "É");
        assert_eq!(category_for("βeta"), "Β");
        assert_eq!(category_for("42 tools"), "@");
        assert_eq!(category_for(""), "@");
    }
}
