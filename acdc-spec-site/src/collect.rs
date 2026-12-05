//! Decides which documents the site publishes.

use std::collections::{BTreeMap, BTreeSet};

use chrono::NaiveDate;

use crate::{EntryKind, Error, MergeRequest, Status, TreeEntry, Upstream, review_status};

const SDR_DIR: &str = "spec/sdrs";
const OUTLINE_PATH: &str = "spec/outline.adoc";
const PROCESS_PATH: &str = "process/sdr-process.adoc";
const GOVERNANCE_PATH: &str = "process/governance.adoc";
const REVIEW_LABEL: &str = "requires SDR";
const HOLD_LABEL: &str = "status::hold";

/// The image file extensions staged beside the SDRs, matched case-insensitively.
const IMAGE_EXTENSIONS: [&str; 7] = ["png", "jpg", "jpeg", "gif", "webp", "svg", "avif"];
const MAX_IMAGE_MIB: u64 = 2;
/// The largest image staged beside the SDRs: 2 MiB.
const MAX_IMAGE_BYTES: u64 = MAX_IMAGE_MIB * 1024 * 1024;

/// An SDR to publish, either accepted on `main` or in review in a merge request.
#[derive(Clone, Debug)]
pub struct SdrSource {
    pub path: String,
    pub stem: String,
    pub number: u32,
    pub text: String,
    pub git_ref: String,
    pub status: Status,
    pub mr: Option<MergeRequest>,
}

/// A fixed document (outline or process) read at `main`.
#[derive(Clone, Debug)]
pub struct DocSource {
    pub path: String,
    pub text: String,
    pub git_ref: String,
}

/// An image beside the SDRs, staged so that `data-uri` embeds it in the pages that show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StagedImage {
    /// Relative to `spec/sdrs/`.
    pub path: String,
    pub bytes: Vec<u8>,
}

/// A note about a source that couldn't be published.
#[derive(Clone, Debug)]
pub struct Annotation {
    pub file: String,
    pub line: Option<u32>,
    pub message: String,
}

/// Everything the site is built from.
pub struct Collected {
    pub main_sha: String,
    /// Sorted by number, then by stem.
    pub sdrs: Vec<SdrSource>,
    pub outline: DocSource,
    pub process: DocSource,
    /// The governance document, read at `main`.
    pub governance: DocSource,
    /// The images under `spec/sdrs/` on `main`.
    pub images: Vec<StagedImage>,
    /// The images each merge request adds under `spec/sdrs/`, by iid. Only a merge request with
    /// an SDR in review has an entry, and none holds a path that clashes with one of `images`.
    pub mr_images: BTreeMap<u64, Vec<StagedImage>>,
    pub annotations: Vec<Annotation>,
}

/// The SDR number of `spec/sdrs/sdr-<digits>-<rest>.adoc`; `None` for anything else.
#[must_use]
pub fn sdr_number(path: &str) -> Option<u32> {
    let name = path.strip_prefix(SDR_DIR)?.strip_prefix('/')?;
    let rest = name.strip_prefix("sdr-")?.strip_suffix(".adoc")?;
    if rest.contains('/') {
        return None;
    }
    let (digits, tail) = rest.split_once('-')?;
    if tail.is_empty() || digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

fn stem_of(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.strip_suffix(".adoc").unwrap_or(name).to_string()
}

/// The longest stem or image path segment, in bytes. Staging adds an extension and a prefix, and
/// a file system caps a name at 255 bytes.
const MAX_NAME_BYTES: usize = 128;

/// Whether the stem is safe to use in a page name and a link, and short enough to stage.
fn stem_is_supported(stem: &str) -> bool {
    stem.len() <= MAX_NAME_BYTES
        && stem
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// `stem`, or when another SDR already has it, `<stem>-mr<iid>`, with `-2`, `-3`… added until no
/// SDR has that either. A merge request can add a file literally named like another's rename.
fn unique_stem(stems: &BTreeSet<String>, stem: String, iid: u64) -> String {
    if !stems.contains(&stem) {
        return stem;
    }
    let renamed = format!("{stem}-mr{iid}");
    let mut candidate = renamed.clone();
    let mut n = 2_u32;
    while stems.contains(&candidate) {
        candidate = format!("{renamed}-{n}");
        n += 1;
    }
    candidate
}

fn unsupported_name(path: String) -> Annotation {
    Annotation {
        message: format!("skipped {path}: unsupported file name"),
        file: path,
        line: None,
    }
}

fn read_doc(upstream: &dyn Upstream, path: &str, git_ref: &str) -> Result<DocSource, Error> {
    Ok(DocSource {
        path: path.to_string(),
        text: upstream.file(path, git_ref)?,
        git_ref: git_ref.to_string(),
    })
}

/// The files the merge request adds, or `None` after noting why they can't be listed.
fn new_files_or_note(
    upstream: &dyn Upstream,
    mr: &MergeRequest,
    annotations: &mut Vec<Annotation>,
) -> Option<Vec<String>> {
    match upstream.new_files(mr.iid) {
        Ok(files) => Some(files),
        Err(err) => {
            annotations.push(Annotation {
                file: mr.web_url.clone(),
                line: None,
                message: format!("skipped !{}: cannot list its new files: {err}", mr.iid),
            });
            None
        }
    }
}

/// Whether the last `.`-separated part of `name` is `extension`, in any letter case.
fn has_extension(name: &str, extension: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, last)| last.eq_ignore_ascii_case(extension))
}

