//! The upstream operations the site needs, and the merge request data it reads.

use chrono::{DateTime, NaiveDate, Utc};
use serde::Deserialize;

use crate::Error;

/// A merge request as reported by the GitLab API (only the fields we use).
#[derive(Deserialize, Clone, Debug)]
pub struct MergeRequest {
    pub iid: u64,
    pub title: String,
    pub description: Option<String>,
    pub draft: bool,
    pub labels: Vec<String>,
    pub merge_after: Option<DateTime<Utc>>,
    pub blocking_discussions_resolved: bool,
    pub author: Author,
    pub web_url: String,
    pub sha: String,
}

/// The author of a merge request.
#[derive(Deserialize, Clone, Debug)]
pub struct Author {
    pub name: String,
}

/// What a tree entry is, from its git mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    /// A file, executable or not.
    Regular,
    Symlink,
    /// A gitlink: a commit of another repository.
    Submodule,
    /// Any other mode.
    Other,
}

/// One entry of a recursive tree listing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeEntry {
    /// From the repository root.
    pub path: String,
    pub kind: EntryKind,
    /// The blob size in bytes; `None` for an entry that isn't a blob, or whose size can't be read.
    pub size: Option<u64>,
}

/// The upstream operations the site needs.
pub trait Upstream {
    /// Open merge requests.
    ///
    /// # Errors
    /// Fails when the upstream request or its decoding fails.
    fn open_merge_requests(&self) -> Result<Vec<MergeRequest>, Error>;

    /// Every path the merge request adds; a file it moves counts as added at its new path.
    ///
    /// # Errors
    /// Fails when the upstream request or its decoding fails.
    fn new_files(&self, iid: u64) -> Result<Vec<String>, Error>;

    /// The full SHA of `main`.
    ///
    /// # Errors
    /// Fails when the upstream request or its decoding fails.
    fn main_head(&self) -> Result<String, Error>;

    /// File paths under `path` on `main`.
    ///
    /// # Errors
    /// Fails when the upstream request or its decoding fails.
    fn list_dir(&self, path: &str) -> Result<Vec<String>, Error>;

    /// The UTC date of the newest commit on `main` that adds `path`.
    ///
    /// # Errors
    /// Fails when the upstream request fails or no commit touches `path`.
    fn added_on(&self, path: &str) -> Result<NaiveDate, Error>;

    /// The content of `path` at `git_ref`.
    ///
    /// # Errors
    /// Fails when the upstream request fails.
    fn file(&self, path: &str, git_ref: &str) -> Result<String, Error>;

    /// Every entry under `dir` at `git_ref` whose path `wanted` accepts, recursively, in path
    /// order. Only these entries are sized: a size needs the blob, which a partial clone may lack.
    ///
    /// # Errors
    /// Fails when the upstream request or its decoding fails.
    fn tree(
        &self,
        git_ref: &str,
        dir: &str,
        wanted: &dyn Fn(&str) -> bool,
    ) -> Result<Vec<TreeEntry>, Error>;

    /// The exact bytes of `path` at `git_ref`.
    ///
    /// # Errors
    /// Fails when the upstream request fails or `path` isn't a blob at `git_ref`.
    fn blob(&self, path: &str, git_ref: &str) -> Result<Vec<u8>, Error>;
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn recorded_merge_requests_deserialize() -> Result<(), Error> {
        let mrs: Vec<MergeRequest> =
            serde_json::from_str(include_str!("../tests/fixtures/gitlab/merge_requests.json"))?;
        let mr61 = mrs.iter().find(|m| m.iid == 61).expect("!61 recorded");
        assert_eq!(
            mr61.merge_after.map(|d| d.date_naive()),
            NaiveDate::from_ymd_opt(2026, 12, 8)
        );
        assert!(mr61.labels.iter().any(|l| l == "requires SDR"));
        assert!(
            mrs.iter()
                .find(|m| m.iid == 11)
                .expect("!11 recorded")
                .draft
        );
        Ok(())
    }
}
