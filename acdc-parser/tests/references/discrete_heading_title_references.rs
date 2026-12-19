//! References by title to discrete headings.
//!
//! Asciidoctor matches a reference by title against each registered target's
//! reference text, else its title, and the first registered target wins.
//! Discrete headings register like sections.

use std::borrow::Cow;

use acdc_parser::{
    CompatibilityMode, Options, ParseResult, WarningKind,
    ast::{BlockKind, InlineKind, StructuralRef},
    parse,
};

type Error = Box<dyn std::error::Error>;

const MODES: [CompatibilityMode; 2] = [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft];

fn parse_in(source: &str, mode: CompatibilityMode) -> Result<ParseResult, Error> {
    Ok(parse(
        source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?)
}

/// Every paragraph cross-reference target, in source order.
fn xref_targets(parsed: &ParseResult) -> Vec<&str> {
    parsed
        .document()
        .descendants()
        .filter_map(|node| {
            let StructuralRef::Block(block) = node else {
                return None;
            };
            let BlockKind::Paragraph(paragraph) = block.kind() else {
                return None;
            };
            Some(paragraph.content().inlines())
        })
        .flatten()
        .filter_map(|inline| {
            let InlineKind::CrossReference(xref) = inline.kind() else {
                return None;
            };
            Some(xref.target())
        })
        .collect()
}

/// Every discrete heading ID, in source order.
fn discrete_heading_ids(parsed: &ParseResult) -> Vec<Option<Cow<'_, str>>> {
    parsed
        .document()
        .descendants()
        .filter_map(|node| {
            let StructuralRef::Block(block) = node else {
                return None;
            };
            let BlockKind::DiscreteHeading(heading) = block.kind() else {
                return None;
            };
            Some(heading.effective_id())
        })
        .collect()
}

fn unresolved(parsed: &ParseResult) -> Vec<&str> {
    parsed
        .warnings()
        .iter()
        .filter_map(|warning| {
            let WarningKind::UnresolvedReference { target } = &warning.kind else {
                return None;
            };
            Some(target.as_str())
        })
        .collect()
}

#[test]
fn the_first_heading_registered_owns_a_shared_title() -> Result<(), Error> {
    for mode in MODES {
        let section_first = parse_in(
            "See <<Same Title>>.\n\n== Same Title\n\nBody.\n\n[discrete]\n== Same Title\n",
            mode,
        )?;
        assert_eq!(xref_targets(&section_first), ["_same_title"], "{mode:?}");
        assert_eq!(
            discrete_heading_ids(&section_first),
            [Some(Cow::Borrowed("_same_title_2"))],
            "{mode:?}"
        );

        let discrete_first = parse_in(
            "See <<Same Title>>.\n\n[discrete]\n== Same Title\n\n== Same Title\n\nBody.\n",
            mode,
        )?;
        assert_eq!(xref_targets(&discrete_first), ["_same_title"], "{mode:?}");
        assert_eq!(
            discrete_heading_ids(&discrete_first),
            [Some(Cow::Borrowed("_same_title"))],
            "{mode:?}"
        );
    }
    Ok(())
}

#[test]
fn discrete_heading_reftext_replaces_its_title() -> Result<(), Error> {
    for mode in MODES {
        let parsed = parse_in(
            "<<Plain Title>> <<Short Ref>> <<Attr Ref>> <<Attr Title>> <<Anchor Ref>> <<Anchored Title>>\n\n\
             [discrete,reftext=Short Ref]\n== Plain Title\n\n\
             [discrete,id=attr,reftext=Attr Ref]\n== Attr Title\n\n\
             [[anch,Anchor Ref]]\n[discrete]\n== Anchored Title\n",
            mode,
        )?;
        assert_eq!(
            xref_targets(&parsed),
            [
                "Plain Title",
                "_plain_title",
                "attr",
                "Attr Title",
                "anch",
                "Anchored Title",
            ],
            "{mode:?}"
        );
        assert_eq!(
            unresolved(&parsed),
            ["Plain Title", "Attr Title", "Anchored Title"],
            "{mode:?}"
        );
    }
    Ok(())
}

