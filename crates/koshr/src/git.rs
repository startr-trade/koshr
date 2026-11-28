//! The only place that runs the `git` program.
//!
//! Every call runs `git` in the repository directory with the process environment unchanged, so
//! git's quarantine variables (`GIT_OBJECT_DIRECTORY`, `GIT_ALTERNATE_OBJECT_DIRECTORIES`) reach
//! it and the pushed objects are readable before they are accepted.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use koshr_verify::ObjectKind;

/// A repository `git` runs in.
pub struct Git {
    dir: PathBuf,
}

impl Git {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    fn output(&self, args: &[&str]) -> Result<Output, String> {
        Self::output_in(&self.dir, args)
    }

    fn output_in(dir: &Path, args: &[&str]) -> Result<Output, String> {
        Command::new("git")
            .args(args)
            .current_dir(dir)
            .output()
            .map_err(|e| format!("cannot run git: {e}"))
    }

    /// Runs `git <args>` and returns its stdout; the error carries its stderr.
    pub fn run(&self, args: &[&str]) -> Result<Vec<u8>, String> {
        self.run_in(&self.dir, args)
    }

    /// Runs `git <args>` in `dir` (a worktree of this repository) and returns its stdout; the
    /// error carries its stderr.
    pub fn run_in(&self, dir: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
        let out = Self::output_in(dir, args)?;
        if out.status.success() {
            Ok(out.stdout)
        } else {
            let stderr = String::from_utf8_lossy(&out.stderr);
            Err(format!("git {} failed: {}", args.join(" "), stderr.trim()))
        }
    }

    /// Runs `git <args>` and reports only whether it exited 0.
    pub fn ok(&self, args: &[&str]) -> bool {
        self.output(args)
            .map(|o| o.status.success())
            .unwrap_or(false)
    }

    /// The object's kind (`git cat-file -t`); kinds other than commit and tag are errors.
    pub fn kind(&self, oid: &str) -> Result<ObjectKind, String> {
        let out = self.run(&["cat-file", "-t", oid])?;
        match String::from_utf8_lossy(&out).trim() {
            "commit" => Ok(ObjectKind::Commit),
            "tag" => Ok(ObjectKind::Tag),
            other => Err(format!("{oid} is a {other}, not a commit or tag")),
        }
    }

    /// The object's raw bytes (`git cat-file <kind> <oid>`).
    pub fn raw(&self, oid: &str) -> Result<Vec<u8>, String> {
        let kind = match self.kind(oid)? {
            ObjectKind::Commit => "commit",
            ObjectKind::Tag => "tag",
        };
        self.run(&["cat-file", kind, oid])
    }

    /// `git rev-list --reverse <args>`, one oid per entry, oldest first.
    pub fn rev_list(&self, args: &[&str]) -> Result<Vec<String>, String> {
        let mut all = vec!["rev-list", "--reverse"];
        all.extend_from_slice(args);
        let out = self.run(&all)?;
        Ok(String::from_utf8_lossy(&out)
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_owned)
            .collect())
    }

    /// The file `path` at `rev`; None when `rev` has no such path.
    pub fn file_at(&self, rev: &str, path: &str) -> Result<Option<Vec<u8>>, String> {
        let spec = format!("{rev}:{path}");
        if !self.ok(&["cat-file", "-e", &spec]) {
            // Distinguish a missing path from a missing revision.
            let commit = format!("{rev}^{{commit}}");
            if self.ok(&["rev-parse", "--verify", "--quiet", &commit]) {
                return Ok(None);
            }
            return Err(format!("{rev} does not name a commit"));
        }
        self.run(&["cat-file", "blob", &spec]).map(Some)
    }

    /// `git config --get <key>`; None when unset.
    pub fn config(&self, key: &str) -> Option<String> {
        let out = self.run(&["config", "--get", key]).ok()?;
        Some(String::from_utf8_lossy(&out).trim().to_owned())
    }

    /// Every value of a multi-valued key (`git config --get-all <key>`); empty when unset.
    pub fn config_all(&self, key: &str) -> Vec<String> {
        self.run(&["config", "--get-all", key])
            .map(|out| {
                String::from_utf8_lossy(&out)
                    .lines()
                    .map(|l| l.trim().to_owned())
                    .filter(|l| !l.is_empty())
                    .collect()
            })
            .unwrap_or_default()
    }
}
