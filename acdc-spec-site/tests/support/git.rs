//! A throwaway git repository with deterministic commits.
#![allow(dead_code, unreachable_pub, clippy::expect_used)]

use std::{
    fs,
    io::Write as _,
    path::Path,
    process::{Command, Stdio},
};

use tempfile::TempDir;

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

/// The commit date used when a test doesn't care.
pub const DEFAULT_DATE: &str = "2025-01-02T00:00:00Z";

/// What a committed path holds.
#[derive(Clone, Copy, Debug)]
pub enum Content<'a> {
    Text(&'a str),
    Bytes(&'a [u8]),
    /// A symlink to the given target.
    Symlink(&'a str),
    /// A submodule (mode 160000) at the given commit sha.
    Gitlink(&'a str),
}

fn texts<'a>(files: &[(&'a str, &'a str)]) -> Vec<(&'a str, Content<'a>)> {
    files
        .iter()
        .map(|(path, text)| (*path, Content::Text(text)))
        .collect()
}

pub struct FixtureRepo {
    dir: TempDir,
}

impl FixtureRepo {
    #[must_use]
    pub fn new() -> Self {
        let repo = Self {
            dir: TempDir::new().expect("temp dir"),
        };
        repo.git(&["init", "-q", "-b", "main"], DEFAULT_DATE);
        repo.git(&["config", "core.symlinks", "false"], DEFAULT_DATE);
        // Git for Windows refuses paths over `MAX_PATH` unless asked, and the global setting is
        // shut out above. Other platforms ignore the key.
        repo.git(&["config", "core.longpaths", "true"], DEFAULT_DATE);
        repo
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    fn command(&self, args: &[&str], date: &str) -> Command {
        let mut command = Command::new("git");
        for name in REPOSITORY_VARIABLES {
            command.env_remove(name);
        }
        command
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .arg("-C")
            .arg(self.path())
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@t")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@t")
            .env("GIT_AUTHOR_DATE", date)
            .env("GIT_COMMITTER_DATE", date);
        command
    }

    fn git(&self, args: &[&str], date: &str) -> String {
        self.git_with_input(args, date, &[])
    }

    fn git_with_input(&self, args: &[&str], date: &str, input: &[u8]) -> String {
        let mut child = self
            .command(args, date)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("run git");
        child
            .stdin
            .take()
            .expect("git stdin")
            .write_all(input)
            .expect("write git input");
        let out = child.wait_with_output().expect("wait for git");
        assert!(
            out.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout)
            .expect("utf-8")
            .trim()
            .to_string()
    }

    /// Puts `entries` in the working tree, and returns the gitlinks, which only the index can hold.
    fn put<'a>(&self, entries: &[(&'a str, Content<'a>)]) -> Vec<(&'a str, &'a str)> {
        let mut gitlinks = Vec::new();
        for (path, entry) in entries {
            let full = self.path().join(path);
            fs::create_dir_all(full.parent().expect("parent")).expect("mkdir");
            match entry {
                Content::Text(text) => fs::write(full, text).expect("write file"),
                Content::Bytes(bytes) => fs::write(full, bytes).expect("write file"),
                Content::Symlink(target) => {
                    let blob = self.git_with_input(
                        &["hash-object", "-w", "--stdin"],
                        DEFAULT_DATE,
                        target.as_bytes(),
                    );
                    self.git(
                        &[
                            "update-index",
                            "--add",
                            "--cacheinfo",
                            &format!("120000,{blob},{path}"),
                        ],
                        DEFAULT_DATE,
                    );
                    // With core.symlinks=false, Git checks out the target as an ordinary file.
                    self.git(&["checkout-index", "--force", "--", path], DEFAULT_DATE);
                }
                Content::Gitlink(sha) => {
                    // An empty directory reads as an unpopulated submodule, so later commits keep it.
                    fs::create_dir_all(full).expect("mkdir");
                    gitlinks.push((*path, *sha));
                }
            }
        }
        gitlinks
    }

    fn commit_all(&self, date: &str, gitlinks: &[(&str, &str)]) -> String {
        self.git(&["add", "--all"], date);
        for (path, sha) in gitlinks {
            self.git(
                &[
                    "update-index",
                    "--add",
                    "--cacheinfo",
                    &format!("160000,{sha},{path}"),
                ],
                date,
            );
        }
        self.git(&["commit", "-q", "-m", "commit"], date);
        self.git(&["rev-parse", "HEAD"], date)
    }

    fn checkout_main(&self, date: &str) {
        // The first commit lands on the unborn `main`, so there is nothing to check out yet.
        if self
            .command(&["rev-parse", "--verify", "-q", "main"], date)
            .output()
            .expect("run git rev-parse")
            .status
            .success()
        {
            self.git(&["checkout", "-q", "main"], date);
        }
    }

    /// Commits `files` on `main`, dated `date` (RFC 3339), and returns the sha.
    pub fn commit_on_main(&self, files: &[(&str, &str)], date: &str) -> String {
        self.commit_entries_on_main(&texts(files), date)
    }

    /// Like [`Self::commit_on_main`], for entries of any kind.
    pub fn commit_entries_on_main(&self, entries: &[(&str, Content<'_>)], date: &str) -> String {
        self.checkout_main(date);
        let gitlinks = self.put(entries);
        self.commit_all(date, &gitlinks)
    }

    /// Like [`Self::commit_on_main`] with one file, whose path is raw bytes that needn't be UTF-8.
    pub fn commit_raw_path_on_main(&self, path: &[u8], text: &str, date: &str) -> String {
        self.checkout_main(date);
        let blob = self.git_with_input(&["hash-object", "-w", "--stdin"], date, text.as_bytes());
        let name = [path, b"\0"].concat();
        let entry = [format!("100644 {blob}\t").as_bytes(), &name].concat();
        self.git_with_input(&["update-index", "-z", "--index-info"], date, &entry);
        // Keep later checkouts and `git add --all` from touching a name the filesystem may reject.
        self.git_with_input(
            &["update-index", "--skip-worktree", "-z", "--stdin"],
            date,
            &name,
        );
        self.git(&["commit", "-q", "-m", "commit"], date);
        self.git(&["rev-parse", "HEAD"], date)
    }

    /// Commits `files` on a branch from `main`, points `refs/remotes/mr/<iid>` at it and
    /// returns the sha.
    pub fn mr_commit(&self, iid: u64, files: &[(&str, &str)]) -> String {
        self.mr_commit_entries(iid, &texts(files))
    }

    /// Like [`Self::mr_commit`], for entries of any kind.
    pub fn mr_commit_entries(&self, iid: u64, entries: &[(&str, Content<'_>)]) -> String {
        self.branch_from_main(iid);
        let gitlinks = self.put(entries);
        self.finish_mr(iid, &gitlinks)
    }

    /// Like [`Self::mr_commit`], adding a symlink `path` that points at `target`.
    pub fn symlink_in_mr(&self, iid: u64, path: &str, target: &str) -> String {
        self.mr_commit_entries(iid, &[(path, Content::Symlink(target))])
    }

    /// A partial clone (`--filter=blob:limit=<blob_limit> --no-checkout`) of this repository, like
    /// the one the deploy makes: it holds every commit and tree, but no blob of `blob_limit` bytes
    /// or more. This repository still serves the blobs it left out, so only a reader that refuses
    /// to fetch keeps them out.
    pub fn partial_clone(&self, blob_limit: usize) -> TempDir {
        self.git(&["config", "uploadpack.allowFilter", "true"], DEFAULT_DATE);
        self.git(
            &["config", "uploadpack.allowAnySHA1InWant", "true"],
            DEFAULT_DATE,
        );
        let dir = TempDir::new().expect("temp dir");
        self.git(
            &[
                "clone",
                "-q",
                &format!("--filter=blob:limit={blob_limit}"),
                "--no-checkout",
                "--no-local",
                self.path().to_str().expect("utf-8 path"),
                dir.path().to_str().expect("utf-8 path"),
            ],
            DEFAULT_DATE,
        );
        dir
    }

    /// The object id of `rev`, such as `<sha>:<path>`.
    pub fn object_id(&self, rev: &str) -> String {
        self.git(&["rev-parse", "--verify", rev], DEFAULT_DATE)
    }

    /// Like [`Self::mr_commit`], moving each `(from, to)` path with `git mv` and changing nothing
    /// else.
    pub fn mr_moves(&self, iid: u64, moves: &[(&str, &str)]) -> String {
        self.branch_from_main(iid);
        for (from, to) in moves {
            let parent = self.path().join(to);
            fs::create_dir_all(parent.parent().expect("parent")).expect("mkdir");
            self.git(&["mv", from, to], DEFAULT_DATE);
        }
        self.finish_mr(iid, &[])
    }

    fn branch_from_main(&self, iid: u64) {
        self.git(
            &["checkout", "-q", "-B", &format!("mr-{iid}"), "main"],
            DEFAULT_DATE,
        );
    }

    fn finish_mr(&self, iid: u64, gitlinks: &[(&str, &str)]) -> String {
        let sha = self.commit_all(DEFAULT_DATE, gitlinks);
        self.git(
            &["update-ref", &format!("refs/remotes/mr/{iid}"), &sha],
            DEFAULT_DATE,
        );
        self.git(&["checkout", "-q", "main"], DEFAULT_DATE);
        sha
    }
}
