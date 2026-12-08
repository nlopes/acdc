use acdc_parser::{CompatibilityMode, Options, parse};

use super::HeadResources;

type Error = Box<dyn std::error::Error>;
type Flags = (bool, bool, bool);

fn flags(source: &str, options: &Options<'_>) -> Result<Flags, Error> {
    let parsed = parse(source, options)?;
    let resources = HeadResources::collect(parsed.document());
    assert_eq!(
        super::uses_stem(parsed.document()),
        resources.stem || resources.nested_stem
    );
    Ok((resources.stem, resources.font_icons, resources.nested_stem))
}

#[test]
fn head_resources_keep_header_values_and_any_enabled_body_resources() -> Result<(), Error> {
    let cases = [
        ("= Doc\n\nBody.\n", (false, false, false)),
        ("= Doc\n:stem:\n\nBody.\n", (true, false, false)),
        ("= Doc\n:icons: font\n\nBody.\n", (false, true, false)),
        (
            "= Doc\n:stem:\n:icons: font\n\nBody.\n\n:stem!:\n:icons!:\n\nAfter.\n",
            (true, true, false),
        ),
        (
            "= Doc\n\nBody.\n\n:stem: latexmath\n:icons: font\n\nAfter.\n\n:stem!:\n:icons: image\n",
            (true, true, false),
        ),
        (
            "= Doc\n\n[source]\n----\n:stem:\n:icons: font\n----\n",
            (false, false, false),
        ),
        (
            "= Doc\n\n////\n:stem:\n:icons: font\n////\n",
            (false, false, false),
        ),
    ];
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        for (source, expected) in cases {
            assert_eq!(flags(source, &options)?, expected, "{mode:?}: {source}");
        }
    }
    Ok(())
}

#[test]
fn head_resources_follow_compound_blocks_and_list_attachments() -> Result<(), Error> {
    let sources = [
        "== Section\n\nInside.\n\n:stem:\n:icons: font\n\nAfter.\n",
        "--\nInside.\n\n:stem:\n:icons: font\n\nAfter.\n--\n",
        "****\nInside.\n\n:stem:\n:icons: font\n\nAfter.\n****\n",
        "____\nInside.\n\n:stem:\n:icons: font\n\nAfter.\n____\n",
        "[NOTE]\n====\nInside.\n\n:stem:\n:icons: font\n\nAfter.\n====\n",
        "* Item\n+\n--\nInside.\n\n:stem:\n:icons: font\n\nAfter.\n--\n",
        ". Item\n+\n--\nInside.\n\n:stem:\n:icons: font\n\nAfter.\n--\n",
        "Term:: Definition\n+\n--\nInside.\n\n:stem:\n:icons: font\n\nAfter.\n--\n",
        "[source]\n----\nputs 'x' <1>\n----\n<1> Explanation\n+\n--\nInside.\n\n:stem:\n:icons: font\n\nAfter.\n--\n",
    ];
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        for source in sources {
            assert_eq!(
                flags(source, &options)?,
                (true, true, false),
                "{mode:?}: {source}"
            );
        }
    }
    Ok(())
}

#[test]
fn head_resources_keep_nested_stem_separate_and_restore_parent_attributes() -> Result<(), Error> {
    let source = "= Doc\n\nOutside.\n\n[cols=a]\n|===\n|\nInside.\n\n:stem:\n:icons: font\n\nAfter.\n|===\n\n:probe: outside\n\nLast.\n";
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        assert_eq!(flags(source, &options)?, (false, false, true));
    }
    Ok(())
}

#[test]
fn head_resources_find_attributes_at_the_start_of_cells_and_after_prose() -> Result<(), Error> {
    let cell_start =
        "= Doc\n\nOutside.\n\n[cols=a]\n|===\n|:stem:\n:icons: font\n\nInside.\n|===\n";
    let body_event = "= Doc\n\nOutside.\n\n[cols=a]\n|===\n|:stem:\n:icons: font\n\nInside.\n\n:probe: body\n\nAfter.\n|===\n";
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        assert_eq!(flags(cell_start, &options)?, (false, false, true));
        assert_eq!(flags(body_event, &options)?, (false, false, true));
    }
    Ok(())
}

#[test]
fn head_resources_keep_cell_overrides_and_column_defaults() -> Result<(), Error> {
    let body = "\nInside.\n\n:stem:\n:icons: font\n\nAfter.\n|===\n";
    for (table, expected) in [
        ("[cols=1]\n|===\na|", (false, false, true)),
        ("[cols=a]\n|===\n|", (false, false, true)),
        ("[cols=1]\n|===\n|", (false, false, false)),
    ] {
        let source = format!("{table}{body}");
        assert_eq!(flags(&source, &Options::default())?, expected, "{source}");
    }
    Ok(())
}

#[test]
fn head_resources_use_stored_cell_order_for_spanning_column_defaults() -> Result<(), Error> {
    assert_eq!(
        flags(
            "[cols=\"1,a,1\"]\n|===\n2+|\n|Inside.\n\n:stem:\n:icons: font\n\nAfter.\n|===\n",
            &Options::default(),
        )?,
        (false, false, true)
    );
    Ok(())
}
