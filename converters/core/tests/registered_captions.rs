//! Registered caption display preserves prefix and recursion policy.

use acdc_converters_core::{
    InlineTextTransform,
    xref::{CaptionPrefix, XrefDisplay, XrefGuard, resolve_reference},
};
use acdc_parser::{
    CompatibilityMode, FormatKind, Options, ParseResult, XrefStyle,
    ast::{BlockKind, CaptionRef, CrossReferenceRef, InlineKind, ReferenceTargetRef},
    parse,
};

type Error = Box<dyn std::error::Error>;

/// The cross-references in the document's top-level paragraphs.
fn xrefs(parsed: &ParseResult) -> Vec<CrossReferenceRef<'_>> {
    parsed
        .document()
        .blocks()
        .filter_map(|block| {
            if let BlockKind::Paragraph(paragraph) = block.kind() {
                Some(paragraph.content().inlines())
            } else {
                None
            }
        })
        .flatten()
        .filter_map(|inline| {
            if let InlineKind::CrossReference(xref) = inline.kind() {
                Some(xref)
            } else {
                None
            }
        })
        .collect()
}

#[test]
fn registered_caption_content_keeps_formatting_policy_and_recursion_guard() -> Result<(), Error> {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let parsed = parse(
            "[#target]\n.Title\n[caption='*Préfixe* ->. ']\n====\nBody.\n====\n\n\
             :xrefstyle: short\n\n<<target>>\n\n:xrefstyle: full\n\n<<target>>\n",
            &Options::builder().with_compatibility_mode(mode).build()?,
        )?;
        let reference = parsed
            .document()
            .references()
            .get("target")
            .ok_or("target")?;
        let Some(CaptionRef::CustomContent(original)) = reference.caption() else {
            return Err("expected parsed caption".into());
        };
        let before = serde_json::to_string(&original)?;
        let guard = XrefGuard::default();
        let occurrences = xrefs(&parsed);
        let styles = occurrences.iter().map(|xref| xref.xrefstyle());
        assert!(styles.eq([XrefStyle::Short, XrefStyle::Full]));
        for &xref in &occurrences {
            let display = resolve_reference(Some(reference), xref, &guard);
            let prefix = if let XrefDisplay::ShortCustomCaption(prefix, _) = &display {
                *prefix
            } else if let XrefDisplay::FullCustomCaption(prefix, _, _) = &display {
                *prefix
            } else {
                return Err(format!("expected custom caption, got {display:?}").into());
            };
            assert_eq!(prefix, original);
            let prefix = CaptionPrefix::new(prefix);
            assert!(
                prefix
                    .leading()
                    .any(|node| matches!(node.kind(), InlineKind::Formatted(span) if span.kind() == FormatKind::Bold))
            );
            assert_eq!(
                InlineTextTransform::default().caption_prefix_to_string(prefix),
                "Préfixe →"
            );
            assert!(guard.is_resolving());
            assert!(matches!(
                resolve_reference(Some(reference), xref, &guard),
                XrefDisplay::Nested(text) if text == "[target]"
            ));
            drop(display);
            assert!(!guard.is_resolving());
            assert_eq!(serde_json::to_string(&original)?, before);
        }
    }
    Ok(())
}

#[test]
fn custom_caption_suffix_does_not_change_formatted_punctuation() -> Result<(), Error> {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        for (source, expected) in [
            ("*Prefix*. ", "Prefix"),
            ("*Prefix.* ", "Prefix. "),
            ("**Prefix. **", "Prefix. "),
            ("Prefix. ", "Prefix"),
            ("Prefix. . ", "Prefix. "),
            ("*Prefix* pass:[. ]", "Prefix "),
            ("*Prefix* pass:[.] ", "Prefix "),
            (
                "[.underline]++Prefix. ++",
                if mode == CompatibilityMode::Draft {
                    "[.underline]Prefix"
                } else {
                    "Prefix. "
                },
            ),
            ("*Prefix*.  ", "Prefix.  "),
            ("*Prefix*.π", "Prefix.π"),
            (". ", ""),
        ] {
            let source = format!("[#target,caption='{source}']\n.Title\n====\nBody.\n====\n");
            let parsed = parse(&source, &options)?;
            let reference = parsed
                .document()
                .references()
                .get("target")
                .ok_or("target")?;
            let Some(CaptionRef::CustomContent(prefix)) = reference.caption() else {
                return Err(format!("expected parsed caption: {source}").into());
            };
            let original = serde_json::to_string(&prefix)?;
            let text =
                InlineTextTransform::default().caption_prefix_to_string(CaptionPrefix::new(prefix));
            assert_eq!(text, expected, "{mode:?}: {source}");
            assert_eq!(serde_json::to_string(&prefix)?, original);
        }
    }
    Ok(())
}

#[test]
fn empty_or_unnumbered_registered_captions_keep_title_fallback() -> Result<(), Error> {
    for (source, caption) in [
        ("[#target]\n.Title\nParagraph.\n", "none"),
        // A listing has no caption unless `listing-caption` is set.
        ("[#target]\n.Title\n----\ncode\n----\n", "unnumbered"),
        (
            ":figure-caption!:\n\n[#target]\n.Title\nimage::photo.png[]\n",
            "unnumbered",
        ),
        (
            "[#target,caption=\"\"]\n.Title\nimage::photo.png[]\n",
            "empty custom",
        ),
    ] {
        let parsed = parse(
            &format!("{source}\n:xrefstyle: short\n\n<<target>>\n"),
            &Options::default(),
        )?;
        let reference = parsed.document().references().get("target");
        let stored = reference.and_then(ReferenceTargetRef::caption);
        if stored.is_none() {
            assert_eq!(caption, "none", "{source}");
        } else if let Some(CaptionRef::Unnumbered) = stored {
            assert_eq!(caption, "unnumbered", "{source}");
        } else if let Some(CaptionRef::CustomContent(prefix)) = stored
            && prefix.is_empty()
        {
            assert_eq!(caption, "empty custom", "{source}");
        } else {
            return Err(format!("unexpected caption {stored:?}: {source}").into());
        }
        let occurrences = xrefs(&parsed);
        let &[xref] = occurrences.as_slice() else {
            return Err("expected one cross-reference".into());
        };
        let guard = XrefGuard::default();
        assert!(
            matches!(
                resolve_reference(reference, xref, &guard),
                XrefDisplay::Title(..)
            ),
            "{source}"
        );
        assert!(!guard.is_resolving());
    }
    Ok(())
}
