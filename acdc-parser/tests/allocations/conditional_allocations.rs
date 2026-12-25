//! Deterministic allocation budgets for conditional preprocessing.
//!
//! BEWARE: this was pretty much all written by Claude not me (@nlopes)!
//!
//! Timing benchmarks remain machine-sensitive, so this test protects the
//! underlying work directly: allocation and reallocation counts plus requested
//! bytes. Keep this file to one test because allocator regions are process-wide.

use std::{fmt::Write as _, hint::black_box, path::Path};

use acdc_parser::{Error, Options, parse, parse_file};
use stats_alloc::{Region, Stats};

use super::ALLOCATOR;

// Requested allocation sizes can differ slightly across compiler targets due
// to standard-library type layout. Keep this fixed tolerance small enough that
// per-line or capacity-growth regressions still fail the budget.
const ALLOCATED_BYTE_LAYOUT_TOLERANCE: usize = 128;

#[derive(Clone, Copy)]
struct Budget {
    allocations: usize,
    reallocations: usize,
    bytes_allocated: usize,
    bytes_reallocated: isize,
}

#[derive(Clone, Copy)]
struct ScenarioBudget {
    line_count: usize,
    active: Budget,
    inactive: Budget,
    plain_control: Budget,
    slow_control: Budget,
}

const BUDGETS: [ScenarioBudget; 2] = [
    ScenarioBudget {
        line_count: 1_000,
        active: Budget {
            allocations: 371,
            reallocations: 25,
            bytes_allocated: 246_395,
            bytes_reallocated: 17_384,
        },
        inactive: Budget {
            allocations: 349,
            reallocations: 9,
            bytes_allocated: 34_202,
            bytes_reallocated: 8_184,
        },
        plain_control: Budget {
            allocations: 350,
            reallocations: 16,
            bytes_allocated: 233_131,
            bytes_reallocated: 9_200,
        },
        slow_control: Budget {
            allocations: 371,
            reallocations: 25,
            bytes_allocated: 245_790,
            bytes_reallocated: 17_384,
        },
    },
    ScenarioBudget {
        line_count: 10_000,
        active: Budget {
            allocations: 371,
            reallocations: 37,
            bytes_allocated: 2_275_619,
            bytes_reallocated: 278_504,
        },
        inactive: Budget {
            allocations: 349,
            reallocations: 13,
            bytes_allocated: 157_082,
            bytes_reallocated: 131_064,
        },
        plain_control: Budget {
            allocations: 350,
            reallocations: 24,
            bytes_allocated: 2_139_475,
            bytes_reallocated: 147_440,
        },
        slow_control: Budget {
            allocations: 371,
            reallocations: 37,
            bytes_allocated: 2_275_014,
            bytes_reallocated: 278_504,
        },
    },
];

fn push_listing(document: &mut String, line_count: usize) {
    document.push_str("....\n");
    for line in 0..line_count {
        let _ = writeln!(
            document,
            "line {line:05}: fixed conditional allocation payload"
        );
    }
    document.push_str("....\n");
}

fn conditional_document(line_count: usize) -> String {
    let mut document = String::with_capacity(line_count * 52);
    document.push_str("ifdef::bench-active[]\n");
    push_listing(&mut document, line_count);
    document.push_str("endif::bench-active[]\n");
    document
}

fn plain_control_document(line_count: usize) -> String {
    let mut document = String::with_capacity(line_count * 52);
    push_listing(&mut document, line_count);
    document
}

fn slow_path_control_document(line_count: usize) -> String {
    let mut document = String::with_capacity(line_count * 52);
    document.push_str(":bench-note: fixed \\\ncontinuation\n\n");
    push_listing(&mut document, line_count);
    document
}

fn measure(input: &str, options: &Options) -> Result<Stats, Error> {
    let region = Region::new(ALLOCATOR);
    let parsed = parse(black_box(input), black_box(options))?;
    black_box(&parsed);
    let stats = region.change();
    drop(parsed);
    Ok(stats)
}

fn measure_steady_state(input: &str, options: &Options) -> Result<Stats, Error> {
    // Intrinsic timestamp values are cached for one second. A parse that crosses
    // that boundary rebuilds the fixed-size intrinsic map, which is unrelated to
    // the conditional line count protected by this test. Of two back-to-back
    // measurements, the smaller result reduces noise from cache refreshes.
    let first = measure(input, options)?;
    let second = measure(input, options)?;
    let key = |stats: &Stats| {
        (
            stats.allocations,
            stats.reallocations,
            stats.bytes_allocated,
            stats.bytes_reallocated,
        )
    };
    Ok(if key(&first) <= key(&second) {
        first
    } else {
        second
    })
}

fn measure_file(path: &Path, options: &Options) -> Result<Stats, Error> {
    let region = Region::new(ALLOCATOR);
    let parsed = parse_file(black_box(path), black_box(options))?;
    black_box(&parsed);
    let stats = region.change();
    drop(parsed);
    Ok(stats)
}

