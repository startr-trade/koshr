//! The outcome of verifying one object.

/// Accepted or refused, with what the caller needs to record or report.
#[derive(Debug, Clone, PartialEq)]
pub enum Verdict {
    Accepted(Accepted),
    Refused(Refusal),
}

/// A signature by a live, bound key; keeps the registry state it was judged against.
#[derive(Debug, Clone, PartialEq)]
pub struct Accepted {
    pub oid: String,
    pub user_id: String,
    pub fingerprint: String,
    pub proofing: String,
    pub registry_commit: String,
    pub checked_at: String,
}

/// The object and the first check it failed.
#[derive(Debug, Clone, PartialEq)]
pub struct Refusal {
    pub oid: String,
    pub reason: Reason,
}

/// Why an object was refused.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Reason {
    Unparseable(String),
    Unsigned,
    UnsupportedSignature(&'static str),
    BadSignature(String),
    UnknownKey {
        fingerprint: String,
    },
    NotASigningKey {
        fingerprint: String,
    },
    KeyNotValid {
        fingerprint: String,
        status: String,
        revoked_reason: Option<String>,
    },
    KeyMaterialMissing {
        fingerprint: String,
    },
    NotInPolicy {
        user_id: String,
        refname: String,
    },
    RegistryUnreachable(String),
    StaleMirror {
        upstream: String,
        synced: String,
    },
    ServerKeyNotPinned(String),
}

/// Sigillr's snake_case words, read as words.
fn words(s: &str) -> String {
    s.replace('_', " ")
}

impl std::fmt::Display for Reason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Reason::Unparseable(why) => write!(f, "the object cannot be read: {why}"),
            Reason::Unsigned => write!(f, "the object is not signed"),
            Reason::UnsupportedSignature(kind) => {
                write!(f, "{kind} signatures are not supported")
            }
            Reason::BadSignature(why) => write!(f, "the signature does not verify: {why}"),
            Reason::UnknownKey { fingerprint } => write!(
                f,
                "signed by {fingerprint} which is bound to no identity in the registry"
            ),
            Reason::NotASigningKey { fingerprint } => write!(
                f,
                "signed by {fingerprint} which is not registered as a signing key"
            ),
            Reason::KeyNotValid {
                fingerprint,
                status,
                revoked_reason,
            } => {
                write!(f, "signed by {fingerprint} which is {}", words(status))?;
                if let Some(reason) = revoked_reason {
                    write!(f, " ({})", words(reason))?;
                }
                Ok(())
            }
            Reason::KeyMaterialMissing { fingerprint } => write!(
                f,
                "signed by {fingerprint} whose public key the registry does not publish"
            ),
            Reason::NotInPolicy { user_id, refname } => write!(
                f,
                "{user_id} may not sign {refname} under {}",
                crate::policy::Policy::PATH
            ),
            Reason::RegistryUnreachable(detail) => {
                write!(f, "the identity registry cannot be reached: {detail}")
            }
            Reason::StaleMirror { upstream, synced } => write!(
                f,
                "the registry mirror of {upstream} was last synced at {synced}, too long ago to trust"
            ),
            Reason::ServerKeyNotPinned(detail) => write!(
                f,
                "the identity registry server's key is not one of the pinned keys: {detail}"
            ),
        }
    }
}

impl Verdict {
    pub fn is_accepted(&self) -> bool {
        matches!(self, Verdict::Accepted(_))
    }
}
