use std::{
    fs::{self, File},
    io::{self, Cursor, Read, Write},
    path::{Path, PathBuf},
};

use flate2::read::GzDecoder;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use zed_extension_api::{
    self as zed, Architecture, LanguageServerInstallationStatus as Status, Os, Result,
    http_client::{HttpMethod, HttpRequest},
    serde_json,
};

use crate::INSTALL_HINT;

const MAX_ARCHIVE: usize = 64 * 1024 * 1024;
const MAX_BINARY: u64 = 128 * 1024 * 1024;

pub(super) fn server(id: &zed::LanguageServerId, release: &mut Option<Asset>) -> Result<String> {
    let status = |status| zed::set_language_server_installation_status(id, &status);
    let result = (|| {
        let (os, arch) = zed::current_platform();
        let target = release_target(os, arch)?;
        let dir = PathBuf::from(format!("acdc-lsp-{target}"));
        let latest = if let Some(asset) = release {
            Ok(&*asset)
        } else {
            status(Status::CheckingForUpdate);
            latest_asset(target, release_page).map(|asset| &*release.insert(asset))
        };
        let path = resolve(
            &dir,
            target,
            latest,
            |url| {
                status(Status::Downloading);
                download_archive(url)
            },
            |path| zed::make_file_executable(&path.to_string_lossy()),
        )?;
        Ok(path.to_string_lossy().into_owned())
    })()
    .map_err(|error: String| format!("Cannot install acdc-lsp: {error}. {INSTALL_HINT}"));
    status(match &result {
        Ok(_) => Status::None,
        Err(error) => Status::Failed(error.clone()),
    });
    result
}

fn release_target(os: Os, arch: Architecture) -> Result<&'static str> {
    match (os, arch) {
        (Os::Mac, Architecture::Aarch64) => Ok("aarch64-apple-darwin"),
        (Os::Mac, Architecture::X8664) => Ok("x86_64-apple-darwin"),
        (Os::Linux, Architecture::Aarch64) => Ok("aarch64-unknown-linux-gnu"),
        (Os::Linux, Architecture::X8664) => Ok("x86_64-unknown-linux-gnu"),
        (Os::Windows, Architecture::X8664) => Ok("x86_64-pc-windows-msvc"),
        _ => Err(format!("no release for {os:?}/{arch:?}")),
    }
}

fn download_archive(url: &str) -> Result<Vec<u8>> {
    let nonce = getrandom::u64().map_err(|e| e.to_string())?;
    let path = format!("acdc-lsp-{nonce}.download");
    // Ask Zed to enforce its download permissions but leave the archive intact for verification.
    let result =
        zed::download_file(url, &path, zed::DownloadedFileType::Uncompressed).and_then(|()| {
            let file = File::open(&path).map_err(|e| e.to_string())?;
            let mut bytes = Vec::new();
            file.take(MAX_ARCHIVE as u64 + 1)
                .read_to_end(&mut bytes)
                .map_err(|e| e.to_string())?;
            if bytes.len() > MAX_ARCHIVE {
                return Err(format!("archive exceeds {MAX_ARCHIVE} bytes"));
            }
            Ok(bytes)
        });
    let _ = fs::remove_file(path);
    result
}

fn release_page(url: &str) -> Result<Vec<u8>> {
    const LIMIT: usize = 8 * 1024 * 1024;
    let stream = HttpRequest::builder()
        .method(HttpMethod::Get)
        .url(url)
        .header("User-Agent", "zed-acdc-lsp")
        .build()?
        .fetch_stream()?;
    let mut bytes = Vec::new();
    while let Some(chunk) = stream.next_chunk()? {
        if chunk.len() > LIMIT - bytes.len() {
            return Err(format!("response from {url} exceeds {LIMIT} bytes"));
        }
        bytes.extend(chunk);
    }
    Ok(bytes)
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<ReleaseAsset>,
}

#[derive(Deserialize)]
struct ReleaseAsset {
    name: String,
    digest: Option<String>,
}

pub(super) struct Asset {
    url: String,
    sha256: String,
}

fn latest_asset(target: &str, mut get: impl FnMut(&str) -> Result<Vec<u8>>) -> Result<Asset> {
    let suffix = if target.ends_with("-windows-msvc") {
        "zip"
    } else {
        "tar.gz"
    };
    let name = format!("acdc-lsp-{target}.{suffix}");
    // The repository publishes several crates, so /releases/latest can select another binary.
    for page in 1..=10 {
        let url =
            format!("https://api.github.com/repos/nlopes/acdc/releases?per_page=100&page={page}");
        let bytes = get(&url)?;
        let releases: Vec<Release> = serde_json::from_slice(&bytes)
            .map_err(|e| format!("invalid GitHub releases response: {e}"))?;
        let last = releases.len() < 100;
        for release in releases {
            let tag = release.tag_name;
            if release.draft
                || release.prerelease
                || !tag.starts_with("acdc-lsp-v")
                || !tag
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'.'))
            {
                continue;
            }
            if let Some(asset) = release.assets.iter().find(|asset| asset.name == name) {
                let sha256 = asset
                    .digest
                    .as_deref()
                    .and_then(|d| d.strip_prefix("sha256:"))
                    .filter(|s| valid_hash(s))
                    .ok_or_else(|| format!("missing or invalid SHA-256 for {tag}/{name}"))?;
                return Ok(Asset {
                    url: format!("https://github.com/nlopes/acdc/releases/download/{tag}/{name}"),
                    sha256: sha256.to_ascii_lowercase(),
                });
            }
        }
        if last {
            break;
        }
    }
    Err(format!("no stable release contains {name}"))
}

