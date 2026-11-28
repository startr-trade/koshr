//! The install scripts verify the archive's checksum, the release attaches them and the Action
//! uses them (FTR-006).

use koshr_archtest::{read, repo_root};

/// R-2 (text half). Both scripts compute a SHA-256 and compare it before unpacking.
#[test]
fn install_scripts_verify_checksum() {
    let sh = read("scripts/install.sh");
    let cmp = sh
        .find(r#"[ "$expected" = "$actual" ]"#)
        .expect("install.sh has no checksum comparison");
    let tail = &sh[cmp..];
    let refusal = &tail[..tail
        .find("tar -xzf")
        .expect("install.sh has no unpack step")];
    assert!(
        sh.contains("sha256sum") && sh.contains("shasum -a 256"),
        "install.sh does not hash with SHA-256"
    );
    assert!(
        refusal.contains("checksum mismatch"),
        "install.sh does not refuse before unpacking"
    );

    let ps1 = read("scripts/install.ps1");
    assert!(
        ps1.contains("Get-FileHash -Algorithm SHA256"),
        "install.ps1 does not hash with SHA256"
    );
    let cmp = ps1
        .find("-ne $expected")
        .expect("install.ps1 has no checksum comparison");
    let tail = &ps1[cmp..];
    let refusal = &tail[..tail.find("Expand-Archive").expect("no extraction")];
    assert!(
        refusal.contains("checksum mismatch") && refusal.contains("exit 1"),
        "install.ps1 does not refuse (exit 1) before extracting"
    );
}

/// R-3. The release step attaches both scripts, `action.yml` runs `scripts/install.sh` and the
/// old `action/install.sh` is gone.
#[test]
fn release_attaches_install_scripts() {
    let release = read(".github/workflows/release.yml");
    let create = release
        .find("gh release create")
        .expect("release.yml has no gh release create step");
    let step = &release[create..];
    assert!(
        step.contains("scripts/install.sh") && step.contains("scripts/install.ps1"),
        "the release step does not attach both install scripts"
    );
    let action = read("action.yml");
    assert!(
        action.contains("scripts/install.sh"),
        "action.yml does not run scripts/install.sh"
    );
    assert!(
        !repo_root().join("action/install.sh").exists(),
        "action/install.sh must be removed"
    );
}

/// R-4. The install page names the same minimum Rust version as `rust-version` in `Cargo.toml`
/// and gives the one-line install for each system.
#[test]
fn install_page_states_minimum_rust() {
    let manifest: toml::Table = read("Cargo.toml").parse().expect("Cargo.toml parses");
    let version = manifest["workspace"]["package"]["rust-version"]
        .as_str()
        .expect("workspace rust-version");
    let page = read("docs/guide/installing.md");
    let want = format!("needs Rust {version} or newer");
    assert!(
        page.contains(&want),
        "docs/guide/installing.md must say `{want}`"
    );
    assert!(
        page.contains("install.sh | sh") && page.contains("install.ps1"),
        "the page gives the one-line install for each system"
    );
}
