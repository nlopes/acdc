//! Lazy passthrough profiles preserve borrowed text when replacements are disabled.

use std::borrow::Cow;

use acdc_converters_core::substitutions::{
    Replacements, TextBoundaries, apply_passthrough_replacements_iter,
};
use acdc_parser::{
    Options, Substitution,
    ast::{InlineKind, InlineRef},
    parse_inline,
};

#[test]
fn passthrough_without_replacements_consumes_a_lazy_profile_and_keeps_the_text()
-> Result<(), Box<dyn std::error::Error>> {
    let parsed = parse_inline("pass:c[<text> -> ... &amp;]", &Options::default())?;
    let Some(InlineKind::Raw(raw)) = parsed.content().inlines().next().map(InlineRef::kind) else {
        return Err("expected raw text".into());
    };
    assert_eq!(
        raw.substitutions().collect::<Vec<_>>(),
        [Substitution::SpecialChars]
    );
    let mut consumed = 0;
    let profile = raw.substitutions().inspect(|_| consumed += 1);
    let result = apply_passthrough_replacements_iter(
        raw.text(),
        profile,
        &Replacements::unicode(),
        TextBoundaries::BOTH,
    );
    assert_eq!(consumed, 1);
    assert!(matches!(result, Cow::Borrowed(_)));
    assert_eq!(result.as_ref(), "<text> -> ... &amp;");
    assert_eq!(result.as_ptr(), raw.text().as_ptr());
    Ok(())
}
