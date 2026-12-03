//! Inline selection copies only the selected value; typed content exports native JSON.

use std::{collections::BTreeSet, hint::black_box};

use acdc_parser::{
    self as parser, Location, Options,
    ast::{ContentRef, InlineKind, InlineRef},
    edit::{Content, InlineNode, Plain},
};
use stats_alloc::Region;

use super::ALLOCATOR;

type Error = Box<dyn std::error::Error>;

fn plain(text: &str) -> InlineNode<'_> {
    InlineNode::Plain(Plain::new(text, Location::default()).with_escaped(true))
}

/// A paragraph, a listing and its callout list that together produce every inline kind
/// except `Passthrough`: parsing resolves passthrough macros, so no source keeps one.
const EVERY_KIND: &str = ":experimental:\n\n\
    [[target]]Plain (C) &copy; +++raw+++ it`'s line +\n\
    *b* **b** _i_ __i__ `m` ``m`` #h# ##h## ~sub~ ^sup^ \"`dq`\" '`sq`'\n\
    footnote:[Note] icon:heart[] image:bird.png[] kbd:[Ctrl+A] btn:[Save] menu:File[Open]\n\
    https://example.org[URL] link:https://example.org[Link] mailto:a@example.org[Mail]\n\
    https://example.org/plain <<target>> stem:[x^2] ((term))\n\n\
    ----\nλ *literal* <1>\n----\n<1> Callout\n";

fn generic_selected_copy_preserves_every_concrete_kind() -> Result<(), Error> {
    let parsed = parser::parse(EVERY_KIND, &Options::default())?;
    let mut kinds = BTreeSet::new();
    let mut spans = BTreeSet::new();
    for field in parsed.document().content_occurrences() {
        let native = serde_json::to_value(field.content())?;
        for (index, read) in field.content().inlines().enumerate() {
            let copy = InlineNode::from(read);
            assert_eq!(Some(&serde_json::to_value(&copy)?), native.get(index));
            assert_eq!(
                Location::from(InlineRef::from(&copy).location()),
                Location::from(read.location())
            );
            let kind = read.kind();
            if let InlineKind::Formatted(span) = kind {
                spans.insert(format!("{:?} {:?}", span.kind(), span.form()));
            }
            let name = format!("{kind:?}");
            kinds.insert(name.split('(').next().unwrap_or_default().to_owned());
        }
    }
    assert_eq!(
        kinds,
        BTreeSet::from(
            [
                "Anchor",
                "Autolink",
                "Button",
                "Callout",
                "CharacterReference",
                "CrossReference",
                "Footnote",
                "Formatted",
                "Icon",
                "Image",
                "IndexTerm",
                "KeyboardShortcut",
                "LineBreak",
                "Link",
                "Mailto",
                "MenuPath",
                "Plain",
                "Raw",
                "StandaloneCurvedApostrophe",
                "Stem",
                "Symbol",
                "UrlMacro",
                "Verbatim",
            ]
            .map(String::from)
        )
    );
    // Subscript, superscript and curved quotes have a single parsed form.
    assert_eq!(
        spans,
        BTreeSet::from(
            [
                "Bold Constrained",
                "Bold Unconstrained",
                "DoubleQuoted Unconstrained",
                "Highlight Constrained",
                "Highlight Unconstrained",
                "Italic Constrained",
                "Italic Unconstrained",
                "Monospace Constrained",
                "Monospace Unconstrained",
                "SingleQuoted Unconstrained",
                "Subscript Unconstrained",
                "Superscript Unconstrained",
            ]
            .map(String::from)
        )
    );
    Ok(())
}

fn selecting_an_atom_does_not_copy_unrelated_siblings() -> Result<(), Error> {
    for count in [1, 1_000] {
        let content = Content::new((0..count).map(|_| plain("*literal* λ")).collect());
        let first = ContentRef::from(&content)
            .inlines()
            .next()
            .ok_or("first inline")?;
        let region = Region::new(ALLOCATOR);
        let copied = black_box(InlineNode::from(first));
        let stats = region.change();
        assert_eq!(stats.allocations, 0);
        let InlineKind::Plain(text) = InlineRef::from(&copied).kind() else {
            return Err("plain copy".into());
        };
        assert_eq!(text.text(), "*literal* λ");
        assert!(text.is_escaped());
        assert_eq!(ContentRef::from(&content).inlines().count(), count);
    }
    Ok(())
}

fn native_content_serialization_does_not_clone_the_tree() -> Result<(), Error> {
    let content = Content::new((0..1_000).map(|_| plain("λ *literal*")).collect());
    let read = ContentRef::from(&content);
    let region = Region::new(ALLOCATOR);
    let result = serde_json::to_writer(std::io::sink(), &read);
    let stats = region.change();
    result?;
    assert_eq!(stats.allocations, 0);
    assert_eq!(
        serde_json::to_value(read)?,
        serde_json::to_value(content.into_inlines())?
    );
    Ok(())
}

fn inline_parse_content_keeps_native_shape_and_selected_lifetimes(
    mode: parser::CompatibilityMode,
) -> Result<(), Error> {
    let options = Options::builder().with_compatibility_mode(mode).build()?;
    let parsed = parser::parse_inline(
        "*Bold λ* and image:photo.svg[Alt,title=Tip] footnote:n[Note] footnote:n[]",
        &options,
    )?;
    let before = serde_json::to_value(parsed.content())?;
    let copied = Content::from(parsed.content()).into_inlines();
    assert_eq!(serde_json::to_value(&copied)?, before);
    assert_eq!(serde_json::to_value(parsed.content())?, before);
    assert_eq!(parsed.warnings(), []);
    #[cfg(feature = "asg")]
    {
        let parsed = parser::parse_inline("*ASG λ* and text", &options)?;
        let before = parser::asg::export_inlines(parsed.content())?;
        let copied = Content::from(parsed.content());
        assert_eq!(
            parser::asg::export_inlines(ContentRef::from(&copied))?,
            before
        );
    }
    Ok(())
}

pub(super) fn trials() -> Vec<libtest_mimic::Trial> {
    trials! {
        tests: [
            generic_selected_copy_preserves_every_concrete_kind,
            selecting_an_atom_does_not_copy_unrelated_siblings,
            native_content_serialization_does_not_clone_the_tree,
        ],
        modes: [inline_parse_content_keeps_native_shape_and_selected_lifetimes],
    }
}
