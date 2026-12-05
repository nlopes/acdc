//! In-memory [`Upstream`] shared by the integration tests.
#![allow(dead_code, unreachable_pub, clippy::expect_used, clippy::panic)]

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

pub mod git;

use acdc_spec_site::{Author, EntryKind, Error, MergeRequest, TreeEntry, Upstream};
use chrono::NaiveDate;

pub const MAIN_SHA: &str = "mainsha";

/// The date reported for files added through [`FakeUpstream::with_main_file`].
#[must_use]
pub fn default_added_on() -> NaiveDate {
    NaiveDate::from_ymd_opt(2025, 1, 2).expect("valid date")
}

/// A merge request with head commit `sha<iid>` and the given labels.
#[must_use]
pub fn mr(iid: u64, labels: &[&str]) -> MergeRequest {
    MergeRequest {
        iid,
        title: format!("MR {iid}"),
        description: None,
        draft: false,
        labels: labels.iter().map(|l| (*l).to_string()).collect(),
        merge_after: None,
        blocking_discussions_resolved: true,
        author: Author {
            name: "Author".to_string(),
        },
        web_url: format!("https://example.test/mr/{iid}"),
        sha: format!("sha{iid}"),
    }
}

#[derive(Default)]
pub struct FakeUpstream {
    mrs: Vec<MergeRequest>,
    new_files: BTreeMap<u64, Vec<String>>,
    main_files: BTreeMap<String, (String, NaiveDate)>,
    ref_files: BTreeMap<(String, String), String>,
    failing: BTreeSet<(String, String)>,
    failing_new_files: BTreeSet<u64>,
}

impl FakeUpstream {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A file on `main`, added on [`default_added_on`].
    #[must_use]
    pub fn with_main_file(self, path: &str, text: &str) -> Self {
        self.with_main_file_on(path, text, default_added_on())
    }

    #[must_use]
    pub fn with_main_file_on(mut self, path: &str, text: &str, added: NaiveDate) -> Self {
        self.main_files
            .insert(path.to_string(), (text.to_string(), added));
        self
    }

    /// An open merge request that adds `new_files`.
    #[must_use]
    pub fn with_mr(mut self, mr: MergeRequest, new_files: &[&str]) -> Self {
        self.new_files
            .insert(mr.iid, new_files.iter().map(|f| (*f).to_string()).collect());
        self.mrs.push(mr);
        self
    }

    /// A file's content at the head commit of merge request `iid`.
    #[must_use]
    pub fn with_mr_file(mut self, iid: u64, path: &str, text: &str) -> Self {
        let sha = self
            .mrs
            .iter()
            .find(|m| m.iid == iid)
            .map(|m| m.sha.clone())
            .expect("with_mr must come before with_mr_file");
        self.ref_files
            .insert((path.to_string(), sha), text.to_string());
        self
    }

    /// Reading `path` at the head commit of merge request `iid` fails.
    #[must_use]
    pub fn failing_file(mut self, iid: u64, path: &str) -> Self {
        let sha = self
            .mrs
            .iter()
            .find(|m| m.iid == iid)
            .map(|m| m.sha.clone())
            .expect("with_mr must come before failing_file");
        self.failing.insert((path.to_string(), sha));
        self
    }
}

impl FakeUpstream {
    /// Listing the new files of merge request `iid` fails.
    #[must_use]
    pub fn failing_new_files(mut self, iid: u64) -> Self {
        self.failing_new_files.insert(iid);
        self
    }
}

impl Upstream for FakeUpstream {
    fn open_merge_requests(&self) -> Result<Vec<MergeRequest>, Error> {
        Ok(self.mrs.clone())
    }

    fn new_files(&self, iid: u64) -> Result<Vec<String>, Error> {
        if self.failing_new_files.contains(&iid) {
            return Err(Error::Git(format!("cannot list files of !{iid}")));
        }
        Ok(self.new_files.get(&iid).cloned().unwrap_or_default())
    }

