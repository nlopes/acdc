use acdc_parser::CompatibilityMode::{self, Asciidoctor, Draft};

use super::{TestResult, assert_streamed_parity};

#[rstest::rstest]
fn revision_recognition_respects_body_metadata(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = include_str!("../../../../fixtures/tests/revision_body_anchor.adoc");
    let parsed = assert_streamed_parity(source, mode)?;
    let document = parsed.document();
    assert_eq!(document.references().contains("r1"), mode == Draft);
    assert_eq!(
        document.attributes().contains("revnumber"),
        mode == Asciidoctor
    );
    let table = "= Doc\nJane Doe\n[cols=\"1,2\"]\n|===\n|a |b\n|===";
    let parsed = assert_streamed_parity(table, mode)?;
    assert_eq!(
        parsed.document().attributes().contains("revnumber"),
        mode == Asciidoctor
    );
    Ok(())
}

#[rstest::rstest]
#[case("v{version}", Some("v1.2"), None, None)]
#[case("v1.0-rc.2: tested", Some("1.0-rc.2"), None, Some("tested"))]
#[case("2025-01-01 10:00", None, Some("2025-01-01 10"), Some("00"))]
#[case("Version 2.3,: tested", None, Some("Version 2.3"), Some("tested"))]
#[case("1.2: testing, docs", Some("1.2: testing"), Some("docs"), None)]
#[case(
    "v1.2, 2025,: test, docs",
    Some("1.2"),
    Some("2025"),
    Some("test, docs")
)]
fn revision_boundaries_are_decided_before_field_substitution(
    #[case] revision: &str,
    #[case] number: Option<&str>,
    #[case] date: Option<&str>,
    #[case] remark: Option<&str>,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!("= Doc\n:version: v1.2\nJane Doe\n{revision}\n:after: OK\n\nBody");
    let parsed = assert_streamed_parity(&source, mode)?;
    let attrs = parsed.document().attributes();
    for (name, value) in [
        ("revnumber", number),
        ("revdate", date),
        ("revremark", remark),
        ("after", Some("OK")),
    ] {
        assert_eq!(
            attrs.get(name).and_then(|v| v.text()),
            value,
            "{name} in {revision}"
        );
    }
    Ok(())
}

#[rstest::rstest]
fn a_date_reference_keeps_its_own_separators(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = include_str!("../../../../fixtures/tests/revision_date_reference.adoc");
    let parsed = assert_streamed_parity(source, mode)?;
    let attrs = parsed.document().attributes();
    assert!(!attrs.contains("revnumber"));
    for key in ["revdate", "published"] {
        assert_eq!(
            attrs.get(key).and_then(|v| v.text()),
            Some("July 1, 2025 10:00")
        );
    }
    assert_eq!(
        attrs.get("revremark").and_then(|v| v.text()),
        Some("Published")
    );
    Ok(())
}
