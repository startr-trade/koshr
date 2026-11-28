//! The GitLab CI template runs `koshr verify` on merge requests and protected pushes (FTR-004).

use koshr_archtest::read;

/// The lines of the `script:` section of the job `job`, trimmed.
fn script_lines(text: &str, job: &str) -> Vec<String> {
    let head = format!("{job}:");
    let job_lines: Vec<&str> = text
        .lines()
        .skip_while(|l| *l != head)
        .skip(1)
        .take_while(|l| l.is_empty() || l.starts_with(' ') || l.starts_with('#'))
        .collect();
    job_lines
        .iter()
        .skip_while(|l| l.trim_end() != "  script:")
        .skip(1)
        .take_while(|l| l.is_empty() || l.starts_with("    "))
        .map(|l| l.trim().to_owned())
        .collect()
}

/// R-3: the template's script lines call `koshr verify` with the merge request's range and the
/// protected push's range; the job runs on both, with full history, and runs in the released
/// koshr image.
#[test]
fn gitlab_template_runs_verify() {
    let text = read("templates/koshr-verify.gitlab-ci.yml");
    let script = script_lines(&text, "koshr-verify");
    let mr = r#"koshr verify "$CI_MERGE_REQUEST_DIFF_BASE_SHA..$CI_COMMIT_SHA" --ref "refs/heads/$CI_MERGE_REQUEST_TARGET_BRANCH_NAME""#;
    let push = r#"koshr verify "$CI_COMMIT_BEFORE_SHA..$CI_COMMIT_SHA" --ref "refs/heads/$CI_COMMIT_BRANCH""#;
    assert!(script.iter().any(|l| l == mr), "script: {script:?}");
    assert!(script.iter().any(|l| l == push), "script: {script:?}");

    assert!(text.contains("GIT_DEPTH: 0"), "the job needs full history");
    assert!(
        text.contains(r#"$CI_PIPELINE_SOURCE == "merge_request_event""#),
        "the job runs on merge requests"
    );
    assert!(
        text.contains(r#"$CI_COMMIT_REF_PROTECTED == "true""#),
        "the job runs on pushes to protected branches"
    );
    assert!(
        text.contains("ghcr.io/startr-trade/koshr:${KOSHR_VERSION}"),
        "the job runs in the released koshr image"
    );
    assert!(
        !text.contains("install.sh"),
        "the binary comes from the image, not a download"
    );
    assert!(text.contains("KOSHR_SIGILLR_URL"));
}