/// Whether `path` names an image: its file name ends in one of [`IMAGE_EXTENSIONS`].
fn is_image(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    IMAGE_EXTENSIONS
        .iter()
        .any(|extension| has_extension(name, extension))
}

/// Whether a path segment passes the stem check and isn't empty, `.`, `..` or an option.
fn segment_is_supported(segment: &str) -> bool {
    stem_is_supported(segment) && !matches!(segment, "" | "." | "..") && !segment.starts_with('-')
}

/// Whether an image path, relative to `spec/sdrs/`, is safe to stage. A folder can't end in
/// `.adoc` either, so an image never takes the place of a staged page source.
fn image_path_is_supported(relative: &str) -> bool {
    let mut segments = relative.rsplit('/');
    segments.next().is_some_and(segment_is_supported)
        && segments.all(|folder| segment_is_supported(folder) && !has_extension(folder, "adoc"))
}

/// Why the image `entry` at `relative` can't be staged, if it can't.
fn image_problem(entry: &TreeEntry, relative: &str) -> Option<String> {
    if !image_path_is_supported(relative) {
        return Some("unsupported file name".to_string());
    }
    let not_regular = match entry.kind {
        EntryKind::Regular => None,
        EntryKind::Symlink => Some("a symlink"),
        EntryKind::Submodule => Some("a submodule"),
        EntryKind::Other => Some("an unknown kind of entry"),
    };
    if let Some(what) = not_regular {
        return Some(format!("{what}, not a regular file"));
    }
    match entry.size {
        Some(size) if size <= MAX_IMAGE_BYTES => None,
        Some(_) => Some(format!("larger than {MAX_IMAGE_MIB} MiB")),
        None => Some("its size is unknown".to_string()),
    }
}

/// Whether `path` lies inside the folder `folder`.
fn is_inside(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder)
        .is_some_and(|rest| rest.starts_with('/'))
}

/// The image of `main_images` that `relative` would replace, sit inside or hold, if any.
fn clash<'a>(main_images: &'a [StagedImage], relative: &str) -> Option<&'a str> {
    main_images
        .iter()
        .map(|image| image.path.as_str())
        .find(|main| *main == relative || is_inside(relative, main) || is_inside(main, relative))
}

/// Where images are read from.
struct ImageSource<'a> {
    git_ref: &'a str,
    /// How a warning names the source: `on main` or `from !<iid>`.
    label: String,
}

