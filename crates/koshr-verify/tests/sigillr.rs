//! The real resolver, `SigillrResolver`, against the client's `FakeTransport` and `FakeClock`.
#![cfg(feature = "sigillr")]

use std::sync::Arc;
use std::time::Duration;

use koshr_verify::{
    ObjectKind, Reason, ResolveError, Resolver, SigillrResolver, Verdict, Verifier,
};
use sigillr_client::testing::{FakeClock, FakeTransport};
use sigillr_client::{HttpResponse, TransportError, TransportErrorKind};

const SSH_COMMIT: &[u8] = include_bytes!("fixtures/ssh-commit.raw");
const SSH_FP: &str = include_str!("fixtures/ssh-key.fp");
const INSTANCE: &str = "https://sigillr.example.org";
const MIRROR: &str = "https://sigillr-mirror.example.org";
const COMMIT_ID: &str = "3f2a9c1e5b7d4f6a8c0e2b4d6f8a1c3e5b7d9f0a";
const OID: &str = "0123456789abcdef0123456789abcdef01234567";

fn fp() -> &'static str {
    SSH_FP.trim()
}

/// A key answer for the fixture key, bound to alice, cached for `max_age` seconds.
fn key_json(
    max_age: u32,
    key_status: &str,
    identity_status: &str,
    mirror: Option<bool>,
) -> Vec<u8> {
    let mirror = match mirror {
        Some(stale) => format!(
            r#", "mirror": {{ "upstream": "{INSTANCE}", "synced_at": "2026-11-23T08:00:00Z", "stale": {stale}, "stale_after_seconds": 86400 }}"#
        ),
        None => String::new(),
    };
    let revoked = if key_status == "revoked" {
        r#"{ "at": "2026-11-23T00:00:00Z", "by": "user", "reason": "key_compromise" }"#
    } else {
        "null"
    };
    format!(
        r#"{{
  "fingerprint": "{fp}", "key_type": "ssh", "algorithm": "ed25519", "usage": "signing",
  "status": "{key_status}", "not_before": "2026-11-22T00:00:00Z", "not_after": null,
  "revoked": {revoked}, "issuer": "self-signed", "user_id": "alice",
  "identity": {{ "user_id": "alice", "kind": "person", "pseudonym": "Alice", "proofing": "self-asserted", "status": "{identity_status}", "pending_recovery": null }},
  "registry_commit": "{COMMIT_ID}", "checked_at": "2026-11-23T08:30:00Z",
  "cache_max_age": {max_age}, "instance": "{INSTANCE}"{mirror}
}}"#,
        fp = fp()
    )
    .into_bytes()
}

fn ok(body: Vec<u8>) -> Result<HttpResponse, TransportError> {
    Ok(HttpResponse::new(200, vec![], body))
}

fn down() -> Result<HttpResponse, TransportError> {
    Err(TransportError::new(
        TransportErrorKind::Connect,
        "connection refused",
    ))
}

fn online(t: &Arc<FakeTransport>, c: &Arc<FakeClock>) -> SigillrResolver {
    SigillrResolver::with_transport(INSTANCE, None, &[], t.clone(), c.clone())
        .expect("a valid configuration")
}

fn verify(r: &Arc<SigillrResolver>) -> Verdict {
    // A fresh verifier per run, as each hook or CI run is: its memo never outlives the run.
    Verifier::new(r.clone() as Arc<dyn Resolver>).verify(
        OID,
        ObjectKind::Commit,
        SSH_COMMIT,
        None,
        None,
    )
}

/// R-6, the client half: an answer read at t0 is served at +59 s with no request; at +61 s,
/// with the registry down, the commit is refused.
#[test]
fn cached_identity_accepted_only_within_lifetime() {
    let t = FakeTransport::new();
    let c = FakeClock::new();
    t.push(ok(key_json(60, "active", "active", None)));
    let r = Arc::new(online(&t, &c));

    assert!(verify(&r).is_accepted());
    assert_eq!(t.calls(), 1);

    c.advance(Duration::from_secs(59));
    assert!(verify(&r).is_accepted());
    assert_eq!(t.calls(), 1, "served from the cache, no request");

    t.push(down());
    c.advance(Duration::from_secs(2));
    match verify(&r) {
        Verdict::Refused(refusal) => {
            assert!(
                matches!(refusal.reason, Reason::RegistryUnreachable(_)),
                "{:?}",
                refusal.reason
            )
        }
        v => panic!("accepted past the lifetime: {v:?}"),
    }
    assert_eq!(t.calls(), 2);
}

