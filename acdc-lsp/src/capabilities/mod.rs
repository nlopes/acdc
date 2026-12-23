//! LSP capability implementations

mod body_occurrences;
pub(crate) mod call_hierarchy;
pub(crate) mod code_actions;
pub(crate) mod code_lens;
pub(crate) mod completion;
pub(crate) mod definition;
pub(crate) mod diagnostics;
pub(crate) mod document_links;
pub(crate) mod file_rename;
pub(crate) mod folding;
pub(crate) mod formatting;
pub(crate) mod hover;
pub(crate) mod identity;
pub(crate) mod inlay_hints;
mod link_occurrences;
pub(crate) mod media;
pub(crate) mod on_type_formatting;
pub(crate) mod references;
pub(crate) mod rename;
mod rename_target;
pub(crate) mod selection_range;
pub(crate) mod semantic_tokens;
pub(crate) mod signature_help;
pub(crate) mod symbols;
pub(crate) mod workspace_symbols;

// Match the parser's per-character mapping, including a final Greek sigma.
fn attribute_key(name: &str) -> String {
    name.chars().flat_map(char::to_lowercase).collect()
}
