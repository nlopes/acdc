use acdc_parser::{CompatibilityMode, Options, parse, parse_file};

type Error = Box<dyn std::error::Error>;

#[test]
fn toc_matching_requires_target_present_title_and_heading_end() -> Result<(), Error> {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        let parsed = parse("== Heading\n\n[[para]]Text.\n", &options)?;
        let entry = parsed.document().toc_entries().next().ok_or("entry")?;
        let references = parsed.document().references();
        let heading = references.get(entry.id()).ok_or("heading reference")?;
        assert!(heading.matches_toc_entry(entry));
        // Another target never matches, even when it has no title to compare.
        let another = references.get("para").ok_or("paragraph reference")?;
        assert!(another.title().is_none());
        assert!(!another.matches_toc_entry(entry));

        // A duplicate ID keeps the first target, which matches only the heading that
        // declared it.
        let parsed = parse("[#dup]\n== Same\n\n[#dup]\n== Same\n", &options)?;
        let entries: Vec<_> = parsed.document().toc_entries().collect();
        let [first, repeated] = entries.as_slice() else {
            return Err("expected two headings".into());
        };
        assert_eq!((first.id(), repeated.id()), ("dup", "dup"));
        let reference = parsed
            .document()
            .references()
            .get("dup")
            .ok_or("duplicate reference")?;
        assert_eq!(reference.title(), first.title());
        assert!(reference.matches_toc_entry(*first));
        assert!(!reference.matches_toc_entry(*repeated));

        // A target without a title does not match a heading with the same ID.
        let parsed = parse("[[same]]Paragraph.\n\n[#same]\n== Heading\n", &options)?;
        let entry = parsed.document().toc_entries().next().ok_or("entry")?;
        let reference = parsed
            .document()
            .references()
            .get(entry.id())
            .ok_or("paragraph reference")?;
        assert!(reference.title().is_none());
        assert!(!reference.matches_toc_entry(entry));
    }
    Ok(())
}

#[test]
fn parsed_targets_and_selected_include_snapshots_keep_their_identity() -> Result<(), Error> {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("main.adoc");
        std::fs::write(
            directory.path().join("part.adoc"),
            "Discarded.\n\n// tag::selected[]\n[#shared]\n== Included heading\n\nBody.\n// end::selected[]\n",
        )?;
        std::fs::write(
            &path,
            "= T\n\ninclude::part.adoc[tag=selected]\n\ninclude::part.adoc[tag=selected]\n\n[#tail]\n== Final heading\n",
        )?;
        let parsed = parse_file(
            path,
            &Options::builder()
                .with_safe_mode(acdc_parser::SafeMode::Unsafe)
                .with_compatibility_mode(mode)
                .build()?,
        )?;
        let doc = parsed.document();
        for (id, reference) in doc.references().iter() {
            assert_eq!(reference.target(), id);
        }
        let entries: Vec<_> = doc.toc_entries().collect();
        let [included, repeated, tail] = entries.as_slice() else {
            return Err("expected three headings".into());
        };
        let first = doc.references().get("shared").ok_or("shared")?;
        assert!(first.matches_toc_entry(*included));
        assert!(!first.matches_toc_entry(*tail));
        assert_eq!(included.id(), repeated.id());
        assert_eq!(first.title(), included.title());
    }
    Ok(())
}
