//! `koshr merge`: a person merges a pull or merge request and every commit that lands on the
//! target stays signed by a key bound in Sigillr: unchanged on a fast-forward, re-signed by the
//! person (with a `Rebased-From:` trailer naming the original signer) on a rebase.
//!
//! The caller's checkout, index and branches are never touched; the rebase happens in a
//! temporary worktree on a detached head, removed on every exit path.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use koshr_verify::{ObjectKind, Policy, Verdict, Verifier};

use crate::git::Git;

/// The parsed command line of `koshr merge`.
pub struct MergeArgs {
    /// A branch name on the remote, or a pull or merge request number.
    pub source: String,
    /// The target branch; None means the remote's default branch.
    pub into: Option<String>,
    pub remote: String,
    /// The request's branch on the remote, when `source` is a number.
    pub head: Option<String>,
    pub dry_run: bool,
}

/// A stop with its exit code and the `koshr:` line that explains it.
struct Stop(i32, String);

type Step<T> = Result<T, Stop>;

fn fault(msg: impl Into<String>) -> Stop {
    Stop(2, msg.into())
}

fn refuse(msg: impl Into<String>) -> Stop {
    Stop(1, msg.into())
}

fn short(oid: &str) -> &str {
    &oid[..oid.len().min(12)]
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "commit" } else { "commits" }
}

/// Runs `koshr merge`. Returns 0 merged (or nothing to merge), 1 refused, 2 usage or
/// configuration fault; every refusal or fault is one `koshr:` line on `err`, and success prints
/// `koshr: merged <n> commits into <branch> at <oid> (fast-forward|rebased)`.
pub fn merge(git: &Git, verifier: &Verifier, a: &MergeArgs, err: &mut dyn Write) -> i32 {
    let code = match run(git, verifier, a, err) {
        Ok(code) => code,
        Err(Stop(code, msg)) => {
            let _ = writeln!(err, "koshr: {msg}");
            code
        }
    };
    let _ = err.flush();
    code
}

fn rev(git: &Git, spec: &str) -> Option<String> {
    let commit = format!("{spec}^{{commit}}");
    git.run(&["rev-parse", "--verify", "--quiet", &commit])
        .ok()
        .map(|out| String::from_utf8_lossy(&out).trim().to_owned())
        .filter(|oid| !oid.is_empty())
}