/// R-6: koshr sets no cap above the client's: a 600 s server answer lives 60 s, the client's cap.
#[test]
fn verifier_sets_no_cap_above_client_default() {
    let t = FakeTransport::new();
    let c = FakeClock::new();
    t.push(ok(key_json(600, "active", "active", None)));
    let r = online(&t, &c);

    assert!(r.key(fp()).is_ok());
    c.advance(Duration::from_secs(59));
    assert!(r.key(fp()).is_ok());
    assert_eq!(t.calls(), 1, "within 60 s: from the cache");

    t.push(down());
    c.advance(Duration::from_secs(2));
    assert!(
        matches!(r.key(fp()), Err(ResolveError::Unreachable { .. })),
        "a 600 s answer must not outlive the client's 60 s cap"
    );
    assert_eq!(t.calls(), 2);
}

/// Found, not found, stale mirror, server key not pinned and unreachable map to koshr's types.
#[test]
fn resolver_maps_client_answers() {
    // Found: every field from the answer.
    let t = FakeTransport::new();
    t.push(ok(key_json(60, "revoked", "disabling", None)));
    let got = online(&t, &FakeClock::new()).key(fp()).expect("found");
    assert_eq!(got.user_id, "alice");
    assert!(!got.key_valid);
    assert_eq!(got.key_status, "revoked");
    assert!(got.signing);
    assert_eq!(got.revoked_reason.as_deref(), Some("key_compromise"));
    assert_eq!(got.identity_status, "disabling");
    assert_eq!(got.proofing, "self-asserted");
    assert_eq!(got.public_key, None);
    assert_eq!(got.registry_commit, COMMIT_ID);
    assert_eq!(got.checked_at, "2026-11-23T08:30:00Z");

    // Valid: an active key of a disabling identity (Sigillr's rule).
    let t = FakeTransport::new();
    t.push(ok(key_json(60, "active", "disabling", None)));
    assert!(
        online(&t, &FakeClock::new())
            .key(fp())
            .expect("found")
            .key_valid
    );

    // Not found.
    let t = FakeTransport::new();
    t.push(Ok(HttpResponse::new(
        404,
        vec![],
        format!(
            r#"{{"type":"about:blank","title":"Not Found","status":404,"code":"key_not_found","cache_max_age":30,"registry_commit":"{COMMIT_ID}"}}"#
        )
        .into_bytes(),
    )));
    assert_eq!(
        online(&t, &FakeClock::new()).key(fp()),
        Err(ResolveError::NotFound {
            registry_commit: Some(COMMIT_ID.to_owned())
        })
    );

    // Stale mirror.
    let t = FakeTransport::new();
    t.push(ok(key_json(60, "active", "active", Some(true))));
    let m =
        SigillrResolver::with_transport(INSTANCE, Some(MIRROR), &[], t.clone(), FakeClock::new())
            .expect("a valid configuration");
    assert_eq!(
        m.key(fp()),
        Err(ResolveError::StaleMirror {
            upstream: INSTANCE.to_owned(),
            synced: "2026-11-23T08:00:00Z".to_owned()
        })
    );
    assert!(t.urls()[0].starts_with(MIRROR), "{:?}", t.urls());

    // A fresh mirror answers.
    let t = FakeTransport::new();
    t.push(ok(key_json(60, "active", "active", Some(false))));
    let m =
        SigillrResolver::with_transport(INSTANCE, Some(MIRROR), &[], t.clone(), FakeClock::new())
            .expect("a valid configuration");
    assert!(m.key(fp()).expect("found").key_valid);

    // Server key not pinned: its own error, never Unreachable.
    let t = FakeTransport::new();
    t.push(Err(TransportError::new(
        TransportErrorKind::ServerKeyNotPinned,
        "the server's key is not pinned",
    )));
    let pins = vec!["sha256//AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=".to_owned()];
    let p = SigillrResolver::with_transport(INSTANCE, None, &pins, t.clone(), FakeClock::new())
        .expect("a valid pin");
    assert!(
        matches!(p.key(fp()), Err(ResolveError::ServerKeyNotPinned { .. })),
        "server key not pinned"
    );

    // A malformed pin is a configuration error.
    assert!(
        SigillrResolver::online(INSTANCE, &["sha256//nope".to_owned()]).is_err(),
        "a bad pin is refused"
    );

    // Unreachable, with the client's message.
    let t = FakeTransport::new();
    t.push(down());
    match online(&t, &FakeClock::new()).key(fp()) {
        Err(ResolveError::Unreachable { detail }) => {
            assert!(detail.contains("connection refused"), "{detail}")
        }
        other => panic!("expected Unreachable, got {other:?}"),
    }
}
