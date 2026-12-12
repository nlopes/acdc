//! A bare URL keeps balanced parentheses and leaves a sentence's closing `)`
//! outside. Unclosed `(` once doubled the parse time per parenthesis, and
//! each `(` used a stack frame.

use acdc_parser::{Options, ast::InlineKind, parse, parse_inline};
use std::{sync::mpsc, thread, time::Duration};

type Error = Box<dyn std::error::Error>;

/// Far above a linear parse, far below the exponential one.
const DEADLINE: Duration = Duration::from_secs(10);
/// Rust's default for spawned threads, set here because the parse must not
/// recurse once per parenthesis.
const STACK_SIZE: usize = 2 * 1024 * 1024;

fn within_deadline<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, Error> {
    let (sender, receiver) = mpsc::channel();
    thread::Builder::new()
        .stack_size(STACK_SIZE)
        .spawn(move || {
            // The receiver is gone only after the deadline has failed the test.
            let _ = sender.send(work());
        })?;
    receiver
        .recv_timeout(DEADLINE)
        .map_err(|_| format!("parsing took longer than {DEADLINE:?}").into())
}

fn autolink_targets(source: &str) -> Result<Vec<String>, String> {
    let parsed = parse_inline(source, &Options::default()).map_err(|error| error.to_string())?;
    Ok(parsed
        .content()
        .inlines()
        .filter_map(|node| {
            if let InlineKind::Autolink(link) = node.kind() {
                Some(link.target().to_string())
            } else {
                None
            }
        })
        .collect())
}

#[test]
fn unclosed_parentheses_after_a_bare_url_stay_in_the_url() -> Result<(), Error> {
    let opens = "(".repeat(64);
    for (source, target) in [
        (
            format!("https://example.org/{opens}"),
            format!("https://example.org/{opens}"),
        ),
        (
            format!("https://example.org/{opens}) after"),
            format!("https://example.org/{opens})"),
        ),
        (
            format!("https://example.org/{opens}.) after"),
            format!("https://example.org/{opens}.)"),
        ),
    ] {
        let targets = within_deadline(move || autolink_targets(&source))??;
        assert_eq!(targets, [target]);
    }
    Ok(())
}

#[test]
fn deeply_nested_url_parentheses_parse_without_recursion() -> Result<(), Error> {
    let depth = 100_000;
    let path = format!("{}x{}", "(".repeat(depth), ")".repeat(depth));
    let source = format!("See https://example.org/{path}) here.");
    let targets = within_deadline(move || autolink_targets(&source))??;
    assert_eq!(targets, [format!("https://example.org/{path}")]);
    Ok(())
}

/// Inputs from `parser_document` and `preprocessor` fuzz runs that timed out.
#[test]
fn fuzzed_url_parentheses_parse_within_the_deadline() -> Result<(), Error> {
    for source in [
        format!(
            "'\n- https:\n- https://-G@00{}000000000000000000000000000000000s's00000s000",
            "(".repeat(36)
        ),
        format!("\\ftp://ftp%%%%%____{}ts\u{17}>", "(".repeat(102)),
    ] {
        within_deadline(move || drop(parse(&source, &Options::default())))?;
    }
    Ok(())
}
