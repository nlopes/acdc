//! Locate and read image bytes under the caller's access policy.
//!
//! The rules match the HTML converter's images: `data:` URIs always display,
//! `secure` safe mode reads nothing else, `safe` and stricter modes confine
//! local files to the document directory, and remote URLs need the
//! caller-supplied `allow-uri-read` attribute.

use std::{
    borrow::Cow,
    io::Read,
    path::{Path, PathBuf},
};

use acdc_converters_core::media::is_data_uri;
use acdc_parser::SafeMode;
use base64::{Engine as _, engine::general_purpose::STANDARD};

/// The largest encoded image read from any source.
const MAX_IMAGE_BYTES: u64 = 20 * 1024 * 1024;

/// What the caller allows the converter to read.
pub(super) struct Access<'a> {
    pub(super) base_dir: &'a Path,
    pub(super) safe_mode: SafeMode,
    pub(super) allow_uri_read: bool,
}

/// Where an image's bytes come from.
pub(super) enum Location<'t> {
    File(PathBuf),
    Data(&'t str),
    Remote(&'t str),
}

impl Location<'_> {
    /// A key that identifies the same bytes across documents.
    pub(super) fn key(&self) -> Cow<'_, str> {
        match self {
            Self::File(path) => path.to_string_lossy(),
            Self::Data(target) | Self::Remote(target) => Cow::Borrowed(target),
        }
    }

    pub(super) fn read(&self) -> Result<Vec<u8>, String> {
        match self {
            Self::File(path) => {
                let file = std::fs::File::open(path).map_err(|error| error.to_string())?;
                read_capped(file)
            }
            Self::Data(target) => decode_data_uri(target),
            Self::Remote(target) => read_remote(target),
        }
    }
}

/// Find an image's bytes without reading them.
///
/// Returns `Ok(None)` when the policy does not allow reading the target. The
/// caller shows the alternative text without a warning in that case, as the
/// HTML converter links a remote image it may not embed.
pub(super) fn locate<'t>(
    target: &'t str,
    access: &Access<'_>,
) -> Result<Option<Location<'t>>, String> {
    if is_data_uri(target) {
        return Ok(Some(Location::Data(target)));
    }
    if access.safe_mode >= SafeMode::Secure {
        return Ok(None);
    }
    if target.starts_with("https://") || target.starts_with("http://") {
        return Ok(access.allow_uri_read.then_some(Location::Remote(target)));
    }
    let path = if target.starts_with("file:") {
        file_url_path(target)?
    } else if target.contains("://") || target.starts_with("//") {
        return Err("unsupported image source".into());
    } else {
        let decoded = percent_encoding::percent_decode_str(target)
            .decode_utf8()
            .map_err(|error| error.to_string())?;
        access.base_dir.join(decoded.as_ref())
    };
    let path = path.canonicalize().map_err(|error| error.to_string())?;
    if access.safe_mode >= SafeMode::Safe {
        let base = access
            .base_dir
            .canonicalize()
            .map_err(|error| error.to_string())?;
        if !path.starts_with(base) {
            return Err("the image is outside the source document directory".into());
        }
    }
    if !path
        .metadata()
        .map_err(|error| error.to_string())?
        .is_file()
    {
        return Err("the image source is not a regular file".into());
    }
    Ok(Some(Location::File(path)))
}

fn read_capped(reader: impl Read) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    reader
        .take(MAX_IMAGE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > MAX_IMAGE_BYTES {
        return Err("the image exceeds the 20 MiB limit".into());
    }
    Ok(bytes)
}

/// Decode a `data:` URI's payload, either base64 or percent-encoded.
fn decode_data_uri(target: &str) -> Result<Vec<u8>, String> {
    let (header, payload) = target
        .get("data:".len()..)
        .and_then(|rest| rest.split_once(','))
        .ok_or("the data URI has no payload")?;
    let bytes = if header
        .rsplit_once(';')
        .is_some_and(|(_, encoding)| encoding.eq_ignore_ascii_case("base64"))
    {
        let payload: String = payload.chars().filter(|c| !c.is_whitespace()).collect();
        STANDARD
            .decode(payload)
            .map_err(|error| format!("invalid base64 data: {error}"))?
    } else {
        percent_encoding::percent_decode_str(payload).collect()
    };
    read_capped(bytes.as_slice())
}

