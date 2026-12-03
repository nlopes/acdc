//! Catalog targets keep content, spans, precedence, and guard behavior across resolutions.

use acdc_converters_core::{
    InlineTextTransform,
    xref::{XrefDisplay, XrefGuard, resolve_reference},
};
use acdc_parser::{
    CompatibilityMode, Options, ParseResult, XrefStyle,
    ast::{ContentRef, CrossReferenceRef, InlineKind},
    parse,
};

type Error = Box<dyn std::error::Error>;

const SOURCE: &str = r#"= Book
:doctype: book

[#plain]
== Plain

:sectnums:

[#chapter]
== A *chapter*

[#section]
=== A _section_

[#labelled,reftext='A *label*']
.Labelled title
====
Body.
====

[#untitled]
Untitled paragraph.

[#figure]
.A figure
image::bird.svg[]

[#custom,caption="Plate. "]
.Custom title
====
Body.
====

[appendix]
[#appendix]
== An appendix
"#;

/// Every cross-reference in the document's content, in source order.
fn xrefs(parsed: &ParseResult) -> Vec<CrossReferenceRef<'_>> {
    parsed
        .document()
        .content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter_map(|node| {
            if let InlineKind::CrossReference(xref) = node.kind() {
                Some(xref)
            } else {
                None
            }
        })
        .collect()
}

fn assert_content(first: ContentRef<'_>, second: ContentRef<'_>) {
    assert_eq!(second, first);
}

fn assert_display(
    first: XrefDisplay<'_, ContentRef<'_>>,
    second: XrefDisplay<'_, ContentRef<'_>>,
) -> Result<(), Error> {
    match (first, second) {
        (XrefDisplay::Title(a, _), XrefDisplay::Title(b, _))
        | (XrefDisplay::Label(a, _), XrefDisplay::Label(b, _))
        | (XrefDisplay::ShortCustomCaption(a, _), XrefDisplay::ShortCustomCaption(b, _)) => {
            assert_content(a, b);
        }
        (XrefDisplay::FullCaption(a, ac, _), XrefDisplay::FullCaption(b, bc, _)) => {
            assert_eq!(a, b);
            assert_content(ac, bc);
        }
        (XrefDisplay::FullCustomCaption(a, ac, _), XrefDisplay::FullCustomCaption(b, bc, _)) => {
            assert_content(a, b);
            assert_content(ac, bc);
        }
        (XrefDisplay::Emphasized(a, ac, _), XrefDisplay::Emphasized(b, bc, _)) => {
            assert_eq!(a, b);
            assert_content(ac, bc);
        }
        (XrefDisplay::ShortCaption(a), XrefDisplay::ShortCaption(b))
        | (XrefDisplay::External(a), XrefDisplay::External(b))
        | (XrefDisplay::Fallback(a), XrefDisplay::Fallback(b))
        | (XrefDisplay::Unresolved(a), XrefDisplay::Unresolved(b))
        | (XrefDisplay::Nested(a), XrefDisplay::Nested(b)) => assert_eq!(a, b),
        (a, b) => return Err(format!("different xref forms: {a:?} vs {b:?}").into()),
    }
    Ok(())
}

#[test]
fn xrefs_keep_repeatable_results_and_guard_lifetimes() -> Result<(), Error> {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        check_mode(mode)?;
    }
    Ok(())
}

const TARGETS: &[&str] = &[
    "plain", "chapter", "section", "labelled", "untitled", "figure", "custom", "appendix",
    "missing",
];

/// References to every target, local and from another document, then the
/// local references without an ID.
fn references_paragraph() -> String {
    let mut paragraph = TARGETS.iter().fold(String::new(), |paragraph, target| {
        format!("{paragraph}<<{target}>> xref:{target}.adoc[] ")
    });
    paragraph.push_str("<<other.adoc#part>> xref:other.adoc#part[] xref:#[]\n\n");
    paragraph
}

fn check_mode(mode: CompatibilityMode) -> Result<(), Error> {
    let paragraph = references_paragraph();
    let source = [
        ":xrefstyle!:",
        ":xrefstyle: basic",
        ":xrefstyle: short",
        ":xrefstyle: full",
    ]
    .iter()
    .fold(format!("{SOURCE}\n"), |source, setting| {
        format!("{source}{setting}\n\n{paragraph}")
    });
    let parsed = parse(
        &source,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let references = parsed.document().references();
    let occurrences = xrefs(&parsed);
    let per_style = TARGETS.len() * 2 + 3;
    assert_eq!(occurrences.len(), per_style * 4);
    let styles = occurrences.chunks(per_style).map(|chunk| {
        chunk
            .iter()
            .map(|xref| xref.xrefstyle())
            .collect::<Vec<_>>()
    });
    for (style, expected) in styles.zip([
        XrefStyle::Default,
        XrefStyle::Basic,
        XrefStyle::Short,
        XrefStyle::Full,
    ]) {
        assert!(style.iter().all(|style| *style == expected));
    }
    let outer = occurrences
        .iter()
        .copied()
        .find(|xref| xref.target() == "labelled" && xref.target_is_local())
        .ok_or("labelled")?;
    for &xref in &occurrences {
        for nested in [false, true] {
            let guard = XrefGuard::default();
            let shared_guard = guard.clone();
            let independent_guard = XrefGuard::default();
            let outer_display =
                nested.then(|| resolve_reference(references.get("labelled"), outer, &guard));
            let independent_outer = nested
                .then(|| resolve_reference(references.get("labelled"), outer, &independent_guard));
            let first = resolve_reference(references.get(xref.target()), xref, &guard);
            let second = resolve_reference(references.get(xref.target()), xref, &independent_guard);
            assert_eq!(
                shared_guard.is_resolving(),
                independent_guard.is_resolving()
            );
            assert_display(first, second)?;
            assert_eq!(guard.is_resolving(), nested);
            assert_eq!(independent_guard.is_resolving(), nested);
            drop((outer_display, independent_outer));
            assert!(!shared_guard.is_resolving());
            assert!(!independent_guard.is_resolving());
        }
    }
    Ok(())
}

#[test]
fn xrefs_preserve_empty_titles_labels_and_reference_position_captions() -> Result<(), Error> {
    for (title, label, form, text) in [
        ("", "", "fallback", "[target]"),
        ("", ",reftext=\"Label\"", "label", "Label"),
        (".{empty}\n", "", "full", ""),
        (".{empty}\n", ",reftext=\"Label\"", "label", "Label"),
        (".A title\n", "", "full", "A title"),
        (".A title\n", ",reftext=\"Label\"", "label", "Label"),
    ] {
        let source = format!(
            "[#target{label}]\n{title}====\nBody.\n====\n\n\
             :example-caption: Plate\n:xrefstyle: full\n\n<<target>>\n"
        );
        let parsed = parse(&source, &Options::default())?;
        let occurrences = xrefs(&parsed);
        let &[xref] = occurrences.as_slice() else {
            return Err(format!("expected one cross-reference: {source}").into());
        };
        let guard = XrefGuard::default();
        let display = resolve_reference(parsed.document().references().get("target"), xref, &guard);
        let transform = InlineTextTransform::default();
        let (actual_form, actual_text) = if let XrefDisplay::Fallback(fallback) = &display {
            ("fallback", fallback.clone())
        } else if let XrefDisplay::Label(content, _) = &display {
            ("label", transform.content_to_string(*content))
        } else if let XrefDisplay::FullCaption(prefix, content, _) = &display {
            assert_eq!(prefix, "Plate 1", "{source}");
            ("full", transform.content_to_string(*content))
        } else {
            return Err(format!("unexpected {display:?}: {source}").into());
        };
        assert_eq!(
            (actual_form, actual_text.as_str()),
            (form, text),
            "{source}"
        );
        drop(display);
        assert!(!guard.is_resolving());
    }
    Ok(())
}

#[test]
fn typed_xref_label_borrows_the_catalog_text() -> Result<(), Error> {
    let parsed = parse("[[target,A label]]Text. <<target>>\n", &Options::default())?;
    let reference = parsed
        .document()
        .references()
        .get("target")
        .ok_or("target")?;
    let label = reference.xreflabel().ok_or("label")?;
    let Some(first) = label.inlines().next() else {
        return Err("empty label".into());
    };
    let InlineKind::Plain(expected) = first.kind() else {
        return Err("plain label".into());
    };
    let guard = XrefGuard::default();
    let occurrences = xrefs(&parsed);
    let &[xref] = occurrences.as_slice() else {
        return Err("expected one cross-reference".into());
    };
    let display = resolve_reference(Some(reference), xref, &guard);
    let XrefDisplay::Label(content, scope) = display else {
        return Err("label result".into());
    };
    let Some(node) = content.inlines().next() else {
        return Err("label node".into());
    };
    let InlineKind::Plain(actual) = node.kind() else {
        return Err("plain result".into());
    };
    assert_eq!(actual.text(), expected.text());
    assert!(std::ptr::eq(
        actual.text().as_ptr(),
        expected.text().as_ptr()
    ));
    assert!(guard.is_resolving());
    drop(scope);
    assert!(!guard.is_resolving());
    Ok(())
}
