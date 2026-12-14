use super::{plain_text_end, plain_text_start};
use crate::{
    InlinePassthrough, Location, PassthroughKind, Substitution, grammar::ParserState,
    model::AttributeInlineFragment,
};

#[test]
fn ordinary_runs_preserve_complete_and_incomplete_placeholders() {
    for marker in [
        "���0���",
        "���12���",
        "���000���",
        "���999999999999999999999999���",
    ] {
        let source = format!("before {marker} after *bold*");
        let state = ParserState::new_for_test(&source);
        assert!(plain_text_start(&state, "before ".len()));
        assert_eq!(plain_text_end(&state, 0), source.len() - "*bold*".len());
    }
    for tail in ["���", "���0", "���0�", "���x���", "�0���", "世界", "\nnext"]
    {
        let source = format!("before {tail}");
        let state = ParserState::new_for_test(&source);
        assert!(!plain_text_start(&state, "before ".len()));
        assert_eq!(plain_text_end(&state, 0), "before ".len());
    }
}

#[test]
fn ordinary_runs_leave_profiled_attribute_effects_to_the_grammar() {
    let mut pass = InlinePassthrough::new(PassthroughKind::AttributeRef, Location::default())
        .with_text("footnote:[note]")
        .with_substitutions(vec![Substitution::Macros]);
    pass.attribute_fragments = vec![AttributeInlineFragment {
        range: 0.."footnote:[note]".len(),
        substitutions: vec![Substitution::Macros].into_boxed_slice(),
        source: None,
    }]
    .into_boxed_slice();
    for marker in ["���0���", "���00���"] {
        let source = format!("before {marker} after");
        let mut state = ParserState::new_for_test(&source);
        state.attribute_passthroughs = vec![pass.clone()].into();
        assert_eq!(plain_text_end(&state, 0), "before ".len());
        assert!(!plain_text_start(&state, "before ".len()));
    }
}

#[test]
fn macro_names_at_colons_stop_plain_runs() {
    for name in [
        "anchor:",
        "asciimath:",
        "btn:",
        "footnote:",
        "ftp://",
        "http://",
        "https://",
        "image:",
        "icon:",
        "indexterm:",
        "indexterm2:",
        "irc://",
        "kbd:",
        "link:",
        "latexmath:",
        "menu:",
        "mailto:",
        "pass:",
        "stem:",
        "xref:",
    ] {
        for offset in [0, 1, 248, 255, 256, 257, 512] {
            let input = format!("{}{name}target[]", "a".repeat(offset));
            let state = ParserState::new_for_test(&input);
            assert_eq!(plain_text_end(&state, 0), offset, "{input}");
            assert!(!plain_text_start(&state, offset), "{input}");
        }
    }
    let before = "anchors: http: ftp:/ https: irc: menus: ";
    let input = format!("{before}footnote:[note]");
    let state = ParserState::new_for_test(&input);
    assert_eq!(plain_text_end(&state, 0), before.len());
}

#[test]
fn lookahead_crosses_run_boundaries_and_can_backtrack() {
    for length in [1, 63, 64, 255, 256, 257, 512] {
        let prefix = "a".repeat(length);
        for (tail, expected) in [
            ("indexterm2:[word]", length),
            ("https://example.org", length),
            (" +\n", length),
            ("@example.org", length.saturating_sub(63)),
        ] {
            let input = format!("{prefix}{tail}");
            let state = ParserState::new_for_test(&input);
            assert_eq!(plain_text_end(&state, 0), expected, "{input}");
        }
    }
    let input = "name@example.org and text";
    let state = ParserState::new_for_test(input);
    assert!(plain_text_start(&state, 5));
    assert!(!plain_text_start(&state, 0));
}

#[test]
fn ordinary_text_stops_at_the_local_part_or_an_earlier_trigger() {
    for width in [0, 245, 255, 256, 511] {
        let prefix = format!("{} ordinary text ", "x".repeat(width));
        for tail in [
            "user.name+tag@example.org",
            "\"a b\"@example.org",
            " +\nmail@example.org",
            "link:x[] a@b.net",
            "*bold* a@b.net",
        ] {
            let input = format!("{prefix}{tail}");
            let state = ParserState::new_for_test(&input);
            assert_eq!(plain_text_end(&state, 0), prefix.len(), "{input}");
        }
    }
}
