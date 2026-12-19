use crate::{Document, Options, asg, parse};

type Error = Box<dyn std::error::Error + Send + Sync>;

#[test]
fn inline_id_catalogs_keep_duplicate_and_stale_checks() -> Result<(), Error> {
    for source in [
        "[#duplicate]*First* and [#duplicate]_Second_",
        "link:one[One,id=duplicate] link:two[Two,id=duplicate]",
        "[#duplicate]\n== Section\n\nlink:one[One,id=duplicate]",
    ] {
        let parsed = parse(source, &Options::default())?;
        assert!(
            matches!(asg::export_document_with_profile(parsed.document(), asg::Profile::Acdc), Err(asg::Error::Unsupported { message, .. }) if message.contains("duplicate"))
        );
    }
    let parsed = parse("link:one[One,id=target]", &Options::default())?;
    let mut document = Document::from(parsed.document());
    document.blocks.editable_nodes_mut().clear();
    assert!(
        matches!(asg::export_document_with_profile((&document).into(), asg::Profile::Acdc), Err(asg::Error::Unsupported { path, .. }) if path == "/references/target")
    );
    Ok(())
}