#[test]
fn nested_discrete_headings_resolve_before_and_after_the_heading() -> Result<(), Error> {
    for mode in MODES {
        let parsed = parse_in(
            "== Outer\n\nBefore: <<Inner Discrete>> and <<Side Discrete>>.\n\n\
             === Sub\n\n[discrete]\n==== Inner Discrete\n\nAfter: <<Inner Discrete>>.\n\n\
             ****\n[discrete]\n== Side Discrete\n****\n",
            mode,
        )?;
        assert_eq!(
            xref_targets(&parsed),
            ["_inner_discrete", "_side_discrete", "_inner_discrete"],
            "{mode:?}"
        );
        assert!(parsed.warnings().is_empty(), "{mode:?}");
    }
    Ok(())
}

#[test]
fn unset_sectids_leave_generated_discrete_titles_unresolved() -> Result<(), Error> {
    for mode in MODES {
        let parsed = parse_in(
            "= Doc\n:sectids!:\n\nSee <<Plain Discrete>> and <<Named Discrete>>.\n\n\
             [discrete]\n== Plain Discrete\n\n[#named]\n[discrete]\n== Named Discrete\n\n\
             :sectids:\n\nLater: <<Back On>>.\n\n[discrete]\n== Back On\n",
            mode,
        )?;
        assert_eq!(
            discrete_heading_ids(&parsed),
            [
                None,
                Some(Cow::Borrowed("named")),
                Some(Cow::Borrowed("_back_on")),
            ],
            "{mode:?}"
        );
        assert_eq!(
            xref_targets(&parsed),
            ["Plain Discrete", "named", "_back_on"],
            "{mode:?}"
        );
        assert_eq!(unresolved(&parsed), ["Plain Discrete"], "{mode:?}");
    }
    Ok(())
}

#[test]
fn discrete_heading_titles_resolve_to_prefixed_ids() -> Result<(), Error> {
    for mode in MODES {
        let parsed = parse_in(
            "= Doc\n:idprefix: id-\n:idseparator: -\n\nSee <<Later Discrete>>.\n\n\
             [discrete]\n== Later Discrete\n",
            mode,
        )?;
        assert_eq!(xref_targets(&parsed), ["id-later-discrete"], "{mode:?}");
        assert!(parsed.warnings().is_empty(), "{mode:?}");
    }
    Ok(())
}

#[test]
fn duplicate_discrete_heading_ids_do_not_register_their_titles() -> Result<(), Error> {
    for mode in MODES {
        let parsed = parse_in(
            "See <<Dup Discrete>>.\n\n[#dup]\nFirst paragraph.\n\n[#dup]\n[discrete]\n== Dup Discrete\n",
            mode,
        )?;
        assert_eq!(xref_targets(&parsed), ["Dup Discrete"], "{mode:?}");
        assert!(
            parsed.warnings().iter().any(|warning| matches!(
                &warning.kind,
                WarningKind::DuplicateId { id, .. } if id == "dup"
            )),
            "{mode:?}"
        );
        assert_eq!(unresolved(&parsed), ["Dup Discrete"], "{mode:?}");
    }
    Ok(())
}

#[test]
fn heading_line_anchors_resolve_discrete_headings_by_title() -> Result<(), Error> {
    for mode in MODES {
        let parsed = parse_in(
            "<<Later Discrete>> <<Label>> <<Labeled Discrete>>\n\n\
             [discrete]\n== Later Discrete [[ld]]\n\n\
             [discrete]\n== Labeled Discrete [[lbl, Label]]\n",
            mode,
        )?;
        assert_eq!(
            discrete_heading_ids(&parsed),
            [Some(Cow::Borrowed("ld")), Some(Cow::Borrowed("lbl"))],
            "{mode:?}"
        );
        assert_eq!(
            xref_targets(&parsed),
            ["ld", "lbl", "Labeled Discrete"],
            "{mode:?}"
        );
        assert_eq!(unresolved(&parsed), ["Labeled Discrete"], "{mode:?}");
    }
    Ok(())
}

