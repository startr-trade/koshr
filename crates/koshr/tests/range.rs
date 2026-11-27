//! `koshr verify <range>`, the check a CI job runs on a pull request's or a push's commits
//! (FTR-004). Built with `--features test-resolver`; needs `git` 2.34 or later and `ssh-keygen`.

mod common;

use std::path::Path;
use std::process::{Command, Output};

use common::{Key, Sandbox};

/// `koshr verify <args>` in `dir`, against the sandbox's resolver file, with only the test's own
/// git config.
fn verify(sb: &Sandbox, dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_koshr"))
        .arg("verify")
        .args(args)
        .args(["--sigillr", "https://sigillr.invalid"])
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("HOME", &sb.root)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("KOSHR_SIGILLR_URL")
        .env_remove("KOSHR_SIGILLR_MIRROR")
        .env_remove("KOSHR_SIGILLR_PINS")
        .env("KOSHR_TEST_RESOLVER", sb.resolver_file())
        .output()
        .expect("koshr runs")
}

fn stdout_lines(out: &Output) -> Vec<String> {
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::to_owned)
        .collect()
}

/// A repository with one signed base commit, signing with `key`.
fn repo(sb: &Sandbox, key: &Key) -> (std::path::PathBuf, String) {
    let server = sb.server("server.git");
    let work = sb.clone(&server, "work", key);
    let base = sb.commit(&work, "base.txt", "base\n", true);
    (work, base)
}

/// An SSH key Sigillr does not know: made with `ssh-keygen`, bound in no resolver entry.
fn unknown_key(sb: &Sandbox) -> Key {
    let private = sb.path("key-stranger");
    let out = Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "", "-C", "stranger", "-f"])
        .arg(&private)
        .env("HOME", &sb.root)
        .output()
        .expect("ssh-keygen runs");
    assert!(out.status.success(), "ssh-keygen: {out:?}");
    Key {
        private,
        fingerprint: String::new(),
    }
}

/// R-1: two unsigned commits among signed ones: exit 1 and exactly two stdout lines naming them;
/// an all-signed range: exit 0.
#[test]
fn verify_range_reports_each_failure() {
    let mut sb = Sandbox::new("range-each");
    let alice = sb.key("alice");
    let (work, base) = repo(&sb, &alice);
    let signed = sb.commit(&work, "a.txt", "a\n", true);
    let first = sb.commit(&work, "b.txt", "b\n", false);
    sb.commit(&work, "c.txt", "c\n", true);
    let second = sb.commit(&work, "d.txt", "d\n", false);
    let head = sb.commit(&work, "e.txt", "e\n", true);

    let out = verify(&sb, &work, &[&format!("{base}..{head}")]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "stderr: {stderr}");
    let lines = stdout_lines(&out);
    assert_eq!(lines.len(), 2, "stdout: {lines:?}");
    assert!(lines[0].starts_with(&format!("{first} ")), "{lines:?}");
    assert!(lines[1].starts_with(&format!("{second} ")), "{lines:?}");
    assert!(lines[0].contains("not signed"), "{lines:?}");
    assert!(
        stderr.contains("koshr: 2 of 5 commits refused"),
        "stderr: {stderr}"
    );

    let out = verify(&sb, &work, &[&format!("{base}..{signed}")]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "stderr: {stderr}");
    assert!(out.stdout.is_empty());
    assert!(
        stderr.contains("koshr: 1 commits verified"),
        "stderr: {stderr}"
    );
}

/// R-4: the base's policy names alice; the range, signed by bob, rewrites it to name bob: refused.
/// With a policy and no --ref the command exits 2.
#[test]
fn verify_range_reads_policy_from_base() {
    let mut sb = Sandbox::new("range-policy");
    let alice = sb.key("alice");
    let bob = sb.key("bob");
    let server = sb.server("server.git");
    let work = sb.clone(&server, "work", &alice);
    let policy = |signers: &str| {
        format!("version = 1\n\n[[rule]]\nrefs = [\"refs/heads/main\"]\nsigners = [{signers}]\n")
    };
    let base = sb.commit(&work, ".koshr/signers.toml", &policy("\"alice\""), true);

    sb.sign_with(&work, &bob);
    let bobs = sb.commit(&work, ".koshr/signers.toml", &policy("\"bob\""), true);
    let range = format!("{base}..{bobs}");

    let out = verify(&sb, &work, &[&range, "--ref", "refs/heads/main"]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "stderr: {stderr}");
    assert_eq!(
        stdout_lines(&out),
        vec![format!(
            "{bobs} bob may not sign refs/heads/main under .koshr/signers.toml"
        )]
    );

    let out = verify(&sb, &work, &[&range]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("--ref"));
}

/// R-5, first half: a merge commit signed by a key Sigillr does not know, on top of verified
/// commits: the push range fails and names that commit only.
#[test]
fn push_check_flags_server_made_merge_commit() {
    let mut sb = Sandbox::new("range-merge");
    let alice = sb.key("alice");
    let (work, before) = repo(&sb, &alice);
    sb.git(&work, &["checkout", "-q", "-b", "topic"]);
    sb.commit(&work, "t.txt", "t\n", true);
    sb.git(&work, &["checkout", "-q", "main"]);
    sb.commit(&work, "m.txt", "m\n", true);

    let stranger = unknown_key(&sb);
    sb.sign_with(&work, &stranger);
    sb.git(
        &work,
        &[
            "-c",
            "commit.gpgsign=true",
            "merge",
            "-q",
            "--no-ff",
            "-m",
            "Merge topic",
            "topic",
        ],
    );
    let merge = sb.git(&work, &["rev-parse", "HEAD"]);

    let out = verify(
        &sb,
        &work,
        &[&format!("{before}..{merge}"), "--ref", "refs/heads/main"],
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "stderr: {stderr}");
    let lines = stdout_lines(&out);
    assert_eq!(lines.len(), 1, "stdout: {lines:?}");
    assert!(lines[0].starts_with(&format!("{merge} ")), "{lines:?}");
    assert!(lines[0].contains("bound to no identity"), "{lines:?}");
}
