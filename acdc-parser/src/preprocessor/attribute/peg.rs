use crate::document_attribute::{AttributeDeclaration, RawAttributeValue, starts_like_entry_name};

peg::parser! {
    pub(super) grammar attribute_parser() for str {
        // As in asciidoctor, a value must be separated from `:name:` by
        // whitespace, so `:name:text` is not an attribute entry. An unset
        // entry (`:!name:` or `:name!:`) ignores its value. Names follow the
        // document grammar, so both read the same entries.
        pub(in crate::preprocessor::attribute) rule document_attribute() -> AttributeDeclaration<'input>
            = ":" entry:(
                entry:(
                    "!" name:$([^':' | '\n']+) { (name, false) }
                    / name:$([^('!' | ':' | '\n')]+) unset:"!"? { (name, unset.is_none()) }
                    / name:$([^':' | '\n']+) { (name, true) }
                ) {?
                    starts_like_entry_name(entry.0)
                        .then_some(entry)
                        .ok_or("attribute name starting with a word character")
                }
            ) ":" value:(whitespace() value:value() { value })? {
                let (name, set) = entry;
                let value = if set {
                    value.map_or(RawAttributeValue::Set, |text| RawAttributeValue::Text(text.into()))
                } else {
                    RawAttributeValue::Unset
                };
                // The document grammar reports ignored unset text when it
                // applies the entry, so the preprocessor doesn't keep it.
                AttributeDeclaration { name, value, ignored_value: None }
            }

        // The reader passes one complete entry, including hard continuations.
        rule value() -> &'input str
            = v:$([_]*) { v }

        rule whitespace() = quiet!{[' ' | '\t']+}
    }
}
