use super::*;
use flate2::{Compression, write::GzEncoder};
use serde_json::json;
use tempfile::tempdir;
use zip::write::SimpleFileOptions;

const MAC: &str = "aarch64-apple-darwin";
const WINDOWS: &str = "x86_64-pc-windows-msvc";

fn tarball(name: &str, contents: &[u8]) -> Vec<u8> {
    let mut tar = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));
    let mut header = tar::Header::new_gnu();
    header.set_size(contents.len() as u64);
    tar.append_data(&mut header, name, contents).unwrap();
    tar.into_inner().unwrap().finish().unwrap()
}

fn asset(bytes: &[u8]) -> Asset {
    Asset {
        url: "test".into(),
        sha256: hex::encode(Sha256::digest(bytes)),
    }
}

fn resolve(
    dir: &Path,
    target: &str,
    latest: Result<&Asset>,
    download: impl FnOnce(&str) -> Result<Vec<u8>>,
) -> Result<PathBuf> {
    super::resolve(dir, target, latest, download, |path| {
        assert!(path.is_file());
        Ok(())
    })
}

fn no_download(_: &str) -> Result<Vec<u8>> {
    panic!("unexpected download")
}

#[test]
fn selects_stable_server_asset_across_release_pages() {
    let digest = "ab".repeat(32);
    let release = json!({
        "tag_name": "acdc-lsp-v0.4.4", "draft": false, "prerelease": false,
        "assets": [
            {"name": format!("acdc-lsp-{MAC}.sha256")},
            {"name": format!("acdc-lsp-{MAC}.tar.gz"), "digest": format!("sha256:{digest}")}
        ]
    });
    let mut other = release.clone();
    other["tag_name"] = json!("acdc-cli-v1");
    let mut draft = release.clone();
    draft["draft"] = json!(true);
    draft["tag_name"] = json!("acdc-lsp-v0.5.0");
    let mut preview = release.clone();
    preview["prerelease"] = json!(true);
    preview["tag_name"] = json!("acdc-lsp-v0.5.0-rc");
    let selected = latest_asset(MAC, |url| {
        let page = if url.ends_with("&page=1") {
            vec![other.clone(); 100]
        } else {
            assert!(url.ends_with("&page=2"));
            vec![draft.clone(), preview.clone(), release.clone()]
        };
        Ok(serde_json::to_vec(&page).unwrap())
    })
    .unwrap();
    assert_eq!(
        selected.url,
        "https://github.com/nlopes/acdc/releases/download/acdc-lsp-v0.4.4/acdc-lsp-aarch64-apple-darwin.tar.gz"
    );
    assert_eq!(selected.sha256, digest);
}

#[test]
fn requires_a_valid_sha256_for_the_matching_asset() {
    for digest in [
        None,
        Some("sha256:123"),
        Some(&format!("sha256:{}", "z".repeat(64))),
    ] {
        let releases = json!([{
            "tag_name":"acdc-lsp-v1", "draft":false, "prerelease":false,
            "assets":[{"name": format!("acdc-lsp-{WINDOWS}.zip"), "digest": digest}]
        }]);
        let error = latest_asset(WINDOWS, |_| Ok(releases.to_string().into_bytes()))
            .err()
            .unwrap();
        assert!(error.contains("SHA-256"));
    }
    assert!(release_target(Os::Windows, Architecture::Aarch64).is_err());
}