#[test]
fn heading_line_anchors_resolve_sections_by_title() -> Result<(), Error> {
    for mode in MODES {
        let parsed = parse_in(
            "<<Later Section>> <<Sec Label>> <<Labeled Section>>\n\n\
             == Later Section [[ls]]\n\nBody.\n\n\
             == Labeled Section [[lbl, Sec Label]]\n\nBody.\n",
            mode,
        )?;
        assert_eq!(
            xref_targets(&parsed),
            ["ls", "lbl", "Labeled Section"],
            "{mode:?}"
        );
        assert_eq!(unresolved(&parsed), ["Labeled Section"], "{mode:?}");
    }
    Ok(())
}

#[test]
fn the_first_heading_owns_a_title_shared_with_heading_line_anchors() -> Result<(), Error> {
    for mode in MODES {
        for (source, target) in [
            (
                "<<Same Title>>\n\n== Same Title [[sec]]\n\nBody.\n\n[discrete]\n== Same Title [[disc]]\n",
                "sec",
            ),
            (
                "<<Same Title>>\n\n[discrete]\n== Same Title [[disc]]\n\n== Same Title [[sec]]\n\nBody.\n",
                "disc",
            ),
            (
                "<<Shared>>\n\n== Section [[sec, Shared]]\n\nBody.\n\n[discrete]\n== Discrete [[disc, Shared]]\n",
                "sec",
            ),
            (
                "<<Shared>>\n\n[discrete]\n== Discrete [[disc, Shared]]\n\n== Section [[sec, Shared]]\n\nBody.\n",
                "disc",
            ),
            (
                "<<Same Title>>\n\n[discrete]\n== Same Title\n\n== Same Title [[sec]]\n\nBody.\n",
                "_same_title",
            ),
            (
                "<<Same Title>>\n\n[discrete]\n== Same Title [[disc]]\n\n== Same Title\n\nBody.\n",
                "disc",
            ),
        ] {
            let parsed = parse_in(source, mode)?;
            assert_eq!(xref_targets(&parsed), [target], "{mode:?}: {source}");
            assert!(parsed.warnings().is_empty(), "{mode:?}: {source}");
        }
    }
    Ok(())
}

#[test]
fn unset_sectids_keep_discrete_heading_line_anchors() -> Result<(), Error> {
    for mode in MODES {
        let parsed = parse_in(
            "= Doc\n:sectids!:\n\n<<Anchored Discrete>> <<Plain Discrete>> <<Disc Label>>\n\n\
             [discrete]\n== Anchored Discrete [[ad]]\n\n\
             [discrete]\n== Plain Discrete\n\n\
             [discrete]\n== Labeled Discrete [[ldd, Disc Label]]\n",
            mode,
        )?;
        assert_eq!(
            discrete_heading_ids(&parsed),
            [Some(Cow::Borrowed("ad")), None, Some(Cow::Borrowed("ldd")),],
            "{mode:?}"
        );
        assert_eq!(
            xref_targets(&parsed),
            ["ad", "Plain Discrete", "ldd"],
            "{mode:?}"
        );
        assert_eq!(unresolved(&parsed), ["Plain Discrete"], "{mode:?}");
    }
    Ok(())
}

#[test]
fn heading_line_anchor_reftext_replaces_discrete_heading_reftext() -> Result<(), Error> {
    for mode in MODES {
        let parsed = parse_in(
            "<<Attr Label>> <<Anchor Label>> <<Kept Label>> <<Both Title>> <<Kept Title>>\n\n\
             [discrete,reftext=Attr Label]\n== Both Title [[both, Anchor Label]]\n\n\
             [discrete,reftext=Kept Label]\n== Kept Title [[kept]]\n",
            mode,
        )?;
        assert_eq!(
            xref_targets(&parsed),
            ["Attr Label", "both", "kept", "Both Title", "Kept Title"],
            "{mode:?}"
        );
        assert_eq!(
            unresolved(&parsed),
            ["Attr Label", "Both Title", "Kept Title"],
            "{mode:?}"
        );
    }
    Ok(())
}