fn conditional_file_paths_have_constant_allocation_overhead()
-> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::temp_dir().join(format!(
        "acdc-conditional-allocation-{}.adoc",
        std::process::id()
    ));
    drop(std::fs::File::create_new(&path)?);
    let options = Options::default();
    let mut first_overhead = None;
    for count in [1, 1_000] {
        let input = "ifdef::missing[]\nendif::missing[]\n".repeat(count);
        std::fs::write(&path, &input)?;
        let _ = parse_file(&path, &options)?;
        let from_string = measure_steady_state(&input, &options)?;
        let first = measure_file(&path, &options)?;
        let second = measure_file(&path, &options)?;
        let file_allocations = first.allocations.min(second.allocations);
        let overhead = file_allocations.saturating_sub(from_string.allocations);
        let baseline = *first_overhead.get_or_insert(overhead);
        assert!(
            overhead <= baseline + 4,
            "file path allocation overhead grew with {count} conditionals: {overhead} > {baseline} + 4"
        );
        eprintln!(
            "conditional file allocations/{count}: string={} file={file_allocations}",
            from_string.allocations
        );
    }
    std::fs::remove_file(path)?;
    Ok(())
}

fn assert_within_budget(case: &str, line_count: usize, stats: Stats, budget: Budget) {
    let allocated_byte_limit = budget
        .bytes_allocated
        .saturating_add(ALLOCATED_BYTE_LAYOUT_TOLERANCE);

    assert!(
        stats.allocations <= budget.allocations,
        "{case}/{line_count} allocation count regressed: {} > {} ({stats:?})",
        stats.allocations,
        budget.allocations
    );
    assert!(
        stats.reallocations <= budget.reallocations,
        "{case}/{line_count} reallocation count regressed: {} > {} ({stats:?})",
        stats.reallocations,
        budget.reallocations
    );
    assert!(
        stats.bytes_allocated <= allocated_byte_limit,
        "{case}/{line_count} allocated-byte count regressed: {} > {} ({stats:?})",
        stats.bytes_allocated,
        allocated_byte_limit
    );
    assert!(
        stats.bytes_reallocated <= budget.bytes_reallocated,
        "{case}/{line_count} reallocated-byte count regressed: {} > {} ({stats:?})",
        stats.bytes_reallocated,
        budget.bytes_reallocated
    );
}

fn conditional_allocation_work_stays_within_budget() -> Result<(), Box<dyn std::error::Error>> {
    let active_options = Options::builder()
        .with_attribute("bench-active", true)
        .build()?;
    let inactive_options = Options::default();

    for budget in BUDGETS {
        let line_count = budget.line_count;
        let conditional = conditional_document(line_count);
        let plain_control = plain_control_document(line_count);
        let slow_control = slow_path_control_document(line_count);

        // Warm caches and one-time parser state before opening allocator regions.
        let _ = parse(&conditional, &active_options)?;
        let _ = parse(&conditional, &inactive_options)?;
        let _ = parse(&plain_control, &inactive_options)?;
        let _ = parse(&slow_control, &inactive_options)?;

        let active = measure_steady_state(&conditional, &active_options)?;
        let inactive = measure_steady_state(&conditional, &inactive_options)?;
        let plain_control = measure_steady_state(&plain_control, &inactive_options)?;
        let slow_control = measure_steady_state(&slow_control, &inactive_options)?;

        eprintln!(
            "conditional allocations/{line_count}: active={active:?} inactive={inactive:?} \
             plain_control={plain_control:?} slow_control={slow_control:?}"
        );

        assert_within_budget("active", line_count, active, budget.active);
        assert_within_budget("inactive", line_count, inactive, budget.inactive);
        assert_within_budget(
            "plain_control",
            line_count,
            plain_control,
            budget.plain_control,
        );
        assert_within_budget(
            "slow_control",
            line_count,
            slow_control,
            budget.slow_control,
        );
    }
    conditional_file_paths_have_constant_allocation_overhead()
}

fn conditional_list_allocations_grow_linearly() -> Result<(), Box<dyn std::error::Error>> {
    let options = Options::default();
    let measure_list = |size| {
        let mut source = String::new();
        for index in 0..size {
            let _ = writeln!(source, ":key{index}: value");
        }
        source.push_str("\nifdef::key0[]\n");
        for index in 0..size {
            let _ = writeln!(source, "* {{key{index}}}");
        }
        source.push_str("endif::key0[]\n");
        measure_steady_state(&source, &options)
    };
    let small = measure_list(256)?;
    let large = measure_list(512)?;
    // Doubling both dimensions must not copy every attribute into every item.
    assert!(
        large.bytes_allocated < 3 * small.bytes_allocated,
        "{small:?} {large:?}"
    );
    Ok(())
}

pub(super) fn trials() -> Vec<libtest_mimic::Trial> {
    trials! {
        tests: [conditional_allocation_work_stays_within_budget, conditional_list_allocations_grow_linearly],
    }
}