#[test]
fn extracts_only_the_windows_executable() {
    let dir = tempdir().unwrap();
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file("other", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(b"ignore").unwrap();
    zip.start_file(
        format!("acdc-lsp-{WINDOWS}/acdc-lsp.exe"),
        SimpleFileOptions::default(),
    )
    .unwrap();
    zip.write_all(b"server").unwrap();
    let bytes = zip.finish().unwrap().into_inner();
    let path = resolve(dir.path(), WINDOWS, Ok(&asset(&bytes)), |_| Ok(bytes)).unwrap();
    assert_eq!(path.extension().unwrap(), "exe");
    assert_eq!(fs::read(path).unwrap(), b"server");
    assert!(!dir.path().join("other").exists());
}

#[test]
fn cache_survives_restarts_and_network_failure_but_rejects_modified_binaries() {
    let dir = tempdir().unwrap();
    let dir = dir.path();
    let bytes = tarball(&format!("acdc-lsp-{MAC}/acdc-lsp"), b"server");
    let release = asset(&bytes);
    let path = resolve(dir, MAC, Ok(&release), |_| Ok(bytes.clone())).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"server");
    assert_eq!(resolve(dir, MAC, Ok(&release), no_download).unwrap(), path);
    assert_eq!(
        resolve(dir, MAC, Err("offline".into()), no_download).unwrap(),
        path
    );
    assert_eq!(
        resolve(dir, MAC, Ok(&asset(b"update")), |_| Err("offline".into())).unwrap(),
        path
    );

    fs::write(&path, "broken").unwrap();
    assert!(resolve(dir, MAC, Err("offline".into()), no_download).is_err());
    resolve(dir, MAC, Ok(&release), |_| Ok(bytes)).unwrap();
    assert_eq!(fs::read(path).unwrap(), b"server");
}

#[test]
fn checks_digest_before_extraction_and_keeps_previous_install_on_failure() {
    let dir = tempdir().unwrap();
    let dir = dir.path();
    let name = format!("acdc-lsp-{MAC}/acdc-lsp");
    let bytes = tarball(&name, b"old");
    let old = resolve(dir, MAC, Ok(&asset(&bytes)), |_| Ok(bytes)).unwrap();
    let update = tarball(&name, b"new");
    let error = resolve(dir, MAC, Ok(&asset(&update)), |_| {
        Ok(b"invalid archive".to_vec())
    })
    .unwrap_err();
    assert!(error.contains("SHA-256 mismatch"));
    for invalid in [
        tarball("other/acdc-lsp", b"wrong"),
        tarball(&name, b""),
        vec![0],
    ] {
        assert!(resolve(dir, MAC, Ok(&asset(&invalid)), |_| Ok(invalid)).is_err());
    }
    assert_eq!(fs::read_dir(dir).unwrap().count(), 2);
    assert_eq!(
        resolve(dir, MAC, Err("offline".into()), no_download).unwrap(),
        old
    );
    assert_eq!(fs::read(&old).unwrap(), b"old");
    let err = super::resolve(
        dir,
        MAC,
        Ok(&asset(&update)),
        |_| Ok(update.clone()),
        |_| Err("permission denied".into()),
    )
    .unwrap_err();
    assert_eq!(err, "permission denied");
    assert_eq!(
        resolve(dir, MAC, Err("offline".into()), no_download).unwrap(),
        old
    );
    let new = resolve(dir, MAC, Ok(&asset(&update)), |_| Ok(update)).unwrap();
    assert_ne!(new, old);
    assert_eq!(fs::read(new).unwrap(), b"new");
    assert!(!old.exists());
}

#[test]
#[ignore = "requires downloaded GitHub release assets"]
fn published_release_installs_on_all_targets() {
    let source = PathBuf::from(std::env::var_os("ZED_RELEASE_DIR").unwrap());
    let releases = fs::read(source.join("releases.json")).unwrap();
    let cache = tempdir().unwrap();
    for (os, arch) in [
        (Os::Mac, Architecture::Aarch64),
        (Os::Mac, Architecture::X8664),
        (Os::Linux, Architecture::Aarch64),
        (Os::Linux, Architecture::X8664),
        (Os::Windows, Architecture::X8664),
    ] {
        let target = release_target(os, arch).unwrap();
        let asset = latest_asset(target, |_| Ok(releases.clone())).unwrap();
        let dir = cache.path().join(target);
        let path = resolve(&dir, target, Ok(&asset), |url| {
            let name = url.rsplit_once('/').unwrap().1;
            fs::read(source.join(name)).map_err(|e| format!("{name}: {e}"))
        })
        .unwrap();
        assert_eq!(
            resolve(&dir, target, Err("offline".into()), no_download).unwrap(),
            path
        );
    }
}
