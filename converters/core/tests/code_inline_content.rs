//! Code-content selection through the public parser read API.

use std::error::Error;

use acdc_converters_core::{InlineTextTransform, code::code_inline_content};
use acdc_parser::{CompatibilityMode, Options, ast::InlineRef, parse_inline};

/// Whether `child` lies inside `parent`'s source span.
fn within(child: InlineRef<'_>, parent: InlineRef<'_>) -> bool {
    let (child, parent) = (child.location(), parent.location());
    parent.absolute_start() <= child.absolute_start()
        && child.absolute_end() <= parent.absolute_end()
}

#[test]
fn typed_code_content_preserves_selection_and_locations() -> Result<(), Box<dyn Error>> {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        for (input, expected, children) in [
            ("*bold _nested_*", "bold nested", 2),
            ("_italic_", "italic", 1),
            ("`mono`", "mono", 1),
            ("#marked#", "marked", 1),
            ("~sub~", "sub", 1),
            ("^sup^", "sup", 1),
            ("\"`double`\"", "double", 1),
            ("'`single`'", "single", 1),
            ("indexterm2:[visible]", "visible", 1),
        ] {
            let parsed = parse_inline(input, &options)?;
            let mut nodes = parsed.content().inlines();
            let (Some(node), None) = (nodes.next(), nodes.next()) else {
                return Err(format!("expected one node: {input}").into());
            };
            let content = code_inline_content(node).ok_or("missing typed content")?;
            let mut text = String::new();
            InlineTextTransform::default().write_inlines(&mut text, content.inlines())?;
            assert_eq!(text, expected, "{mode:?} {input}");
            assert_eq!(content.inlines().count(), children, "{mode:?} {input}");
            assert!(
                content.inlines().all(|child| within(child, node)),
                "{mode:?} {input}"
            );
        }
        for input in [
            "plain",
            "indexterm:[hidden]",
            "image:picture.png[alt]",
            "icon:heart[]",
            "link:page.html[label]",
            "https://example.org[label]",
            "<<target,label>>",
            "footnote:[note]",
            "kbd:[Ctrl+C]",
            "btn:[Save]",
            "menu:File[Open]",
            "stem:[x]",
            "[[anchor]]",
            "pass:[raw]",
        ] {
            let parsed = parse_inline(input, &options)?;
            assert!(!parsed.content().is_empty(), "{mode:?} {input}");
            for node in parsed.content().inlines() {
                assert!(code_inline_content(node).is_none(), "{mode:?} {input}");
            }
        }
    }
    Ok(())
}

#[test]
fn typed_code_content_keeps_present_empty_formatting() -> Result<(), Box<dyn Error>> {
    // Asciidoctor mode keeps a formatting span whose text resolves to nothing.
    let parsed = parse_inline(
        "[.keep]*{empty}*",
        &Options::builder()
            .with_compatibility_mode(CompatibilityMode::Asciidoctor)
            .build()?,
    )?;
    let mut nodes = parsed.content().inlines();
    let (Some(node), None) = (nodes.next(), nodes.next()) else {
        return Err("expected bold text".into());
    };
    let content = code_inline_content(node).ok_or("empty content is present")?;
    assert_eq!(content.inlines().count(), 0);
    Ok(())
}
