//! `Verifier`: the checks, in order, that decide whether one object is accepted.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use crate::object::{ObjectKind, RawSignature, split};
use crate::policy::Policy;
use crate::resolver::{ResolveError, Resolved, Resolver};
use crate::verdict::{Accepted, Reason, Refusal, Verdict};

type Memo = HashMap<String, Result<Resolved, ResolveError>>;

/// Verifies objects against one resolver, memoizing each fingerprint's answer (errors included)
/// for its own life, so a push of many commits by one key makes one lookup.
pub struct Verifier {
    resolver: Arc<dyn Resolver>,
    memo: Mutex<Memo>,
}

impl Verifier {
    pub fn new(resolver: Arc<dyn Resolver>) -> Self {
        Self {
            resolver,
            memo: Mutex::new(HashMap::new()),
        }
    }

    /// `refname` and `policy` together apply the signers policy; either None skips the policy check.
    pub fn verify(
        &self,
        oid: &str,
        kind: ObjectKind,
        raw: &[u8],
        refname: Option<&str>,
        policy: Option<&Policy>,
    ) -> Verdict {
        match self.check(oid, kind, raw, refname, policy) {
            Ok(accepted) => Verdict::Accepted(accepted),
            Err(reason) => Verdict::Refused(Refusal {
                oid: oid.to_owned(),
                reason,
            }),
        }
    }

    fn check(
        &self,
        oid: &str,
        kind: ObjectKind,
        raw: &[u8],
        refname: Option<&str>,
        policy: Option<&Policy>,
    ) -> Result<Accepted, Reason> {
        let object = split(kind, raw).map_err(|e| Reason::Unparseable(e.to_string()))?;
        let (fingerprint, resolved) = match &object.signature {
            None => return Err(Reason::Unsigned),
            Some(RawSignature::X509(_)) => return Err(Reason::UnsupportedSignature("x509")),
            Some(RawSignature::Ssh(armor)) => {
                let fingerprint =
                    crate::sshsig::verify(armor, &object.payload).map_err(Reason::BadSignature)?;
                let resolved = self.resolve(&fingerprint)?;
                (fingerprint, resolved)
            }
            Some(RawSignature::OpenPgp(armor)) => {
                let (sig, fingerprint) =
                    crate::openpgp::parse(armor).map_err(Reason::BadSignature)?;
                let resolved = self.resolve(&fingerprint)?;
                let Some(public_key) = resolved.public_key.as_deref() else {
                    return Err(Reason::KeyMaterialMissing { fingerprint });
                };
                crate::openpgp::verify(&sig, &fingerprint, public_key, &object.payload)
                    .map_err(Reason::BadSignature)?;
                (fingerprint, resolved)
            }
        };
        if !resolved.signing {
            return Err(Reason::NotASigningKey { fingerprint });
        }
        if !resolved.key_valid {
            return Err(Reason::KeyNotValid {
                fingerprint,
                status: resolved.key_status,
                revoked_reason: resolved.revoked_reason,
            });
        }
        if let (Some(refname), Some(policy)) = (refname, policy)
            && let Some(signers) = policy.signers_for(refname)
        {
            let user = resolved.user_id.to_lowercase();
            if !signers.iter().any(|s| s.to_lowercase() == user) {
                return Err(Reason::NotInPolicy {
                    user_id: resolved.user_id,
                    refname: refname.to_owned(),
                });
            }
        }
        Ok(Accepted {
            oid: oid.to_owned(),
            user_id: resolved.user_id,
            fingerprint,
            proofing: resolved.proofing,
            registry_commit: resolved.registry_commit,
            checked_at: resolved.checked_at,
        })
    }

    /// One lookup per fingerprint; the lock is never held across the resolver call.
    fn resolve(&self, fingerprint: &str) -> Result<Resolved, Reason> {
        let memoized = lock(&self.memo).get(fingerprint).cloned();
        let answer = match memoized {
            Some(answer) => answer,
            None => {
                let answer = self.resolver.key(fingerprint);
                lock(&self.memo).insert(fingerprint.to_owned(), answer.clone());
                answer
            }
        };
        answer.map_err(|e| match e {
            ResolveError::NotFound { .. } => Reason::UnknownKey {
                fingerprint: fingerprint.to_owned(),
            },
            ResolveError::Unreachable { detail } => Reason::RegistryUnreachable(detail),
            ResolveError::StaleMirror { upstream, synced } => {
                Reason::StaleMirror { upstream, synced }
            }
            ResolveError::ServerKeyNotPinned { detail } => Reason::ServerKeyNotPinned(detail),
        })
    }
}

/// A poisoned memo is treated as empty.
fn lock(memo: &Mutex<Memo>) -> MutexGuard<'_, Memo> {
    match memo.lock() {
        Ok(guard) => guard,
        Err(poisoned) => {
            memo.clear_poison();
            let mut guard = poisoned.into_inner();
            guard.clear();
            guard
        }
    }
}
