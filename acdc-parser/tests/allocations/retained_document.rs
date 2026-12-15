//! Count the heap bytes released when the caller drops a parsed document.
//! This excludes the caller's input, temporary work and shared caches.

use std::hint::black_box;

use acdc_parser::{
    CompatibilityMode, Options,
    ast::{BlockKind, InlineKind},
    parse,
};
use stats_alloc::Region;

use super::ALLOCATOR;

type Error = Box<dyn std::error::Error>;

fn check_retained(
    source: &str,
    mode: CompatibilityMode,
    blocks: usize,
    budget: usize,
) -> Result<(), Error> {
    let options = Options::builder().with_compatibility_mode(mode).build()?;
    let result = parse(source, &options)?;
    assert_eq!(result.document().blocks().count(), blocks);
    assert_eq!(result.warnings(), []);
    assert!(result.source_recovery().is_none());

    let region = Region::new(ALLOCATOR);
    drop(result);
    let released = region.change().bytes_deallocated;
    assert!(
        released <= budget,
        "document held {released} bytes, budget {budget}"
    );
    Ok(())
}

fn plain_text_retains_one_source_buffer(mode: CompatibilityMode) -> Result<(), Error> {
    let source = "a".repeat(64 * 1024);
    // Allow fixed document overhead, but no second source-sized buffer.
    check_retained(&source, mode, 1, source.len() + 8192)
}

fn list_and_listing_rows(mode: CompatibilityMode) -> Result<(), Error> {
    let count = 1024;
    let list = "* A *small* item\n".repeat(count);
    let listings = "----\ncode\n----\n\n".repeat(count);
    // Include the line index and body tokens. A range of child blocks for
    // every item or a full block slot per listing would exceed these limits.
    check_retained(&list, mode, 1, list.len() + count * 32 + 4096)?;
    check_retained(&listings, mode, count, listings.len() + count * 640)
}

fn listing_with_callout(mode: CompatibilityMode) -> Result<(), Error> {
    let code = "while i < limit { i += 1; }\n".repeat(2048);
    let source = format!("----\n{code}done <1>\n----\n\n<1> Finish.\n");
    // Splitting at the marker should still borrow the original listing.
    check_retained(&source, mode, 2, source.len() + 8192)
}

fn short_paragraphs(mode: CompatibilityMode) -> Result<(), Error> {
    // Just over a power of two to exercise excess block vector capacity.
    let count = 513;
    let source = "a\n\n".repeat(count);
    // One block and one text node per paragraph, plus fixed overhead.
    check_retained(&source, mode, count, 8192 + count * 320)
}

fn unicode_columns(mode: CompatibilityMode) -> Result<(), Error> {
    let source = "日本語 *Été* café\n\n".repeat(256);
    // Source, line index, paragraph and inline spans, plus fixed overhead.
    check_retained(&source, mode, 256, 8192 + source.len() + 256 * 140)
}

fn table_cells(mode: CompatibilityMode) -> Result<(), Error> {
    let rows = 256;
    let source = format!("[cols=2]\n|===\n{}|===\n", "|a |b\n".repeat(rows));
    // A one-paragraph cell should hold a single block and its inline text.
    check_retained(&source, mode, 1, 8192 + rows * 2 * 480)
}

fn formatted_text(mode: CompatibilityMode) -> Result<(), Error> {
    let count = 513;
    let source = "*a* ".repeat(count);
    // One span, its child text and a separating space per repetition.
    check_retained(&source, mode, 1, 8192 + count * 352)
}

fn allocation_free_reads(mode: CompatibilityMode) -> Result<(), Error> {
    let count = 513;
    let source = "A *small* paragraph.\n\n".repeat(count);
    let options = Options::builder().with_compatibility_mode(mode).build()?;
    let parsed = parse(&source, &options)?;
    let region = Region::new(ALLOCATOR);
    let mut spans = 0;
    for _ in 0..3 {
        for block in parsed.document().blocks() {
            let BlockKind::Paragraph(p) = block.kind() else {
                return Err("paragraph".into());
            };
            assert_eq!(p.content(), p.content());
            black_box(p.source_text());
            black_box(p.metadata().style());
            for inline in p.content().inlines() {
                black_box(inline.location().end().column());
                if let InlineKind::Formatted(span) = inline.kind() {
                    let child = span.content().inlines().next().ok_or("text")?;
                    let InlineKind::Plain(text) = child.kind() else {
                        return Err("plain".into());
                    };
                    black_box(text.text());
                    black_box(text.location().start().line());
                    spans += 1;
                }
            }
        }
    }
    let change = region.change();
    assert_eq!(spans, count * 3);
    assert_eq!(change.allocations, 0);
    assert_eq!(change.reallocations, 0);
    let region = Region::new(ALLOCATOR);
    drop(parsed);
    let released = region.change().bytes_deallocated;
    let budget = 8192 + source.len() + count * 128;
    assert!(
        released <= budget,
        "document held {released} bytes, budget {budget}"
    );
    Ok(())
}

fn short_runs(mode: CompatibilityMode) -> Result<(), Error> {
    let options = Options::builder().with_compatibility_mode(mode).build()?;
    for (source, blocks, formatted) in [
        ("a\n\n".repeat(1786), 1786, 0),
        ("*x* ".repeat(1339), 1, 1339),
    ] {
        let result = parse(&source, &options)?;
        let region = Region::new(ALLOCATOR);
        let mut spans = 0;
        for _ in 0..3 {
            assert_eq!(result.document().blocks().count(), blocks);
            for block in result.document().blocks() {
                let BlockKind::Paragraph(p) = block.kind() else {
                    return Err("paragraph".into());
                };
                black_box(p.location().end().line());
                for inline in p.content().inlines().rev() {
                    black_box(inline.location().start().column());
                    if let InlineKind::Formatted(span) = inline.kind() {
                        black_box(span.content().inlines().next_back());
                        spans += 1;
                    }
                }
            }
        }
        let change = region.change();
        assert_eq!(spans, formatted * 3);
        assert_eq!((change.allocations, change.reallocations), (0, 0));
        let region = Region::new(ALLOCATOR);
        drop(result);
        let released = region.change().bytes_deallocated;
        assert!(
            released <= source.len() * 2,
            "document held {released} bytes for {} bytes of input",
            source.len()
        );
    }
    Ok(())
}

pub(super) fn trials() -> Vec<libtest_mimic::Trial> {
    trials! {
        modes: [plain_text_retains_one_source_buffer, list_and_listing_rows, listing_with_callout, short_paragraphs, unicode_columns, table_cells, formatted_text, allocation_free_reads, short_runs],
    }
}