#[test]
fn equivalent_quote_delimiters_match_the_first_formatted_heading() -> Result<(), Error> {
    for mode in MODES {
        let parsed = parse_in(
            "<<Using **Tools**>> <<Using *Tools*>> <<Using Tools>> <<Using _Tools_>> <<Using ``Tools``>> <<Using ##Tools##>>\n\n[discrete#strong]\n== Using *Tools*\n\n[#later]\n== Using **Tools**\n\n[discrete#plain]\n== Using Tools\n\n[discrete#em]\n== Using __Tools__\n\n[discrete#code]\n== Using `Tools`\n\n[discrete#mark]\n== Using #Tools#\n",
            mode,
        )?;
        assert_eq!(
            xref_targets(&parsed),
            ["strong", "strong", "plain", "em", "code", "mark"]
        );
        assert!(parsed.warnings().is_empty(), "{:?}", parsed.warnings());
    }
    Ok(())
}

#[test]
fn equivalent_quote_delimiters_preserve_surrounding_markup_and_reftext() -> Result<(), Error> {
    for mode in MODES {
        let parsed = parse_in(
            "<<Using **Tools** (C)>> <<Using Tools (C)>> <<Short __Label__>>\n\n[discrete#tools]\n== Using *Tools* (C)\n\n[[short,Short _Label_]]\n[discrete]\n== Long Heading\n",
            mode,
        )?;
        assert_eq!(xref_targets(&parsed), ["tools", "Using Tools (C)", "short"]);
        assert_eq!(unresolved(&parsed), ["Using Tools (C)"]);
    }
    Ok(())
}

#[test]
fn the_document_reftext_precedes_an_equivalent_discrete_title() -> Result<(), Error> {
    let parsed = parse_in(
        "[#doc]\n= Doc\n:reftext: Using *Tools*\n\nSee <<Using *Tools*>> and <<Using **Tools**>>.\n\n[discrete#other]\n== Using **Tools**\n",
        CompatibilityMode::Asciidoctor,
    )?;
    assert_eq!(xref_targets(&parsed), ["doc", "doc"]);
    assert_eq!(unresolved(&parsed), [] as [&str; 0]);
    Ok(())
}

#[test]
fn block_titles_resolve_only_with_an_id_and_without_reftext() -> Result<(), Error> {
    for mode in MODES {
        let parsed = parse_in(
            "= Doc\n:part: Block\n\n\
             <<Block Title>> <<Listing Title>> <<Image Title>> <<Labeled Ref>> <<No ID Title>>\n\n\
             [#ex]\n.{part} Title\n====\nexample\n====\n\n\
             [#code,title=\"Listing Title\"]\n----\nx\n----\n\n\
             [#img,reftext=Labeled Ref]\n.Image Title\nimage::a.png[]\n\n\
             .No ID Title\n====\nno id\n====\n",
            mode,
        )?;
        assert_eq!(
            xref_targets(&parsed),
            ["ex", "code", "Image Title", "img", "No ID Title"],
            "{mode:?}"
        );
        assert_eq!(
            unresolved(&parsed),
            ["Image Title", "No ID Title"],
            "{mode:?}"
        );
    }
    Ok(())
}

#[test]
fn block_and_section_titles_resolve_in_document_order() -> Result<(), Error> {
    let section = "[#chapter]\n== Shared Title\n\n";
    let block = "[[block]]\n.Shared Title\n====\nexample\n====\n\n";
    for mode in MODES {
        for (first, second, expected) in [(section, block, "chapter"), (block, section, "block")] {
            let parsed = parse_in(&format!("See <<Shared Title>>.\n\n{first}{second}"), mode)?;
            assert_eq!(xref_targets(&parsed), [expected], "{mode:?}");
            assert!(parsed.warnings().is_empty(), "{mode:?}");
        }
    }
    Ok(())
}
