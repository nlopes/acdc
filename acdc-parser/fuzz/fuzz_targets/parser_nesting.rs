#![no_main]

use acdc_parser::{
    CompatibilityMode, ErrorKind, Options,
    ast::{ContentRef, InlineKind},
    parse, parse_inline,
};
use libfuzzer_sys::fuzz_target;
use std::fmt::Write as _;

const INLINE_LIMIT: usize = 8;
const BLOCK_LIMIT: usize = 12;

fn check_inline_depth(content: ContentRef<'_>, depth: usize) {
    for node in content.inlines() {
        if let InlineKind::Formatted(span) = node.kind() {
            assert!(
                depth < INLINE_LIMIT,
                "formatted span exceeds {INLINE_LIMIT} levels"
            );
            check_inline_depth(span.content(), depth + 1);
        }
    }
}

fuzz_target!(|data: &[u8]| {
    let [shape, size, rest @ ..] = data else {
        return;
    };
    let mode = if shape & 1 == 0 {
        CompatibilityMode::Asciidoctor
    } else {
        CompatibilityMode::Draft
    };
    let options = Options::builder()
        .with_compatibility_mode(mode)
        .build()
        .unwrap();
    let kind = (shape >> 1) % 3;
    if kind == 0 {
        let marks = ['*', '#', '`', '_'];
        let count = usize::from(*size) % (INLINE_LIMIT + 5);
        let default_pattern = [shape >> 3];
        let pattern = if rest.is_empty() {
            &default_pattern
        } else {
            rest
        };
        let opening: String = pattern
            .iter()
            .cycle()
            .take(count)
            .map(|&byte| marks[usize::from(byte) % marks.len()])
            .collect();
        let closing: String = opening.chars().rev().collect();
        let source = format!("Text {opening}{closing} end.");
        let parsed = parse_inline(&source, &options).unwrap();
        check_inline_depth(parsed.content(), 0);
    } else {
        // Vary actual block depth. A paragraph inside an example also counts as a block.
        let depth = 1 + usize::from(*size) % (BLOCK_LIMIT + 1);
        let mut source = String::new();
        if kind == 1 {
            let marker = if shape & 8 == 0 { "*" } else { "." };
            for level in 1..=depth {
                writeln!(source, "{} Item", marker.repeat(level)).unwrap();
            }
        } else {
            for level in 1..depth {
                writeln!(source, "{}", "=".repeat(3 + level)).unwrap();
            }
            source.push_str("Body.\n");
            for level in (1..depth).rev() {
                writeln!(source, "{}", "=".repeat(3 + level)).unwrap();
            }
        }
        match parse(&source, &options) {
            Ok(_) => assert!(depth <= BLOCK_LIMIT, "accepted {depth} block levels"),
            Err(error) if depth > BLOCK_LIMIT => {
                assert_eq!(error.kind(), ErrorKind::ResourceLimit);
                assert!(error.to_string().contains("block nesting"), "{error}");
            }
            Err(error) => panic!("unexpected error at {depth} block levels: {error}"),
        }
    }
});