fn run(git: &Git, verifier: &Verifier, a: &MergeArgs, err: &mut dyn Write) -> Step<i32> {
    // 1. A signing key, before anything is fetched or changed.
    if git.config("user.signingkey").is_none_or(|k| k.is_empty()) {
        return Err(fault(
            "no signing key is configured; set an SSH signing key with `git config gpg.format ssh` and `git config user.signingkey <path>`",
        ));
    }
    let remote = a.remote.as_str();
    let into = match &a.into {
        Some(into) => into.clone(),
        None => default_branch(git, remote).ok_or_else(|| {
            fault(format!(
                "the remote {remote} has no default branch (refs/remotes/{remote}/HEAD); pass --into <branch>"
            ))
        })?,
    };

    // 2. Fetch the source and the target.
    git.run(&["fetch", "-q", remote]).map_err(refuse)?;
    let number = a
        .source
        .bytes()
        .all(|b| b.is_ascii_digit())
        .then_some(a.source.as_str());
    let source = match number {
        Some(n) => fetch_request(git, remote, n)?,
        None => rev(git, &format!("refs/remotes/{remote}/{}", a.source))
            .ok_or_else(|| refuse(format!("no branch {} on {remote}", a.source)))?,
    };
    let target = rev(git, &format!("refs/remotes/{remote}/{into}"))
        .ok_or_else(|| fault(format!("no branch {into} on {remote}; check --into")))?;
    let refname = format!("refs/heads/{into}");

    // 3. Every incoming commit verifies under the target's policy.
    let incoming = git
        .rev_list(&[&format!("{target}..{source}")])
        .map_err(refuse)?;
    if incoming.is_empty() {
        let _ = writeln!(err, "koshr: nothing to merge");
        return Ok(0);
    }
    let policy = read_policy(git, &target)?;
    let signers = match verify_all(git, verifier, &incoming, &refname, policy.as_ref(), err)? {
        Some(signers) => signers,
        None => return Ok(1),
    };

    // 4. Fast-forward: every commit and signature lands unchanged.
    if git.ok(&["merge-base", "--is-ancestor", &target, &source]) {
        if a.dry_run {
            let _ = writeln!(
                err,
                "koshr: would push {source} to {refname} on {remote} (fast-forward, {} {})",
                incoming.len(),
                plural(incoming.len())
            );
            return Ok(0);
        }
        git.run(&["push", "-q", remote, &format!("{source}:{refname}")])
            .map_err(refuse)?;
        let _ = writeln!(
            err,
            "koshr: merged {} {} into {into} at {source} (fast-forward)",
            incoming.len(),
            plural(incoming.len())
        );
        return Ok(0);
    }

    // 5. Otherwise rebase.
    // a. The rebased commits go to the request's branch first, so it must be one koshr can push.
    let label = number.map_or_else(|| a.source.clone(), |n| format!("#{n}"));
    let head = match (&a.head, number) {
        (Some(head), _) => head.clone(),
        (None, None) => a.source.clone(),
        (None, Some(n)) => {
            return Err(refuse(format!(
                "{into} has moved on; the author must rebase #{n}, or pass --head <branch> if you can push to its branch"
            )));
        }
    };
    let merges = git
        .rev_list(&["--merges", &format!("{target}..{source}")])
        .map_err(refuse)?;
    if let Some(m) = merges.first() {
        return Err(refuse(format!(
            "{} is a merge commit and {into} has moved on; the author must rebase {label}",
            short(m)
        )));
    }

    // b. Replay each commit on the target in a temporary worktree, re-signed by the person.
    let wt = Worktree::add(git, &target)?;
    let mut rebased = Vec::with_capacity(incoming.len());
    for c in &incoming {
        if git
            .run_in(wt.path(), &["cherry-pick", "--no-commit", c])
            .is_err()
        {
            return Err(refuse(format!(
                "{} does not apply on {into}; the author must rebase",
                short(c)
            )));
        }
        let trailer = format!("Rebased-From: {c} signed-by {}", signers[c]);
        git.run_in(
            wt.path(),
            &["commit", "-q", "-S", "-C", c, "--trailer", &trailer],
        )
        .map_err(refuse)?;
        let out = git
            .run_in(wt.path(), &["rev-parse", "HEAD"])
            .map_err(refuse)?;
        rebased.push(String::from_utf8_lossy(&out).trim().to_owned());
    }
    drop(wt);
    let tip = rebased.last().cloned().unwrap_or_else(|| target.clone());

    // c. The result must verify under the same policy and ref before anything is pushed.
    if verify_all(git, verifier, &rebased, &refname, policy.as_ref(), err)?.is_none() {
        return Ok(1);
    }
    let n = rebased.len();
    if a.dry_run {
        let _ = writeln!(
            err,
            "koshr: would push {tip} to refs/heads/{head} and then to {refname} on {remote} (rebased, {n} {})",
            plural(n)
        );
        return Ok(0);
    }

    // d. The request's branch first, only if it is still where it was fetched.
    let lease = format!("--force-with-lease=refs/heads/{head}:{source}");
    git.run(&[
        "push",
        "-q",
        &lease,
        remote,
        &format!("{tip}:refs/heads/{head}"),
    ])
    .map_err(|e| refuse(format!("{e}; {into} is untouched")))?;

    // e. Then the target, never forced.
    git.run(&["push", "-q", remote, &format!("{tip}:{refname}")])
        .map_err(|e| {
            refuse(format!(
                "{e}; {head} is already rebased: run koshr merge again (it may now be a fast-forward)"
            ))
        })?;
    let _ = writeln!(
        err,
        "koshr: merged {n} {} into {into} at {tip} (rebased)",
        plural(n)
    );
    Ok(0)
}

