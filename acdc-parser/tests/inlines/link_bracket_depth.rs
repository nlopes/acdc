//! Brackets nested in a link, URL or image label keep their pairs. Each
//! nested `[` once used a stack frame, so a deep enough label overflowed the
//! stack and aborted the process.

use acdc_parser::{
    Options,
    ast::{BlockKind, BlockRef, ContentRef, InlineKind},
    parse,
};
use std::thread;

type Error = Box<dyn std::error::Error>;

/// Rust's default for spawned threads, set here because the parse must not
/// recurse once per bracket.
const STACK_SIZE: usize = 2 * 1024 * 1024;
/// Deep enough to overflow a 2 MiB stack at one frame per bracket.
const DEPTH: usize = 20_000;

fn on_small_stack<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, Error> {
    thread::Builder::new()
        .stack_size(STACK_SIZE)
        .spawn(work)?
        .join()
        .map_err(|_| "the parse panicked")?
        .map_err(Into::into)
}

fn plain_text(content: ContentRef<'_>) -> String {
    content
        .inlines()
        .map(|node| {
            if let InlineKind::Plain(text) = node.kind() {
                text.text().to_string()
            } else if let InlineKind::Raw(text) = node.kind() {
                text.text().to_string()
            } else {
                format!("<{node:?}>")
            }
        })
        .collect()
}

/// The paragraph's inlines, summarized as the macro's label (or alt text) and
/// the plain text around it.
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
            } else if let InlineKind::Link(link) = node.kind() {
                format!("link {}", plain_text(link.text()))
            } else if let InlineKind::UrlMacro(url) = node.kind() {
                format!("url {}", plain_text(url.text()))
            } else if let InlineKind::Image(image) = node.kind() {
                format!("image {}", image.alt().map(plain_text).unwrap_or_default())
            } else {
                format!("{node:?}")
            }
        })
        .collect())
}

const MACROS: [(&str, &str); 3] = [
    ("link:https://example.org[", "link"),
    ("https://example.org[", "url"),
    ("image:logo.png[", "image"),
];

#[test]
fn deeply_nested_label_brackets_do_not_overflow_the_stack() -> Result<(), Error> {
    for (open, kind) in MACROS {
        let label = format!("{}x{}", "[".repeat(DEPTH), "]".repeat(DEPTH));
        let source = format!("Before {open}{label}] after.\n");
        let inlines = on_small_stack(move || summarize(&source))?;
        assert_eq!(
            inlines,
            [
                "text Before ".to_string(),
                format!("{kind} {label}"),
                "text  after.".to_string(),
            ],
            "{open}"
        );
    }
    Ok(())
}

#[test]
fn deeply_nested_macros_do_not_overflow_the_stack() -> Result<(), Error> {
    for (open, _) in MACROS {
        let source = format!("{}x{}\n", open.repeat(DEPTH), "]".repeat(DEPTH));
        on_small_stack(move || summarize(&source))?;
    }
    Ok(())
}

#[test]
fn label_brackets_still_pair_up() -> Result<(), Error> {
    for (source, expected) in [
        ("link:a[b [c] d] e", vec!["link b [c] d", "text  e"]),
        ("link:a[b [c [d]] e] f", vec!["link b [c [d]] e", "text  f"]),
        ("image:x.png[a [b]] c", vec!["image a [b]", "text  c"]),
        // A `]` with no `[` before it ends the label.
        ("link:a[b] c] d", vec!["link b", "text  c] d"]),
        // With no `]` left to end the label, the macro stays text.
        ("link:a[b [c] d", vec!["text link:a", "text [b [c] d"]),
        ("link:a[[x] y", vec!["text link:a", "text [[x] y"]),
    ] {
        let inlines = summarize(&format!("{source}\n"))?;
        assert_eq!(inlines, expected, "{source}");
    }
    Ok(())
}