    fn main_head(&self) -> Result<String, Error> {
        Ok(MAIN_SHA.to_string())
    }

    fn list_dir(&self, path: &str) -> Result<Vec<String>, Error> {
        let prefix = format!("{}/", path.trim_end_matches('/'));
        Ok(self
            .main_files
            .keys()
            .filter(|p| p.strip_prefix(&prefix).is_some_and(|r| !r.contains('/')))
            .cloned()
            .collect())
    }

    fn added_on(&self, path: &str) -> Result<NaiveDate, Error> {
        self.main_files
            .get(path)
            .map(|(_, d)| *d)
            .ok_or_else(|| Error::Git(format!("no commit for {path}")))
    }

    fn file(&self, path: &str, git_ref: &str) -> Result<String, Error> {
        let key = (path.to_string(), git_ref.to_string());
        if self.failing.contains(&key) {
            return Err(Error::Git(format!("cannot read {path} at {git_ref}")));
        }
        let found = if git_ref == MAIN_SHA {
            self.main_files.get(path).map(|(t, _)| t.clone())
        } else {
            self.ref_files.get(&key).cloned()
        };
        found.ok_or_else(|| Error::Git(format!("{path} not found at {git_ref}")))
    }

    /// The files under `dir` at `git_ref` that `wanted` accepts, all regular: `main`'s, or those
    /// added for one merge request.
    fn tree(
        &self,
        git_ref: &str,
        dir: &str,
        wanted: &dyn Fn(&str) -> bool,
    ) -> Result<Vec<TreeEntry>, Error> {
        let prefix = format!("{}/", dir.trim_end_matches('/'));
        let files: Vec<(&String, &String)> = if git_ref == MAIN_SHA {
            self.main_files
                .iter()
                .map(|(path, (text, _))| (path, text))
                .collect()
        } else {
            self.ref_files
                .iter()
                .filter(|((_, sha), _)| sha == git_ref)
                .map(|((path, _), text)| (path, text))
                .collect()
        };
        Ok(files
            .into_iter()
            .filter(|(path, _)| path.starts_with(&prefix) && wanted(path))
            .map(|(path, text)| TreeEntry {
                path: path.clone(),
                kind: EntryKind::Regular,
                size: u64::try_from(text.len()).ok(),
            })
            .collect())
    }

    fn blob(&self, path: &str, git_ref: &str) -> Result<Vec<u8>, Error> {
        self.file(path, git_ref).map(String::into_bytes)
    }
}

/// The `acdc` that `ACDC_BIN` names, for the ignored tests that render with the real CLI.
#[must_use]
pub fn acdc_bin() -> PathBuf {
    let bin = std::env::var_os("ACDC_BIN").expect(
        "ACDC_BIN must name an acdc built with the html, highlighting and html-terminal features",
    );
    PathBuf::from(bin)
}

/// The environment variable that makes [`check_snapshot`] write a missing or changed snapshot.
pub const BLESS: &str = "ACDC_SPEC_SITE_BLESS";

/// Compares `actual` with the snapshot at `relative` (from the crate root), or writes it when
/// `ACDC_SPEC_SITE_BLESS=1`.
pub fn check_snapshot(actual: &str, relative: &str) {
    let snapshot = Path::new(env!("CARGO_MANIFEST_DIR")).join(relative);
    if std::env::var_os(BLESS).is_some_and(|value| value == "1") {
        fs::create_dir_all(snapshot.parent().expect("snapshot has a parent")).expect("create dir");
        fs::write(&snapshot, actual).expect("write snapshot");
        return;
    }
    let Ok(expected) = fs::read_to_string(&snapshot) else {
        panic!("{relative} is missing; run with {BLESS}=1 to generate it");
    };
    assert_eq!(actual, expected, "{relative} differs; run with {BLESS}=1");
}
