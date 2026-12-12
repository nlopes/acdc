//! Parser integration tests for extensions.

mod block_macros;
mod compound_styles;
mod inline_macros;
mod parity;
mod raw_styles;
mod recovery;

use acdc_parser::extensions::{BlockContext, DocumentEditor, ExtensionError, TreeProcessor};

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// Checks that a committed macro left one image and no extension placeholder.
struct ObserveLogo;

impl TreeProcessor for ObserveLogo {
    fn process(&mut self, editor: &mut DocumentEditor<'_>) -> Result<(), ExtensionError> {
        assert_eq!(editor.query().select(BlockContext::Image).count(), 1);
        assert_eq!(editor.query().select(BlockContext::Extension).count(), 0);
        Ok(())
    }
}
