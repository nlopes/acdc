//! [`Upstream`] over a local clone of the `asciidoc-lang` repository.

use std::{
    path::{Path, PathBuf},
    process::Command,
};

use chrono::NaiveDate;

use crate::{EntryKind, Error, MergeRequest, TreeEntry, Upstream};

/// Variables that point git at a repository, index or object store other than `-C <repo>`.
const REPOSITORY_VARIABLES: [&str; 7] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_COMMON_DIR",
    "GIT_NAMESPACE",
];

/// Reads `main` and the merge request heads from a local clone, with `git`.
///
/// The merge request list comes from a saved copy of the GitLab response; the clone must
/// already hold each merge request's head commit.
pub struct GitClone {
    repo: PathBuf,
    mrs: Vec<MergeRequest>,
}

impl GitClone {
    /// Opens `repo` and reads the merge requests in `mrs_json`.
    ///
    /// # Errors
    /// Fails when `mrs_json` can't be read or decoded.
    pub fn open(repo: &Path, mrs_json: &Path) -> Result<Self, Error> {
        let mrs = serde_json::from_str(&std::fs::read_to_string(mrs_json)?)?;
        Ok(Self {
            repo: repo.to_path_buf(),
            mrs,
        })
    }

    /// Runs `git -C <repo> <args>` without any user or system configuration, in UTC, and
    /// returns its standard output. Inherited repository-location variables are dropped: under a
    /// git hook they would redirect git away from `<repo>`. Git never fetches here: reading a
    /// blob that a partial clone left out fails instead of downloading it, so the clone's blob
    /// limit caps what a merge request makes the deploy download.
    fn run(&self, args: &[&str]) -> Result<Vec<u8>, Error> {
        let mut command = Command::new("git");
        for name in REPOSITORY_VARIABLES {
            command.env_remove(name);
        }
        let output = command
            .arg("-C")
            .arg(&self.repo)
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_NO_LAZY_FETCH", "1")
            .env("TZ", "UTC")
            .output()?;
        if !output.status.success() {
            return Err(Error::Git(format!(
                "git {}: {}",
                args.join(" "),
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
        Ok(output.stdout)
    }

    /// Like [`Self::run`], for output that must be UTF-8.
    fn git(&self, args: &[&str]) -> Result<String, Error> {
        String::from_utf8(self.run(args)?)
            .map_err(|_| Error::Git(format!("git {}: output isn't UTF-8", args.join(" "))))
    }

    /// Like [`Self::run`], for a `-z` listing: one path per NUL, exactly as stored, never
    /// C-quoted. A path that isn't UTF-8 comes back with U+FFFD in place of its bad bytes, so
    /// the caller skips it with a warning instead of failing the whole listing.
    fn paths(&self, args: &[&str]) -> Result<Vec<String>, Error> {
        Ok(self
            .run(args)?
            .split(|&byte| byte == 0)
            .filter(|path| !path.is_empty())
            .map(|path| String::from_utf8_lossy(path).into_owned())
            .collect())
    }

    /// The size of the blob `object`, or `None` when git can't read it, such as when the partial
    /// clone left it out: the caller then skips that one entry.
    fn blob_size(&self, object: &str) -> Option<u64> {
        self.git(&["cat-file", "-s", object])
            .ok()?
            .trim()
            .parse()
            .ok()
    }
}

fn is_full_sha(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Checked here, not by the caller: only a full sha reaches git's argv.
fn require_full_sha(git_ref: &str) -> Result<(), Error> {
    if is_full_sha(git_ref) {
        Ok(())
    } else {
        Err(Error::Git(format!(
            "refusing the ref {git_ref:?}: not a 40-character lowercase hex sha"
        )))
    }
}

/// One record of `git ls-tree -r -z`: `<mode> <type> <object>\t<path>`. The entry comes back
/// unsized, with its object id when it's a blob.
fn tree_record(record: &[u8]) -> Result<(TreeEntry, Option<&str>), Error> {
    let malformed = || {
        Error::Git(format!(
            "unexpected ls-tree record {:?}",
            String::from_utf8_lossy(record)
        ))
    };
    let mut halves = record.splitn(2, |&byte| byte == b'\t');
    let (Some(meta), Some(path)) = (halves.next(), halves.next()) else {
        return Err(malformed());
    };
    let meta = std::str::from_utf8(meta).map_err(|_| malformed())?;
    let fields: Vec<&str> = meta.split_ascii_whitespace().collect();
    let [mode, object_type, object] = fields.as_slice() else {
        return Err(malformed());
    };
    let kind = match *mode {
        "100644" | "100755" => EntryKind::Regular,
        "120000" => EntryKind::Symlink,
        "160000" => EntryKind::Submodule,
        _ => EntryKind::Other,
    };
    let entry = TreeEntry {
        // Lossy like `Self::paths`: a path that isn't UTF-8 fails the caller's name check.
        path: String::from_utf8_lossy(path).into_owned(),
        kind,
        size: None,
    };
    Ok((entry, (*object_type == "blob").then_some(*object)))
}

impl Upstream for GitClone {
    fn open_merge_requests(&self) -> Result<Vec<MergeRequest>, Error> {
        Ok(self.mrs.clone())
    }

    fn new_files(&self, iid: u64) -> Result<Vec<String>, Error> {
        let mr = self
            .mrs
            .iter()
            .find(|m| m.iid == iid)
            .ok_or_else(|| Error::Git(format!("!{iid} isn't in the merge request list")))?;
        if !is_full_sha(&mr.sha) {
            return Err(Error::Git(format!(
                "!{iid} has a head that isn't a 40-character lowercase hex sha"
            )));
        }
        self.git(&["cat-file", "-e", &format!("{}^{{commit}}", mr.sha)])
            .map_err(|_| {
                Error::Git(format!(
                    "!{iid} head {} isn't a commit in the clone",
                    mr.sha
                ))
            })?;
        let main = self.main_head()?;
        // Without `--no-renames`, a file the merge request moves is an `R`, not an `A`, whenever
        // git's similarity heuristic pairs it with the old path.
        self.paths(&[
            "diff",
            "-z",
            "--name-only",
            "--no-renames",
            "--diff-filter=A",
            &format!("{main}...{}", mr.sha),
            "--",
        ])
    }

    fn main_head(&self) -> Result<String, Error> {
        let sha = self
            .git(&["rev-parse", "--verify", "refs/remotes/origin/main"])
            .or_else(|_| self.git(&["rev-parse", "--verify", "refs/heads/main"]))?;
        Ok(sha.trim().to_string())
    }

    fn list_dir(&self, path: &str) -> Result<Vec<String>, Error> {
        let main = self.main_head()?;
        self.paths(&[
            "ls-tree",
            "-z",
            "--name-only",
            &main,
            "--",
            &format!("{}/", path.trim_end_matches('/')),
        ])
    }

    fn added_on(&self, path: &str) -> Result<NaiveDate, Error> {
        let main = self.main_head()?;
        let out = self.git(&[
            "log",
            "--diff-filter=A",
            "-1",
            // The committer date as a UTC day: `format-local` reads `TZ`, which `Self::run` sets.
            "--format=%cd",
            "--date=format-local:%Y-%m-%d",
            &main,
            "--",
            path,
        ])?;
        let date = out.trim();
        if date.is_empty() {
            return Err(Error::Git(format!("no commit on main adds {path}")));
        }
        NaiveDate::parse_from_str(date, "%Y-%m-%d")
            .map_err(|e| Error::Git(format!("bad commit date {date:?} for {path}: {e}")))
    }

    fn file(&self, path: &str, git_ref: &str) -> Result<String, Error> {
        require_full_sha(git_ref)?;
        self.git(&["show", &format!("{git_ref}:{path}")])
    }

    fn tree(
        &self,
        git_ref: &str,
        dir: &str,
        wanted: &dyn Fn(&str) -> bool,
    ) -> Result<Vec<TreeEntry>, Error> {
        require_full_sha(git_ref)?;
        // No `-l`: it sizes every blob under `dir`, and one blob the partial clone left out
        // would fail the whole listing.
        let listing = self.run(&[
            "ls-tree",
            "-r",
            "-z",
            git_ref,
            "--",
            &format!("{}/", dir.trim_end_matches('/')),
        ])?;
        let mut entries = Vec::new();
        for record in listing.split(|&byte| byte == 0) {
            if record.is_empty() {
                continue;
            }
            let (mut entry, blob) = tree_record(record)?;
            if wanted(&entry.path) {
                entry.size = blob.and_then(|object| self.blob_size(object));
                entries.push(entry);
            }
        }
        Ok(entries)
    }

    fn blob(&self, path: &str, git_ref: &str) -> Result<Vec<u8>, Error> {
        require_full_sha(git_ref)?;
        // `<sha>:<path>` starts with the sha, so git never reads the path as an option.
        self.run(&["cat-file", "blob", &format!("{git_ref}:{path}")])
    }
}
