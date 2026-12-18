use serde_json::json;

use crate::{
    Block, CompatibilityMode, Document, Image, InlineNode, Listing, Location, Options, Paragraph,
    Quote, Source, Verbatim, asg, parse,
};

type Error = Box<dyn std::error::Error + Send + Sync>;

fn single(block: Block<'static>) -> Document<'static> {
    Document {
        blocks: crate::storage::Body::Nodes(vec![block]),
        ..Document::default()
    }
}

#[test]
fn media_targets_and_retained_slots_are_read_from_owners() -> Result<(), Error> {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder().with_compatibility_mode(mode).build()?;
        for (source, name, target) in [
            ("audio::track.ogg[]", "audio", "track.ogg"),
            ("video::movie.mp4[]", "video", "movie.mp4"),
            (
                "video::RvRhUHTV_8k,_SvwdK_HibQ,SGqg_ZzThDU[youtube]",
                "video",
                "RvRhUHTV_8k,_SvwdK_HibQ,SGqg_ZzThDU",
            ),
        ] {
            let parsed = parse(source, &options)?;
            let value = asg::export_document(parsed.document())?;
            assert_eq!(value.pointer("/blocks/0/name"), Some(&json!(name)));
            assert_eq!(value.pointer("/blocks/0/form"), Some(&json!("macro")));
            assert_eq!(
                value.pointer("/blocks/0/target"),
                Some(&json!(target)),
                "{source}"
            );
        }
    }
    let document = single(Block::Image(Box::new(Image::new(
        Source::name("photo.png"),
        Location::default(),
    ))));
    assert_eq!(
        asg::export_document((&document).into())?.pointer("/blocks/0/target"),
        Some(&json!("photo.png"))
    );
    let parsed = parse("video::movie.mp4[youtube,640,\"\"]", &Options::default())?;
    let value = asg::export_document(parsed.document())?;
    assert_eq!(
        value.pointer("/blocks/0/metadata/attributes/poster"),
        Some(&json!("youtube"))
    );
    assert_eq!(
        value.pointer("/blocks/0/metadata/attributes/$1"),
        Some(&json!("640"))
    );
    assert_eq!(
        value.pointer("/blocks/0/metadata/attributes/$2"),
        Some(&json!(""))
    );
    assert!(value.pointer("/blocks/0/metadata/attributes/$3").is_none());

    Ok(())
}

#[test]
fn missing_forms_and_unsupported_semantics_fail_explicitly() -> Result<(), Error> {
    for (source, property) in [
        ("NOTE: Paragraph.", "form"),
        ("[NOTE]\n    Body.", "form"),
        ("[stem]\n++++\nx+y\n++++", "notation"),
        ("|===\n|Cell\n|===", "inner"),
        ("image::photo.png[Alternative]", "alt"),
        ("[sidebar]\nParagraph.", "form"),
        ("[subs=unknown]\n....\nText\n....", "metadata/substitutions"),
    ] {
        let parsed = parse(source, &Options::default())?;
        assert!(
            matches!(asg::export_document(parsed.document()), Err(asg::Error::Unsupported {path, ..})
            if path == format!("/blocks/0/{property}")),
            "{source}"
        );
    }
    let mut quote = Quote::new(Vec::new(), Location::default());
    quote.set_delimiter(">");
    let document = single(Block::DelimitedQuote(quote));
    assert!(
        matches!(asg::export_document((&document).into()), Err(asg::Error::Unsupported {path, ..}) if path == "/blocks/0/delimiter")
    );
    Ok(())
}

#[test]
fn uncaptioned_library_listing_forms_are_supported() -> Result<(), Error> {
    for delimited in [false, true] {
        let content = vec![InlineNode::Verbatim(Verbatim::new(
            "<code> *literal*",
            Location::default(),
        ))];
        let block = if delimited {
            let mut listing = Listing::new(content, Location::default());
            listing.set_delimiter("```");
            Block::DelimitedListing(listing)
        } else {
            let mut paragraph = Paragraph::new(content, Location::default());
            paragraph.metadata_mut().replace_style("source");
            Block::Paragraph(paragraph)
        };
        let document = single(block);
        let value = asg::export_document((&document).into())?;
        assert_eq!(value.pointer("/blocks/0/name"), Some(&json!("listing")));
        assert_eq!(
            value.pointer("/blocks/0/form"),
            Some(&json!(if delimited { "delimited" } else { "paragraph" }))
        );
        assert_eq!(
            value.pointer("/blocks/0/inlines/0/value"),
            Some(&json!("<code> *literal*"))
        );
    }
    for source in ["----\nText\n----", "[source,rust]\nText"] {
        let parsed = parse(source, &Options::default())?;
        assert!(
            matches!(asg::export_document(parsed.document()), Err(asg::Error::Unsupported {path, ..})
            if path == "/blocks/0/metadata/caption")
        );
    }
    Ok(())
}
