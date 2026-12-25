use acdc_parser::CompatibilityMode::{self, Asciidoctor, Draft};

use super::{TestResult, assert_streamed_parity};

#[rstest::rstest]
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
        "= Doc\n:version: 1.0\n:stamp: 2025-01-01 10:00\nJane Doe\n{revision}\n:published: {{revdate}}\n\nBody."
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
        "= Doc\n:revinfo: v1.2, 2025-01-01 \\{{name}}: Keep \\{{name}}\n:revdated: v1.2, 2025-01-01 \\{{name}}\n:name: example\nJane Doe\n{line}\n\nBody."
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
