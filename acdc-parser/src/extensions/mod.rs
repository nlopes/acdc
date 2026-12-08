//! Query and edit parsed documents with registered tree processors.
//! Each successful edit repairs references, the table of contents, and footnotes
//! before the next query. Finish the session to obtain a normal parse result.

mod builder;
mod editor;
pub(crate) mod finalization;
mod inline;
mod query;
mod registry;
mod session;
mod target;
mod title;
mod traversal;
mod tree_processor;

pub use builder::BlockBuilder;
pub(crate) use builder::SourceContext;
pub use editor::DocumentEditor;
pub use inline::InlineSpec;
pub use query::{BlockContext, BlockView, DocumentQuery};
pub use registry::{RegistrationError, Registry, RegistryBuilder};
pub use session::ExtensionParseResult;
pub use target::{TargetError, TargetId};
pub use title::TitleSource;
pub use tree_processor::{TreeProcessor, TreeProcessorRegistration};

pub(crate) use session::Session;

// Registries, their builders and descriptors, and the values processors
// exchange can be shared across threads. Per-parse sessions, editors,
// and queries can't: they borrow single-threaded storage.
const _: () = {
    const fn shared<T: Send + Sync>() {}
    shared::<Registry>();
    shared::<RegistryBuilder>();
    shared::<RegistrationError>();
    shared::<TreeProcessorRegistration>();
    shared::<BlockContext>();
    shared::<BlockBuilder>();
    shared::<InlineSpec>();
    shared::<TargetId>();
    shared::<TitleSource<'static>>();
};

#[cfg(test)]
mod tests;
