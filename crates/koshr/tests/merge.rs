//! `koshr merge`: a person merges a pull or merge request with signatures intact (FTR-005).
//! Built with `--features test-resolver`; needs `git` 2.34 or later and `ssh-keygen`. A bare
//! repository stands in for the host; the author's and the maintainer's keys are bound in the
//! resolver file.

mod common;

use std::path::{Path, PathBuf};
use std::process::Output;

use common::{Key, Sandbox};

const SIGILLR: &str = "--sigillr=https://sigillr.invalid";

/// The host, an author's clone and a maintainer's clone, with one signed commit on main.
struct Setup {
    sb: Sandbox,
    alice: Key,
    bob: Key,
    host: PathBuf,
    author: PathBuf,
}

impl Setup {
    fn new(name: &str) -> Self {
        let mut sb = Sandbox::new(name);
        let alice = sb.key("alice");
        let bob = sb.key("bob");
        let host = sb.bare("host.git");
        let author = sb.clone(&host, "author", &alice);
        sb.git(&author, &["config", "user.name", "Alice Author"]);
        sb.git(&author, &["config", "user.email", "alice@example.invalid"]);
        Self {
            sb,
            alice,
            bob,
            host,
            author,
        }
    }

    /// The maintainer's clone, made once the host has a default branch.
    fn maintainer(&self) -> PathBuf {
        let dir = self.sb.clone(&self.host, "maintainer", &self.bob);
        self.sb
            .git(&dir, &["config", "user.name", "Bob Maintainer"]);
        self.sb
            .git(&dir, &["config", "user.email", "bob@example.invalid"]);
        dir
    }

    fn merge(&self, dir: &Path, args: &[&str]) -> Output {
        let mut all = vec!["merge", SIGILLR];
        all.extend_from_slice(args);
        self.sb.koshr(dir, &all)
    }

    fn host_rev(&self, branch: &str) -> Option<String> {
        self.sb.rev(&self.host, &format!("refs/heads/{branch}"))
    }

    /// The command left no temporary worktree behind.
    fn assert_no_worktree(&self, dir: &Path) {
        let list = self.sb.git(dir, &["worktree", "list", "--porcelain"]);
        assert_eq!(
            list.matches("worktree ").count(),
            1,
            "leftover worktree: {list}"
        );
    }
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// R-1: a request whose branch has the target as an ancestor fast-forwards: the target equals
/// the source afterwards, with the same commit ids.
#[test]
fn merge_fast_forwards_when_target_is_ancestor() {
    let s = Setup::new("ff");
    let sb = &s.sb;
    sb.commit(&s.author, "a.txt", "a\n", true);
    sb.git(&s.author, &["push", "-q", "origin", "main"]);
    sb.git(&s.author, &["checkout", "-q", "-b", "feature"]);
    sb.commit(&s.author, "b.txt", "b\n", true);
    let tip = sb.commit(&s.author, "c.txt", "c\n", true);
    sb.git(&s.author, &["push", "-q", "origin", "feature"]);

    let maint = s.maintainer();
    let out = s.merge(&maint, &["feature"]);
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr(&out));
    assert_eq!(s.host_rev("main"), Some(tip.clone()));
    assert_eq!(s.host_rev("feature"), Some(tip.clone()));
    let line = format!("koshr: merged 2 commits into main at {tip} (fast-forward)");
    assert!(stderr(&out).contains(&line), "stderr: {}", stderr(&out));
    s.assert_no_worktree(&maint);

    // Nothing left to merge.
    let out = s.merge(&maint, &["feature"]);
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr(&out));
    assert!(stderr(&out).contains("koshr: nothing to merge"));
}

/// R-3: an unsigned incoming commit refuses the merge, names the commit, and leaves the remote
/// unchanged.
#[test]
fn merge_refuses_unverified_incoming_commit() {
    let s = Setup::new("unverified");
    let sb = &s.sb;
    let base = sb.commit(&s.author, "a.txt", "a\n", true);
    sb.git(&s.author, &["push", "-q", "origin", "main"]);
    sb.git(&s.author, &["checkout", "-q", "-b", "feature"]);
    sb.commit(&s.author, "b.txt", "b\n", true);
    let unsigned = sb.commit(&s.author, "c.txt", "c\n", false);
    sb.git(&s.author, &["push", "-q", "origin", "feature"]);

    let maint = s.maintainer();
    let out = s.merge(&maint, &["feature", "--into", "main"]);
    let err = stderr(&out);
    assert_eq!(out.status.code(), Some(1), "stderr: {err}");
    let line = format!("koshr: refused {} on refs/heads/main: ", &unsigned[..12]);
    assert!(err.contains(&line), "stderr: {err}");
    assert!(err.contains("not signed"), "stderr: {err}");
    assert_eq!(s.host_rev("main"), Some(base));
    assert_eq!(s.host_rev("feature"), Some(unsigned));
    s.assert_no_worktree(&maint);
}

/// R-6: with no `user.signingkey` the command exits 2 and says how to set one, before it
/// fetches anything.
#[test]
fn merge_refuses_without_signing_key() {
    let s = Setup::new("nokey");
    let sb = &s.sb;
    let base = sb.commit(&s.author, "a.txt", "a\n", true);
    sb.git(&s.author, &["push", "-q", "origin", "main"]);
    let maint = s.maintainer();
    sb.git(&maint, &["config", "--unset", "user.signingkey"]);

    sb.git(&s.author, &["checkout", "-q", "-b", "feature"]);
    sb.commit(&s.author, "b.txt", "b\n", true);
    sb.git(&s.author, &["push", "-q", "origin", "feature"]);

    let out = s.merge(&maint, &["feature"]);
    let err = stderr(&out);
    assert_eq!(out.status.code(), Some(2), "stderr: {err}");
    assert!(err.contains("git config gpg.format ssh"), "stderr: {err}");
    assert!(err.contains("git config user.signingkey"), "stderr: {err}");
    // Nothing was fetched: the maintainer's clone has not seen the feature branch.
    assert_eq!(sb.rev(&maint, "refs/remotes/origin/feature"), None);
    assert_eq!(s.host_rev("main"), Some(base));
    let _ = (&s.alice, &s.bob);
}
