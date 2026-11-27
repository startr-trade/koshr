//! Test doubles for the resolver (feature `testing`).

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde::Deserialize;

use crate::resolver::{ResolveError, Resolved, Resolver};

/// When `bound` says the registry was read.
pub const CHECKED_AT: &str = "2026-01-01T00:00:00Z";

/// A resolver answering from a map; a fingerprint it does not hold is `NotFound`. Counts calls.
#[derive(Default)]
pub struct MapResolver {
    map: HashMap<String, Result<Resolved, ResolveError>>,
    calls: AtomicUsize,
}

impl MapResolver {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with(mut self, fingerprint: &str, r: Result<Resolved, ResolveError>) -> Self {
        self.map.insert(fingerprint.to_owned(), r);
        self
    }

    /// How many lookups were made.
    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl Resolver for MapResolver {
    fn key(&self, fingerprint: &str) -> Result<Resolved, ResolveError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.map
            .get(fingerprint)
            .cloned()
            .unwrap_or(Err(ResolveError::NotFound {
                registry_commit: None,
            }))
    }
}

/// Reads a JSON object `{ "<fingerprint>": {"ok": Resolved} | {"err": "not_found"|"unreachable"|"stale_mirror"|"server_key_not_pinned"} }`.
pub struct FileResolver;

#[derive(Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum Entry {
    Ok(ResolvedFile),
    Err(ErrFile),
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum ErrFile {
    NotFound,
    Unreachable,
    StaleMirror,
    ServerKeyNotPinned,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ResolvedFile {
    user_id: String,
    key_valid: bool,
    key_status: String,
    signing: bool,
    #[serde(default)]
    revoked_reason: Option<String>,
    identity_status: String,
    proofing: String,
    #[serde(default)]
    public_key: Option<String>,
    registry_commit: String,
    checked_at: String,
}

impl FileResolver {
    pub fn open(path: &std::path::Path) -> std::io::Result<MapResolver> {
        let text = std::fs::read_to_string(path)?;
        let entries: HashMap<String, Entry> = serde_json::from_str(&text)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        let mut map = MapResolver::new();
        for (fp, entry) in entries {
            let r = match entry {
                Entry::Ok(f) => Ok(Resolved {
                    user_id: f.user_id,
                    key_valid: f.key_valid,
                    key_status: f.key_status,
                    signing: f.signing,
                    revoked_reason: f.revoked_reason,
                    identity_status: f.identity_status,
                    proofing: f.proofing,
                    public_key: f.public_key,
                    registry_commit: f.registry_commit,
                    checked_at: f.checked_at,
                }),
                Entry::Err(ErrFile::NotFound) => Err(ResolveError::NotFound {
                    registry_commit: None,
                }),
                Entry::Err(ErrFile::Unreachable) => Err(ResolveError::Unreachable {
                    detail: format!("{} says unreachable", path.display()),
                }),
                Entry::Err(ErrFile::StaleMirror) => Err(ResolveError::StaleMirror {
                    upstream: path.display().to_string(),
                    synced: CHECKED_AT.to_owned(),
                }),
                Entry::Err(ErrFile::ServerKeyNotPinned) => Err(ResolveError::ServerKeyNotPinned {
                    detail: format!("{} says server_key_not_pinned", path.display()),
                }),
            };
            map = map.with(&fp, r);
        }
        Ok(map)
    }
}

/// A valid signing key of an active identity, registry_commit "test".
pub fn bound(user_id: &str) -> Resolved {
    Resolved {
        user_id: user_id.to_owned(),
        key_valid: true,
        key_status: "active".to_owned(),
        signing: true,
        revoked_reason: None,
        identity_status: "active".to_owned(),
        proofing: "verified".to_owned(),
        public_key: None,
        registry_commit: "test".to_owned(),
        checked_at: CHECKED_AT.to_owned(),
    }
}
