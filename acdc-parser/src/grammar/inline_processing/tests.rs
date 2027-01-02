use std::rc::Rc;

use bumpalo::Bump;
use proptest::prelude::*;

use super::{
    BlockParsingMetadata, InlineTarget, ParserState, parse_inline_syntax, parse_processed_inlines,
    preprocess_inline_content, processed_text_as_outer,
};
use crate::{CompatibilityMode, Options};

#[test]
fn inline_error_preserves_cause_and_reports_document_position() -> Result<(), &'static str> {
    let arena = Bump::new();
    let state = ParserState::new("Title\ntext", &arena, Rc::new(Options::default()));
    let mut failure = peg::error::ErrorState::new(1);
    failure.reparse_for_error();
    failure.mark_failure(1, "closing delimiter");
    let cause = failure.into_parse_error("text");
    let error = super::adjust_peg_error_position(cause.clone(), "Title\n".len(), &state);
    assert_eq!(error.kind(), crate::ErrorKind::Syntax);
    assert_eq!(error.to_string(), "PEG parsing error");
    let reported = std::error::Error::source(&error)
        .and_then(|source| source.downcast_ref::<peg::error::ParseError<peg::str::LineCol>>())
        .ok_or("original PEG error")?;
    assert_eq!(reported.expected, cause.expected);
    assert_eq!((reported.location.line, reported.location.column), (2, 2));
    assert_eq!(
        crate::error_message(&error),
        "PEG parsing error: error at 2:2: expected closing delimiter"
    );
    Ok(())
}

#[test]
fn contractions_preserve_symbols_and_offsets() {
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        let options = Options::builder()
            .with_compatibility_mode(mode)
            .build()
            .expect("valid options");
        let arena = Bump::new();
        for input in [
            "It's *bold* and isn't plain.",
            "a'b'c",
            "one\ntwo's café",
            "123'x",
        ] {
            let mut state = ParserState::new(input, &arena, Rc::new(options.clone()));
            let metadata = BlockParsingMetadata::new(mode);
            let actual =
                super::scan::nodes(&state, input, 0, true).expect("unambiguous contractions");
            let (location, processed) = preprocess_inline_content(
                &mut state,
                0,
                input.len(),
                0,
                input,
                metadata.substitutions,
            )
            .expect("preprocessing");
            let expected = parse_inline_syntax(
                &processed,
                input,
                &mut state,
                &metadata,
                &location,
                true,
                InlineTarget::Content,
            )
            .expect("general parsing");
            assert_eq!(actual, expected);
        }
    }
}

proptest! {
    #[test]
    fn simple_text_matches_general_inline_parser(
        value in "[A-Za-z0-9][A-Za-z0-9 ,;.!?-]{0,119}",
        draft in any::<bool>(),
        expanded in any::<bool>(),
        autolinks in any::<bool>(),
        verbatim in any::<bool>(),
    ) {
        let mode = if draft { CompatibilityMode::Draft } else { CompatibilityMode::Asciidoctor };
        let options = Options::builder()
            .with_compatibility_mode(mode)
            .with_attribute("value", value.clone())
            .build().expect("valid options");
        let source = if expanded { "{value}" } else { &value };
        let prefix = "An earlier line.\n";
        let input = format!("{prefix}{source}");
        let arena = Bump::new();
        let mut state = ParserState::new(&input, &arena, Rc::new(options));
        let metadata = BlockParsingMetadata::new(mode);
        let (location, processed) = preprocess_inline_content(
            &mut state, prefix.len(), input.len(), 0, &input[prefix.len()..], metadata.substitutions,
        ).expect("valid text preprocessing");
        let text = processed_text_as_outer(&processed, &state);
        let target = if verbatim { InlineTarget::Verbatim } else { InlineTarget::Content };
        let actual = parse_processed_inlines(
            &processed, text, &mut state, &metadata, &location, autolinks, target,
        ).expect("valid simple text");
        let expected = parse_inline_syntax(
            &processed, text, &mut state, &metadata, &location, autolinks, target,
        ).expect("valid general parsing");
        prop_assert_eq!(actual, expected);
    }
}
