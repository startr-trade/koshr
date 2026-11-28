//! `scripts/install.sh` installs the archive that matches this machine and refuses a corrupted one
//! (FTR-006 R-1, R-2).
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn repo_root() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    dir.parent()
        .and_then(|p| p.parent())
        .expect("two levels below the repository root")
        .to_path_buf()
}

fn host_target() -> &'static str {
    let uname = |flag: &str| {
        let out = Command::new("uname").arg(flag).output().expect("uname");
        String::from_utf8(out.stdout)
            .expect("utf8")
            .trim()
            .to_string()
    };
    match (uname("-s").as_str(), uname("-m").as_str()) {
        ("Linux", "x86_64" | "amd64") => "x86_64-unknown-linux-musl",
        ("Linux", "aarch64" | "arm64") => "aarch64-unknown-linux-musl",
        ("Darwin", "x86_64") => "x86_64-apple-darwin",
        ("Darwin", "arm64" | "aarch64") => "aarch64-apple-darwin",
        other => panic!("unsupported host for the install test: {other:?}"),
    }
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("koshr-install-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch dir");
    dir
}

fn run_ok(cmd: &mut Command) {
    let out = cmd.output().expect("spawn");
    assert!(
        out.status.success(),
        "{cmd:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A fixture release in `base/v<version>/`: the archive for this machine, built from the test
/// binary, and its `.sha256`. Returns the archive's path.
fn fixture(base: &Path, version: &str) -> PathBuf {
    let rel = base.join(format!("v{version}"));
    let name = format!("koshr-{version}-{}", host_target());
    let src = base.join("src").join(&name);
    std::fs::create_dir_all(&src).expect("src");
    std::fs::copy(env!("CARGO_BIN_EXE_koshr"), src.join("koshr")).expect("copy binary");
    std::fs::create_dir_all(&rel).expect("release dir");
    let archive = format!("{name}.tar.gz");
    run_ok(
        Command::new("tar")
            .arg("-czf")
            .arg(rel.join(&archive))
            .arg("-C")
            .arg(base.join("src"))
            .arg(&name),
    );
    run_ok(
        Command::new("sh")
            .args([
                "-c",
                &format!(
                    "(sha256sum {archive} 2>/dev/null || shasum -a 256 {archive}) > {archive}.sha256"
                ),
            ])
            .current_dir(&rel),
    );
    rel.join(archive)
}

fn install(base: &Path, dir: &Path) -> Output {
    Command::new("sh")
        .arg(repo_root().join("scripts/install.sh"))
        .env("KOSHR_BASE_URL", format!("file://{}", base.display()))
        .env("KOSHR_VERSION", "9.9.9")
        .env("KOSHR_INSTALL_DIR", dir)
        .env_remove("GITHUB_PATH")
        .output()
        .expect("run install.sh")
}

/// R-1. The script picks the archive for this machine from the release folder and installs a
/// working `koshr`.
#[test]
fn install_script_installs_matching_archive() {
    let base = scratch("ok");
    fixture(&base, "9.9.9");
    let dir = base.join("bin");
    let out = install(&base, &dir);
    assert!(
        out.status.success(),
        "install failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let ver = Command::new(dir.join("koshr"))
        .arg("--version")
        .output()
        .expect("run the installed koshr");
    assert!(
        ver.status.success(),
        "the installed koshr does not run: {ver:?}"
    );
    assert!(String::from_utf8_lossy(&ver.stdout).contains("koshr"));
    let _ = std::fs::remove_dir_all(&base);
}

/// R-2 (second half). A corrupted archive exits 1, names the mismatch and leaves the folder empty.
#[test]
fn install_script_refuses_corrupted_archive() {
    let base = scratch("bad");
    let archive = fixture(&base, "9.9.9");
    let mut bytes = std::fs::read(&archive).expect("archive");
    bytes.extend_from_slice(b"corrupt");
    std::fs::write(&archive, bytes).expect("write");
    let dir = base.join("bin");
    let out = install(&base, &dir);
    assert_eq!(out.status.code(), Some(1), "a mismatch must exit 1");
    assert!(String::from_utf8_lossy(&out.stderr).contains("checksum mismatch"));
    assert!(!dir.join("koshr").exists(), "nothing may be installed");
    let _ = std::fs::remove_dir_all(&base);
}
