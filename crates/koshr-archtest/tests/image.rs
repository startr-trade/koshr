//! The container image is built from a pinned base, runs as a non-root user, and is scanned
//! before it is published (FTR-007).

use koshr_archtest::read;

/// R-1: every `FROM` of an outside image has `@sha256:`, the last `USER` is a numeric non-zero
/// id, and nothing is added from a URL.
#[test]
fn image_runs_as_non_root_with_pinned_base() {
    let text = read("Containerfile");
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('#'))
        .collect();
    let mut stages: Vec<String> = vec![];
    let mut froms = 0;
    for l in lines.iter().filter(|l| l.starts_with("FROM ")) {
        froms += 1;
        let words: Vec<&str> = l.split_whitespace().collect();
        let image = words[1];
        if !stages.iter().any(|s| s == image) {
            assert!(image.contains("@sha256:"), "FROM not pinned by digest: {l}");
        }
        if let Some(i) = words.iter().position(|w| w.eq_ignore_ascii_case("AS")) {
            stages.push(words[i + 1].to_owned());
        }
    }
    assert!(froms >= 1, "no FROM");
    let user = lines
        .iter()
        .rev()
        .find_map(|l| l.strip_prefix("USER "))
        .expect("no USER instruction");
    let uid = user.split(':').next().unwrap();
    let n: u32 = uid
        .parse()
        .unwrap_or_else(|_| panic!("USER not numeric: {user}"));
    assert_ne!(n, 0, "USER is root");
    for l in lines.iter().filter(|l| l.starts_with("ADD ")) {
        assert!(!l.contains("://"), "ADD from a URL: {l}");
    }
}

/// The text of job `name` in release.yml and the names it needs.
fn release_job(name: &str) -> (String, Vec<String>) {
    let text = read(".github/workflows/release.yml");
    let head = format!("  {name}:");
    let body: Vec<&str> = text
        .lines()
        .skip_while(|l| *l != head)
        .skip(1)
        .take_while(|l| !l.starts_with("  ") || l.starts_with("   ") || l.is_empty())
        .collect();
    let needs = body
        .iter()
        .find_map(|l| l.strip_prefix("    needs:"))
        .unwrap_or("")
        .trim()
        .trim_matches(['[', ']'])
        .split(',')
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect();
    (body.join("\n"), needs)
}

/// R-2: job `image` needs `build` and `scan`, scans the image, and only then pushes and attests;
/// the push and attestation wait for a tag push or `publish`.
#[test]
fn image_scanned_before_publish() {
    let (body, needs) = release_job("image");
    assert!(!body.is_empty(), "no image job in release.yml");
    assert!(needs.iter().any(|n| n == "scan"), "image needs: {needs:?}");
    assert!(needs.iter().any(|n| n == "build"), "image needs: {needs:?}");
    let at = |needle: &str| {
        body.find(needle)
            .unwrap_or_else(|| panic!("image job has no `{needle}`"))
    };
    let scan = at("scan-type: image");
    assert!(body.contains("severity: HIGH,CRITICAL") && body.contains("ignore-unfixed: true"));
    assert!(body.contains("exit-code: \"1\""));
    let push = at("push: true");
    assert!(scan < push, "the image is pushed before it is scanned");
    assert!(scan < at("actions/attest-build-provenance@"));
    assert!(
        at("load: true") < scan,
        "the scanned image is not loaded first"
    );
    for needle in ["packages: write", "id-token: write", "attestations: write"] {
        assert!(body.contains(needle), "image lacks {needle}");
    }
    assert!(body.contains("ghcr.io/startr-trade/koshr"));
    let gate = "if: ${{ github.event_name == 'push' || inputs.publish }}";
    let gated: Vec<&str> = body
        .split("      - ")
        .filter(|s| s.contains(gate))
        .collect();
    assert!(
        gated.iter().any(|s| s.contains("push: true"))
            && gated.iter().any(|s| s.contains("attest-build-provenance@")),
        "the push and the attestation must wait for a tag push or inputs.publish"
    );
}
