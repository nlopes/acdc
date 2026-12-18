use acdc_parser::CompatibilityMode;
use proptest::prelude::*;

#[path = "../support/escaped_formatting.rs"]
mod escapes;

#[test]
fn escaped_pairs_leave_the_outer_closer_available() -> Result<(), Box<dyn std::error::Error>> {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        for marker in escapes::MARKERS {
            for later in [None, Some("more")] {
                escapes::check(mode, marker, "glob", "then", later)?;
            }
        }
    }
    Ok(())
}

proptest! {
    #[test]
    fn escaped_pairs_preserve_span_boundaries(
        marker in prop::sample::select(escapes::MARKERS.to_vec()),
        word in "[a-z0-9é中]{1,24}",
        gap in "[a-zé中]{1,12}",
        later in prop::option::of("[a-z0-9é中]{1,24}"),
    ) {
        for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
            escapes::check(mode, marker, &word, &gap, later.as_deref())
                .map_err(|error| TestCaseError::fail(error.to_string()))?;
        }
    }
}
