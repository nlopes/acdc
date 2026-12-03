//! URI helpers keep their results after temporary inputs are dropped.

use acdc_converters_core::{TraversalContext, icon::image_source, link::mailto_target};
use acdc_parser::{
    Options,
    ast::{InlineKind, InlineRef},
    parse_inline,
};

type Error = Box<dyn std::error::Error>;

#[test]
fn mail_queries_follow_current_optional_values_and_outlive_them() -> Result<(), Error> {
    let options = Options::builder()
        .with_attribute("body", "first\rsecond\nthird\r\nfourth")
        .build()?;
    let mut targets = Vec::new();
    for attributes in [
        "Team,\"One & two\",\"{body}\"",
        "Team,\"One & two\",\"\"",
        "Team,\"One & two\"",
        "Team",
    ] {
        let source = format!(
            "mailto:team@example.test?SUBJECT=Old&%62ody=Old&cc=team%40example.test[{attributes}]"
        );
        let parsed = parse_inline(&source, &options)?;
        let Some(InlineKind::Mailto(mail)) = parsed.content().inlines().next().map(InlineRef::kind)
        else {
            return Err(format!("expected a mailto link: {source}").into());
        };
        targets.push(mailto_target(mail));
    }
    // Without a subject, the original query stays unchanged.
    assert_eq!(
        targets,
        [
            "mailto:team@example.test?cc=team%40example.test&subject=One%20%26%20two&body=first%0D%0Asecond%0D%0Athird%0D%0Afourth",
            "mailto:team@example.test?cc=team%40example.test&subject=One%20%26%20two&body=",
            "mailto:team@example.test?%62ody=Old&cc=team%40example.test&subject=One%20%26%20two",
            "mailto:team@example.test?SUBJECT=Old&%62ody=Old&cc=team%40example.test",
        ]
    );
    Ok(())
}

#[test]
fn icon_image_sources_outlive_the_target_and_attribute_snapshot() -> Result<(), Error> {
    let resolved = {
        let attributes = Options::builder()
            .with_attribute("iconsdir", "assets/icons/")
            .with_attribute("icontype", ".svg")
            .build()?
            .into_document_attributes();
        let source = String::from("icon:arrow-left[]");
        let parsed = parse_inline(&source, &Options::default())?;
        let Some(InlineKind::Icon(icon)) = parsed.content().inlines().next().map(InlineRef::kind)
        else {
            return Err("expected an icon".into());
        };
        image_source(&TraversalContext::new(&attributes), icon.target())
    };
    assert_eq!(resolved, "assets/icons/arrow-left.svg");
    Ok(())
}