fn valid_hash(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|c| c.is_ascii_hexdigit())
}

fn binary_path(dir: &Path, target: &str, hash: &str) -> PathBuf {
    let suffix = if target.ends_with("-windows-msvc") {
        ".exe"
    } else {
        ""
    };
    dir.join(format!("acdc-lsp-{hash}{suffix}"))
}

// The record binds the release archive digest to the executable digest for offline checks.
fn cached(dir: &Path, target: &str) -> Option<(String, PathBuf)> {
    let record = dir.join("current");
    let metadata = record.symlink_metadata().ok()?;
    if !metadata.is_file() || metadata.len() != 129 {
        return None;
    }
    let record = fs::read_to_string(record).ok()?;
    let (archive, binary) = record.split_once(' ')?;
    if !valid_hash(archive) || !valid_hash(binary) {
        return None;
    }
    let path = binary_path(dir, target, archive);
    let metadata = path.symlink_metadata().ok()?;
    if !metadata.is_file() {
        return None;
    }
    let actual = copy_and_hash(File::open(&path).ok()?, metadata.len(), io::sink()).ok()?;
    (actual == binary).then(|| (archive.to_owned(), path))
}

fn resolve(
    dir: &Path,
    target: &str,
    latest: Result<&Asset>,
    download: impl FnOnce(&str) -> Result<Vec<u8>>,
    make_executable: impl FnOnce(&Path) -> Result<()>,
) -> Result<PathBuf> {
    let cache = cached(dir, target);
    let asset = match latest {
        Ok(asset) => asset,
        Err(error) => return cache.map(|(_, path)| path).ok_or(error),
    };
    if let Some((hash, path)) = &cache
        && hash == &asset.sha256
    {
        return Ok(path.clone());
    }
    let bytes = match download(&asset.url) {
        Ok(bytes) => bytes,
        Err(error) => return cache.map(|(_, path)| path).ok_or(error),
    };
    if hex::encode(Sha256::digest(&bytes)) != asset.sha256 {
        return Err(format!("SHA-256 mismatch for {}", asset.url));
    }
    let path = binary_path(dir, target, &asset.sha256);
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let binary = atomic_write(&path, |out| extract(target, &bytes, out))
        .map_err(|e| format!("cannot unpack {}: {e}", asset.url))?;
    make_executable(&path)?;
    // Publish the cache record only after the complete executable is in place.
    atomic_write(&dir.join("current"), |mut out| {
        write!(out, "{} {binary}", asset.sha256)
    })
    .map_err(|e| format!("cannot save cache record: {e}"))?;
    if let Some((_, old)) = cache {
        let _ = fs::remove_file(old);
    }
    Ok(path)
}

fn atomic_write<T>(path: &Path, write: impl FnOnce(File) -> io::Result<T>) -> io::Result<T> {
    let temp = path.with_extension(format!(
        "{}.tmp",
        getrandom::u64().map_err(io::Error::other)?
    ));
    let file = File::create_new(&temp)?;
    let result = write(file).and_then(|value| {
        fs::rename(&temp, path)?;
        Ok(value)
    });
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

fn extract(target: &str, bytes: &[u8], out: File) -> io::Result<String> {
    let name = format!("acdc-lsp-{target}/acdc-lsp");
    if target.ends_with("-windows-msvc") {
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes))?;
        let mut entry = archive.by_name(&format!("{name}.exe"))?;
        if entry.is_file() {
            let size = entry.size();
            return copy_and_hash(&mut entry, size, out);
        }
    } else {
        let mut archive = tar::Archive::new(GzDecoder::new(bytes).take(MAX_BINARY + 1024 * 1024));
        for entry in archive.entries()? {
            let mut entry = entry?;
            if entry.header().entry_type().is_file() && entry.path_bytes() == name.as_bytes() {
                let size = entry.size();
                return copy_and_hash(&mut entry, size, out);
            }
        }
    }
    Err(io::Error::other(
        "archive lacks the expected acdc-lsp executable",
    ))
}

fn copy_and_hash(mut input: impl Read, size: u64, mut output: impl Write) -> io::Result<String> {
    if !(1..=MAX_BINARY).contains(&size) {
        return Err(io::Error::other("invalid acdc-lsp size"));
    }
    let mut hash = Sha256::new();
    let mut total = 0;
    let mut buf = [0; 16 * 1024];
    loop {
        let n = input.read(&mut buf)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > size {
            return Err(io::Error::other("acdc-lsp is too large"));
        }
        hash.update(&buf[..n]);
        output.write_all(&buf[..n])?;
    }
    if total != size {
        return Err(io::Error::other("truncated acdc-lsp executable"));
    }
    Ok(hex::encode(hash.finalize()))
}

#[cfg(test)]
mod tests;
