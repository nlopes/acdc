//! Registered block macros, block styles, and inline macros.
//!
//! ```
//! use acdc_parser::extensions::{
//!     BlockMacro, BlockMacroOutput, BlockMacroProcessor, MacroInvocation, Registry,
//! };
//!
//! struct Greeting;
//! impl BlockMacroProcessor for Greeting {
//!     fn process(&mut self, call: &MacroInvocation<'_>, _: &mut acdc_parser::extensions::MacroExecutionContext) -> Result<BlockMacroOutput, String> {
//!         Ok(BlockMacroOutput::Paragraph(format!("Hello, {}!", call.target)))
//!     }
//! }
//!
//! let mut builder = Registry::builder();
//! builder.register(BlockMacro::new("greet", || Greeting))?;
//! let registry = builder.build();
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! Each accepted macro runs once at its committed block boundary, in source order.
//! Its attribute snapshot reflects the macro's position. The callback's mutable
//! [`MacroExecutionContext`] queues attribute sets and unsets. The host applies
//! accepted changes as body attribute events before advancing the source reader.
//! Caller locks, intrinsic restrictions, and nested-document policy still apply.
//! Callback errors stop parsing; effects from earlier callbacks are not undone.
//!
//! ```
//! use acdc_parser::extensions::{
//!     BlockMacro, BlockMacroOutput, MacroExecutionContext, MacroInvocation, Registry,
//! };
//!
//! let mut builder = Registry::builder();
//! builder.register(BlockMacro::new("configure", || {
//!     |call: &MacroInvocation<'_>, context: &mut MacroExecutionContext| {
//!         context.set_attribute("audience", call.target.to_string());
//!         Ok(BlockMacroOutput::None)
//!     }
//! }))?;
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod block_macro;
mod block_style;
pub use block_style::{
    BlockStyle, BlockStyleOutput, MAX_STYLE_NESTING, RawBlockContext, RawBlockInput,
    RawBlockProcessor,
};
mod builder;
mod inline;
pub(crate) mod late_inline;
mod registry;
mod title;

pub use block_macro::{
    BlockMacro, BlockMacroOutput, BlockMacroProcessor, MacroContext, MacroExecutionContext,
    MacroInvocation, MacroTarget,
};
pub use builder::BlockBuilder;
pub use inline::InlineSpec;
pub use late_inline::{
    InlineConversionContext, InlineInvocation, InlineMacroOutput, InlineMacroProcessor,
    InlineMatcher,
};
pub use registry::{RegistrationError, Registry, RegistryBuilder};
pub use title::TitleSource;
