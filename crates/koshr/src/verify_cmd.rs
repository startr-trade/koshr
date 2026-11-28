//! `koshr verify --pre-receive`: the hook that refuses a push carrying an object whose signature
//! does not verify against an identity bound in Sigillr; and `koshr verify <range>`, the same
//! check over a range of commits, run by a CI job.

use std::io::{BufRead, Write};

use koshr_verify::{ObjectKind, Policy, Verdict, Verifier};

use crate::git::Git;

/// After this many refusal lines the rest are counted, not printed.
const MAX_LINES: usize = 50;

/// Collects the `koshr:` lines and caps what is printed.
struct Report<'a> {
    err: &'a mut dyn Write,
    lines: usize,
    refused: bool,
}

impl Report<'_> {
    fn line(&mut self, text: &str) {
        self.refused = true;
        self.lines += 1;
        if self.lines <= MAX_LINES {
            let _ = writeln!(self.err, "koshr: {text}");
        }
    }

    fn refuse(&mut self, oid: &str, refname: &str, why: &dyn std::fmt::Display) {
        let short = &oid[..oid.len().min(12)];
        self.line(&format!("refused {short} on {refname}: {why}"));
    }

    fn finish(self) -> i32 {
        if self.lines > MAX_LINES {
            let _ = writeln!(self.err, "koshr: and {} more", self.lines - MAX_LINES);
        }
        let _ = self.err.flush();
        i32::from(self.refused)
    }
}

fn is_zero(oid: &str) -> bool {
    oid.bytes().all(|b| b == b'0')
}

/// Reads git's pre-receive lines (`<old> <new> <ref>`) from `input` and verifies every object
/// each ref update adds. Returns 0 when everything verifies and nothing was printed, else 1, with
/// one `koshr:` line per refused object (at most 50, then a count) on `err`.
pub fn pre_receive(
    git: &Git,
    verifier: &Verifier,
    input: &mut dyn BufRead,
    err: &mut dyn Write,
) -> i32 {
    let mut report = Report {
        err,
        lines: 0,
        refused: false,
    };
    let mut text = String::new();
    if let Err(e) = input.read_to_string(&mut text) {
        report.line(&format!("cannot read the pushed refs: {e}"));
        return report.finish();
    }
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let [old, new, refname] = fields[..] else {
            report.line(&format!("cannot read the pre-receive line {line:?}"));
            continue;
        };
        if let Err(e) = check_ref(git, verifier, old, new, refname, &mut report) {
            report.line(&e);
        }
    }
    report.finish()
}

/// Verifies one ref update; an Err is a fault of git or the policy lookup.
fn check_ref(
    git: &Git,
    verifier: &Verifier,
    old: &str,
    new: &str,
    refname: &str,
    report: &mut Report<'_>,
) -> Result<(), String> {
    // A deletion adds nothing.
    if is_zero(new) {
        return Ok(());
    }
    // The policy in force is the one the ref already has, never the one being pushed.
    let policy_text = if !is_zero(old) {
        git.file_at(old, Policy::PATH)?
    } else if git.ok(&["rev-parse", "--verify", "--quiet", "HEAD^{commit}"]) {
        git.file_at("HEAD", Policy::PATH)?
    } else {
        None
    };
    let policy = match policy_text {
        None => Ok(None),
        Some(bytes) => Policy::parse(&String::from_utf8_lossy(&bytes)).map(Some),
    };

    let mut objects: Vec<(String, ObjectKind)> = Vec::new();
    let commit = match git.kind(new)? {
        ObjectKind::Tag => {
            objects.push((new.to_owned(), ObjectKind::Tag));
            let peeled = git.run(&["rev-parse", "--verify", &format!("{new}^{{commit}}")])?;
            String::from_utf8_lossy(&peeled).trim().to_owned()
        }
        ObjectKind::Commit => new.to_owned(),
    };
    for oid in git.rev_list(&[&commit, "--not", "--all"])? {
        objects.push((oid, ObjectKind::Commit));
    }

    let policy = match policy {
        Ok(policy) => policy,
        Err(e) => {
            for (oid, _) in &objects {
                report.refuse(oid, refname, &e);
            }
            return Ok(());
        }
    };
    for (oid, kind) in objects {
        let raw = git.raw(&oid)?;
        if let Verdict::Refused(r) =
            verifier.verify(&oid, kind, &raw, Some(refname), policy.as_ref())
        {
            report.refuse(&oid, refname, &r.reason);
        }
    }
    Ok(())
}

/// `koshr verify <range>`: the arguments of the range mode.
pub struct RangeArgs {
    /// Anything `git rev-list` takes, normally `A..B`.
    pub range: String,
    /// The branch the commits are going to (`refs/heads/main`).
    pub refname: Option<String>,
    /// Where the policy is read from; defaults to `A` of an `A..B` range.
    pub policy_ref: Option<String>,
}

/// `A` of a range of the form `A..B` (not `A...B`), else None.
fn range_base(range: &str) -> Option<&str> {
    let (base, tip) = range.split_once("..")?;
    if base.is_empty() || tip.is_empty() || tip.starts_with('.') {
        return None;
    }
    Some(base)
}

/// Verifies each commit of `git rev-list --reverse <range>`. Prints one line per refused commit
/// on `out` (`<full oid> <reason>`), then the count on `err`. Returns 0 when every commit passes,
/// 1 when any is refused, 2 for a usage or configuration fault. The policy is read from
/// `policy_ref` (default: `A` of `A..B`), never from the commits being checked.
pub fn range(
    git: &Git,
    verifier: &Verifier,
    a: &RangeArgs,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let fault = |err: &mut dyn Write, e: &str| {
        let _ = writeln!(err, "koshr: {e}");
        let _ = err.flush();
        2
    };
    let policy_ref = a.policy_ref.as_deref().or_else(|| range_base(&a.range));
    let policy_text = match policy_ref.map(|r| git.file_at(r, Policy::PATH)) {
        None => None,
        Some(Ok(text)) => text,
        Some(Err(e)) => return fault(err, &e),
    };
    let policy = match policy_text {
        None => Ok(None),
        Some(_) if a.refname.is_none() => {
            let e = format!(
                "{} sets a signers policy: pass --ref with the full name of the branch the commits are going to",
                Policy::PATH
            );
            return fault(err, &e);
        }
        Some(bytes) => Policy::parse(&String::from_utf8_lossy(&bytes)).map(Some),
    };
    let commits = match git.rev_list(&[&a.range]) {
        Ok(commits) => commits,
        Err(e) => return fault(err, &e),
    };
    let mut refused = 0;
    for oid in &commits {
        let reason = match &policy {
            // A policy that does not parse refuses every commit, as the hook does.
            Err(e) => Some(e.to_string()),
            Ok(policy) => {
                let raw = match git.raw(oid) {
                    Ok(raw) => raw,
                    Err(e) => return fault(err, &e),
                };
                let refname = a.refname.as_deref();
                match verifier.verify(oid, ObjectKind::Commit, &raw, refname, policy.as_ref()) {
                    Verdict::Refused(r) => Some(r.reason.to_string()),
                    Verdict::Accepted(_) => None,
                }
            }
        };
        if let Some(reason) = reason {
            refused += 1;
            let _ = writeln!(out, "{oid} {reason}");
        }
    }
    let _ = out.flush();
    let total = commits.len();
    if refused > 0 {
        let _ = writeln!(err, "koshr: {refused} of {total} commits refused");
    } else {
        let _ = writeln!(err, "koshr: {total} commits verified");
    }
    let _ = err.flush();
    i32::from(refused > 0)
}
