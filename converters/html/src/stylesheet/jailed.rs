use std::{
    collections::VecDeque,
    ffi::{OsStr, OsString},
    io::{self, Read as _, Write as _},
    path::{Component, Path, PathBuf},
};

use acdc_converters_core::Diagnostics;
use cap_std::fs::{Dir, File, OpenOptions};
#[cfg(unix)]
use cap_std::fs::{OpenOptionsExt as _, Permissions, PermissionsExt as _};

use super::{ResolvedPath, STYLESHEET_ADVICE};

pub(super) struct Location {
    directory: Dir,
    relative: PathBuf,
}

pub(super) fn resolve(
    base: &Path,
    target: &Path,
    diagnostics: &mut Diagnostics<'_>,
) -> io::Result<ResolvedPath> {
    let base = or_current_dir(base);
    let directory = open_base(base)?;
    let jail = base.canonicalize()?;
    let logical_jail = std::path::absolute(base)?;
    let relative = stylesheet_relative_path(target, &jail, &logical_jail, diagnostics);
    resolve_relative_path(directory, relative, &jail, &logical_jail)
}

fn stylesheet_relative_path(
    target: &Path,
    jail: &Path,
    logical_jail: &Path,
    diagnostics: &mut Diagnostics<'_>,
) -> PathBuf {
    if let Some(relative) = strip_jail_prefix(target, jail, logical_jail) {
        // Interpret parent components after the caller's base, which can contain
        // symlinks and parent components of its own.
        let (relative, climbed_above_base) = normalize_path(relative);
        if !climbed_above_base {
            return relative;
        }
    }
    let (target, climbed_above_base) = normalize_path(target);
    if !target.is_absolute() {
        if climbed_above_base {
            diagnostics.warn_with_advice("stylesheet path has illegal reference to ancestor of jail; recovering automatically", STYLESHEET_ADVICE);
        }
        return target;
    }
    if let Some(relative) = strip_jail_prefix(&target, jail, logical_jail) {
        return relative.to_path_buf();
    }
    diagnostics.warn_with_advice(
        "stylesheet path is outside of jail; recovering automatically",
        STYLESHEET_ADVICE,
    );
    target
        .components()
        .filter_map(|component| match component {
            Component::Normal(segment) => Some(segment),
            Component::Prefix(_)
            | Component::RootDir
            | Component::CurDir
            | Component::ParentDir => None,
        })
        .collect()
}

fn strip_jail_prefix<'a>(target: &'a Path, jail: &Path, logical_jail: &Path) -> Option<&'a Path> {
    target
        .strip_prefix(jail)
        .or_else(|_| target.strip_prefix(logical_jail))
        .ok()
}

fn or_current_dir(path: &Path) -> &Path {
    if path.as_os_str().is_empty() {
        Path::new(".")
    } else {
        path
    }
}

fn open_base(path: &Path) -> io::Result<Dir> {
    #[cfg(target_os = "macos")]
    {
        use std::{fs, os::unix::fs::OpenOptionsExt as _};
        // Permit access to known names in directories with search permission.
        fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_SEARCH)
            .open(path)
            .map(Dir::from_std_file)
    }
    #[cfg(not(target_os = "macos"))]
    Dir::open_ambient_dir(path, cap_std::ambient_authority())
}

fn open_dir(parent: &Dir, path: &Path) -> io::Result<Dir> {
    #[cfg(target_os = "macos")]
    {
        let mut options = OpenOptions::new();
        options.read(true).custom_flags(libc::O_SEARCH);
        parent
            .open_with(path, &options)
            .map(|directory| Dir::from_std_file(directory.into_std()))
    }
    #[cfg(not(target_os = "macos"))]
    parent.open_dir(path)
}

fn outside_jail() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "stylesheet path is outside of jail",
    )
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

enum Step {
    Name(OsString),
    Parent,
    EndLink,
}

fn prepend_steps(path: &Path, pending: &mut VecDeque<Step>) -> io::Result<()> {
    for component in path.components().rev() {
        let step = match component {
            Component::Normal(name) => Step::Name(name.to_owned()),
            Component::ParentDir => Step::Parent,
            Component::CurDir => continue,
            Component::Prefix(_) | Component::RootDir => return Err(outside_jail()),
        };
        pending.push_front(step);
    }
    Ok(())
}