/// A temporary worktree on a detached head, removed when dropped (on every exit path).
struct Worktree<'a> {
    git: &'a Git,
    path: PathBuf,
}

impl<'a> Worktree<'a> {
    fn add(git: &'a Git, at: &str) -> Step<Self> {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!("koshr-merge-{}-{nanos}", std::process::id()));
        let dir = path.to_string_lossy().into_owned();
        let wt = Self { git, path };
        git.run(&["worktree", "add", "-q", "--detach", &dir, at])
            .map_err(refuse)?;
        Ok(wt)
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Worktree<'_> {
    fn drop(&mut self) {
        let dir = self.path.to_string_lossy().into_owned();
        let _ = self.git.run(&["worktree", "remove", "--force", &dir]);
        let _ = std::fs::remove_dir_all(&self.path);
        let _ = self.git.run(&["worktree", "prune"]);
    }
}

/// The branch `refs/remotes/<remote>/HEAD` points at.
fn default_branch(git: &Git, remote: &str) -> Option<String> {
    let head = format!("refs/remotes/{remote}/HEAD");
    let out = git.run(&["symbolic-ref", "--quiet", &head]).ok()?;
    let target = String::from_utf8_lossy(&out).trim().to_owned();
    target
        .strip_prefix(&format!("refs/remotes/{remote}/"))
        .filter(|b| !b.is_empty())
        .map(str::to_owned)
}

/// Fetches request `n` from `refs/pull/<n>/head`, else `refs/merge-requests/<n>/head`, into
/// `refs/koshr/merge/<n>`, and returns its commit.
fn fetch_request(git: &Git, remote: &str, n: &str) -> Step<String> {
    let local = format!("refs/koshr/merge/{n}");
    for from in [
        format!("refs/pull/{n}/head"),
        format!("refs/merge-requests/{n}/head"),
    ] {
        let spec = format!("+{from}:{local}");
        if git.ok(&["fetch", "-q", remote, &spec]) {
            return rev(git, &local)
                .ok_or_else(|| refuse(format!("#{n} on {remote} does not name a commit")));
        }
    }
    Err(refuse(format!(
        "no pull or merge request #{n} on {remote} (neither refs/pull/{n}/head nor refs/merge-requests/{n}/head)"
    )))
}

/// The policy read from `.koshr/signers.toml` at `target`; a malformed file refuses the merge.
fn read_policy(git: &Git, target: &str) -> Step<Option<Policy>> {
    match git.file_at(target, Policy::PATH).map_err(refuse)? {
        None => Ok(None),
        Some(bytes) => Policy::parse(&String::from_utf8_lossy(&bytes))
            .map(Some)
            .map_err(|e| refuse(e.to_string())),
    }
}

/// Verifies each commit for `refname` under `policy`, printing one `koshr:` line per refusal.
/// Returns each commit's signer's user_id, or None when any was refused.
fn verify_all(
    git: &Git,
    verifier: &Verifier,
    commits: &[String],
    refname: &str,
    policy: Option<&Policy>,
    err: &mut dyn Write,
) -> Step<Option<HashMap<String, String>>> {
    let mut signers = HashMap::new();
    let mut refused = false;
    for oid in commits {
        let raw = git.raw(oid).map_err(refuse)?;
        match verifier.verify(oid, ObjectKind::Commit, &raw, Some(refname), policy) {
            Verdict::Accepted(ok) => {
                signers.insert(oid.clone(), ok.user_id);
            }
            Verdict::Refused(r) => {
                refused = true;
                let _ = writeln!(
                    err,
                    "koshr: refused {} on {refname}: {}",
                    short(oid),
                    r.reason
                );
            }
        }
    }
    Ok((!refused).then_some(signers))
}