/// Reads the images among `entries`. An image that's odd or clashes with one of `main_images`
/// is skipped with a warning; a file that isn't an image is left out silently.
fn read_images(
    upstream: &dyn Upstream,
    entries: Vec<TreeEntry>,
    source: &ImageSource<'_>,
    main_images: &[StagedImage],
    annotations: &mut Vec<Annotation>,
) -> Vec<StagedImage> {
    let mut images = Vec::new();
    for entry in entries {
        let Some(relative) = entry
            .path
            .strip_prefix(SDR_DIR)
            .and_then(|rest| rest.strip_prefix('/'))
        else {
            continue;
        };
        if !is_image(relative) {
            continue;
        }
        let problem = image_problem(&entry, relative).or_else(|| {
            clash(main_images, relative).map(|main| format!("main has {SDR_DIR}/{main}"))
        });
        let read = match problem {
            Some(problem) => Err(problem),
            None => upstream
                .blob(&entry.path, source.git_ref)
                .map_err(|err| err.to_string()),
        };
        match read {
            Ok(bytes) => images.push(StagedImage {
                path: relative.to_string(),
                bytes,
            }),
            Err(reason) => annotations.push(Annotation {
                message: format!("skipped {} {}: {reason}", entry.path, source.label),
                file: entry.path,
                line: None,
            }),
        }
    }
    images
}

/// The images `mr` adds under `spec/sdrs/`, without those that clash with `main_images`.
fn added_images(
    upstream: &dyn Upstream,
    mr: &MergeRequest,
    new_files: &[String],
    main_images: &[StagedImage],
    annotations: &mut Vec<Annotation>,
) -> Vec<StagedImage> {
    let added: BTreeSet<&str> = new_files
        .iter()
        .map(String::as_str)
        .filter(|path| is_image(path))
        .collect();
    if added.is_empty() {
        return Vec::new();
    }
    let entries = match upstream.tree(&mr.sha, SDR_DIR, &|path| added.contains(path)) {
        Ok(entries) => entries,
        Err(err) => {
            annotations.push(Annotation {
                file: mr.web_url.clone(),
                line: None,
                message: format!("skipped the images of !{}: {err}", mr.iid),
            });
            return Vec::new();
        }
    };
    let source = ImageSource {
        git_ref: &mr.sha,
        label: format!("from !{}", mr.iid),
    };
    read_images(upstream, entries, &source, main_images, annotations)
}

/// The accepted SDRs on `main`, and the path of every numbered SDR there, read or not.
fn accepted_sdrs(
    upstream: &dyn Upstream,
    main_sha: &str,
    annotations: &mut Vec<Annotation>,
) -> Result<(Vec<SdrSource>, BTreeSet<String>), Error> {
    let mut sdrs = Vec::new();
    let mut paths = BTreeSet::new();
    for path in upstream.list_dir(SDR_DIR)? {
        let Some(number) = sdr_number(&path) else {
            continue;
        };
        if !stem_is_supported(&stem_of(&path)) {
            annotations.push(unsupported_name(path));
            continue;
        }
        let fetched = upstream
            .added_on(&path)
            .and_then(|merged_on| Ok((merged_on, upstream.file(&path, main_sha)?)));
        paths.insert(path.clone());
        match fetched {
            Ok((merged_on, text)) => sdrs.push(SdrSource {
                stem: stem_of(&path),
                path,
                number,
                text,
                git_ref: main_sha.to_string(),
                status: Status::Accepted { merged_on },
                mr: None,
            }),
            Err(err) => annotations.push(Annotation {
                message: format!("skipped {path} on main: {err}"),
                file: path,
                line: None,
            }),
        }
    }
    Ok((sdrs, paths))
}

/// Whether `mr` asks for an SDR review and isn't on hold.
fn is_up_for_review(mr: &MergeRequest) -> bool {
    mr.labels.iter().any(|l| l == REVIEW_LABEL) && !mr.labels.iter().any(|l| l == HOLD_LABEL)
}

/// The SDRs among `new_files`, each with a stem that isn't in `stems` yet; their stems join it.
fn in_review_sdrs(
    upstream: &dyn Upstream,
    mr: &MergeRequest,
    new_files: &[String],
    accepted_paths: &BTreeSet<String>,
    stems: &mut BTreeSet<String>,
    today: NaiveDate,
    annotations: &mut Vec<Annotation>,
) -> Vec<SdrSource> {
    let mut sdrs = Vec::new();
    for path in new_files {
        let Some(number) = sdr_number(path) else {
            continue;
        };
        if accepted_paths.contains(path) {
            continue;
        }
        if !stem_is_supported(&stem_of(path)) {
            annotations.push(unsupported_name(path.clone()));
            continue;
        }
        let text = match upstream.file(path, &mr.sha) {
            Ok(text) => text,
            Err(err) => {
                annotations.push(Annotation {
                    message: format!("skipped {path} from !{}: {err}", mr.iid),
                    file: path.clone(),
                    line: None,
                });
                continue;
            }
        };
        let stem = unique_stem(stems, stem_of(path), mr.iid);
        stems.insert(stem.clone());
        sdrs.push(SdrSource {
            path: path.clone(),
            stem,
            number,
            text,
            git_ref: mr.sha.clone(),
            status: review_status(mr, today),
            mr: Some(mr.clone()),
        });
    }
    sdrs
}