/// Resolve aliases through directory handles, retaining the closest existing parent.
fn resolve_relative_path(
    mut directory: Dir,
    mut relative: PathBuf,
    jail: &Path,
    logical_jail: &Path,
) -> io::Result<ResolvedPath> {
    let mut pending = VecDeque::new();
    prepend_steps(&relative, &mut pending)?;
    let mut parents = Vec::new();
    let mut physical_parent = PathBuf::new();
    let mut links_followed = 0;
    relative.clear();
    while let Some(step) = pending.pop_front() {
        let name = match step {
            Step::Name(name) => name,
            Step::Parent => {
                directory = parents.pop().ok_or_else(outside_jail)?;
                physical_parent.pop();
                continue;
            }
            Step::EndLink => continue,
        };
        match directory.symlink_metadata(&name) {
            Ok(metadata) if metadata.is_symlink() => {
                links_followed += 1;
                if links_followed > 40 {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "too many stylesheet symbolic links",
                    ));
                }
                let link = directory.read_link_contents(&name)?;
                let target = if link.is_absolute() {
                    if !parents.is_empty() {
                        directory = parents.remove(0);
                        parents.clear();
                        physical_parent.clear();
                    }
                    strip_jail_prefix(&link, jail, logical_jail).ok_or_else(outside_jail)?
                } else {
                    &link
                };
                // Missing components inside a link are a dangling link. A
                // missing component after the link can be a new destination.
                pending.push_front(Step::EndLink);
                prepend_steps(target, &mut pending)?;
            }
            Ok(_) if pending.iter().all(|step| matches!(step, Step::EndLink)) => {
                relative.push(name);
                break;
            }
            Ok(_) => {
                let child = open_dir(&directory, Path::new(&name))?;
                parents.push(directory);
                directory = child;
                physical_parent.push(name);
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                relative.push(name);
                for step in pending {
                    let Step::Name(name) = step else {
                        return Err(error);
                    };
                    relative.push(name);
                }
                break;
            }
            Err(error) => return Err(error),
        }
    }
    Ok(ResolvedPath {
        path: jail.join(physical_parent).join(&relative),
        jailed: Some(Location {
            directory,
            relative,
        }),
    })
}

impl Location {
    pub(super) fn is_file(&self) -> io::Result<bool> {
        self.directory
            .metadata(or_current_dir(&self.relative))
            .map(|metadata| metadata.is_file())
    }

    fn open(&self) -> io::Result<File> {
        let mut options = OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        options.custom_flags(libc::O_NONBLOCK);
        let file = self
            .directory
            .open_with(or_current_dir(&self.relative), &options)?;
        if file.metadata()?.is_file() {
            return Ok(file);
        }
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "stylesheet source is not a regular file",
        ))
    }

    pub(super) fn read_to_string(&self) -> io::Result<String> {
        let mut contents = String::new();
        self.open()?.read_to_string(&mut contents)?;
        Ok(contents)
    }

    pub(super) fn write(&self, contents: &[u8], create_parent: bool) -> io::Result<()> {
        self.replace(
            create_parent,
            #[cfg(unix)]
            None,
            |file| file.write_all(contents),
        )
    }

    pub(super) fn copy_from(&self, source: &Self, create_parent: bool) -> io::Result<()> {
        let mut source = source.open()?;
        self.replace(
            create_parent,
            #[cfg(unix)]
            Some(source.metadata()?.permissions()),
            |file| io::copy(&mut source, file).map(|_| ()),
        )
    }

    /// Replace the destination entry without writing through existing hard links.
    fn replace(
        &self,
        create_parent: bool,
        #[cfg(unix)] source_permissions: Option<Permissions>,
        write_contents: impl FnOnce(&mut File) -> io::Result<()>,
    ) -> io::Result<()> {
        let name = self.relative.file_name().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::IsADirectory,
                "stylesheet destination is a directory",
            )
        })?;
        let mut opened_parent = None;
        if let Some(parent) = self
            .relative
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
        {
            if create_parent {
                self.directory.create_dir_all(parent)?;
            }
            opened_parent = Some(open_dir(&self.directory, parent)?);
        }
        let parent = opened_parent.as_ref().unwrap_or(&self.directory);
        let existing = match parent.symlink_metadata(name) {
            Ok(metadata) => Some(metadata),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        if existing
            .as_ref()
            .is_some_and(|metadata| !metadata.is_file())
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "stylesheet destination is not a regular file",
            ));
        }
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        if existing.is_some() {
            // Keep private CSS private while the replacement is being written.
            options.mode(0o600);
        } else if let Some(permissions) = source_permissions {
            options.mode(permissions.mode() & 0o777);
        }
        let (temporary_name, mut file) = create_temp(parent, name, &options)?;
        let result = (|| {
            write_contents(&mut file)?;
            #[cfg(unix)]
            if let Some(metadata) = existing {
                file.set_permissions(Permissions::from_mode(
                    metadata.permissions().mode() & 0o777,
                ))?;
            }
            parent.rename(&temporary_name, parent, name)
        })();
        if result.is_err() {
            drop(file);
            let _ = parent.remove_file(&temporary_name);
        }
        result
    }
}

