//! Point file cross-references at local fragments before resolution when the
//! caller forces local file xrefs.

use std::convert::Infallible;

use crate::{Document, InlineNode, Options, model::XrefSourceSyntax};

use super::{ParserState, location_walk::try_walk_owned_inline_nodes_mut};

fn force_local<'a>(state: &ParserState<'a>, node: &mut InlineNode<'a>) {
    let InlineNode::CrossReference(xref) = node else {
        return;
    };
    let target = state.intern_text(&xref.target);
    if let Some((path, fragment)) = target.split_once('#')
        && !fragment.is_empty()
        && !excluded(path)
    {
        xref.target = fragment.into();
        xref.source_syntax = XrefSourceSyntax::LocalFragment;
    }
    xref.target_is_local = xref.source_syntax.target_is_local(&xref.target);
}

/// Preserve network paths and multi-letter URI schemes. A single letter can be a Windows drive.
fn excluded(target: &str) -> bool {
    target.starts_with("//") || crate::preprocessor::uri_scheme(target).is_some()
}

fn is_active(options: &Options<'_>) -> bool {
    options.force_local_file_xrefs()
}

pub(super) fn normalize_document<'a>(state: &ParserState<'a>, document: &mut Document<'a>) {
    if is_active(&state.options) {
        super::walk_document_inline_nodes_mut(document, &mut |node| force_local(state, node));
    }
}

pub(crate) fn normalize_fragment<'a>(state: &ParserState<'a>, inlines: &mut [InlineNode<'a>]) {
    if is_active(&state.options) {
        for node in inlines {
            try_walk_owned_inline_nodes_mut(node, &mut |node| {
                force_local(state, node);
                Ok::<(), Infallible>(())
            })
            .unwrap_or_else(|never| match never {});
        }
    }
}
