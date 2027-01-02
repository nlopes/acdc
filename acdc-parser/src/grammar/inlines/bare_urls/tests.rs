use proptest::prelude::*;

use super::bare_url_path_end;

const PLACEHOLDER: &str = "\u{FFFD}\u{FFFD}\u{FFFD}12\u{FFFD}\u{FFFD}\u{FFFD}";

fn path(input: &str) -> &str {
    &input[..bare_url_path_end(input, 0, false)]
}

#[test]
fn balanced_groups_stay_in_the_path_and_a_closing_sentence_paren_does_not() {
    for (input, expected) in [
        ("Foo_(bar_(baz)) tail", "Foo_(bar_(baz))"),
        ("example.org) tail", "example.org"),
        ("a(b)c) tail", "a(b)c"),
        ("a((b) tail", "a((b)"),
        ("a(b tail", "a(b"),
    ] {
        assert_eq!(path(input), expected, "{input:?}");
    }
}

#[test]
fn trailing_punctuation_stays_only_before_more_of_the_path() {
    for (input, expected) in [
        ("example.org.", "example.org"),
        ("example.org.)", "example.org"),
        ("example.org/a.b", "example.org/a.b"),
        ("a(b.)", "a(b.)"),
        ("a(b.", "a(b"),
        ("a(b., c)", "a(b."),
    ] {
        assert_eq!(path(input), expected, "{input:?}");
    }
}

#[test]
fn passthrough_placeholders_are_path_characters() {
    let input = format!("a{PLACEHOLDER}.b{PLACEHOLDER}. tail");
    assert_eq!(path(&input), format!("a{PLACEHOLDER}.b{PLACEHOLDER}"));
    assert_eq!(path("a\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}"), "a");
}

/// The former grammar rules, which backtrack: `bare_url_path` after its first
/// character, with `bare_url_paren_group` nested inside.
mod former_grammar {
    pub(super) fn path_end(input: &str, start: usize) -> usize {
        let mut position = start;
        loop {
            if let Some(end) = safe(input, position).or_else(|| group(input, position)) {
                position = end;
            } else if let Some(end) = byte(input, position, b'(') {
                position = end;
            } else if let Some(end) = trailing(input, position)
                && url_char(input, end)
            {
                position = end;
            } else {
                return position;
            }
        }
    }

    fn group(input: &str, start: usize) -> Option<usize> {
        let mut position = byte(input, start, b'(')?;
        while let Some(end) = safe(input, position)
            .or_else(|| trailing(input, position))
            .or_else(|| group(input, position))
            .or_else(|| byte(input, position, b'('))
        {
            position = end;
        }
        byte(input, position, b')')
    }

    fn url_char(input: &str, position: usize) -> bool {
        safe(input, position)
            .or_else(|| trailing(input, position))
            .or_else(|| byte(input, position, b'('))
            .is_some()
    }

    fn safe(input: &str, position: usize) -> Option<usize> {
        placeholder(input, position).or_else(|| {
            input
                .as_bytes()
                .get(position)
                .filter(|byte| byte.is_ascii_alphanumeric() || b"-_~/#@$&+=%\\".contains(byte))
                .map(|_| position + 1)
        })
    }

    fn trailing(input: &str, position: usize) -> Option<usize> {
        input
            .as_bytes()
            .get(position)
            .filter(|byte| b".,;!?:'*".contains(byte))
            .map(|_| position + 1)
    }

    fn placeholder(input: &str, position: usize) -> Option<usize> {
        const FENCE: &str = "\u{FFFD}\u{FFFD}\u{FFFD}";
        let after_fence = position + FENCE.len();
        if !input.get(position..)?.starts_with(FENCE) {
            return None;
        }
        let digits = input
            .get(after_fence..)?
            .bytes()
            .take_while(u8::is_ascii_digit)
            .count();
        let closing = after_fence + digits;
        (digits > 0 && input.get(closing..)?.starts_with(FENCE)).then_some(closing + FENCE.len())
    }

    fn byte(input: &str, position: usize, expected: u8) -> Option<usize> {
        (input.as_bytes().get(position) == Some(&expected)).then_some(position + 1)
    }
}

fn path_token() -> impl Strategy<Value = &'static str> {
    prop::sample::select(vec![
        "a",
        "/",
        "(",
        "(",
        ")",
        ")",
        ".",
        ",",
        "'",
        " ",
        "<",
        "é",
        "\u{FFFD}",
        PLACEHOLDER,
    ])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4096))]

    #[test]
    fn scanner_matches_the_former_grammar(tokens in prop::collection::vec(path_token(), 0..16)) {
        let input = tokens.concat();
        prop_assert_eq!(bare_url_path_end(&input, 0, false), former_grammar::path_end(&input, 0), "{:?}", input);
    }
}
