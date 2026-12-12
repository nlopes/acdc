use acdc_parser::{
    Options,
    ast::{
        AnchorRef, AttributeValueRef, BlockKind, BlockRef, CaptionRef, ElementIdRef, StructuralRef,
    },
    parse,
};

type Error = Box<dyn std::error::Error>;

fn blocks(parsed: &acdc_parser::ParseResult) -> impl Iterator<Item = BlockRef<'_>> + '_ {
    parsed.document().descendants().filter_map(|node| {
        if let StructuralRef::Block(block) = node {
            Some(block)
        } else {
            None
        }
    })
}

#[test]
fn blocks_with_a_role_are_found_without_matching_their_kind() -> Result<(), Error> {
    let source = "\
[.warning#para]
A paragraph.

[.warning#listing]
----
code
----

[.warning#list]
* item
+
[.warning#nested]
Nested.

[.warning#figure]
image::bird.svg[]

[.warning#aside]
****
[.other]
Inside.
****

[.warning#grid]
|===
| cell
|===

[.warning#chapter]
== Section

Plain.
";
    let parsed = parse(source, &Options::default())?;
    let ids = blocks(&parsed)
        .map(BlockRef::metadata)
        .filter(|metadata| metadata.roles().contains("warning"))
        .map(|metadata| metadata.id().map(ElementIdRef::as_str))
        .collect::<Vec<_>>();
    assert_eq!(
        ids,
        [
            Some("para"),
            Some("listing"),
            Some("list"),
            Some("nested"),
            Some("figure"),
            Some("aside"),
            Some("grid"),
            Some("chapter"),
        ]
    );
    Ok(())
}

#[test]
fn kind_metadata_matches_block_metadata() -> Result<(), Error> {
    let source = "\
[source.code%linenums#example,rust,caption=\"Code: \",reftext=Ref]
.Listing title
----
fn main() {}
----
";
    let parsed = parse(source, &Options::default())?;
    let block = parsed.document().blocks().next().ok_or("listing")?;
    let BlockKind::DelimitedListing(listing) = block.kind() else {
        return Err("expected listing".into());
    };
    for metadata in [block.metadata(), listing.metadata()] {
        assert_eq!(metadata.id().map(ElementIdRef::as_str), Some("example"));
        assert_eq!(metadata.style(), Some("source"));
        assert!(metadata.roles().contains("code"));
        assert!(metadata.options().contains("linenums"));
        assert!(metadata.title().is_some_and(|title| !title.is_empty()));
        assert!(matches!(
            metadata.caption(),
            Some(CaptionRef::CustomContent(_))
        ));
        assert_eq!(
            metadata.primary_anchor().map(AnchorRef::id),
            Some("example")
        );
        assert_eq!(
            metadata.anchors().map(AnchorRef::id).collect::<Vec<_>>(),
            ["example"]
        );
        assert_eq!(
            metadata.attributes().get("language"),
            Some(AttributeValueRef::Text("rust"))
        );
        let span = metadata.location().ok_or("metadata span")?;
        assert_eq!(span.absolute_start(), 0);
        assert!(span.absolute_end() < source.find("----").ok_or("delimiter")?);
    }
    Ok(())
}

#[test]
fn blocks_without_metadata_read_as_empty() -> Result<(), Error> {
    let parsed = parse(
        "Before.\n\n// comment\n\n:name: value\n",
        &Options::default(),
    )?;
    let kinds = parsed
        .document()
        .blocks()
        .skip(1)
        .map(|block| {
            let metadata = block.metadata();
            assert!(metadata.attributes().is_empty());
            assert!(metadata.id().is_none());
            assert!(metadata.anchors().next().is_none());
            assert!(!metadata.roles().is_present());
            assert!(!metadata.options().is_present());
            assert!(metadata.style().is_none());
            assert!(metadata.title().is_none());
            assert!(metadata.caption().is_none());
            assert!(metadata.location().is_none());
            block.kind()
        })
        .collect::<Vec<_>>();
    assert!(matches!(
        kinds.as_slice(),
        [BlockKind::Comment(_), BlockKind::DocumentAttribute(_)]
    ));
    Ok(())
}
