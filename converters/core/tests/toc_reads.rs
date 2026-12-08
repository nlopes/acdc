//! TOC configuration and numbering retain authored controls and catalog order.

use acdc_converters_core::{
    TraversalContext,
    toc::{Config, NumberingConfig, entry_level, has_parts, number_prefixes},
};
use acdc_parser::{
    CompatibilityMode, Options, SectionKind,
    ast::{BlockKind, BlockRef},
    parse,
};

type Error = Box<dyn std::error::Error>;

const BOOK: &str = "= Book\n:doctype: book\n:sectnums:\n:partnums:\n\n[preface]\n= Preface\n\n=== Preface Topic\n\n= Part\n\n== Chapter\n\n=== Topic\n\n[appendix]\n== Appendix Material\n\n=== Appendix Topic\n";

#[test]
fn local_levels_keep_exact_text_parsing_and_document_fallback() -> Result<(), Error> {
    for (local, expected) in [
        ("", 4),
        ("levels", 4),
        ("levels=\"\"", 4),
        ("levels=0", 0),
        ("levels=255", 255),
        ("levels=256", 4),
        ("levels=\" 3 \"", 4),
        ("levels='\"3\"'", 4),
        ("levels=3", 3),
    ] {
        let source = format!("= Manual\n:toc: macro\n:toclevels: 4\n\ntoc::[{local}]\n");
        let parsed = parse(&source, &Options::default())?;
        let Some(BlockKind::TableOfContents(toc)) =
            parsed.document().blocks().next().map(BlockRef::kind)
        else {
            return Err("missing TOC macro".into());
        };
        let context = TraversalContext::new(parsed.document().attributes());
        let config = Config::resolve(Some(toc), &context);
        assert_eq!(config.levels(), expected, "{local}");
        assert_eq!(config.placement(), "macro");
        assert_eq!(config.toc_class(), "toc");
    }
    Ok(())
}

#[test]
fn configuration_keeps_placement_class_and_empty_title_rules() -> Result<(), Error> {
    for (attributes, placement, class, title, levels) in [
        ("", "none", "toc", Some("Table of Contents"), 2),
        (":toc:\n", "auto", "toc", Some("Table of Contents"), 2),
        (":toc: left\n", "left", "toc2", Some("Table of Contents"), 2),
        (
            ":toc: right\n:toc-class: custom\n:toc-title:\n",
            "right",
            "custom",
            None,
            2,
        ),
        (
            ":toc: preamble\n:toc-class:\n:toc-title: Contents\n:toclevels: 3\n",
            "preamble",
            "toc",
            Some("Contents"),
            3,
        ),
        (
            ":toc!:\n:toc-title!:\n:toclevels: 256\n",
            "none",
            "toc",
            None,
            2,
        ),
    ] {
        let source = format!("= Manual\n{attributes}\nText.\n");
        let parsed = parse(&source, &Options::default())?;
        let context = TraversalContext::new(parsed.document().attributes());
        let config = Config::resolve(None, &context);
        assert_eq!(config.placement(), placement, "{attributes}");
        assert_eq!(config.toc_class(), class, "{attributes}");
        assert_eq!(config.title(), title, "{attributes}");
        assert_eq!(config.levels(), levels, "{attributes}");
    }
    Ok(())
}

#[test]
fn numbering_keeps_catalog_alignment_parts_specials_and_appendix_controls() -> Result<(), Error> {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        let parsed = parse(BOOK, &options)?;
        let entries: Vec<_> = parsed.document().toc_entries().collect();
        assert_eq!(entries.len(), 7);
        assert!(has_parts(parsed.document().toc_entries()));
        let [preface, _, part, ..] = entries.as_slice() else {
            return Err("missing book entries".into());
        };
        assert_eq!(entry_level(*preface, false), 1);
        assert_eq!(entry_level(*preface, true), 0);
        assert_eq!(entry_level(*part, false), 0);
        assert_eq!(preface.kind(), SectionKind::Preface);
        let context = TraversalContext::new(parsed.document().attributes());
        assert_eq!(
            number_prefixes(
                entries.iter().copied(),
                &NumberingConfig::new(&context, Some("Part"), Some("Chapter"))
            ),
            [
                None,
                None,
                Some("Part I: ".into()),
                Some("Chapter 1. ".into()),
                Some("1.1. ".into()),
                Some("Appendix A: ".into()),
                Some("A.1. ".into())
            ]
        );
        for (declaration, expected) in [
            (":appendix-caption!:\n", "A. "),
            (":appendix-caption:\n", "Appendix A: "),
            (":appendix-caption: Annex\n", "Annex A: "),
        ] {
            let source = BOOK.replacen(":partnums:\n", &format!(":partnums:\n{declaration}"), 1);
            let parsed = parse(&source, &options)?;
            let context = TraversalContext::new(parsed.document().attributes());
            let numbers = number_prefixes(
                parsed.document().toc_entries(),
                &NumberingConfig::new(&context, None, None),
            );
            assert_eq!(
                numbers.get(5).ok_or("missing appendix prefix")?.as_deref(),
                Some(expected)
            );
        }
    }
    Ok(())
}

#[test]
fn typed_catalog_helpers_accept_single_pass_and_temporary_inputs() -> Result<(), Error> {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        let parsed = parse(BOOK, &options)?;
        let entries: Vec<_> = parsed.document().toc_entries().collect();
        let mut remaining = parsed.document().toc_entries();
        let mut pulled = 0;
        let input = std::iter::from_fn(|| {
            let entry = remaining.next()?;
            pulled += 1;
            Some(entry)
        });
        assert!(has_parts(input));
        assert_eq!(pulled, 3);
        assert!(remaining.next().is_some());
        assert!(!has_parts(std::iter::empty()));

        let context = TraversalContext::new(parsed.document().attributes());
        let config = NumberingConfig::new(&context, None, None);
        let mut remaining = parsed.document().toc_entries();
        let mut pulled = 0;
        let input = std::iter::from_fn(|| {
            let entry = remaining.next()?;
            pulled += 1;
            Some(entry)
        });
        let numbers = number_prefixes(input, &config);
        assert_eq!(pulled, 7);
        assert_eq!(numbers, number_prefixes(entries.iter().copied(), &config));
        assert_eq!(
            number_prefixes(std::iter::empty(), &config),
            Vec::<Option<String>>::new()
        );

        let temporary_numbers = {
            let source = String::from(BOOK);
            let parsed = parse(&source, &options)?;
            let context = TraversalContext::new(parsed.document().attributes());
            number_prefixes(
                parsed.document().toc_entries(),
                &NumberingConfig::new(&context, None, None),
            )
        };
        assert_eq!(temporary_numbers, numbers);
    }
    Ok(())
}
