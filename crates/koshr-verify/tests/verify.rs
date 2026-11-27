//! FTR-002's tracked tests. Run with `--features testing`.

use koshr_verify::Policy;

const POLICY: &str = r#"
version = 1

[[rule]]
refs = ["refs/heads/main"]
signers = ["Someone-Else"]

[[rule]]
refs = ["refs/heads/main", "refs/tags/*"]
signers = ["alice"]

[[rule]]
refs = ["refs/heads/release/**"]
signers = ["bob"]
"#;

/// R-5: a ref's signers come from the first matching rule; `*` and `**`; malformed is an error.
#[test]
fn signer_outside_policy_refused() {
    let p = Policy::parse(POLICY).expect("policy parses");
    // First matching rule wins.
    assert_eq!(
        p.signers_for("refs/heads/main"),
        Some(&["Someone-Else".to_owned()][..])
    );
    assert_eq!(p.signers_for("refs/heads/dev"), None);
    assert_eq!(
        p.signers_for("refs/tags/v1"),
        Some(&["alice".to_owned()][..])
    );
    assert_eq!(p.signers_for("refs/tags/a/b"), None, "* stops at /");
    assert_eq!(
        p.signers_for("refs/heads/release/1/2"),
        Some(&["bob".to_owned()][..]),
        "** crosses /"
    );

    for bad in [
        "version = 2\n",
        "[[rule]]\nrefs = [\"x\"]\nsigners = [\"a\"]\n",
        "version = 1\n[[rule]]\nsigners = [\"a\"]\n",
        "version = 1\n[[rule]]\nrefs = [\"x\"]\n",
        "version = 1\n[[rule]]\nrefs = [\"x\"]\nsigners = []\n",
        "version = 1\nunknown = true\n",
        "version = 1\n[[rule]]\nrefs = [\"x\"]\nsigners = [\"a\"]\nextra = 1\n",
        "version = 1\n[[rule]\n",
    ] {
        let e = Policy::parse(bad).expect_err(bad);
        assert!(e.0.contains("line "), "{bad:?} gave {:?}", e.0);
    }
}
