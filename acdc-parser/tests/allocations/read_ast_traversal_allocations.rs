use std::hint::black_box;

use acdc_parser::{
    Options, ParseResult,
    ast::{BlockKind, BlockRef},
    parse,
};
use stats_alloc::{Region, Stats};

use super::ALLOCATOR;

type Error = Box<dyn std::error::Error>;

/// One example block holding `width` paragraphs, wrapped `depth` times in
/// example blocks that each hold the inner block and one paragraph. Longer
/// delimiters nest inside shorter ones.
fn tree(width: usize, depth: usize) -> Result<ParseResult, Error> {
    let delimiter = |level: usize| "=".repeat(4 + level);
    let mut source = String::new();
    for level in 0..=depth {
        source.push_str(&delimiter(level));
        source.push('\n');
    }
    source.push_str(&"Text.\n\n".repeat(width));
    for level in (0..=depth).rev() {
        if level < depth {
            source.push_str("\nText.\n");
        }
        source.push_str(&delimiter(level));
        source.push('\n');
    }
    // Parsing the nested examples needs more stack than the Windows main thread provides.
    // Join before measuring so the fixture thread cannot affect the allocation counts.
    let parser = std::thread::Builder::new()
        .stack_size(16 * 1024 * 1024)
        .spawn(move || parse(&source, &Options::default()))?;
    Ok(parser
        .join()
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))?)
}

/// The outermost example block.
fn root(parsed: &ParseResult) -> Result<BlockRef<'_>, Error> {
    let block = parsed.document().blocks().next().ok_or("example")?;
    if !matches!(block.kind(), BlockKind::DelimitedExample(_)) {
        return Err("example".into());
    }
    Ok(block)
}

fn direct_children_and_flat_walks_do_not_allocate() -> Result<(), acdc_parser::Error> {
    let parsed = parse(&"Text.\n\n".repeat(4096), &Options::default())?;
    let root = parsed.document();
    let region = Region::new(ALLOCATOR);
    let mut children = 0;
    for node in root.children() {
        black_box(node);
        children += 1;
    }
    let mut descendants = 0;
    for node in root.descendants() {
        black_box(node);
        descendants += 1;
    }
    let stats = region.change();
    assert_eq!((children, descendants), (4096, 4096));
    assert_eq!(stats.allocations, 0);
    assert_eq!(stats.reallocations, 0);
    assert_eq!(stats.deallocations, 0);
    Ok(())
}

fn measure(block: BlockRef<'_>) -> (usize, Stats) {
    let region = Region::new(ALLOCATOR);
    let mut count = 0;
    for node in block.descendants() {
        black_box(node);
        count += 1;
    }
    (count, region.change())
}

fn nested_walk_scratch_depends_on_depth_not_width() -> Result<(), Error> {
    let narrow = tree(1, 40)?;
    let wide = tree(4096, 40)?;
    let (narrow_count, narrow_stats) = measure(root(&narrow)?);
    let (wide_count, wide_stats) = measure(root(&wide)?);
    assert_eq!((narrow_count, wide_count), (81, 4176));
    assert!(narrow_stats.allocations > 0);
    assert_eq!(narrow_stats.allocations, wide_stats.allocations);
    assert_eq!(narrow_stats.reallocations, wide_stats.reallocations);
    assert_eq!(narrow_stats.bytes_allocated, wide_stats.bytes_allocated);
    assert_eq!(narrow_stats.bytes_reallocated, wide_stats.bytes_reallocated);
    Ok(())
}

fn stopping_before_descent_does_not_allocate_pending_stack_frames() -> Result<(), Error> {
    let parsed = tree(4096, 40)?;
    let owner = root(&parsed)?;
    let region = Region::new(ALLOCATOR);
    let count = owner.descendants().take(1).count();
    let stats = region.change();
    assert_eq!(count, 1);
    assert_eq!(stats.allocations, 0);
    assert_eq!(stats.reallocations, 0);
    assert_eq!(stats.deallocations, 0);
    Ok(())
}

pub(super) fn trials() -> Vec<libtest_mimic::Trial> {
    trials! {
        tests: [direct_children_and_flat_walks_do_not_allocate, nested_walk_scratch_depends_on_depth_not_width, stopping_before_descent_does_not_allocate_pending_stack_frames],
    }
}
