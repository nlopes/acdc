//! Standalone example from #623. Run from this directory after creating
//! `site/partials/link.adoc` as a symlink to `../../outside.adoc`.
use std::{error::Error, fs, path::Path};

use acdc_parser::{
    IncludeLoader, IncludeSource, IncludeSourceError, IncludeSourceErrorKind as Kind,
    IncludeSourceTarget, Options, ParseResult, SafeMode, parse_file,
};

pub(crate) fn parse_site(site: &Path) -> Result<ParseResult, Box<dyn Error>> {
    let root = site.canonicalize()?;
    let provider = move |target: &IncludeSourceTarget| {
        let IncludeSourceTarget::File(path) = target else {
            return Err(IncludeSourceError::new(
                Kind::Unsupported,
                "local files only",
            ));
        };
        let real = path
            .canonicalize()
            .map_err(|e| IncludeSourceError::new(Kind::NotFound, e.to_string()))?;
        if !real.starts_with(&root) {
            return Err(IncludeSourceError::new(
                Kind::Unavailable,
                "include outside the site folder",
            ));
        }
        fs::read(real)
            .map(IncludeSource::from_bytes)
            .map_err(|e| IncludeSourceError::new(Kind::Unavailable, e.to_string()))
    };
    let options = Options::builder()
        .with_safe_mode(SafeMode::Unsafe)
        .with_include_loader(IncludeLoader::custom(provider))
        .build()?;
    Ok(parse_file(site.join("main.adoc"), &options)?)
}

#[cfg(not(test))]
fn main() -> Result<(), Box<dyn Error>> {
    for warning in parse_site(Path::new("site"))?.warnings() {
        println!("{warning}");
    }
    Ok(())
}
