#[derive(thiserror::Error, Debug)]
#[non_exhaustive]
pub enum Error {
    #[error(transparent)]
    Fmt(#[from] std::fmt::Error),

    #[error(transparent)]
    FromUtf8(#[from] std::string::FromUtf8Error),

    #[error(transparent)]
    Io(#[from] std::io::Error),

    #[error("Parsing error: {0}")]
    Parse(#[from] acdc_parser::Error),

    #[error(transparent)]
    VideoUrl(#[from] acdc_converters_core::video::UrlError),

    #[cfg(feature = "terminal")]
    #[error(transparent)]
    Terminal(#[from] acdc_converters_terminal::Error),

    #[cfg(feature = "terminal")]
    #[error(transparent)]
    TerminalGrid(#[from] acdc_converters_terminal::cell_grid::Error),

    #[cfg(feature = "terminal")]
    #[error(transparent)]
    TerminalReplay(#[from] acdc_converters_terminal::replay::Error),

    #[error(transparent)]
    Extension(#[from] acdc_converters_core::render::RenderError),

    #[error("input file and output file cannot be the same: {0}")]
    OutputPathSameAsInput(std::path::PathBuf),

    #[error(
        "Invalid admonition caption: {0} - caption attribute should match one of the defaults provided by the parser (e.g., 'note-caption', 'tip-caption', 'important-caption', 'warning-caption', 'caution-caption')"
    )]
    InvalidAdmonitionCaption(String),

    #[error("Index out of bounds for {0}: {1}")]
    IndexOutOfBounds(&'static str, usize),

    #[error(transparent)]
    Subtree(#[from] acdc_converters_core::subtree::SubtreeError),

    #[error(
        "The 'css-signature' attribute is not supported. Set an ID on your document title instead:\n\n  [[my-id]]\n  = Document Title\n\nThis will set id=\"my-id\" on the <body> element."
    )]
    UnsupportedCssSignature,
}
