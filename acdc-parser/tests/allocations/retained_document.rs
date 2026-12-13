//! Count the heap bytes released when the caller drops a parsed document.
//! This excludes the caller's input, temporary work and shared caches.

use acdc_parser::{CompatibilityMode, Options, parse};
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

fn listing_with_callout(mode: CompatibilityMode) -> Result<(), Error> {
    let code = "while i < limit { i += 1; }\n".repeat(2048);
    let source = format!("----\n{code}done <1>\n----\n\n<1> Finish.\n");
    // Splitting at the marker should still borrow the original listing.
    check_retained(&source, mode, 2, source.len() + 16 * 1024)
}

fn short_paragraphs(mode: CompatibilityMode) -> Result<(), Error> {
    // Just over a power of two to exercise excess block vector capacity.
    let count = 513;
    let source = "a\n\n".repeat(count);
    // One block and one text node per paragraph, plus fixed overhead.
    check_retained(&source, mode, count, 8192 + count * 320)
}

fn formatted_text(mode: CompatibilityMode) -> Result<(), Error> {
    let count = 513;
    let source = "*a* ".repeat(count);
    // One span, its child text and a separating space per repetition.
    check_retained(&source, mode, 1, 8192 + count * 352)
}

pub(super) fn trials() -> Vec<libtest_mimic::Trial> {
    trials! {
        modes: [plain_text_retains_one_source_buffer, listing_with_callout, short_paragraphs, formatted_text],
    }
}
