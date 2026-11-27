//! FTR-002's tracked tests. Run with `--features testing`.

use std::sync::Arc;

use koshr_verify::testing::{CHECKED_AT, MapResolver, bound};
use koshr_verify::{ObjectKind, Policy, Reason, ResolveError, Resolved, Verdict, Verifier};

const SSH_COMMIT: &[u8] = include_bytes!("fixtures/ssh-commit.raw");
const SSH_TAG: &[u8] = include_bytes!("fixtures/ssh-tag.raw");
const SSH_MERGE: &[u8] = include_bytes!("fixtures/ssh-merge.raw");
const UNSIGNED: &[u8] = include_bytes!("fixtures/unsigned-commit.raw");
const SSH_FP: &str = include_str!("fixtures/ssh-key.fp");
const SSH_FP2: &str = include_str!("fixtures/ssh-key2.fp");
const GPG_COMMIT: &[u8] = include_bytes!("fixtures/gpg-commit.raw");
const GPG_FP: &str = include_str!("fixtures/gpg-key.fp");
const GPG_KEY: &str = include_str!("fixtures/gpg-key.asc");

fn gpg_fp() -> &'static str {
    GPG_FP.trim()
}

/// The fixture key as Sigillr publishes it: user IDs stripped, armored.
fn stripped_gpg_key() -> String {
    use pgp::composed::{Deserializable, SignedPublicKey};
    let (mut key, _) = SignedPublicKey::from_string(GPG_KEY).expect("fixture key parses");
    assert!(!key.details.users.is_empty(), "fixture key has a user ID");
    key.details.users.clear();
    key.details.user_attributes.clear();
    key.to_armored_string(Default::default())
        .expect("key armors")
}

