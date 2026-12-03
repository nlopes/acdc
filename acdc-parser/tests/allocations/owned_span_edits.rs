//! Formatting owners transfer prepared content buffers.

use acdc_parser::{
    FormatKind, FormattingForm, Location,
    ast::FormattedRef,
    edit::{Formatted, InlineNode, Plain},
};

const KINDS: [FormatKind; 8] = [
    FormatKind::Bold,
    FormatKind::Italic,
    FormatKind::Monospace,
    FormatKind::Highlight,
    FormatKind::Subscript,
    FormatKind::Superscript,
    FormatKind::DoubleQuoted,
    FormatKind::SingleQuoted,
];

fn plain(text: &str) -> InlineNode<'_> {
    InlineNode::Plain(Plain::new(text, Location::default()).with_escaped(true))
}

fn span_content_transfers_keep_buffers_and_original_source_lifetimes() {
    let source = String::from("*original*");
    let replacement = String::from("footnote:[unregistered]");
    for kind in KINDS {
        let initial = vec![plain(&source)];
        let initial_pointer = initial.as_ptr();
        let new = vec![plain(&replacement)];
        let replacement_pointer = new.as_ptr();
        let (old, transferred) = {
            let mut span = Formatted::new(
                kind,
                FormattingForm::Constrained,
                initial,
                Location::default(),
            );
            let old = std::mem::replace(span.content_mut(), new.into());
            let transferred = std::mem::take(span.content_mut());
            assert!(FormattedRef::from(&span).content().is_empty());
            (old.into_inlines(), transferred.into_inlines())
        };
        assert_eq!(old.as_ptr(), initial_pointer);
        assert_eq!(transferred.as_ptr(), replacement_pointer);
        assert_eq!(old, [plain(&source)]);
        assert_eq!(transferred, [plain(&replacement)]);
    }
}

pub(super) fn trials() -> Vec<libtest_mimic::Trial> {
    trials! {
        tests: [span_content_transfers_keep_buffers_and_original_source_lifetimes],
    }
}
