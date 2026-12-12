#[test]
fn section_kind_reads_preserve_an_inconsistent_private_storage_snapshot() {
    let mut section = crate::Section::new(
        crate::Content::default(),
        1,
        Vec::new(),
        crate::Location::default(),
    );
    section.metadata.replace_style("index");
    assert_eq!(
        crate::ast::SectionRef::from(&section).kind(),
        crate::SectionKind::Normal
    );
    assert_eq!(
        crate::ast::SectionRef::from(&section).metadata().style(),
        Some("index")
    );
}
