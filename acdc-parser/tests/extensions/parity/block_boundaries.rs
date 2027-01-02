use acdc_parser::CompatibilityMode::{self, Asciidoctor, Draft};

use super::{TestResult, assert_streamed_parity};

mod byline;
mod headings;
mod revision;

#[rstest::rstest]
#[case::separator("Version 1.0, 2025-01-01,:Published", "2025-01-01", Some("Published"))]
#[case::date_comma("v1.0, July 1, 2025 ,: Published", "July 1, 2025", Some("Published"))]
#[case::trailing("v1.0, 2025,", "2025,", None)]
#[case::space("v1.0, 2025, : Published", "2025,", Some("Published"))]
#[case::doubled("v1.0, 2025,,:Published", "2025,", Some("Published"))]
#[case::timestamp("v1.0, {stamp},:Published", "2025-01-01 10:00", Some("Published"))]
#[case::compact("v1.0, 2025-01-01 1000", "2025-01-01 1000", None)]
#[case::stamp("v1.0, {stamp}", "2025-01-01 10:00", None)]
#[case::prefix("Version 1.0, {stamp}", "2025-01-01 10:00", None)]
#[case::remark("v{version}, {stamp}: Released", "2025-01-01 10:00", Some("Released"))]
fn revision_fields_expand_after_the_remark_is_separated(
    #[case] revision: &str,
    #[case] date: &str,
    #[case] remark: Option<&str>,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!(
        ":version: 1.0\n:stamp: 2025-01-01 10:00\n= Doc\nJane Doe\n{revision}\n:published: {{revdate}}\n\nBody."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let attrs = parsed.document().attributes();
    for (name, value) in [
        ("revnumber", Some("1.0")),
        ("revdate", Some(date)),
        ("published", Some(date)),
        ("revremark", remark),
    ] {
        assert_eq!(attrs.get(name).and_then(|v| v.text()), value, "{name}");
    }
    Ok(())
}

#[rstest::rstest]
#[case("{revinfo}", "Keep {name}")]
#[case("{revdated}: By {name}", "By example")]
#[case("{revinfo}, by {name}", "Keep {name}, by example")]
fn revision_fields_expand_only_authored_references(
    #[case] line: &str,
    #[case] remark: &str,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = format!(
        ":revinfo: v1.2, 2025-01-01 \\{{name}}: Keep \\{{name}}\n:revdated: v1.2, 2025-01-01 \\{{name}}\n:name: example\n= Doc\nJane Doe\n{line}\n\nBody."
    );
    let parsed = assert_streamed_parity(&source, mode)?;
    let attrs = parsed.document().attributes();
    assert_eq!(
        attrs.get("revdate").and_then(|v| v.text()),
        Some("2025-01-01 {name}")
    );
    assert_eq!(attrs.get("revremark").and_then(|v| v.text()), Some(remark));
    Ok(())
}

#[rstest::rstest]
#[case("v1.2,:Published", Some("1.2"), None)]
#[case("v1.2, :Published", Some("1.2"), None)]
#[case("Version 1.2 , 2025,:Published", Some("1.2"), Some("2025"))]
#[case("2026-01-02,:Published", None, Some("2026-01-02"))]
#[case("2026:Published", None, Some("2026"))]
#[case("2026 : Published", None, Some("2026"))]
#[case("2026-01-02:Published", None, Some("2026-01-02"))]
#[case("1.2:Published", None, Some("1.2"))]
#[case("v2026:Published", Some("2026"), None)]
#[case("2026, 2025:Published", Some("2026"), Some("2025"))]
#[case("v1.2,  2026 :Published", Some("1.2"), Some("2026"))]
fn revision_number_requires_a_prefix_or_date(
    #[case] revision: &str,
    #[case] number: Option<&str>,
    #[case] date: Option<&str>,
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source =
        format!("= Doc\nJane Doe\n{revision}\n\nifdef::revnumber[Version {{revnumber}}]\nBody");
    let parsed = assert_streamed_parity(&source, mode)?;
    let attrs = parsed.document().attributes();
    for (name, value) in [
        ("revnumber", number),
        ("revdate", date),
        ("revremark", Some("Published")),
    ] {
        assert_eq!(attrs.get(name).and_then(|v| v.text()), value, "{name}");
    }
    if mode == Asciidoctor {
        assert_eq!(
            parsed.preprocessed_source().contains("Version"),
            number.is_some()
        );
    }
    Ok(())
}

#[rstest::rstest]
fn revision_number_from_a_reference_keeps_its_prefix(
    #[values(Asciidoctor, Draft)] mode: CompatibilityMode,
) -> TestResult {
    let source = include_str!("../../../fixtures/tests/revision_number_reference.adoc");
    let parsed = assert_streamed_parity(source, mode)?;
    assert_eq!(
        parsed
            .document()
            .attributes()
            .get("revnumber")
            .and_then(|v| v.text()),
        Some("v2.5")
    );
    Ok(())
}
