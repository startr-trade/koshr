//! SSHSIG verification (git's `gpg.format=ssh`) and Sigillr's SSH key fingerprint.

use sha2::{Digest, Sha256};
use ssh_key::{PublicKey, SshSig, public::KeyData};

/// The namespace git signs commits and tags under.
pub const NAMESPACE: &str = "git";

/// Sigillr's fingerprint of an SSH key: `ssh:` plus the lower-case hex SHA-256 of the
/// wire-format public key blob.
pub fn fingerprint(key: &KeyData) -> Result<String, String> {
    let blob = PublicKey::from(key.clone())
        .to_bytes()
        .map_err(|e| format!("cannot encode the signing key: {e}"))?;
    Ok(format!("ssh:{}", hex(&Sha256::digest(&blob))))
}

/// Verifies an armored SSHSIG over `payload` with the key embedded in it, and returns that
/// key's fingerprint. The error text is the reason for a `BadSignature` refusal.
pub fn verify(armor: &str, payload: &[u8]) -> Result<String, String> {
    let sig = SshSig::from_pem(armor).map_err(|e| format!("malformed SSH signature: {e}"))?;
    if sig.namespace() != NAMESPACE {
        return Err(format!(
            "SSH signature namespace is {:?}, not {NAMESPACE:?}",
            sig.namespace()
        ));
    }
    PublicKey::from(sig.public_key().clone())
        .verify(NAMESPACE, payload, &sig)
        .map_err(|e| format!("SSH signature check failed: {e}"))?;
    fingerprint(sig.public_key())
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}
