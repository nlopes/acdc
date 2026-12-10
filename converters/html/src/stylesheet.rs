use std::{
    fs, io,
    path::{Component, Path, PathBuf},
};

use acdc_converters_core::Diagnostics;
use acdc_parser::SafeMode;

use crate::STYLESHEET_ADVICE;

/// Resolve a local stylesheet before reading it or creating any output directories.
pub(crate) fn resolve(
    mode: SafeMode,
    base: &Path,
    target: &Path,
    diagnostics: &mut Diagnostics<'_>,
) -> Option<PathBuf> {
    if mode == SafeMode::Unsafe {
        return Some(base.join(target));
    }
    let base = if base.as_os_str().is_empty() {
        Path::new(".")
    } else {
        base
    };
    match resolve_in_jail(base, target, diagnostics) {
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

fn resolve_in_jail(
    base: &Path,
    target: &Path,
    diagnostics: &mut Diagnostics<'_>,
) -> io::Result<PathBuf> {
    let (jail, _) = normalize_path(&std::path::absolute(base)?);
    let (target, climbed_above_base) = normalize_path(target);
    let path = if target.is_absolute() && !target.starts_with(&jail) {
        diagnostics.warn_with_advice(
            "stylesheet path is outside of jail; recovering automatically",
            STYLESHEET_ADVICE,
        );
        let mut path = jail.clone();
        for component in target.components() {
            if let Component::Normal(segment) = component {
                path.push(segment);
            }
        }
        path
    } else {
        if !target.is_absolute() && climbed_above_base {
            diagnostics.warn_with_advice("stylesheet path has illegal reference to ancestor of jail; recovering automatically", STYLESHEET_ADVICE);
        }
        jail.join(target)
    };
    if !path.starts_with(&jail) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "stylesheet path is outside of jail",
        ));
    }
    resolve_existing_ancestor(base, &path)
}

/// Collapse parent components and report whether any climbed above the start.
fn normalize_path(path: &Path) -> (PathBuf, bool) {
    let mut normalized = PathBuf::new();
    let mut climbed_above_base = false;
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !normalized.pop() {
                    climbed_above_base = true;
                }
            }
            Component::Normal(_) | Component::RootDir | Component::Prefix(_) => {
                normalized.push(component);
            }
        }
    }
    (normalized, climbed_above_base)
}

fn resolve_existing_ancestor(base: &Path, path: &Path) -> io::Result<PathBuf> {
    let root = base.canonicalize()?;
    for ancestor in path.ancestors() {
        match fs::symlink_metadata(ancestor) {
            Ok(_) => {
                let mut physical = ancestor.canonicalize()?;
                if physical.starts_with(&root) {
                    let suffix = path.strip_prefix(ancestor).map_err(io::Error::other)?;
                    physical.extend(suffix.components());
                    return Ok(physical);
                }
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "stylesheet path is outside of jail",
                ));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        "stylesheet base directory is missing",
    ))
}

/// Replace an existing jailed file without modifying other hard links to it.
pub(crate) fn write(
    path: &Path,
    mode: SafeMode,
    create_parent: bool,
    write_file: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<()> {
    if path.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::IsADirectory,
            "stylesheet destination is a directory",
        ));
    }
    let parent = path.parent().unwrap_or(Path::new("."));
    if create_parent {
        fs::create_dir_all(parent)?;
    }
    if mode == SafeMode::Unsafe {
        return write_file(path);
    }
    let builder = tempfile::Builder::new();
    #[cfg(unix)]
    let builder = {
        use std::os::unix::fs::PermissionsExt as _;
        let mut builder = builder;
        let permissions = match fs::metadata(path) {
            Ok(metadata) => metadata.permissions(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                fs::Permissions::from_mode(0o666)
            }
            Err(error) => return Err(error),
        };
        builder.permissions(permissions);
        builder
    };
    let temp = builder.tempfile_in(parent)?.into_temp_path();
    write_file(&temp)?;
    temp.persist(path).map_err(|error| error.error)
}