/// Collects the accepted SDRs, the in-review SDRs, the images beside them, the outline and the
/// process doc.
///
/// # Errors
/// Fails when the merge request list, the `main` head, the outline, the process doc, the
/// governance doc or the files under `spec/sdrs/` on `main` can't be read. A failure on a single
/// SDR or image becomes an [`Annotation`] instead.
pub fn collect(upstream: &dyn Upstream, today: NaiveDate) -> Result<Collected, Error> {
    let mut mrs = upstream.open_merge_requests()?;
    let main_sha = upstream.main_head()?;
    let [outline, process, governance] = [OUTLINE_PATH, PROCESS_PATH, GOVERNANCE_PATH]
        .map(|path| read_doc(upstream, path, &main_sha));
    let (outline, process, governance) = (outline?, process?, governance?);

    let mut annotations = Vec::new();
    let (mut sdrs, accepted_paths) = accepted_sdrs(upstream, &main_sha, &mut annotations)?;
    let main_source = ImageSource {
        git_ref: &main_sha,
        label: "on main".to_string(),
    };
    let images = read_images(
        upstream,
        upstream.tree(&main_sha, SDR_DIR, &is_image)?,
        &main_source,
        &[],
        &mut annotations,
    );

    let mut stems: BTreeSet<String> = sdrs.iter().map(|sdr| sdr.stem.clone()).collect();
    let mut mr_images = BTreeMap::new();
    mrs.sort_by_key(|mr| mr.iid);
    for mr in mrs.iter().filter(|mr| is_up_for_review(mr)) {
        let Some(new_files) = new_files_or_note(upstream, mr, &mut annotations) else {
            continue;
        };
        let added = in_review_sdrs(
            upstream,
            mr,
            &new_files,
            &accepted_paths,
            &mut stems,
            today,
            &mut annotations,
        );
        // A merge request without an SDR in review stages nothing, not even its images.
        if added.is_empty() {
            continue;
        }
        sdrs.extend(added);
        let own = added_images(upstream, mr, &new_files, &images, &mut annotations);
        if !own.is_empty() {
            mr_images.insert(mr.iid, own);
        }
    }

    sdrs.sort_by(|a, b| (a.number, &a.stem).cmp(&(b.number, &b.stem)));
    Ok(Collected {
        main_sha,
        sdrs,
        outline,
        process,
        governance,
        images,
        mr_images,
        annotations,
    })
}

#[cfg(test)]
mod tests {
    use super::{image_path_is_supported, is_image};

    #[test]
    fn image_paths_keep_to_safe_segments() {
        for supported in ["a.png", "sdr-001/figure.svg", "a/b/c_d.e.PNG"] {
            assert!(image_path_is_supported(supported), "{supported}");
        }
        for unsupported in [
            "",
            "/a.png",
            "a//b.png",
            "a/",
            "./a.png",
            "a/./b.png",
            "../a.png",
            "a/../b.png",
            "..",
            "-a.png",
            "a/-b/c.png",
            "a b.png",
            "caf\u{e9}.png",
            "a\\b.png",
            "index.adoc/a.png",
            "x/sdr-001-a.adoc/b.png",
            "INDEX.ADOC/a.png",
        ] {
            assert!(!image_path_is_supported(unsupported), "{unsupported}");
        }
    }

    #[test]
    fn images_are_known_by_their_extension_in_any_case() {
        for image in [
            "a.png", "a.JPG", "b/c.jpeg", "d.Gif", "e.webp", "f.svg", "g.AVIF",
        ] {
            assert!(is_image(image), "{image}");
        }
        for other in [
            "a.sh",
            "a.html",
            "a.png.sh",
            "a.png/b.txt",
            "png",
            "a.svgz",
            "a.",
        ] {
            assert!(!is_image(other), "{other}");
        }
    }
}
