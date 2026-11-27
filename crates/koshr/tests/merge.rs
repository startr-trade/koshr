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
}

/// The signers policy for refs/heads/main naming `signers`.
fn policy(signers: &str) -> String {
    format!("version = 1\n\n[[rule]]\nrefs = [\"refs/heads/main\"]\nsigners = [{signers}]\n")
}

/// A request branch `feature` with two commits by the author, and a main that moved on after it
/// was branched (one commit by the author or the maintainer). Returns the maintainer's clone, the original request
/// commits and main's tip on the host.
fn moved_target(
    s: &Setup,
    base_file: (&str, &str),
    author_moves: bool,
) -> (PathBuf, Vec<String>, String) {
    let sb = &s.sb;
    sb.commit(&s.author, base_file.0, base_file.1, true);
    sb.git(&s.author, &["push", "-q", "origin", "main"]);
    let maint = s.maintainer();
    sb.git(&s.author, &["checkout", "-q", "-b", "feature"]);
    let b = sb.commit(&s.author, "b.txt", "b\n", true);
    let c = sb.commit(&s.author, "c.txt", "c\n", true);
    sb.git(&s.author, &["push", "-q", "origin", "feature"]);
    let dir = if author_moves { &s.author } else { &maint };
    sb.git(dir, &["checkout", "-q", "main"]);
    sb.git(dir, &["pull", "-q", "--ff-only", "origin", "main"]);
    let moved = sb.commit(dir, "m.txt", "m\n", true);
    sb.git(dir, &["push", "-q", "origin", "main"]);
    (maint, vec![b, c], moved)
}

/// The verdict of the host's commit `oid` against the resolver file.
fn signer(s: &Setup, oid: &str) -> String {
    let resolver =
        koshr_verify::testing::FileResolver::open(&s.sb.resolver_file()).expect("resolver");
    let verifier = koshr_verify::Verifier::new(std::sync::Arc::new(resolver));
    let raw = s.sb.git_out(&s.host, &["cat-file", "commit", oid]).stdout;
    match verifier.verify(oid, koshr_verify::ObjectKind::Commit, &raw, None, None) {
        koshr_verify::Verdict::Accepted(a) => a.user_id,
        koshr_verify::Verdict::Refused(r) => panic!("{oid} refused: {}", r.reason),
    }
}

/// R-2: when the target moved on, the request is rebased onto it: author kept, each new commit
/// signed by the maintainer's key with a `Rebased-From:` trailer naming the original and the
/// author's user_id.
#[test]
fn merge_rebases_and_resigns_when_target_moved() {
    let s = Setup::new("rebase");
    let sb = &s.sb;
    let (maint, originals, moved) = moved_target(&s, ("a.txt", "a\n"), false);

    let out = s.merge(&maint, &["feature"]);
    let err = stderr(&out);
    assert_eq!(out.status.code(), Some(0), "stderr: {err}");
    let tip = s.host_rev("main").expect("main");
    let line = format!("koshr: merged 2 commits into main at {tip} (rebased)");
    assert!(err.contains(&line), "stderr: {err}");

    let new = sb.git(
        &s.host,
        &["rev-list", "--reverse", &format!("{moved}..main")],
    );
    let new: Vec<&str> = new.lines().collect();
    assert_eq!(new.len(), 2, "new commits: {new:?}");
    assert_eq!(
        sb.git(&s.host, &["rev-parse", &format!("{}^", new[0])]),
        moved
    );
    for (oid, original) in new.iter().zip(&originals) {
        assert_ne!(oid, original);
        let who = sb.git(&s.host, &["log", "-1", "--format=%an <%ae>|%cn", oid]);
        assert_eq!(who, "Alice Author <alice@example.invalid>|Bob Maintainer");
        let same = |fmt: &str| {
            (
                sb.git(&s.host, &["log", "-1", fmt, oid]),
                sb.git(&s.host, &["log", "-1", fmt, original]),
            )
        };
        let (a, b) = same("--format=%ad");
        assert_eq!(a, b, "author date changed");
        let (a, b) = same("--format=%s");
        assert_eq!(a, b, "subject changed");
        let body = sb.git(&s.host, &["log", "-1", "--format=%B", oid]);
        let trailer = format!("Rebased-From: {original} signed-by alice");
        assert!(body.contains(&trailer), "message: {body}");
        assert_eq!(signer(&s, oid), "bob");
    }
    s.assert_no_worktree(&maint);
}

/// R-4: the policy names only the author, so the maintainer's re-signed commits do not verify:
/// exit 1 and neither remote branch moves.
#[test]
fn merge_pushes_nothing_when_result_fails_verify() {
    let s = Setup::new("resultfails");
    let (maint, originals, moved) =
        moved_target(&s, (".koshr/signers.toml", &policy("\"alice\"")), true);

    let out = s.merge(&maint, &["feature"]);
    let err = stderr(&out);
    assert_eq!(out.status.code(), Some(1), "stderr: {err}");
    assert!(
        err.contains("bob may not sign refs/heads/main"),
        "stderr: {err}"
    );
    assert_eq!(s.host_rev("main"), Some(moved));
    assert_eq!(s.host_rev("feature"), originals.last().cloned());
    s.assert_no_worktree(&maint);
}

/// R-5: the request's branch is updated before the target, so the host sees the request merged;
/// a refused head push leaves the target untouched; a numbered request without `--head` that
/// needs a rebase is refused.
#[test]
fn merge_updates_pr_head_before_target() {
    // After a rebase the head branch and the target point at the same commit.
    let s = Setup::new("head");
    let (maint, _, _) = moved_target(&s, ("a.txt", "a\n"), false);
    let out = s.merge(&maint, &["feature"]);
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr(&out));
    assert_eq!(s.host_rev("feature"), s.host_rev("main"));

    // The host's hook refuses the head push: the target is unchanged.
    let s = Setup::new("headrefused");
    let (maint, originals, moved) = moved_target(&s, ("a.txt", "a\n"), false);
    let hook = s.host.join("hooks/update");
    std::fs::write(
        &hook,
        "#!/bin/sh\nif [ \"$1\" = refs/heads/feature ]; then echo 'no pushes to feature' >&2; exit 1; fi\nexit 0\n",
    )
    .expect("write the hook");
    common::make_executable(&hook);
    let out = s.merge(&maint, &["feature"]);
    let err = stderr(&out);
    assert_eq!(out.status.code(), Some(1), "stderr: {err}");
    assert!(err.contains("no pushes to feature"), "stderr: {err}");
    assert_eq!(s.host_rev("main"), Some(moved));
    assert_eq!(s.host_rev("feature"), originals.last().cloned());
    s.assert_no_worktree(&maint);

    // A numbered request without --head that needs a rebase is refused; with --head it merges.
    let s = Setup::new("number");
    let (maint, originals, moved) = moved_target(&s, ("a.txt", "a\n"), false);
    let tip = originals.last().expect("a commit").clone();
    s.sb.git(&s.host, &["update-ref", "refs/pull/7/head", &tip]);
    let out = s.merge(&maint, &["7"]);
    let err = stderr(&out);
    assert_eq!(out.status.code(), Some(1), "stderr: {err}");
    assert!(
        err.contains(
            "koshr: main has moved on; the author must rebase #7, or pass --head <branch>"
        ),
        "stderr: {err}"
    );
    assert_eq!(s.host_rev("main"), Some(moved));
    let out = s.merge(&maint, &["7", "--head", "feature"]);
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr(&out));
    assert_eq!(s.host_rev("feature"), s.host_rev("main"));
    s.assert_no_worktree(&maint);
}
