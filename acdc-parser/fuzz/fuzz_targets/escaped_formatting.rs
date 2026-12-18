#![no_main]

use acdc_parser::CompatibilityMode;
use libfuzzer_sys::fuzz_target;

#[path = "../../tests/support/escaped_formatting.rs"]
mod escapes;

// Keep the surrounding words free of markup so the expected spans are known.
fn word(bytes: &[u8]) -> String {
    const CHARS: &[char] = &['a', 'z', '0', 'é', '中', '🦀'];
    bytes
        .iter()
        .map(|&b| CHARS[usize::from(b) % CHARS.len()])
        .collect()
}

fuzz_target!(|data: &[u8]| {
    let [flags, rest @ ..] = data else { return };
    let mode = if flags & 1 == 0 {
        CompatibilityMode::Asciidoctor
    } else {
        CompatibilityMode::Draft
    };
    let marker = escapes::MARKERS[usize::from(flags >> 1) % escapes::MARKERS.len()];
    let mut parts = rest.splitn(3, |&b| b == 0);
    let mut next = || match parts.next() {
        Some(bytes) if !bytes.is_empty() => word(bytes),
        _ => "x".to_owned(),
    };
    // A non-word character immediately after the pair can close the outer span.
    let first = format!("a{}", next());
    let gap = next();
    let later = (flags & 8 != 0).then(next);
    escapes::check(mode, marker, &first, &gap, later.as_deref()).unwrap();
});
