//! `SigillrResolver`: the real [`Resolver`], answering from a Sigillr instance or a mirror of it
//! through sigillr-client.
//!
//! The client's own lifetime cap (60 s, or the server's smaller `cache_max_age`) stands: koshr
//! sets no `max_lifetime` of its own, and never accepts a stale mirror.

use sigillr_client::wire::{IdentityStatus, KeyStatus, KeyUsage, Proofing};
use sigillr_client::{Client, ClientBuilder, Error, KeyLookup, Lookup};
use time::format_description::well_known::Rfc3339;

use crate::resolver::{ResolveError, Resolved, Resolver};

/// Looks keys up in Sigillr through sigillr-client. The second field is the instance, which a
/// mirror copies: a stale mirror's refusal names it as the upstream.
#[derive(Debug)]
pub struct SigillrResolver(Client, String);

impl SigillrResolver {
    /// Answer from the instance itself. `pins` are `sha256//<base64>` values, passed to the
    /// client untouched; empty means no pinning.
    pub fn online(instance: &str, pins: &[String]) -> Result<Self, String> {
        build(instance, Client::builder(instance), pins)
    }

    /// Answer only from `mirror_url`, a mirror of `instance`; a stale mirror is refused.
    pub fn mirror(instance: &str, mirror_url: &str, pins: &[String]) -> Result<Self, String> {
        build(instance, Client::builder(instance).mirror(mirror_url), pins)
    }

    /// As [`online`](Self::online) or [`mirror`](Self::mirror), over the given transport and
    /// clock: for tests with the client's `FakeTransport` and `FakeClock`.
    #[cfg(feature = "testing")]
    pub fn with_transport(
        instance: &str,
        mirror_url: Option<&str>,
        pins: &[String],
        transport: std::sync::Arc<dyn sigillr_client::Transport>,
        clock: std::sync::Arc<dyn sigillr_client::Clock>,
    ) -> Result<Self, String> {
        let mut b = Client::builder(instance).transport(transport).clock(clock);
        if let Some(m) = mirror_url {
            b = b.mirror(m);
        }
        build(instance, b, pins)
    }
}

/// The one configuration every constructor shares: no stale mirror, no `max_lifetime` (the
/// client's cap stands), and the pins when any are given.
fn build(
    instance: &str,
    builder: ClientBuilder,
    pins: &[String],
) -> Result<SigillrResolver, String> {
    let mut b = builder.accept_stale_mirror(false);
    if !pins.is_empty() {
        let pins: Vec<&str> = pins.iter().map(String::as_str).collect();
        b = b.pin_server_keys(&pins).map_err(|e| e.to_string())?;
    }
    let client = b.build().map_err(|e| e.to_string())?;
    let upstream = instance.strip_suffix('/').unwrap_or(instance).to_owned();
    Ok(SigillrResolver(client, upstream))
}

fn rfc3339(t: time::OffsetDateTime) -> String {
    t.format(&Rfc3339).unwrap_or_else(|_| t.to_string())
}

fn key_status(s: KeyStatus) -> &'static str {
    match s {
        KeyStatus::Active => "active",
        KeyStatus::NotYetValid => "not_yet_valid",
        KeyStatus::Expired => "expired",
        KeyStatus::Revoked => "revoked",
        KeyStatus::Unknown => "unknown",
        _ => "other",
    }
}

fn identity_status(s: IdentityStatus) -> &'static str {
    match s {
        IdentityStatus::Active => "active",
        IdentityStatus::Disabling => "disabling",
        IdentityStatus::Disabled => "disabled",
        IdentityStatus::Retired => "retired",
        _ => "other",
    }
}

fn proofing(p: Proofing) -> &'static str {
    match p {
        Proofing::SelfAsserted => "self-asserted",
        Proofing::Verified => "verified",
        _ => "other",
    }
}

fn resolved(k: KeyLookup) -> Resolved {
    Resolved {
        user_id: k.user_id.clone(),
        key_valid: k.is_valid(),
        key_status: key_status(k.status).to_owned(),
        signing: k.usage == KeyUsage::Signing,
        revoked_reason: k.revoked.map(|r| r.reason),
        identity_status: identity_status(k.identity.status).to_owned(),
        proofing: proofing(k.identity.proofing).to_owned(),
        public_key: k.public_key,
        registry_commit: k.registry_commit,
        checked_at: rfc3339(k.checked_at),
    }
}

impl Resolver for SigillrResolver {
    fn key(&self, fingerprint: &str) -> Result<Resolved, ResolveError> {
        match self.0.key(fingerprint) {
            Ok(answer) => match answer.result {
                Lookup::Found(k) => Ok(resolved(k)),
                Lookup::NotFound(nf) => Err(ResolveError::NotFound {
                    registry_commit: nf.registry_commit,
                }),
            },
            Err(Error::MirrorStale { synced_at }) => Err(ResolveError::StaleMirror {
                upstream: self.1.clone(),
                synced: rfc3339(synced_at),
            }),
            Err(e @ Error::ServerKeyNotPinned) => Err(ResolveError::ServerKeyNotPinned {
                detail: e.to_string(),
            }),
            Err(e) => Err(ResolveError::Unreachable {
                detail: e.to_string(),
            }),
        }
    }
}
