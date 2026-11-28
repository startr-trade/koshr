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

/// The Forgejo image the end-to-end test runs, pinned by version.
const FORGEJO_IMAGE: &str = "codeberg.org/forgejo/forgejo:12.0.4";
const FORGEJO_USER: &str = "koshr";
const FORGEJO_PASSWORD: &str = "koshr-e2e-Passw0rd";

/// Removes the container, with its anonymous volumes, however the test ends.
struct Container(String);

impl Drop for Container {
    fn drop(&mut self) {
        let _ = std::process::Command::new("docker")
            .args(["rm", "-f", "-v", &self.0])
            .output();
    }
}

fn docker(args: &[&str]) -> String {
    let out = std::process::Command::new("docker")
        .args(args)
        .output()
        .expect("docker runs");
    assert!(
        out.status.success(),
        "docker {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

/// R-4: under a Forgejo container, with the musl build of koshr (KOSHR_E2E_BIN, which `make e2e`
/// builds) in `hooks/pre-receive.d/koshr`, a signed push over HTTP passes and an unsigned one is
/// refused with the same line as on plain git.
#[test]
#[ignore = "needs docker and the musl build: run by make e2e"]
fn hook_runs_under_forgejo() {
    let bin = std::env::var("KOSHR_E2E_BIN")
        .expect("KOSHR_E2E_BIN names the musl build of koshr (make e2e sets it)");
    assert!(std::path::Path::new(&bin).is_file(), "no binary at {bin}");
    let mut sb = Sandbox::new("forgejo");
    let alice = sb.key("alice");

    let name = format!("koshr-e2e-{}", std::process::id());
    let id = docker(&[
        "run",
        "-d",
        "--name",
        &name,
        "-p",
        "127.0.0.1::3000",
        "-e",
        "FORGEJO__security__INSTALL_LOCK=true",
        "-e",
        "FORGEJO__database__DB_TYPE=sqlite3",
        "-v",
        &format!("{bin}:/usr/local/bin/koshr:ro"),
        "-v",
        &format!("{}:/koshr/resolver.json:ro", sb.resolver_file().display()),
        FORGEJO_IMAGE,
    ]);
    let container = Container(id);
    let port = docker(&["port", &container.0, "3000/tcp"]);
    let base = format!("http://{}", port.lines().next().expect("a mapped port"));

    // Wait for the server.
    let ready = (0..90).any(|_| {
        let ok = std::process::Command::new("curl")
            .args(["-sf", "-o", "/dev/null", &format!("{base}/api/healthz")])
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            std::thread::sleep(std::time::Duration::from_secs(2));
        }
        ok
    });
    assert!(ready, "Forgejo did not come up at {base}");

    docker(&[
        "exec",
        "-u",
        "git",
        &container.0,
        "forgejo",
        "admin",
        "user",
        "create",
        "--admin",
        "--username",
        FORGEJO_USER,
        "--password",
        FORGEJO_PASSWORD,
        "--email",
        "koshr@example.invalid",
        "--must-change-password=false",
    ]);
    let out = std::process::Command::new("curl")
        .args([
            "-sf",
            "-u",
            &format!("{FORGEJO_USER}:{FORGEJO_PASSWORD}"),
            "-H",
            "Content-Type: application/json",
            "-d",
            r#"{"name":"project"}"#,
            &format!("{base}/api/v1/user/repos"),
        ])
        .output()
        .expect("curl runs");
    assert!(out.status.success(), "creating the repository: {out:?}");

    let hooks = format!("/data/git/repositories/{FORGEJO_USER}/project.git/hooks/pre-receive.d");
    let script = "#!/bin/sh\nKOSHR_TEST_RESOLVER=/koshr/resolver.json\nKOSHR_SIGILLR_URL=https://sigillr.invalid\nexport KOSHR_TEST_RESOLVER KOSHR_SIGILLR_URL\nexec /usr/local/bin/koshr verify --pre-receive\n";
    let mut child = std::process::Command::new("docker")
        .args([
            "exec",
            "-i",
            "-u",
            "git",
            &container.0,
            "sh",
            "-c",
            &format!("mkdir -p {hooks} && cat > {hooks}/koshr && chmod 755 {hooks}/koshr"),
        ])
        .stdin(std::process::Stdio::piped())
        .spawn()
        .expect("docker exec runs");
    {
        use std::io::Write;
        let mut stdin = child.stdin.take().expect("stdin");
        stdin.write_all(script.as_bytes()).expect("write the hook");
    }
    assert!(
        child.wait().expect("docker exec").success(),
        "installing the hook"
    );

    let url = format!(
        "http://{FORGEJO_USER}:{FORGEJO_PASSWORD}@{}/{FORGEJO_USER}/project.git",
        base.trim_start_matches("http://")
    );
    let work = sb.clone(std::path::Path::new(&url), "work", &alice);
    let signed = sb.commit(&work, "a.txt", "a\n", true);
    let out = sb.git_out(&work, &["push", "-q", "origin", "HEAD:refs/heads/main"]);
    assert!(
        out.status.success(),
        "signed push refused: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let unsigned = sb.commit(&work, "b.txt", "b\n", false);
    let out = sb.git_out(&work, &["push", "-q", "origin", "HEAD:refs/heads/main"]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "unsigned push accepted: {stderr}");
    let line = format!(
        "koshr: refused {} on refs/heads/main: the object is not signed",
        &unsigned[..12]
    );
    assert!(stderr.contains(&line), "stderr: {stderr}");

    let out = sb.git_out(&work, &["ls-remote", "origin", "refs/heads/main"]);
    let remote = String::from_utf8_lossy(&out.stdout);
    assert!(remote.starts_with(&signed), "server main moved: {remote}");
}
