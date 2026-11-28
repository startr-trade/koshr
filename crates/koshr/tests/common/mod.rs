//! Test helpers: temporary repositories, throwaway SSH signing keys made with `ssh-keygen`, and
//! the resolver file that binds them. Every git call runs with the global and system git config
//! turned off and HOME inside the temporary directory, so the machine's own config never leaks in.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(0);

/// A temporary directory holding the keys, the resolver file and the repositories; removed on drop.
pub struct Sandbox {
    pub root: PathBuf,
    keys: Vec<(String, String)>,
}

/// A throwaway SSH signing key.
pub struct Key {
    pub private: PathBuf,
    pub fingerprint: String,
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// Runs `git` in `dir` with only the test's own config.
pub fn git_cmd(home: &Path, dir: &Path) -> Command {
    let mut c = Command::new("git");
    c.current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("HOME", home)
        .env_remove("SSH_AUTH_SOCK")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("KOSHR_SIGILLR_URL")
        .env_remove("KOSHR_SIGILLR_MIRROR")
        .env_remove("KOSHR_SIGILLR_PINS")
        .env_remove("KOSHR_TEST_RESOLVER");
    c
}

impl Sandbox {
    pub fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "koshr-test-{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("make the sandbox");
        Self { root, keys: vec![] }
    }

    pub fn path(&self, rel: &str) -> PathBuf {
        self.root.join(rel)
    }

    /// `git <args>` in `dir`; panics unless it exits 0, and returns trimmed stdout.
    pub fn git(&self, dir: &Path, args: &[&str]) -> String {
        let out = self.git_out(dir, args);
        assert!(
            out.status.success(),
            "git {args:?} in {}: {}",
            dir.display(),
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    /// `git <args>` in `dir`, whatever its exit status.
    pub fn git_out(&self, dir: &Path, args: &[&str]) -> Output {
        git_cmd(&self.root, dir)
            .args(args)
            .output()
            .expect("git runs")
    }

    /// A new ed25519 key made with `ssh-keygen`, bound in the resolver file to `user_id`.
    pub fn key(&mut self, user_id: &str) -> Key {
        let private = self.path(&format!("key-{user_id}"));
        let out = Command::new("ssh-keygen")
            .args(["-q", "-t", "ed25519", "-N", "", "-C", user_id, "-f"])
            .arg(&private)
            .env("HOME", &self.root)
            .output()
            .expect("ssh-keygen runs");
        assert!(out.status.success(), "ssh-keygen: {out:?}");
        let public = std::fs::read_to_string(private.with_extension("pub")).expect("public key");
        let key = ssh_key::PublicKey::from_openssh(public.trim()).expect("parse the public key");
        let fingerprint =
            koshr_verify::sshsig::fingerprint(key.key_data()).expect("fingerprint of the key");
        self.keys.push((fingerprint.clone(), user_id.to_owned()));
        self.write_resolver();
        Key {
            private,
            fingerprint,
        }
    }

    /// The resolver file `koshr_verify::testing::FileResolver` reads.
    pub fn resolver_file(&self) -> PathBuf {
        self.path("resolver.json")
    }

    fn write_resolver(&self) {
        let entries: Vec<String> = self
            .keys
            .iter()
            .map(|(fp, user)| {
                format!(
                    r#""{fp}": {{"ok": {{"user_id": "{user}", "key_valid": true, "key_status": "active", "signing": true, "identity_status": "active", "proofing": "verified", "registry_commit": "test", "checked_at": "2026-01-01T00:00:00Z"}}}}"#
                )
            })
            .collect();
        std::fs::write(
            self.resolver_file(),
            format!("{{{}}}\n", entries.join(",\n")),
        )
        .expect("write the resolver file");
    }

    /// A bare "server" repository whose pre-receive hook runs `koshr verify --pre-receive`
    /// against the resolver file.
    pub fn server(&self, name: &str) -> PathBuf {
        let dir = self.path(name);
        self.git(&self.root, &["init", "-q", "--bare", "-b", "main", name]);
        self.git(
            &dir,
            &["config", "koshr.sigillr", "https://sigillr.invalid"],
        );
        let hook = dir.join("hooks/pre-receive");
        std::fs::write(
            &hook,
            format!(
                "#!/bin/sh\nKOSHR_TEST_RESOLVER='{}'\nexport KOSHR_TEST_RESOLVER\nexec '{}' verify --pre-receive\n",
                self.resolver_file().display(),
                env!("CARGO_BIN_EXE_koshr")
            ),
        )
        .expect("write the hook");
        make_executable(&hook);
        dir
    }

    /// A bare repository with no hooks, standing in for a git host.
    pub fn bare(&self, name: &str) -> PathBuf {
        self.git(&self.root, &["init", "-q", "--bare", "-b", "main", name]);
        self.path(name)
    }

    /// Runs `koshr <args>` in `dir` with the test's own git config and the resolver file.
    pub fn koshr(&self, dir: &Path, args: &[&str]) -> Output {
        let mut c = git_cmd(&self.root, dir);
        c.env("KOSHR_TEST_RESOLVER", self.resolver_file());
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_koshr"));
        cmd.current_dir(dir);
        for (k, v) in c.get_envs() {
            match v {
                Some(v) => cmd.env(k, v),
                None => cmd.env_remove(k),
            };
        }
        cmd.args(args).output().expect("koshr runs")
    }

    /// A clone of `server` that signs every commit and tag with `key`.
    pub fn clone(&self, server: &Path, name: &str, key: &Key) -> PathBuf {
        let dir = self.path(name);
        self.git(
            &self.root,
            &["clone", "-q", &server.display().to_string(), name],
        );
        self.git(&dir, &["config", "user.name", "Test Signer"]);
        self.git(&dir, &["config", "user.email", "signer@example.invalid"]);
        self.git(&dir, &["config", "gpg.format", "ssh"]);
        self.git(&dir, &["config", "commit.gpgsign", "true"]);
        self.git(&dir, &["config", "tag.gpgsign", "true"]);
        self.sign_with(&dir, key);
        dir
    }

    /// Signs from now on with `key`.
    pub fn sign_with(&self, dir: &Path, key: &Key) {
        self.git(
            dir,
            &[
                "config",
                "user.signingkey",
                &key.private.display().to_string(),
            ],
        );
    }

    /// Writes `file` and commits it, signed or not; returns the commit's oid.
    pub fn commit(&self, dir: &Path, file: &str, content: &str, signed: bool) -> String {
        let path = dir.join(file);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("make the file's folder");
        }
        std::fs::write(&path, content).expect("write the file");
        self.git(dir, &["add", file]);
        let sign = if signed {
            "commit.gpgsign=true"
        } else {
            "commit.gpgsign=false"
        };
        self.git(dir, &["-c", sign, "commit", "-q", "-m", file]);
        self.git(dir, &["rev-parse", "HEAD"])
    }

    /// The server's value of `refname`, if it has one.
    pub fn rev(&self, server: &Path, refname: &str) -> Option<String> {
        let out = self.git_out(server, &["rev-parse", "--verify", "--quiet", refname]);
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
    }
}

#[cfg(unix)]
pub fn make_executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).expect("chmod the hook");
}

#[cfg(not(unix))]
pub fn make_executable(_path: &Path) {}
