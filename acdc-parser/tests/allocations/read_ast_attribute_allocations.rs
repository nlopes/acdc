use std::hint::black_box;

use acdc_parser::{
    Options, ParseResult,
    ast::{AttributeValueRef, BlockKind, InlineKind, InlineRef},
    parse,
};
use stats_alloc::Region;

use super::ALLOCATOR;

type Error = Box<dyn std::error::Error>;

/// The inlines of the first paragraph.
fn inlines(parsed: &ParseResult) -> Result<impl Iterator<Item = InlineRef<'_>>, Error> {
    let block = parsed.document().blocks().next().ok_or("paragraph")?;
    let BlockKind::Paragraph(paragraph) = block.kind() else {
        return Err("paragraph".into());
    };
    Ok(paragraph.content().inlines())
}

fn block_content_and_substitution_reads_do_not_allocate() -> Result<(), Error> {
    let parsed = parse(
        "[attribution='Credit',citetitle='Cite',reftext='Reference',caption='Prefix',subs=\"quotes,+macros,unknown\"]\nText.\n",
        &Options::default(),
    )?;
    let block = parsed.document().blocks().next().ok_or("paragraph")?;
    let BlockKind::Paragraph(paragraph) = block.kind() else {
        return Err("paragraph".into());
    };
    let attributes = paragraph.metadata().attributes();
    for name in ["attribution", "citetitle", "reftext", "caption"] {
        assert!(
            matches!(attributes.get(name), Some(AttributeValueRef::Content(_))),
            "{name}"
        );
    }
    assert!(matches!(
        attributes.get("subs"),
        Some(AttributeValueRef::Substitutions(_))
    ));
    let region = Region::new(ALLOCATOR);
    let attributes = paragraph.metadata().attributes();
    for (name, value) in attributes.iter() {
        black_box(attributes.get(name));
        black_box(attributes.contains(name));
        if let AttributeValueRef::Content(content) = value {
            for node in content.inlines() {
                black_box(node);
            }
        } else if let AttributeValueRef::Substitutions(spec) = value {
            black_box(spec.kind());
            black_box(spec.is_empty());
            for entry in spec.entries() {
                black_box(entry);
            }
        }
    }
    let stats = region.change();
    assert_eq!(stats.allocations, 0);
    assert_eq!(stats.reallocations, 0);
    assert_eq!(stats.deallocations, 0);
    Ok(())
}

fn direct_attribute_reads_do_not_allocate_for_text_tokens_or_content() -> Result<(), Error> {
    let parsed = parse(
        "image:bird[Bird,custom=\"owned text\",role=\"one two\",opts=\"first,second\",title=\"\"]",
        &Options::default(),
    )?;
    let image = inlines(&parsed)?
        .find_map(|inline| {
            if let InlineKind::Image(image) = inline.kind() {
                Some(image)
            } else {
                None
            }
        })
        .ok_or("image")?;
    assert!(image.attributes().contains("custom"));
    assert!(image.roles().contains("two"));
    assert!(image.alt().is_some());
    let region = Region::new(ALLOCATOR);
    let attributes = image.attributes();
    black_box(attributes.get(black_box("custom")));
    black_box(attributes.contains(black_box("role")));
    for (name, value) in attributes.iter() {
        black_box(name);
        black_box(value);
        if let AttributeValueRef::Tokens(tokens) = value {
            for token in tokens.iter() {
                black_box(token);
            }
        } else if let AttributeValueRef::Content(content) = value {
            for inline in content.inlines() {
                black_box(inline);
            }
        }
    }
    let stats = region.change();
    assert_eq!(stats.allocations, 0);
    assert_eq!(stats.reallocations, 0);
    assert_eq!(stats.deallocations, 0);
    Ok(())
}

fn span_attribute_reads_split_role_text_without_allocating() -> Result<(), Error> {
    let parsed = parse("[#span.one.two.one]**content**", &Options::default())?;
    let span = inlines(&parsed)?
        .find_map(|inline| {
            if let InlineKind::Formatted(span) = inline.kind() {
                Some(span)
            } else {
                None
            }
        })
        .ok_or("span")?;
    assert!(span.id().is_some());
    assert!(span.roles().contains("two"));
    let region = Region::new(ALLOCATOR);
    black_box(span.id());
    black_box(span.form());
    black_box(span.roles().contains(black_box("two")));
    black_box(span.roles().is_empty());
    let roles = black_box(span.roles());
    black_box(span.roles() == roles);
    for inline in span.content().inlines() {
        black_box(inline);
    }
    for (name, value) in span.attributes().iter() {
        black_box(span.attributes().get(name));
        if let AttributeValueRef::Tokens(tokens) = value {
            for token in tokens.iter() {
                black_box(token);
            }
        }
    }
    let stats = region.change();
    assert_eq!(stats.allocations, 0);
    assert_eq!(stats.reallocations, 0);
    assert_eq!(stats.deallocations, 0);
    Ok(())
}

