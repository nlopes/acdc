//! A `[` that nothing closes stays text, and costs little. Each URL macro once
//! read the rest of the paragraph at every later `[`, and the `[role]` before
//! quoted text read it again at every `[`, so a paragraph of unclosed URL
//! macros took cubic time to parse (#626).

use acdc_parser::{
    Options,
    ast::{BlockKind, BlockRef, ContentRef, InlineKind},
    parse,
};
use std::{sync::mpsc, thread, time::Duration};

type Error = Box<dyn std::error::Error>;

/// Far above the quadratic parse of `COUNT` macros, far below the cubic one.
const DEADLINE: Duration = Duration::from_secs(10);
/// Unclosed macros in one paragraph.
const COUNT: usize = 1000;

fn within_deadline<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, Error> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        // The receiver is gone only after the deadline has failed the test.
        let _ = sender.send(work());
    });
    receiver
        .recv_timeout(DEADLINE)
        .map_err(|_| format!("parsing took longer than {DEADLINE:?}").into())
}

fn plain_text(content: ContentRef<'_>) -> String {
    content
        .inlines()
        .map(|node| {
            if let InlineKind::Plain(text) = node.kind() {
                text.text().to_string()
            } else {
                format!("<{node:?}>")
            }
        })
        .collect()
}

/// The paragraph's inlines, summarized by kind and text.
fn summarize(source: &str) -> Result<Vec<String>, String> {
    let parsed = parse(source, &Options::default()).map_err(|error| error.to_string())?;
    let [BlockKind::Paragraph(paragraph)] = &*parsed
        .document()
        .blocks()
        .map(BlockRef::kind)
        .collect::<Vec<_>>()
    else {
        return Err("expected one paragraph".into());
    };
    Ok(paragraph
        .content()
        .inlines()
        .map(|node| {
            if let InlineKind::Plain(text) = node.kind() {
                format!("text {}", text.text())
            } else if let InlineKind::Autolink(link) = node.kind() {
                format!("autolink {}", link.target())
            } else if let InlineKind::UrlMacro(url) = node.kind() {
                format!("url {}", plain_text(url.text()))
            } else if let InlineKind::Link(link) = node.kind() {
                format!("link {}", plain_text(link.text()))
            } else if let InlineKind::Formatted(span) = node.kind() {
                let roles = span.roles().iter().collect::<Vec<_>>().join(" ");
                format!("{:?} [{roles}] {}", span.kind(), plain_text(span.content()))
            } else {
                format!("{node:?}")
            }
        })
        .collect())
}

#[test]
fn unclosed_brackets_stay_text() -> Result<(), Error> {
    for (source, expected) in [
        (
            "Go to https://example.org[ now.",
            vec!["text Go to ", "autolink https://example.org", "text [ now."],
        ),
        (
            "https://example.org[a https://example.org[b] c",
            vec![
                "autolink https://example.org",
                "text [a ",
                "url b",
                "text  c",
            ],
        ),
        ("link:a[b [c", vec!["text link:a[b [c"]),
        // A bare role runs from the first `[` to the `]`, as it did before.
        (
            "[a [.role]#styled# d",
            vec!["Highlight [a [.role] styled", "text  d"],
        ),
        (
            "[.role]#styled# [.x#y",
            vec!["Highlight [role] styled", "text  [.x#y"],
        ),
    ] {
        assert_eq!(summarize(source)?, expected, "{source}");
    }
    Ok(())
}

#[test]
fn many_unclosed_url_macros_parse_within_the_deadline() -> Result<(), Error> {
    for open in ["https://example.org[", "link:https://example.org[", "[a "] {
        let source = format!("{}\n", open.repeat(COUNT));
        within_deadline(move || summarize(&source))??;
    }
    Ok(())
}

#[test]
fn many_url_macros_with_one_closing_bracket_parse_within_the_deadline() -> Result<(), Error> {
    // The final ] keeps the lookahead from rejecting any opener. Without the
    // cache, each failed macro rescans every later unmatched bracket.
    let source = format!("{}]\n", "https://example.org[".repeat(COUNT));
    within_deadline(move || summarize(&source))??;
    Ok(())
}
