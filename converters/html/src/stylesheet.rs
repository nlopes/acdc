use std::{
    fs, io,
    path::{Display, Path, PathBuf},
};

use acdc_converters_core::Diagnostics;
use acdc_parser::SafeMode;

use crate::STYLESHEET_ADVICE;

#[cfg(any(unix, windows))]
mod jailed;

pub(crate) struct ResolvedPath {
    path: PathBuf,
    #[cfg(any(unix, windows))]
    jailed: Option<jailed::Location>,
}

impl ResolvedPath {
    pub(crate) fn display(&self) -> Display<'_> {
        self.path.display()
    }

    pub(crate) fn is_file(&self) -> io::Result<bool> {
        #[cfg(any(unix, windows))]
        if let Some(location) = &self.jailed {
            return location.is_file();
        }
        fs::metadata(&self.path).map(|metadata| metadata.is_file())
    }

    pub(crate) fn same_path(&self, other: &Self) -> bool {
        if self.path == other.path {
            return true;
        }
        #[cfg(any(unix, windows))]
        if self.jailed.is_some() || other.jailed.is_some() {
            return false;
        }
        self.path
            .canonicalize()
            .is_ok_and(|path| other.path.canonicalize().ok() == Some(path))
    }

    pub(crate) fn read_to_string(&self) -> io::Result<String> {
        #[cfg(any(unix, windows))]
        if let Some(location) = &self.jailed {
            return location.read_to_string();
        }
        fs::read_to_string(&self.path)
    }

    pub(crate) fn write(&self, contents: impl AsRef<[u8]>, create_parent: bool) -> io::Result<()> {
        #[cfg(any(unix, windows))]
        if let Some(location) = &self.jailed {
            return location.write(contents.as_ref(), create_parent);
        }
        self.prepare_ambient_write(create_parent)?;
        fs::write(&self.path, contents)
    }

    pub(crate) fn copy_from(&self, source: &Self, create_parent: bool) -> io::Result<()> {
        #[cfg(any(unix, windows))]
        match (&self.jailed, &source.jailed) {
            (Some(destination), Some(source)) => {
                return destination.copy_from(source, create_parent);
            }
            (None, None) => {}
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "stylesheet copy requires the same path access mode for source and destination",
                ));
            }
        }
        self.prepare_ambient_write(create_parent)?;
        fs::copy(&source.path, &self.path).map(|_| ())
    }

    fn prepare_ambient_write(&self, create_parent: bool) -> io::Result<()> {
        if self.path.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::IsADirectory,
                "stylesheet destination is a directory",
            ));
        }
        if create_parent {
            fs::create_dir_all(self.path.parent().unwrap_or(Path::new(".")))?;
        }
        Ok(())
    }
}

/// Resolve a local stylesheet before reading it or creating any output directories.
pub(crate) fn resolve(
    mode: SafeMode,
    base: &Path,
    target: &Path,
    diagnostics: &mut Diagnostics<'_>,
) -> Option<ResolvedPath> {
    if mode == SafeMode::Unsafe {
        return Some(ResolvedPath {
            path: base.join(target),
            #[cfg(any(unix, windows))]
            jailed: None,
        });
    }
    #[cfg(any(unix, windows))]
    let resolved = jailed::resolve(base, target, diagnostics);
    #[cfg(not(any(unix, windows)))]
    let resolved = Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "jailed stylesheet access is unavailable on this platform",
    ));
    match resolved {
        Ok(path) => Some(path),
        Err(error) => {
            diagnostics.warn_with_advice(
                format!(
                    "could not resolve stylesheet path {}: {error}",
                    target.display()
                ),
                STYLESHEET_ADVICE,
            );
            None
        }
    }
}