fn icon_reads_borrow_content_and_controls_without_allocating() -> Result<(), Error> {
    let parsed = parse(
        "icon:star[custom=owned,size=2x,role=red,opts=nofollow,alt=\"\",title=\"\"]",
        &Options::default(),
    )?;
    let icon = inlines(&parsed)?
        .find_map(|inline| {
            if let InlineKind::Icon(icon) = inline.kind() {
                Some(icon)
            } else {
                None
            }
        })
        .ok_or("icon")?;
    assert!(icon.attributes().contains("custom"));
    assert!(icon.roles().contains("red"));
    let region = Region::new(ALLOCATOR);
    black_box(icon.target().kind());
    black_box(icon.id());
    black_box(icon.size());
    black_box(icon.alt());
    black_box(icon.tooltip());
    for (name, value) in icon.attributes().iter() {
        black_box(icon.attributes().get(name));
        if let AttributeValueRef::Tokens(tokens) = value {
            for token in tokens.iter() {
                black_box(token);
            }
        }
    }
    let stats = region.change();
    assert_eq!(stats.allocations, 0);
    assert_eq!(stats.reallocations, 0);
    assert_eq!(stats.deallocations, 0);
    Ok(())
}

fn hyperlink_reads_do_not_allocate() -> Result<(), Error> {
    let parsed = parse(
        "link:guide.adoc[Guide,window=reading,role=one,opts=first,title=\"\"] mailto:a@example.org[Mail,Hello & café,\"\"]",
        &Options::default(),
    )?;
    let mut link = None;
    let mut mail = None;
    for inline in inlines(&parsed)? {
        if let InlineKind::Link(node) = inline.kind() {
            link = Some(node);
        } else if let InlineKind::Mailto(node) = inline.kind() {
            mail = Some(node);
        }
    }
    let (link, mail) = (link.ok_or("link")?, mail.ok_or("mailto")?);
    assert_eq!(link.window(), Some("reading"));
    assert!(link.roles().contains("one"));
    assert!(mail.subject().is_some());
    let region = Region::new(ALLOCATOR);
    black_box(link.target().kind());
    black_box(link.text().inlines().next());
    black_box(link.tooltip());
    black_box(link.id());
    black_box(link.window());
    black_box(link.hides_uri_scheme());
    for (name, value) in link.attributes().iter() {
        black_box(link.attributes().get(name));
        if let AttributeValueRef::Tokens(tokens) = value {
            for token in tokens.iter() {
                black_box(token);
            }
        }
    }
    black_box(mail.subject());
    black_box(mail.body());
    let stats = region.change();
    assert_eq!(stats.allocations, 0);
    assert_eq!(stats.reallocations, 0);
    assert_eq!(stats.deallocations, 0);
    Ok(())
}

fn cross_reference_reads_do_not_allocate() -> Result<(), Error> {
    let parsed = parse(
        "[[target]]Target xref:target[xrefstyle=short,role=resource,opts=nofollow,custom=owned]",
        &Options::default(),
    )?;
    let node = inlines(&parsed)?
        .find_map(|inline| {
            if let InlineKind::CrossReference(node) = inline.kind() {
                Some(node)
            } else {
                None
            }
        })
        .ok_or("cross reference")?;
    assert!(node.attributes().contains("custom"));
    assert!(node.roles().contains("resource"));
    let region = Region::new(ALLOCATOR);
    black_box(node.target());
    black_box(node.target_is_local());
    black_box(node.text().inlines().next());
    black_box(node.id());
    black_box(node.xrefstyle());
    black_box(node.caption_label());
    black_box(node.signifier());
    for (name, value) in node.attributes().iter() {
        black_box(node.attributes().get(name));
        if let AttributeValueRef::Tokens(tokens) = value {
            for token in tokens.iter() {
                black_box(token);
            }
        }
    }
    let stats = region.change();
    assert_eq!(stats.allocations, 0);
    assert_eq!(stats.reallocations, 0);
    assert_eq!(stats.deallocations, 0);
    Ok(())
}

pub(super) fn trials() -> Vec<libtest_mimic::Trial> {
    trials! {
        tests: [
            block_content_and_substitution_reads_do_not_allocate,
            direct_attribute_reads_do_not_allocate_for_text_tokens_or_content,
            span_attribute_reads_split_role_text_without_allocating,
            icon_reads_borrow_content_and_controls_without_allocating,
            hyperlink_reads_do_not_allocate,
            cross_reference_reads_do_not_allocate,
        ],
    }
}
