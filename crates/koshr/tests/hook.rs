//! `koshr verify --pre-receive` installed as a bare repository's pre-receive hook (FTR-003).
//! Built with `--features test-resolver`; needs `git` 2.34 or later and `ssh-keygen`.

mod common;

use common::Sandbox;

/// R-1: three signed commits and a signed tag are pushed and arrive.
#[test]
fn hook_accepts_push_of_signed_commits() {
    let mut sb = Sandbox::new("accepts");
    let alice = sb.key("alice");
    let server = sb.server("server.git");
    let work = sb.clone(&server, "work", &alice);
    sb.commit(&work, "a.txt", "a\n", true);
    sb.commit(&work, "b.txt", "b\n", true);
    let head = sb.commit(&work, "c.txt", "c\n", true);
    sb.git(&work, &["tag", "-s", "-m", "v1", "v1"]);
    let tag = sb.git(&work, &["rev-parse", "v1"]);

    let out = sb.git_out(&work, &["push", "-q", "origin", "main", "v1"]);
    assert!(
        out.status.success(),
        "push refused: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(sb.rev(&server, "refs/heads/main"), Some(head));
    assert_eq!(sb.rev(&server, "refs/tags/v1"), Some(tag));
}

/// R-2: one unsigned commit among signed ones refuses the push, names the commit, and leaves the
/// server's ref unchanged.
#[test]
fn hook_refuses_push_with_unsigned_commit() {
    let mut sb = Sandbox::new("refuses");
    let alice = sb.key("alice");
    let server = sb.server("server.git");
    let work = sb.clone(&server, "work", &alice);
    let base = sb.commit(&work, "a.txt", "a\n", true);
    sb.git(&work, &["push", "-q", "origin", "main"]);

    sb.commit(&work, "b.txt", "b\n", true);
    let unsigned = sb.commit(&work, "c.txt", "c\n", false);
    sb.commit(&work, "d.txt", "d\n", true);
    let out = sb.git_out(&work, &["push", "-q", "origin", "main"]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "push accepted: {stderr}");
    let line = format!("koshr: refused {} on refs/heads/main: ", &unsigned[..12]);
    assert!(stderr.contains(&line), "stderr: {stderr}");
    assert!(stderr.contains("not signed"), "stderr: {stderr}");
    assert_eq!(
        stderr.matches("koshr: refused").count(),
        1,
        "stderr: {stderr}"
    );
    assert_eq!(sb.rev(&server, "refs/heads/main"), Some(base));
}

/// R-3: deleting a branch, and pushing a new branch at an existing commit, both pass.
#[test]
fn hook_accepts_ref_deletion() {
    let mut sb = Sandbox::new("deletion");
    let alice = sb.key("alice");
    let server = sb.server("server.git");
    let work = sb.clone(&server, "work", &alice);
    let first = sb.commit(&work, "a.txt", "a\n", true);
    sb.commit(&work, "b.txt", "b\n", true);
    sb.git(&work, &["push", "-q", "origin", "main"]);

    let out = sb.git_out(
        &work,
        &["push", "-q", "origin", &format!("{first}:refs/heads/old")],
    );
    assert!(
        out.status.success(),
        "new branch at an existing commit refused: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(sb.rev(&server, "refs/heads/old"), Some(first));

    let out = sb.git_out(&work, &["push", "-q", "origin", "--delete", "old"]);
    assert!(
        out.status.success(),
        "deletion refused: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(sb.rev(&server, "refs/heads/old"), None);
}

/// R-5: the policy in force is main's before the push: bob's push that rewrites it to name bob
/// is refused, and alice's push passes.
#[test]
fn hook_reads_policy_from_ref_before_push() {
    let mut sb = Sandbox::new("policy");
    let alice = sb.key("alice");
    let bob = sb.key("bob");
    let server = sb.server("server.git");
    let work = sb.clone(&server, "work", &alice);
    let policy = |signers: &str| {
        format!("version = 1\n\n[[rule]]\nrefs = [\"refs/heads/main\"]\nsigners = [{signers}]\n")
    };
    let base = sb.commit(&work, ".koshr/signers.toml", &policy("\"alice\""), true);
    sb.git(&work, &["push", "-q", "origin", "main"]);

    sb.sign_with(&work, &bob);
    let bobs = sb.commit(
        &work,
        ".koshr/signers.toml",
        &policy("\"alice\", \"bob\""),
        true,
    );
    let out = sb.git_out(&work, &["push", "-q", "origin", "main"]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "bob's push accepted: {stderr}");
    let line = format!(
        "koshr: refused {} on refs/heads/main: bob may not sign refs/heads/main",
        &bobs[..12]
    );
    assert!(stderr.contains(&line), "stderr: {stderr}");
    assert_eq!(sb.rev(&server, "refs/heads/main"), Some(base.clone()));

    sb.git(&work, &["reset", "-q", "--hard", &base]);
    sb.sign_with(&work, &alice);
    let alices = sb.commit(&work, "a.txt", "a\n", true);
    let out = sb.git_out(&work, &["push", "-q", "origin", "main"]);
    assert!(
        out.status.success(),
        "alice's push refused: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(sb.rev(&server, "refs/heads/main"), Some(alices));
}
