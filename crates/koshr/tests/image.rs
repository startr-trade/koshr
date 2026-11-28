//! The container image (FTR-007). Needs docker and the musl target; run by `make e2e`.

use std::process::{Command, Output};

fn run(cmd: &mut Command) -> Output {
    cmd.output().expect("command runs")
}

/// R-3: `make image` builds the image, `docker run --rm <image> --version` prints
/// `koshr <version>`, and the image's user is 10001:10001.
#[test]
#[ignore = "builds and runs a container; run by make e2e"]
fn image_runs_koshr_version() {
    let tag = std::env::var("KOSHR_IMAGE").unwrap_or_else(|_| "koshr:test".to_owned());
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    // The caller holds the heavy lock around this test, so make builds without taking it again.
    let made = run(Command::new("make")
        .current_dir(&root)
        .args(["image", "HEAVY=", "HEAVY_DOCKER="])
        .arg(format!("IMAGE={tag}")));
    assert!(
        made.status.success(),
        "make image failed: {}",
        String::from_utf8_lossy(&made.stderr)
    );

    let out = run(Command::new("docker").args(["run", "--rm", &tag, "--version"]));
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let user = run(Command::new("docker").args(["inspect", "--format", "{{.Config.User}}", &tag]));
    let user = String::from_utf8_lossy(&user.stdout).trim().to_owned();
    let _ = run(Command::new("docker").args(["rmi", "-f", &tag]));

    assert!(out.status.success(), "docker run failed: {stdout}");
    assert_eq!(stdout, format!("koshr {}\n", env!("CARGO_PKG_VERSION")));
    assert_eq!(user, "10001:10001");
}
