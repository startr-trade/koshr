//! How a key fingerprint becomes an identity: the resolver answers from Sigillr's registry.

/// Looks up the identity a key fingerprint is bound to. Fingerprints are Sigillr's forms:
/// `ssh:<64 lower hex>` and `gpg:<lower hex>`.
pub trait Resolver: Send + Sync {
    fn key(&self, fingerprint: &str) -> Result<Resolved, ResolveError>;
}

/// The registry's answer for a key it knows.
#[derive(Debug, Clone, PartialEq)]
pub struct Resolved {
    pub user_id: String,
    pub key_valid: bool,
    /// Sigillr's status word, for the message.
    pub key_status: String,
    /// The key's usage is signing.
    pub signing: bool,
    pub revoked_reason: Option<String>,
    pub identity_status: String,
    pub proofing: String,
    /// The public key, needed for OpenPGP only.
    pub public_key: Option<String>,
    pub registry_commit: String,
    /// RFC 3339: when the registry was read for this answer.
    pub checked_at: String,
}

/// The registry gave no usable answer.
#[derive(Debug, Clone, PartialEq)]
pub enum ResolveError {
    NotFound {
        registry_commit: Option<String>,
    },
    /// No answer, or a cached one past its lifetime.
    Unreachable {
        detail: String,
    },
    /// A mirror whose last sync is too old. `synced` is RFC 3339.
    StaleMirror {
        upstream: String,
        synced: String,
    },
    /// The server's TLS key matches none of the configured pins.
    ServerKeyNotPinned {
        detail: String,
    },
}
