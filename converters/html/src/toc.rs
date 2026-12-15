use std::{borrow::Cow, io::Write, ops::Range};

use acdc_converters_core::{
    TraversalContext,
    section::book_chapter_signifier,
    toc::{Config as TocConfig, NumberingConfig, entry_level, has_parts, number_prefixes},
};
use acdc_parser::{
    SectionKind,
    ast::{TableOfContentsRef, TocEntryRef},
};

use crate::{Error, HtmlVariant, HtmlVisitor};

struct TocRenderConfig<'a> {
    max_level: u8,
    section_numbers: &'a [Option<String>],
    semantic: bool,
    /// Whether the document has normal level-0 parts.
    /// Controls where level-0 special sections are placed; see [`entry_level`].
    has_real_parts: bool,
}

/// Render TOC entries recursively.
///
/// When `parts_at_current_level` is true, level-0 entries (parts) are rendered
/// alongside level-1 entries in the same list. This matches asciidoctor behavior
/// when pre-part sections exist before the first level-0 section.
fn render_entries<'a, 'doc, W: Write>(
    traversal: &mut TraversalContext<'a>,
    entries: &[TocEntryRef<'doc>],
    visitor: &mut HtmlVisitor<'a, '_, W>,
    config: &TocRenderConfig,
    current_level: u8,
    range: Range<usize>,
    parts_at_current_level: bool,
) -> Result<(), Error> {
    if current_level > config.max_level {
        return Ok(());
    }

    // When parts_at_current_level is true, include level-0 entries alongside
    // level-1 entries. Only include level-1 entries that appear before the
    // first level-0 entry (pre-part sections); level-1 entries after a part
    // are children of that part.
    // Only normal level-0 sections are parts.
    let first_real_part_idx = if parts_at_current_level {
        entries
            .get(range.clone())
            .unwrap_or_default()
            .iter()
            .position(|entry| entry.level() == 0 && entry.kind() == SectionKind::Normal)
            .map(|index| range.start + index)
    } else {
        None
    };

    // Slice before adapting the entries. Skipping through a mapped iterator
    // walks its prefix again for every sibling and becomes quadratic.
    let current_level_entries: Vec<(usize, TocEntryRef<'doc>)> = entries
        .get(range.clone())
        .unwrap_or_default()
        .iter()
        .copied()
        .enumerate()
        .map(|(index, entry)| (range.start + index, entry))
        .filter(|(idx, entry)| {
            let eff_level = entry_level(*entry, config.has_real_parts);
            if eff_level == current_level {
                // When merging, only include level-1 entries before the first part
                if let Some(first_l0) = first_real_part_idx {
                    *idx < first_l0 || entry.level() != current_level
                } else {
                    true
                }
            } else {
                // Merge level-0 parts into the level-1 tier when required.
                parts_at_current_level && entry.level() == 0 && eff_level == 0
            }
        })
        .collect();

    if current_level_entries.is_empty() {
        return Ok(());
    }

    if config.semantic {
        writeln!(
            visitor.writer_mut(),
            "<ol class=\"toc-list level-{current_level}\">"
        )?;
    } else {
        writeln!(
            visitor.writer_mut(),
            "<ul class=\"sectlevel{current_level}\">"
        )?;
    }

    for (i, (entry_index, entry)) in current_level_entries.iter().enumerate() {
        writeln!(visitor.writer_mut(), "<li>")?;
        write!(
            visitor.writer_mut(),
            "<a href=\"#{}\">",
            crate::inlines::escape_attribute(entry.id())
        )?;

        // Include section number if available
        if let Some(Some(number)) = config.section_numbers.get(*entry_index) {
            write!(visitor.writer_mut(), "{number}")?;
        }

        visitor.visit_link_title(traversal, entry.title())?;

        writeln!(visitor.writer_mut(), "</a>")?;
        // Find children: entries that come after this one but before the next
        // entry at the current tier
        let start_search = entry_index + 1;
        let end_search = if let Some(next_entry) = current_level_entries.get(i + 1) {
            next_entry.0 // Next entry at current level
        } else {
            range.end // End of this subtree
        };

        // A source level-0 special section is presented at the chapter tier, so
        // its valid children start at source level 2.
        let child_level = if entry.level() == 0 && entry.kind().is_special() {
            2
        } else {
            entry_level(*entry, config.has_real_parts) + 1
        };

        let children = start_search..end_search;
        let has_children = entries
            .get(children.clone())
            .unwrap_or_default()
            .iter()
            .any(|entry| entry.level() == child_level);

        if has_children && child_level <= config.max_level {
            render_entries(
                traversal,
                entries,
                visitor,
                config,
                child_level,
                children,
                false, // no more merging in nested lists
            )?;
        }
        writeln!(visitor.writer_mut(), "</li>")?;
    }

    if config.semantic {
        writeln!(visitor.writer_mut(), "</ol>")?;
    } else {
        writeln!(visitor.writer_mut(), "</ul>")?;
    }
    Ok(())
}

fn section_numbers(
    traversal: &TraversalContext<'_>,
    entries: &[TocEntryRef<'_>],
) -> Vec<Option<String>> {
    let signifier = |name| {
        let value = traversal.get(name)?;
        let text = value.text()?;
        Some(if crate::document_supplied_setting(traversal, name) {
            Cow::Owned(crate::inlines::render_setting_text(value))
        } else {
            Cow::Borrowed(text)
        })
    };
    let part = signifier("part-signifier");
    let chapter =
        book_chapter_signifier(traversal, None).and_then(|_| signifier("chapter-signifier"));
    let appendix = signifier("appendix-caption");
    let mut config = NumberingConfig::new(traversal, part.as_deref(), chapter.as_deref());
    if let Some(caption) = appendix.as_deref() {
        config = config.with_appendix_caption(caption);
    }
    number_prefixes(entries.iter().copied(), &config)
}

fn toc_class(toc_macro: Option<TableOfContentsRef<'_>>, default: &str, embedded: bool) -> String {
    if let Some(toc_macro) = toc_macro {
        let roles = toc_macro.metadata().roles();
        if roles.is_present() {
            let mut class = String::new();
            for role in roles.iter() {
                if !class.is_empty() {
                    class.push(' ');
                }
                class.push_str(role);
            }
            return crate::inlines::escape_attribute_preserving_references(&class).into_owned();
        }
    }
    crate::inlines::escape_attribute_preserving_references(if embedded && default == "toc2" {
        "toc"
    } else {
        default
    })
    .into_owned()
}

impl<'a, W: Write> HtmlVisitor<'a, '_, W> {
    pub(crate) fn render_toc(
        &mut self,
        traversal: &mut TraversalContext<'a>,
        toc_macro: Option<TableOfContentsRef<'_>>,
        placement: &str,
    ) -> Result<(), Error> {
        let converter = self.converter.clone();
        let config = TocConfig::resolve(toc_macro, traversal);

        // Determine if TOC should render at this placement point
        // - "auto" placement point accepts: auto, left, right, top, bottom (all render in header)
        // - "preamble" placement point accepts: preamble
        // - "macro" placement point accepts: macro
        let should_render = match placement {
            "auto" => matches!(
                config.placement(),
                "auto" | "left" | "right" | "top" | "bottom"
            ),
            other => config.placement() == other,
        };

        if should_render && !converter.toc_entries.is_empty() {
            let semantic = converter.variant() == HtmlVariant::Semantic;
            let embedded = self.render_options.embedded;

            // Embedded output downgrades only the default sidebar class.
            let toc_class = toc_class(toc_macro, config.toc_class(), embedded);

            // toc::[] macro adds class="title" to the toctitle div
            let is_macro = placement == "macro";

            let entries = converter.toc_entries.as_slice();
            let section_numbers = section_numbers(traversal, entries);

            let title = config
                .title_value()
                .map(crate::inlines::render_attribute_text);
            if semantic {
                writeln!(
                    self.writer_mut(),
                    "<nav id=\"toc\" class=\"{toc_class}\" role=\"doc-toc\">"
                )?;
                let title = title.as_deref().unwrap_or("Table of Contents");
                writeln!(self.writer_mut(), "<h2 id=\"toc-title\">{title}</h2>")?;
            } else {
                writeln!(self.writer_mut(), "<div id=\"toc\" class=\"{toc_class}\">")?;
                let title_class = if is_macro { " class=\"title\"" } else { "" };
                if let Some(title) = title {
                    writeln!(
                        self.writer_mut(),
                        "<div id=\"toctitle\"{title_class}>{title}</div>"
                    )?;
                } else {
                    writeln!(
                        self.writer_mut(),
                        "<div id=\"toctitle\"{title_class}>Table of Contents</div>"
                    )?;
                }
            }

            // Determine starting level: use the first entry's effective level.
            // Only normal level-0 sections count as parts. A level-0 special
            // section can sit at that tier without establishing a part.
            // When pre-part sections (level 1) appear before the first part (level 0),
            // the outer list starts at sectlevel1 and parts are merged into that tier.
            let has_real_parts = has_parts(entries.iter().copied());
            let first_level = entries
                .first()
                .copied()
                .map_or(1, |entry| entry_level(entry, has_real_parts));
            let parts_at_current_level = first_level > 0 && has_real_parts;
            let start_level = if parts_at_current_level {
                1
            } else {
                first_level
            };

            let render_config = TocRenderConfig {
                max_level: config.levels(),
                section_numbers: &section_numbers,
                semantic,
                has_real_parts,
            };
            render_entries(
                traversal,
                entries,
                self,
                &render_config,
                start_level,
                0..entries.len(),
                parts_at_current_level,
            )?;
            if semantic {
                writeln!(self.writer_mut(), "</nav>")?;
            } else {
                writeln!(self.writer_mut(), "</div>")?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use acdc_converters_core::Options as ConverterOptions;
    use acdc_parser::{CompatibilityMode, Options, ast::BlockKind, parse};

    use super::toc_class;
    use crate::{Converter, HtmlVariant, RenderOptions};

    #[rstest::rstest]
    fn many_siblings_keep_nested_lists_and_global_section_numbers(
        #[values(HtmlVariant::Standard, HtmlVariant::Semantic)] variant: HtmlVariant,
        #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let mut source = String::from("= Contents\n:toc:\n:toclevels: 3\n:sectnums:\n\n");
        for index in 0..64 {
            writeln!(
                source,
                "== Parent {index}\n\n=== Child {index}\n\n==== Leaf {index}\n"
            )?;
        }
        let parsed = parse(
            &source,
            &Options::builder().with_compatibility_mode(mode).build()?,
        )?;
        let converter = Converter::new_with_variant(
            ConverterOptions::default(),
            Options::builder().with_compatibility_mode(mode),
            variant,
        )?;
        let output = converter.convert_to_string(parsed.document(), &RenderOptions::default())?;
        let tag = if variant == HtmlVariant::Semantic {
            "ol class=\"toc-list level-"
        } else {
            "ul class=\"sectlevel"
        };
        assert_eq!(output.matches(&format!("<{tag}1\">")).count(), 1);
        assert_eq!(output.matches(&format!("<{tag}2\">")).count(), 64);
        assert_eq!(output.matches(&format!("<{tag}3\">")).count(), 64);
        let mut previous = 0;
        for index in 0..64 {
            let number = index + 1;
            for (name, prefix) in [
                ("Parent", format!("{number}.")),
                ("Child", format!("{number}.1.")),
                ("Leaf", format!("{number}.1.1.")),
            ] {
                let link = format!(
                    "<a href=\"#_{}_{index}\">{prefix} {name} {index}</a>",
                    name.to_lowercase()
                );
                assert_eq!(
                    output.matches(&link).count(),
                    1,
                    "{variant:?} {mode:?}: {link}"
                );
                let position = output.find(&link).ok_or("missing TOC link")?;
                assert!(position > previous);
                previous = position;
            }
        }
        Ok(())
    }

    #[rstest::rstest]
    #[case("toc::[role=\"custom second\"]", "custom second", "custom second")]
    #[case("[.preceding]\ntoc::[]", "preceding", "preceding")]
    #[case(
        "[.preceding]\ntoc::[role=\"last second\"]",
        "last second",
        "preceding last second"
    )]
    #[case("toc::[roles=\"alias second\"]", "alias second", "alias second")]
    #[case("toc::[role=\"toc2\"]", "toc2", "toc2")]
    #[case("toc::[]", "configured", "configured")]
    #[case("toc::[role=\"\"]", "", "")]
    #[case("[.preceding]\ntoc::[role=\"\"]", "", "preceding")]
    fn authored_roles_replace_the_default_without_losing_parser_selection(
        #[case] source: &str,
        #[case] asciidoctor: &str,
        #[case] draft: &str,
        #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)] mode: CompatibilityMode,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let parsed = parse(
            source,
            &Options::builder().with_compatibility_mode(mode).build()?,
        )?;
        let BlockKind::TableOfContents(toc) =
            parsed.document().blocks().next().ok_or("toc")?.kind()
        else {
            return Err("toc".into());
        };
        assert_eq!(
            toc_class(Some(toc), "configured", true),
            if mode == CompatibilityMode::Asciidoctor {
                asciidoctor
            } else {
                draft
            }
        );
        Ok(())
    }

    #[test]
    fn only_default_sidebar_classes_are_downgraded_in_embedded_output() {
        assert_eq!(toc_class(None, "toc2", true), "toc");
        assert_eq!(toc_class(None, "toc2", false), "toc2");
        assert_eq!(toc_class(None, "custom", true), "custom");
        assert_eq!(toc_class(None, "a&b\"c", true), "a&amp;b&quot;c");
    }
}
