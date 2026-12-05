//! Automatic reference results borrow prepared content and retain their resolution guard.

use acdc_converters_core::{
    InlineTextTransform,
    xref::{XrefDisplay, XrefGuard, resolve_reference},
};
use acdc_parser::{
    Options, ParseResult, XrefStyle,
    ast::{BlockKind, BlockRef, CrossReferenceRef, InlineKind},
    parse,
};

type TestError = Box<dyn std::error::Error>;

/// The cross-references in paragraphs, including those inside sections.
fn paragraph_xrefs<'doc>(
    blocks: impl Iterator<Item = BlockRef<'doc>>,
) -> Vec<CrossReferenceRef<'doc>> {
    let mut references = Vec::new();
    for block in blocks {
        if let BlockKind::Section(section) = block.kind() {
            references.extend(paragraph_xrefs(section.blocks()));
        } else if let BlockKind::Paragraph(paragraph) = block.kind() {
            references.extend(paragraph.content().inlines().filter_map(|inline| {
                if let InlineKind::CrossReference(xref) = inline.kind() {
                    Some(xref)
                } else {
                    None
                }
            }));
        }
    }
    references
}

fn xrefs(parsed: &ParseResult) -> Vec<CrossReferenceRef<'_>> {
    paragraph_xrefs(parsed.document().blocks())
}

#[test]
fn resolved_title_keeps_catalog_content_and_its_guard() -> Result<(), TestError> {
    let parsed = parse(
        "[#target]\n== A *title*\n\nBody <<target>>.\n",
        &Options::default(),
    )?;
    let reference = parsed.document().references().get("target");
    let occurrences = xrefs(&parsed);
    let &[occurrence] = occurrences.as_slice() else {
        return Err("expected one cross-reference".into());
    };
    let guard = XrefGuard::default();
    let shared = guard.clone();
    let display = resolve_reference(reference, occurrence, &guard);
    let XrefDisplay::Title(content, scope) = display else {
        return Err(format!("expected title, got {display:?}").into());
    };
    assert_eq!(
        InlineTextTransform::default().content_to_string(content),
        "A title"
    );
    assert!(shared.is_resolving());
    assert!(matches!(
        resolve_reference(reference, occurrence, &shared),
        XrefDisplay::Nested(text) if text == "[target]"
    ));
    drop(scope);
    assert!(!shared.is_resolving());
    Ok(())
}

#[test]
fn caption_prefixes_own_temporary_overrides_and_read_current_controls() -> Result<(), TestError> {
    // Example references read the caption label active where they are written.
    let parsed = parse(
        "[#target]\n.Photo\n====\nBody.\n====\n\n\
         :example-caption: Plate\n:xrefstyle: short\n\n<<target>>\n\n\
         :example-caption:\n\n<<target>>\n\n\
         :example-caption: Plate\n:xrefstyle: full\n\n<<target>>\n",
        &Options::default(),
    )?;
    let reference = parsed.document().references().get("target");
    let occurrences = xrefs(&parsed);
    let &[plate, number_only, full] = occurrences.as_slice() else {
        return Err("expected three cross-references".into());
    };
    let guard = XrefGuard::default();
    assert!(matches!(
        resolve_reference(reference, plate, &guard),
        XrefDisplay::ShortCaption(prefix) if prefix == "Plate 1"
    ));
    assert!(matches!(
        resolve_reference(reference, number_only, &guard),
        XrefDisplay::ShortCaption(prefix) if prefix == "1"
    ));
    assert_eq!(full.xrefstyle(), XrefStyle::Full);
    let display = resolve_reference(reference, full, &guard);
    let XrefDisplay::FullCaption(prefix, content, scope) = display else {
        return Err(format!("expected full caption, got {display:?}").into());
    };
    assert_eq!(prefix, "Plate 1");
    assert_eq!(
        InlineTextTransform::default().content_to_string(content),
        "Photo"
    );
    assert!(guard.is_resolving());
    drop(scope);
    assert!(!guard.is_resolving());
    Ok(())
}

#[test]
fn labels_and_external_classification_keep_precedence() -> Result<(), TestError> {
    let parsed = parse(
        "[#target,reftext=\"Label\"]\n== A title\n\nBody <<target>> xref:target.adoc[].\n",
        &Options::default(),
    )?;
    let reference = parsed.document().references().get("target");
    let occurrences = xrefs(&parsed);
    let &[local, external] = occurrences.as_slice() else {
        return Err("expected two cross-references".into());
    };
    let guard = XrefGuard::default();
    let display = resolve_reference(reference, local, &guard);
    let XrefDisplay::Label(content, scope) = display else {
        return Err(format!("expected the label, got {display:?}").into());
    };
    assert_eq!(
        InlineTextTransform::default().content_to_string(content),
        "Label"
    );
    drop(scope);
    assert!(!external.target_is_local());
    assert!(matches!(
        resolve_reference(reference, external, &guard),
        XrefDisplay::External(target) if target == "target.adoc"
    ));
    assert!(!guard.is_resolving());
    Ok(())
}
