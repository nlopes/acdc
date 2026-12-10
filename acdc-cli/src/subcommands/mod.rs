pub(super) mod json;
pub(super) mod parse;

#[cfg(any(
    feature = "html",
    feature = "manpage",
    feature = "markdown",
    feature = "pdf",
    feature = "terminal"
))]
pub(super) mod convert;

#[cfg(feature = "execute")]
pub(super) mod execute;

#[cfg(feature = "inspect")]
pub(super) mod inspect;

#[cfg(feature = "lint")]
pub(super) mod lint;

#[cfg(feature = "tck")]
pub(super) mod tck;

#[derive(Debug, clap::Args)]
struct NestingArgs {
    /// Maximum inline grammar depth. Deeper markup stays as text and produces a warning
    #[arg(long, value_name = "LEVELS", default_value_t = acdc_parser::NestingLimits::default().inline)]
    max_inline_depth: usize,

    /// Maximum block depth, counting a top-level block as one. Deeper blocks are errors
    #[arg(long, value_name = "LEVELS", default_value_t = acdc_parser::NestingLimits::default().block)]
    max_block_depth: usize,
}

impl NestingArgs {
    fn limits(&self) -> acdc_parser::NestingLimits {
        acdc_parser::NestingLimits {
            inline: self.max_inline_depth,
            block: self.max_block_depth,
        }
    }
}
