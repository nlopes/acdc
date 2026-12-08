//! Resolved symbols retain their meaning across converter replacement settings.

use acdc_converters_core::{InlineTextTransform, substitutions::Replacements};
use acdc_parser::{Options, SymbolKind, ast::InlineKind, parse_inline};

#[test]
fn resolved_text_reads_do_not_depend_on_converter_replacement_settings()
-> Result<(), Box<dyn std::error::Error>> {
    let parsed = parse_inline("(C)... it's", &Options::default())?;
    let symbols = parsed
        .content()
        .inlines()
        .filter_map(|node| {
            if let InlineKind::Symbol(symbol) = node.kind() {
                Some(symbol.kind())
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    assert_eq!(
        symbols,
        [
            SymbolKind::Copyright,
            SymbolKind::Ellipsis,
            SymbolKind::CurvedApostrophe
        ]
    );
    for transform in [
        InlineTextTransform::default(),
        InlineTextTransform::default().rendered(),
    ] {
        assert_eq!(transform.content_to_string(parsed.content()), "©… it’s");
    }
    Ok(())
}

#[test]
fn symbol_encoding_keeps_backend_specific_spacing() {
    let mut roff = Replacements::unicode();
    roff.em_dash_spaced = " — ";
    roff.em_dash_word_bounded = "—";
    assert_eq!(roff.symbol(SymbolKind::SpacedEmDash), " — ");
    assert_eq!(roff.symbol(SymbolKind::WordBoundedEmDash), "—");
    assert_eq!(roff.symbol(SymbolKind::Copyright), "©");
}
