//! Shared inputs and observations for converter fixture adapters.

use std::{
    error::Error,
    fs,
    path::{Component, Path, PathBuf, Prefix},
};

use acdc_converters_core::Warning;
use acdc_parser::{Options, ParseResult, SafeMode, parse_file};

/// Output and structured diagnostics produced by a fixture adapter.
pub struct FixtureOutput {
    /// Rendered bytes, before test-specific normalization.
    pub output: Vec<u8>,
    /// Converter warnings, retained for semantic assertions.
    pub warnings: Vec<Warning>,
}

/// Parse a reference fixture with the same include access as the CLI.
///
/// # Errors
/// Returns an error when parser options or the input are invalid.
pub fn parse_fixture(path: &Path) -> Result<ParseResult, Box<dyn Error>> {
    let options = Options::builder()
        .with_safe_mode(SafeMode::Unsafe)
        .build()?;
    Ok(parse_file(without_verbatim_disk(path), &options)?)
}

/// rstest's `#[files]` canonicalizes fixture paths, which on Windows yields a
/// verbatim `\\?\D:\...` path. Fixtures such as `:imagesdir: {docdir}/...`
/// expect the ordinary `D:\...` spelling a user's path has, so drop the prefix.
fn without_verbatim_disk(path: &Path) -> PathBuf {
    let mut components = path.components();
    if let Some(Component::Prefix(prefix)) = components.next()
        && let Prefix::VerbatimDisk(disk) = prefix.kind()
    {
        let mut ordinary = PathBuf::from(format!("{}:", char::from(disk)));
        ordinary.extend(components);
        return ordinary;
    }
    path.to_path_buf()
}

/// Discover sorted `.adoc` files directly inside a fixture source directory.
/// Supporting inputs in `includes/` and other subdirectories are not cases.
///
/// # Errors
/// Returns an error when the directory or an entry cannot be read.
pub fn source_files(directory: &Path) -> Result<Vec<PathBuf>, Box<dyn Error>> {
    let mut paths = Vec::new();
    for entry in fs::read_dir(directory)? {
        let path = entry?.path();
        if path
            .extension()
            .is_some_and(|extension| extension == "adoc")
            && fs::metadata(&path)?.is_file()
        {
            paths.push(path);
        }
    }
    paths.sort();
    Ok(paths)
}

#[cfg(all(test, windows))]
mod tests {
    use std::path::Path;

    use super::without_verbatim_disk;

    #[test]
    fn verbatim_disk_paths_lose_only_their_prefix() {
        assert_eq!(
            without_verbatim_disk(Path::new(r"\\?\D:\fixtures\case.adoc")),
            Path::new(r"D:\fixtures\case.adoc")
        );
        assert_eq!(
            without_verbatim_disk(Path::new(r"D:\fixtures\case.adoc")),
            Path::new(r"D:\fixtures\case.adoc")
        );
        assert_eq!(
            without_verbatim_disk(Path::new(r"\\?\UNC\server\share\case.adoc")),
            Path::new(r"\\?\UNC\server\share\case.adoc")
        );
    }
}