#[cfg(feature = "network")]
fn read_remote(target: &str) -> Result<Vec<u8>, String> {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(10)))
        .build();
    let mut response = ureq::Agent::new_with_config(config)
        .get(target)
        .call()
        .map_err(|error| error.to_string())?;
    read_capped(response.body_mut().as_reader())
}

#[cfg(not(feature = "network"))]
fn read_remote(_target: &str) -> Result<Vec<u8>, String> {
    Err("remote images require the network feature".into())
}

// Match the targets where url exposes Url::to_file_path.
#[cfg(any(
    unix,
    windows,
    target_os = "redox",
    target_os = "wasi",
    target_os = "hermit"
))]
fn file_url_path(target: &str) -> Result<PathBuf, String> {
    url::Url::parse(target)
        .map_err(|error| error.to_string())?
        .to_file_path()
        .map_err(|()| "not a local file URL".into())
}

#[cfg(not(any(
    unix,
    windows,
    target_os = "redox",
    target_os = "wasi",
    target_os = "hermit"
)))]
fn file_url_path(_target: &str) -> Result<PathBuf, String> {
    Err("local file URLs are not supported on this platform".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn access(base_dir: &Path, safe_mode: SafeMode, allow_uri_read: bool) -> Access<'_> {
        Access {
            base_dir,
            safe_mode,
            allow_uri_read,
        }
    }

    fn read(target: &str, access: &Access<'_>) -> Result<Option<Vec<u8>>, String> {
        locate(target, access)?
            .map(|location| location.read())
            .transpose()
    }

    #[test]
    fn reads_percent_encoded_paths_relative_to_the_document() -> TestResult {
        let dir = tempfile::tempdir()?;
        std::fs::write(dir.path().join("my image.png"), b"bytes")?;
        let access = access(dir.path(), SafeMode::Safe, false);
        assert_eq!(read("my%20image.png", &access)?, Some(b"bytes".to_vec()));
        Ok(())
    }

    #[test]
    fn safe_mode_confines_files_to_the_document_directory() -> TestResult {
        let outer = tempfile::tempdir()?;
        let docs = outer.path().join("docs");
        std::fs::create_dir(&docs)?;
        std::fs::write(outer.path().join("secret.png"), b"secret")?;

        assert!(read("../secret.png", &access(&docs, SafeMode::Safe, false)).is_err());
        assert_eq!(
            read("../secret.png", &access(&docs, SafeMode::Unsafe, false))?,
            Some(b"secret".to_vec())
        );
        assert_eq!(
            read("../secret.png", &access(&docs, SafeMode::Secure, false))?,
            None
        );
        Ok(())
    }

    #[test]
    fn remote_images_need_allow_uri_read() -> TestResult {
        let here = Path::new(".");
        assert!(
            locate(
                "https://example.org/a.png",
                &access(here, SafeMode::Unsafe, false)
            )?
            .is_none()
        );
        assert!(matches!(
            locate(
                "https://example.org/a.png",
                &access(here, SafeMode::Unsafe, true)
            )?,
            Some(Location::Remote(_))
        ));
        Ok(())
    }

    #[test]
    fn decodes_data_uris() -> TestResult {
        let here = Path::new(".");
        let access = access(here, SafeMode::Secure, false);
        assert_eq!(
            read("data:image/png;base64,cG5n", &access)?,
            Some(b"png".to_vec())
        );
        assert_eq!(
            read("data:image/svg+xml,%3Csvg%2F%3E", &access)?,
            Some(b"<svg/>".to_vec())
        );
        assert!(read("data:image/png;base64", &access).is_err());
        Ok(())
    }
}
