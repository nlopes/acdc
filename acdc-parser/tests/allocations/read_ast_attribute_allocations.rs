use std::hint::black_box;

use acdc_parser::{
    FormatKind, FormattingForm, Location,
    ast::{AttributeValueRef, FormattedRef, IconRef, InlineImageRef},
    edit::{ContentAttribute, Formatted, Icon, InlineImage, InlineNode, Plain, Source},
};
use stats_alloc::Region;

use super::ALLOCATOR;

fn block_content_and_substitution_reads_do_not_allocate() -> Result<(), Box<dyn std::error::Error>>
{
    let mut paragraph = acdc_parser::edit::Paragraph::new(Vec::new(), Location::default());
    let mut metadata = paragraph.take_metadata();
    metadata.attribution = Some(ContentAttribute::default());
    metadata.citetitle = Some(ContentAttribute::default());
    metadata.reftext = Some(ContentAttribute::default());
    metadata.caption = Some(acdc_parser::edit::Caption::CustomContent(
        ContentAttribute::default(),
    ));
    metadata.substitutions = Some(acdc_parser::SubstitutionSpec::Source(vec![
        String::from("q"),
        String::from("+macros"),
        String::from("unknown"),
    ]));
    paragraph.set_metadata(metadata)?;
    let region = Region::new(ALLOCATOR);
    let attributes = acdc_parser::ast::ParagraphRef::from(&paragraph).attributes();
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

fn direct_attribute_reads_do_not_allocate_for_owned_text_or_content()
-> Result<(), Box<dyn std::error::Error>> {
    let mut image = InlineImage::new(Source::Name("bird"), Location::default());
    image.set_attribute(
        String::from("custom").into(),
        String::from("\"owned text\"").into(),
    )?;
    let mut image_metadata = image.take_metadata();
    image_metadata.roles = vec!["one", "two"].into();
    image.set_metadata(image_metadata);
    image.replace_options(vec!["first", "second"]);
    image.set_alt(Some(ContentAttribute::new(vec![InlineNode::Plain(
        Plain::new("Bird", Location::default()),
    )])));
    image.set_tooltip(Some(ContentAttribute::default()));
    let region = Region::new(ALLOCATOR);
    let attributes = InlineImageRef::from(&image).attributes();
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

fn span_attribute_reads_split_role_text_without_allocating() {
    let bold = {
        let mut prepared_span = Formatted::new(
            FormatKind::Bold,
            FormattingForm::Unconstrained,
            vec![InlineNode::Plain(Plain::new(
                "content",
                Location::default(),
            ))],
            Location::default(),
        );
        prepared_span.replace_role(Some("one\ttwo\u{2003}one"));
        prepared_span.set_id(Some(acdc_parser::edit::ElementId::new(
            "span",
            Location::default(),
        )));
        prepared_span
    };
    let region = Region::new(ALLOCATOR);
    let span = FormattedRef::from(&bold);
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
}

fn icon_reads_borrow_content_and_controls_without_allocating()
-> Result<(), Box<dyn std::error::Error>> {
    let mut icon = Icon::new(Source::Name("star"), Location::default());
    icon.set_attribute(String::from("custom").into(), String::from("owned").into())?;
    icon.set_attribute("size".into(), "2x".into())?;
    let mut icon_metadata = icon.take_metadata();
    icon_metadata.roles.push("red");
    icon.set_metadata(icon_metadata);
    icon.push_option("nofollow");
    icon.set_alt(Some(ContentAttribute::default()));
    icon.set_tooltip(Some(ContentAttribute::default()));
    let region = Region::new(ALLOCATOR);
    let icon = IconRef::from(&icon);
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

fn hyperlink_reads_do_not_allocate() -> Result<(), Box<dyn std::error::Error>> {
    let mut link = acdc_parser::edit::Link::new(Source::Name("guide.adoc"), Location::default());
    link.set_attribute(
        String::from("window").into(),
        String::from("reading").into(),
    )?;
    let mut metadata = link.take_metadata();
    metadata.roles.push("one");
    link.set_metadata(metadata);
    link.push_option("first");
    link.set_tooltip(Some(ContentAttribute::default()));
    let mut mail =
        acdc_parser::edit::Mailto::new(Source::Name("mailto:a@example.org"), Location::default());
    mail.replace_subject(Some("Hello & café"));
    mail.replace_body(Some(""));
    let region = Region::new(ALLOCATOR);
    let link = acdc_parser::ast::LinkRef::from(&link);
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
    let mail = acdc_parser::ast::MailtoRef::from(&mail);
    black_box(mail.subject());
    black_box(mail.body());
    let stats = region.change();
    assert_eq!(stats.allocations, 0);
    assert_eq!(stats.reallocations, 0);
    assert_eq!(stats.deallocations, 0);
    Ok(())
}

fn cross_reference_reads_do_not_allocate() -> Result<(), Box<dyn std::error::Error>> {
    let mut owner = acdc_parser::edit::CrossReference::new("target", Location::default());
    owner.set_xrefstyle(acdc_parser::XrefStyle::Short);
    let mut metadata = owner.take_metadata();
    metadata.roles.push("resource");
    owner.set_metadata(metadata);
    owner.push_option("nofollow");
    owner.set_attribute(String::from("custom").into(), String::from("owned").into())?;
    let region = Region::new(ALLOCATOR);
    let node = acdc_parser::ast::CrossReferenceRef::from(&owner);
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
        tests: [block_content_and_substitution_reads_do_not_allocate, direct_attribute_reads_do_not_allocate_for_owned_text_or_content, span_attribute_reads_split_role_text_without_allocating, icon_reads_borrow_content_and_controls_without_allocating, hyperlink_reads_do_not_allocate, cross_reference_reads_do_not_allocate],
    }
}
