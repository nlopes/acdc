use super::super::{DocumentEditor, Registry, TreeProcessor, TreeProcessorRegistration};
use crate::Error;

struct Noop;

impl TreeProcessor for Noop {
    fn process(&mut self, _: &mut DocumentEditor<'_>) -> Result<(), Error> {
        Ok(())
    }
}

pub(super) fn registry() -> Registry {
    let mut builder = Registry::builder();
    builder
        .register_tree_processor(TreeProcessorRegistration::new("observe", || Noop))
        .expect("valid test registration");
    builder.build()
}
