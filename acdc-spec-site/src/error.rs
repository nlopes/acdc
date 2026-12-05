/// Errors raised while building the site.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("git failed: {0}")]
    Git(String),
    /// An empty `--out` would write the site into the working directory.
    #[error("the output directory is empty: --out must name a directory")]
    EmptyOutDir,
}