/// The same key as bare base64: the armor's body without its headers, footer or checksum.
fn bare_base64(armored: &str) -> String {
    armored
        .lines()
        .filter(|l| {
            !l.is_empty() && !l.starts_with("-----") && !l.starts_with('=') && !l.contains(": ")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn gpg_bound(public_key: Option<String>) -> Resolved {
    Resolved {
        public_key,
        ..bound("carol")
    }
}

const OID: &str = "0123456789abcdef0123456789abcdef01234567";

fn ssh_fp() -> &'static str {
    SSH_FP.trim()
}

fn verifier(resolver: MapResolver) -> (Verifier, Arc<MapResolver>) {
    let r = Arc::new(resolver);
    (Verifier::new(r.clone()), r)
}

fn commit(v: &Verifier, raw: &[u8]) -> Verdict {
    v.verify(OID, ObjectKind::Commit, raw, None, None)
}

fn reason(v: Verdict) -> Reason {
    match v {
        Verdict::Refused(r) => {
            assert_eq!(r.oid, OID);
            r.reason
        }
        Verdict::Accepted(a) => panic!("expected a refusal, got {a:?}"),
    }
}

/// Flips one byte of the signed message text, leaving the signature intact.
fn tamper(raw: &[u8]) -> Vec<u8> {
    let mut out = raw.to_vec();
    let at = out
        .windows(7)
        .rposition(|w| w == b"signed ")
        .expect("fixture message says signed");
    out[at] ^= 0x20;
    out
}

/// R-1: SSH-signed commit and tag by a bound key are accepted, naming the user and registry commit.
#[test]
fn ssh_signed_commit_by_bound_key_accepted() {
    let (v, _) = verifier(MapResolver::new().with(ssh_fp(), Ok(bound("alice"))));
    for (kind, raw) in [(ObjectKind::Commit, SSH_COMMIT), (ObjectKind::Tag, SSH_TAG)] {
        match v.verify(OID, kind, raw, None, None) {
            Verdict::Accepted(a) => {
                assert_eq!(a.oid, OID);
                assert_eq!(a.user_id, "alice");
                assert_eq!(a.fingerprint, ssh_fp());
                assert_eq!(a.registry_commit, "test");
                assert_eq!(a.proofing, "verified");
                assert_eq!(a.checked_at, CHECKED_AT);
            }
            other => panic!("{kind:?}: {other:?}"),
        }
    }
}

/// R-2: a GPG-signed commit by a bound key, with the registry's stripped key, is accepted;
/// with no key material it is refused.
#[test]
fn gpg_signed_commit_by_bound_key_accepted() {
    let armored = stripped_gpg_key();
    for key in [armored.clone(), bare_base64(&armored)] {
        let (v, _) = verifier(MapResolver::new().with(gpg_fp(), Ok(gpg_bound(Some(key)))));
        match commit(&v, GPG_COMMIT) {
            Verdict::Accepted(a) => {
                assert_eq!(a.user_id, "carol");
                assert_eq!(a.fingerprint, gpg_fp());
                assert_eq!(a.registry_commit, "test");
                assert_eq!(a.checked_at, CHECKED_AT);
            }
            other => panic!("{other:?}"),
        }
    }

    let (v, _) = verifier(MapResolver::new().with(gpg_fp(), Ok(gpg_bound(None))));
    assert_eq!(
        reason(commit(&v, GPG_COMMIT)),
        Reason::KeyMaterialMissing {
            fingerprint: gpg_fp().to_owned()
        }
    );

    let (v, _) = verifier(MapResolver::new());
    assert_eq!(
        reason(commit(&v, GPG_COMMIT)),
        Reason::UnknownKey {
            fingerprint: gpg_fp().to_owned()
        }
    );
}

/// R-3: an unsigned commit is refused.
#[test]
fn unsigned_commit_refused() {
    let (v, r) = verifier(MapResolver::new().with(ssh_fp(), Ok(bound("alice"))));
    assert_eq!(reason(commit(&v, UNSIGNED)), Reason::Unsigned);
    assert_eq!(
        reason(commit(&v, b"not an object")),
        Reason::Unparseable("not a git object: no header block".into())
    );
    let x509 = b"tree aa\ngpgsig -----BEGIN SIGNED MESSAGE-----\n abc\n -----END SIGNED MESSAGE-----\n\nmsg\n";
    assert_eq!(
        reason(commit(&v, x509)),
        Reason::UnsupportedSignature("x509")
    );
    assert_eq!(r.calls(), 0);
}

/// R-3: one payload byte flipped in each signed fixture is a bad signature, with no resolver call for SSH.
#[test]
fn tampered_commit_refused() {
    let (v, r) = verifier(MapResolver::new().with(ssh_fp(), Ok(bound("alice"))));
    for (kind, raw) in [
        (ObjectKind::Commit, SSH_COMMIT),
        (ObjectKind::Tag, SSH_TAG),
        (ObjectKind::Commit, SSH_MERGE),
    ] {
        let bad = tamper(raw);
        assert_ne!(bad, raw);
        let got = reason(v.verify(OID, kind, &bad, None, None));
        assert!(matches!(got, Reason::BadSignature(_)), "{kind:?}: {got:?}");
    }
    assert_eq!(r.calls(), 0, "no lookup before the signature verifies");

    // OpenPGP: the key comes from the registry, so the lookup precedes the check.
    let (v, _) =
        verifier(MapResolver::new().with(gpg_fp(), Ok(gpg_bound(Some(stripped_gpg_key())))));
    let bad = tamper(GPG_COMMIT);
    assert_ne!(bad, GPG_COMMIT);
    let got = reason(commit(&v, &bad));
    assert!(matches!(got, Reason::BadSignature(_)), "{got:?}");
}

/// R-4: a key bound to no identity is refused.
#[test]
fn commit_by_unbound_key_refused() {
    let (v, _) = verifier(MapResolver::new());
    assert_eq!(
        reason(commit(&v, SSH_COMMIT)),
        Reason::UnknownKey {
            fingerprint: ssh_fp().to_owned()
        }
    );
}

/// R-4: a revoked key is refused, with the revocation reason when given; a login-only key is refused.
#[test]
fn commit_by_revoked_key_refused() {
    let revoked = |reason: Option<&str>| Resolved {
        key_valid: false,
        key_status: "revoked".into(),
        revoked_reason: reason.map(str::to_owned),
        ..bound("alice")
    };

    let (v, _) = verifier(MapResolver::new().with(ssh_fp(), Ok(revoked(Some("key_compromise")))));
    let got = reason(commit(&v, SSH_COMMIT));
    assert_eq!(
        got,
        Reason::KeyNotValid {
            fingerprint: ssh_fp().to_owned(),
            status: "revoked".into(),
            revoked_reason: Some("key_compromise".into()),
        }
    );
    assert_eq!(
        got.to_string(),
        format!("signed by {} which is revoked (key compromise)", ssh_fp())
    );

    let (v, _) = verifier(MapResolver::new().with(ssh_fp(), Ok(revoked(None))));
    let got = reason(commit(&v, SSH_COMMIT));
    assert_eq!(
        got.to_string(),
        format!("signed by {} which is revoked", ssh_fp())
    );

    let login_only = Resolved {
        signing: false,
        ..bound("alice")
    };
    let (v, _) = verifier(MapResolver::new().with(ssh_fp(), Ok(login_only)));
    assert_eq!(
        reason(commit(&v, SSH_COMMIT)),
        Reason::NotASigningKey {
            fingerprint: ssh_fp().to_owned()
        }
    );
}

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

/// R-5: a ref's signers come from the first matching rule; `*` and `**`; malformed is an error;
/// a signer outside the rule is refused, the same commit on an unruled ref accepted.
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

    let (v, _) = verifier(MapResolver::new().with(ssh_fp(), Ok(bound("alice"))));
    let on = |refname: &str, policy: &Policy| {
        v.verify(
            OID,
            ObjectKind::Commit,
            SSH_COMMIT,
            Some(refname),
            Some(policy),
        )
    };
    assert_eq!(
        reason(on("refs/heads/main", &p)),
        Reason::NotInPolicy {
            user_id: "alice".into(),
            refname: "refs/heads/main".into()
        }
    );
    assert!(on("refs/heads/dev", &p).is_accepted());
    // Either half missing skips the check.
    assert!(
        v.verify(OID, ObjectKind::Commit, SSH_COMMIT, None, Some(&p))
            .is_accepted()
    );
    assert!(
        v.verify(
            OID,
            ObjectKind::Commit,
            SSH_COMMIT,
            Some("refs/heads/main"),
            None
        )
        .is_accepted()
    );
    // User ids compare in lower case.
    let upper = Policy::parse("version = 1\n[[rule]]\nrefs = [\"**\"]\nsigners = [\"ALICE\"]\n")
        .expect("parses");
    assert!(on("refs/heads/main", &upper).is_accepted());
}

/// R-6 (resolver half): no usable answer from the registry refuses the commit.
#[test]
fn cached_identity_accepted_only_within_lifetime() {
    let (v, _) = verifier(MapResolver::new().with(
        ssh_fp(),
        Err(ResolveError::Unreachable {
            detail: "cached answer past its lifetime".into(),
        }),
    ));
    assert_eq!(
        reason(commit(&v, SSH_COMMIT)),
        Reason::RegistryUnreachable("cached answer past its lifetime".into())
    );
}

/// R-7: a merge commit signed by a key the registry does not know (a server's) is refused.
#[test]
fn server_signed_merge_commit_refused() {
    let (v, _) = verifier(MapResolver::new().with(ssh_fp(), Ok(bound("alice"))));
    assert_eq!(
        reason(commit(&v, SSH_MERGE)),
        Reason::UnknownKey {
            fingerprint: SSH_FP2.trim().to_owned()
        }
    );
}

/// R-8: a stale mirror's answer is refused, naming the mirror and its sync time.
#[test]
fn stale_mirror_answer_refused() {
    let (v, _) = verifier(MapResolver::new().with(
        ssh_fp(),
        Err(ResolveError::StaleMirror {
            upstream: "https://registry.example.invalid".into(),
            synced: "2026-01-01T00:00:00Z".into(),
        }),
    ));
    let got = reason(commit(&v, SSH_COMMIT));
    assert!(matches!(got, Reason::StaleMirror { .. }), "{got:?}");
    let text = got.to_string();
    assert!(text.contains("https://registry.example.invalid"), "{text}");
    assert!(text.contains("2026-01-01T00:00:00Z"), "{text}");
}

/// R-8 (untracked): a registry server whose key matches none of the pins is refused, never
/// treated as unreachable.
#[test]
fn unpinned_server_key_refused() {
    let detail = "registry.example.invalid presented sha256:00ff";
    let (v, _) = verifier(MapResolver::new().with(
        ssh_fp(),
        Err(ResolveError::ServerKeyNotPinned {
            detail: detail.into(),
        }),
    ));
    let got = reason(commit(&v, SSH_COMMIT));
    assert_eq!(got, Reason::ServerKeyNotPinned(detail.into()));
    let text = got.to_string();
    assert!(text.contains("not one of the pinned keys"), "{text}");
    assert!(text.contains(detail), "{text}");
}

/// Performance: 1,000 verifications of one key make one lookup.
#[test]
fn thousand_commits_one_key_one_lookup() {
    let (v, r) = verifier(MapResolver::new().with(ssh_fp(), Ok(bound("alice"))));
    for _ in 0..1000 {
        assert!(commit(&v, SSH_COMMIT).is_accepted());
    }
    assert_eq!(r.calls(), 1);
}