fn create_temp(
    parent: &Dir,
    destination: &OsStr,
    options: &OpenOptions,
) -> io::Result<(String, File)> {
    loop {
        let name = format!(".acdc-stylesheet-{:032x}", fastrand::u128(..));
        if OsStr::new(&name) == destination {
            continue;
        }
        match parent.open_with(&name, options) {
            Ok(file) => return Ok((name, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink};

    use acdc_converters_core::WarningSource;

    fn resolve_from(base: &Path, target: &str) -> io::Result<ResolvedPath> {
        let warning_source = WarningSource::new("html");
        let mut warnings = Vec::new();
        resolve(
            base,
            Path::new(target),
            &mut Diagnostics::new(&warning_source, &mut warnings),
        )
    }

    #[test]
    fn jailed_write_uses_the_resolved_parent() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let parent = temp.path().join("assets");
        let renamed = temp.path().join("renamed-assets");
        fs::create_dir(&parent)?;
        let resolved = resolve_from(temp.path(), "assets/site.css")?;

        fs::rename(&parent, &renamed)?;
        fs::create_dir(&parent)?;
        resolved.write("p {}", true)?;
        assert_eq!(fs::read_to_string(renamed.join("site.css"))?, "p {}");
        assert!(!parent.join("site.css").exists());
        Ok(())
    }

    #[test]
    fn jailed_read_resolves_a_relative_symlink_with_a_parent_component() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        fs::create_dir(temp.path().join("links"))?;
        fs::create_dir(temp.path().join("styles"))?;
        fs::write(temp.path().join("styles/site.css"), "p {}")?;
        symlink("../styles", temp.path().join("links/theme"))?;

        let resolved = resolve_from(temp.path(), "links/theme/site.css")?;
        assert_eq!(resolved.read_to_string()?, "p {}");
        Ok(())
    }

    #[test]
    fn a_dangling_stylesheet_link_fails_resolution() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        symlink("missing.css", temp.path().join("link.css"))?;

        let missing = resolve_from(temp.path(), "missing.css")?;
        assert!(matches!(missing.is_file(), Err(error) if error.kind() == io::ErrorKind::NotFound));
        assert!(matches!(
            resolve_from(temp.path(), "link.css"),
            Err(error) if error.kind() == io::ErrorKind::NotFound
        ));
        Ok(())
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn jailed_read_finds_a_stylesheet_in_a_search_only_directory() -> io::Result<()> {
        use std::os::unix::fs::PermissionsExt as _;

        let temp = tempfile::tempdir()?;
        let styles = temp.path().join("styles");
        fs::create_dir(&styles)?;
        fs::write(styles.join("site.css"), "p {}")?;
        let original_permissions = fs::metadata(&styles)?.permissions();
        fs::set_permissions(&styles, fs::Permissions::from_mode(0o111))?;

        let contents =
            resolve_from(temp.path(), "styles/site.css").and_then(|path| path.read_to_string());
        fs::set_permissions(&styles, original_permissions)?;
        assert_eq!(contents?, "p {}");
        Ok(())
    }
}
