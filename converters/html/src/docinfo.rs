use std::path::Path;

use acdc_converters_core::Diagnostics;
use acdc_parser::{DocumentAttributes, SafeMode, ast::DocumentAttributesRef};

/// Resolved docinfo content for each injection position.
///
/// Constructed once per conversion via `DocInfo::resolve()`, then queried
/// at each injection point.
pub(crate) struct DocInfo {
    pub(super) head: Option<String>,
    pub(super) header: Option<String>,
    pub(super) footer: Option<String>,
}

impl DocInfo {
    /// Return an empty `DocInfo` with no content at any position.
    pub(super) fn empty() -> Self {
        Self {
            head: None,
            header: None,
            footer: None,
        }
    }

    /// Resolve all docinfo files for the current document.
    ///
    /// Returns a `DocInfo` with pre-loaded content for each position,
    /// or `None` values when no files exist or docinfo is disabled.
    pub(super) fn resolve(
        attributes: &DocumentAttributes,
        safe_mode: SafeMode,
        base: &Path,
        docname: Option<&str>,
        diagnostics: &mut Diagnostics<'_>,
    ) -> Self {
        // Secure mode disables docinfo entirely
        if safe_mode >= SafeMode::Secure {
            return Self::empty();
        }

        let docinfo_val: String = match attributes.get("docinfo") {
            Some(value) if value.as_str().is_some_and(|text| !text.is_empty()) => {
                value.as_str().unwrap_or_default().to_string()
            }
            // `:docinfo:` set with no value defaults to "private"
            Some(value) if value.as_str().is_some() || value.is_presence() => "private".to_string(),
            Some(_) | None => {
                return Self::empty();
            }
        };

        let positions = parse_docinfo_value(&docinfo_val, diagnostics);
        if positions.is_empty() {
            return Self::empty();
        }

        let dir = attributes
            .get("docinfodir")
            .and_then(|v| v.text())
            .unwrap_or(".");
        let dir = Path::new(dir);
        let base = if base.as_os_str().is_empty() {
            Path::new(".")
        } else {
            base
        };
        #[cfg(not(any(unix, windows)))]
        if safe_mode != SafeMode::Unsafe {
            diagnostics.warn("confined docinfo access is unavailable on this platform");
            return Self::empty();
        }
        #[cfg(any(unix, windows))]
        let root = if safe_mode == SafeMode::Unsafe {
            None
        } else {
            match cap_std::fs::Dir::open_ambient_dir(base, cap_std::ambient_authority()) {
                Ok(root) => Some(root),
                Err(error) => {
                    diagnostics.warn(format!("cannot open docinfo base directory: {error}"));
                    return Self::empty();
                }
            }
        };
        // Keep the entire lookup, including symlinks and the final filename,
        // relative to the open base directory.
        let relative = if dir.is_absolute() && safe_mode != SafeMode::Unsafe {
            let Some(relative) = std::path::absolute(base)
                .ok()
                .and_then(|base| dir.strip_prefix(base).ok())
            else {
                diagnostics.warn("docinfodir is outside the base directory");
                return Self::empty();
            };
            relative
        } else {
            dir
        };
        let passes = attribute_passes(attributes, diagnostics);
        let mut read = |filename: &str| {
            let path = relative.join(filename);
            #[cfg(not(any(unix, windows)))]
            let result = std::fs::read_to_string(base.join(&path));
            #[cfg(any(unix, windows))]
            let result = match &root {
                Some(root) => root.read_to_string(&path),
                None => std::fs::read_to_string(base.join(&path)),
            };
            if let Err(error) = &result
                && error.kind() == std::io::ErrorKind::PermissionDenied
            {
                diagnostics.warn_once_with_advice(
                    format!("access denied to docinfo in {}", dir.display()),
                    "Keep docinfodir and its files inside the base directory.",
                );
            }
            result
        };
        let mut load = |position| {
            load_position_content(&positions, position, &mut read, docname, passes, attributes)
        };
        let head = load(Position::Head);
        let header = load(Position::Header);
        let footer = load(Position::Footer);

        Self {
            head,
            header,
            footer,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Position {
    Head,
    Header,
    Footer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scope {
    Shared,
    Private,
}

/// A resolved (scope, position) pair that should be loaded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct EnabledPosition {
    scope: Scope,
    position: Position,
}

/// Parse the `:docinfo:` attribute value into a set of enabled positions.
///
/// Supported values:
/// - `shared` — all 3 shared positions
/// - `private` — all 3 private positions
/// - Granular: `shared-head`, `shared-header`, `shared-footer`,
///   `private-head`, `private-header`, `private-footer`
/// - Comma-separated combinations
fn parse_docinfo_value(value: &str, diagnostics: &mut Diagnostics<'_>) -> Vec<EnabledPosition> {
    value
        .split(',')
        .flat_map(|token| {
            let token = token.trim();
            match token {
                "shared" => vec![
                    EnabledPosition {
                        scope: Scope::Shared,
                        position: Position::Head,
                    },
                    EnabledPosition {
                        scope: Scope::Shared,
                        position: Position::Header,
                    },
                    EnabledPosition {
                        scope: Scope::Shared,
                        position: Position::Footer,
                    },
                ],
                "private" => vec![
                    EnabledPosition {
                        scope: Scope::Private,
                        position: Position::Head,
                    },
                    EnabledPosition {
                        scope: Scope::Private,
                        position: Position::Header,
                    },
                    EnabledPosition {
                        scope: Scope::Private,
                        position: Position::Footer,
                    },
                ],
                "shared-head" => vec![EnabledPosition {
                    scope: Scope::Shared,
                    position: Position::Head,
                }],
                "shared-header" => vec![EnabledPosition {
                    scope: Scope::Shared,
                    position: Position::Header,
                }],
                "shared-footer" => vec![EnabledPosition {
                    scope: Scope::Shared,
                    position: Position::Footer,
                }],
                "private-head" => vec![EnabledPosition {
                    scope: Scope::Private,
                    position: Position::Head,
                }],
                "private-header" => vec![EnabledPosition {
                    scope: Scope::Private,
                    position: Position::Header,
                }],
                "private-footer" => vec![EnabledPosition {
                    scope: Scope::Private,
                    position: Position::Footer,
                }],
                _ => {
                    diagnostics.warn_with_advice(
                        format!("unknown docinfo value `{token}`, ignoring value"),
                        "Use `shared`, `private`, or a supported scope-position value such as `shared-head`.",
                    );
                    vec![]
                }
            }
        })
        .collect()
}

/// Count each requested attribute pass, including repeated entries.
fn attribute_passes(attributes: &DocumentAttributes, diagnostics: &mut Diagnostics<'_>) -> usize {
    if let Some(subs_str) = attributes.get("docinfosubs").and_then(|value| value.text()) {
        let mut passes = 0;
        for token in subs_str.split(',') {
            match token.trim() {
                "attributes" => passes += 1,
                other => {
                    diagnostics.warn_with_advice(
                        format!("unsupported docinfosubs value `{other}`, ignoring value"),
                        "Use `attributes`; other docinfo substitutions are not supported.",
                    );
                }
            }
        }
        passes
    } else {
        1
    }
}

/// Build the filename for a docinfo file.
///
/// Shared files: `docinfo.html`, `docinfo-header.html`, `docinfo-footer.html`
/// Private files: `{docname}-docinfo.html`, `{docname}-docinfo-header.html`, etc.
fn docinfo_filename(scope: Scope, position: Position, docname: Option<&str>) -> Option<String> {
    let position_suffix = match position {
        Position::Head => "",
        Position::Header => "-header",
        Position::Footer => "-footer",
    };

    match scope {
        Scope::Shared => Some(format!("docinfo{position_suffix}.html")),
        Scope::Private => {
            let name = docname?;
            Some(format!("{name}-docinfo{position_suffix}.html"))
        }
    }
}

/// Load and concatenate content for a specific position from all enabled scopes.
///
/// Private content comes first, then shared (matching asciidoctor ordering).
fn load_position_content(
    positions: &[EnabledPosition],
    target: Position,
    read: &mut impl FnMut(&str) -> std::io::Result<String>,
    docname: Option<&str>,
    passes: usize,
    attributes: &DocumentAttributes,
) -> Option<String> {
    let mut parts = Vec::new();

    // Private first, then shared
    for scope in [Scope::Private, Scope::Shared] {
        let enabled = positions
            .iter()
            .any(|p| p.scope == scope && p.position == target);
        if !enabled {
            continue;
        }

        let Some(filename) = docinfo_filename(scope, target, docname) else {
            continue;
        };

        match read(&filename) {
            Ok(content) => {
                let attributes = DocumentAttributesRef::from(attributes);
                let mut processed = content;
                for _ in 0..passes {
                    if let std::borrow::Cow::Owned(expanded) =
                        attributes.substitute_attributes(&processed)
                    {
                        processed = expanded;
                    }
                }
                if !processed.trim().is_empty() {
                    parts.push(processed);
                }
            }
            Err(e) => {
                tracing::debug!(
                    %filename,
                    error = %e,
                    "docinfo file not found or unreadable"
                );
            }
        }
    }

    if parts.is_empty() {
        None
    } else {
        Some(parts.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acdc_converters_core::WarningSource;

    fn test_diag<'a>(
        source: &'a WarningSource,
        warnings: &'a mut Vec<acdc_converters_core::Warning>,
    ) -> Diagnostics<'a> {
        Diagnostics::new(source, warnings)
    }

    #[test]
    fn docinfo_directory_respects_safe_mode() -> Result<(), Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        let site = tmp.path().join("site");
        std::fs::create_dir(&site)?;
        std::fs::write(tmp.path().join("docinfo.html"), "outside")?;
        std::fs::write(site.join("docinfo.html"), "inside")?;
        let source = WarningSource::new("html");
        for dir in ["..", tmp.path().to_str().ok_or("non-UTF-8 temp path")?, "."] {
            for mode in [
                SafeMode::Unsafe,
                SafeMode::Safe,
                SafeMode::Server,
                SafeMode::Secure,
            ] {
                let attributes = acdc_parser::Options::builder()
                    .with_attribute("docinfo", "shared")
                    .with_attribute("docinfodir", dir)
                    .build()?
                    .into_document_attributes();
                let mut warnings = Vec::new();
                let info = DocInfo::resolve(
                    &attributes,
                    mode,
                    &site,
                    None,
                    &mut test_diag(&source, &mut warnings),
                );
                let expected = match mode {
                    SafeMode::Secure => None,
                    _ if dir == "." => Some("inside"),
                    SafeMode::Unsafe => Some("outside"),
                    SafeMode::Safe | SafeMode::Server => None,
                };
                assert_eq!(info.head.as_deref(), expected);
                assert_eq!(
                    warnings.len(),
                    usize::from(expected.is_none() && mode != SafeMode::Secure)
                );
            }
        }
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn docinfo_file_symlink_cannot_escape_the_base() -> Result<(), Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        let site = tmp.path().join("site");
        std::fs::create_dir(&site)?;
        std::fs::write(tmp.path().join("outside.html"), "outside")?;
        std::os::unix::fs::symlink("../outside.html", site.join("docinfo.html"))?;
        let attributes = acdc_parser::Options::builder()
            .with_attribute("docinfo", "shared")
            .build()?
            .into_document_attributes();
        let source = WarningSource::new("html");
        let mut warnings = Vec::new();
        let info = DocInfo::resolve(
            &attributes,
            SafeMode::Safe,
            &site,
            None,
            &mut test_diag(&source, &mut warnings),
        );
        assert!(info.head.is_none());
        assert_eq!(warnings.len(), 1);
        Ok(())
    }

    #[test]
    fn parse_shared_expands_all_positions() {
        let source = WarningSource::new("html");
        let mut warnings = Vec::new();
        let mut diag = test_diag(&source, &mut warnings);
        let positions = parse_docinfo_value("shared", &mut diag);
        assert_eq!(positions.len(), 3);
        assert!(positions.iter().all(|p| p.scope == Scope::Shared));
        assert!(positions.iter().any(|p| p.position == Position::Head));
        assert!(positions.iter().any(|p| p.position == Position::Header));
        assert!(positions.iter().any(|p| p.position == Position::Footer));
    }

    #[test]
    fn parse_private_expands_all_positions() {
        let source = WarningSource::new("html");
        let mut warnings = Vec::new();
        let mut diag = test_diag(&source, &mut warnings);
        let positions = parse_docinfo_value("private", &mut diag);
        assert_eq!(positions.len(), 3);
        assert!(positions.iter().all(|p| p.scope == Scope::Private));
    }

    #[test]
    fn parse_granular_values() {
        let source = WarningSource::new("html");
        let mut warnings = Vec::new();
        let mut diag = test_diag(&source, &mut warnings);
        let positions = parse_docinfo_value("shared-head,private-footer", &mut diag);
        assert_eq!(positions.len(), 2);
        assert!(
            positions
                .first()
                .is_some_and(|p| p.scope == Scope::Shared && p.position == Position::Head)
        );
        assert!(
            positions
                .get(1)
                .is_some_and(|p| p.scope == Scope::Private && p.position == Position::Footer)
        );
    }

    #[test]
    fn parse_comma_separated_combination() {
        let source = WarningSource::new("html");
        let mut warnings = Vec::new();
        let mut diag = test_diag(&source, &mut warnings);
        let positions = parse_docinfo_value("shared, private-footer", &mut diag);
        assert_eq!(positions.len(), 4); // 3 shared + 1 private-footer
    }

    #[test]
    fn parse_unknown_value_ignored() {
        let source = WarningSource::new("html");
        let mut warnings = Vec::new();
        let mut diag = test_diag(&source, &mut warnings);
        let positions = parse_docinfo_value("bogus", &mut diag);
        assert_eq!(positions, []);
        assert!(
            warnings
                .first()
                .is_some_and(|warning| warning.advice().is_some())
        );
    }

    #[test]
    fn unsupported_docinfo_substitution_has_advice() -> Result<(), Box<dyn std::error::Error>> {
        let mut attributes = std::collections::HashMap::<
            std::borrow::Cow<'_, str>,
            acdc_parser::AttributeValue<'_>,
        >::new();
        attributes.insert("docinfosubs".into(), "quotes".into());
        let source = WarningSource::new("html");
        let mut warnings = Vec::new();
        let mut diag = test_diag(&source, &mut warnings);

        let attributes = acdc_parser::Options::builder()
            .with_defaults(attributes)
            .build()?
            .into_document_attributes();

        let passes = attribute_passes(&attributes, &mut diag);

        assert_eq!(passes, 0);
        assert!(
            warnings
                .first()
                .is_some_and(|warning| warning.advice().is_some())
        );
        Ok(())
    }

    #[test]
    fn docinfo_filename_shared_head() {
        assert_eq!(
            docinfo_filename(Scope::Shared, Position::Head, None),
            Some("docinfo.html".to_string())
        );
    }

    #[test]
    fn docinfo_filename_shared_header() {
        assert_eq!(
            docinfo_filename(Scope::Shared, Position::Header, None),
            Some("docinfo-header.html".to_string())
        );
    }

    #[test]
    fn docinfo_filename_shared_footer() {
        assert_eq!(
            docinfo_filename(Scope::Shared, Position::Footer, None),
            Some("docinfo-footer.html".to_string())
        );
    }

    #[test]
    fn docinfo_filename_private_head() {
        assert_eq!(
            docinfo_filename(Scope::Private, Position::Head, Some("mydoc")),
            Some("mydoc-docinfo.html".to_string())
        );
    }

    #[test]
    fn docinfo_filename_private_no_docname() {
        assert_eq!(docinfo_filename(Scope::Private, Position::Head, None), None);
    }
}
