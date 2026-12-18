//! Shared by the inline regression tests and the structured formatting fuzzer.

use acdc_parser::{CompatibilityMode, FormatKind, Options, ast::InlineKind, parse_inline};

pub(super) const MARKERS: [(char, FormatKind); 4] = [
    ('*', FormatKind::Bold),
    ('_', FormatKind::Italic),
    ('#', FormatKind::Highlight),
    ('`', FormatKind::Monospace),
];

/// An escaped pair inside a single-marker span must leave its closer available.
/// The later pair is either literal or the start of a separate span.
pub(super) fn check(
    mode: CompatibilityMode,
    (marker, kind): (char, FormatKind),
    word: &str,
    gap: &str,
    later: Option<&str>,
) -> Result<(), Box<dyn std::error::Error>> {
    let pair = format!("{marker}{marker}");
    let first = format!(r"{marker}Use \{pair}{word}{marker}");
    let tail = later.map_or_else(|| pair.clone(), |text| format!("{pair}{text}{pair}"));
    let source = format!("{first} {gap} {tail}.");
    let options = Options::builder().with_compatibility_mode(mode).build()?;
    let parsed = parse_inline(&source, &options)?;
    assert!(parsed.warnings().is_empty(), "{source:?}");
    let mut spans = Vec::new();
    let mut text = String::new();
    for node in parsed.content().inlines() {
        if let InlineKind::Plain(plain) = node.kind() {
            text.push_str(plain.text());
        } else if let InlineKind::Formatted(span) = node.kind() {
            let loc = node.location();
            let raw = source
                .get(loc.absolute_start()..=loc.absolute_end())
                .ok_or("invalid span")?;
            spans.push((span.kind(), raw));
            for child in span.content().inlines() {
                if let InlineKind::Plain(plain) = child.kind() {
                    text.push_str(plain.text());
                } else if let InlineKind::Raw(raw) = child.kind() {
                    text.push_str(raw.text());
                } else {
                    return Err(format!("unexpected nested formatting in {source:?}").into());
                }
            }
        } else {
            return Err(format!("unexpected inline in {source:?}").into());
        }
    }
    let mut expected = vec![(kind, first.as_str())];
    if later.is_some() {
        expected.push((kind, tail.as_str()));
    }
    assert_eq!(spans, expected, "{source:?}");
    let suffix = later.unwrap_or(&pair);
    assert_eq!(
        text,
        format!("Use {pair}{word} {gap} {suffix}."),
        "{source:?}"
    );
    Ok(())
}
