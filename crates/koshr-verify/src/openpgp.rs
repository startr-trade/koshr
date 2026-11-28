//! OpenPGP detached-signature verification from a key that carries no user IDs.
//!
//! The binding of a key to an identity is the registry's job, so the key is used directly:
//! none of the library's user-ID or self-signature checks are run.

use pgp::composed::{Deserializable, DetachedSignature, SignedPublicKey};
use pgp::types::KeyDetails;

/// Parses an armored detached signature and returns it with Sigillr's fingerprint of its
/// issuer, `gpg:<lower hex>`. The error text is the reason for a `BadSignature` refusal.
pub fn parse(armor: &str) -> Result<(DetachedSignature, String), String> {
    let (sig, _) = DetachedSignature::from_string(armor)
        .map_err(|e| format!("malformed OpenPGP signature: {e}"))?;
    let issuer = sig
        .signature
        .issuer_fingerprint()
        .first()
        .map(|fp| format!("gpg:{}", crate::sshsig::hex(fp.as_bytes())))
        .ok_or_else(|| "no issuer fingerprint".to_owned())?;
    Ok((sig, issuer))
}

/// Verifies `sig` over `payload` with the key or subkey of `public_key` (a transferable public
/// key, armored or bare base64) whose fingerprint is `fingerprint`.
pub fn verify(
    sig: &DetachedSignature,
    fingerprint: &str,
    public_key: &str,
    payload: &[u8],
) -> Result<(), String> {
    let key = parse_key(public_key)?;
    let matches = |fp: pgp::types::Fingerprint| {
        format!("gpg:{}", crate::sshsig::hex(fp.as_bytes())) == fingerprint
    };
    let failed = |e: pgp::errors::Error| format!("OpenPGP signature check failed: {e}");
    if matches(key.primary_key.fingerprint()) {
        return sig.verify(&key.primary_key, payload).map_err(failed);
    }
    for sub in &key.public_subkeys {
        if matches(sub.key.fingerprint()) {
            return sig.verify(&sub.key, payload).map_err(failed);
        }
    }
    Err(format!(
        "the registry's key for {fingerprint} holds no key with that fingerprint"
    ))
}

const BEGIN: &str = "-----BEGIN PGP PUBLIC KEY BLOCK-----";
const END: &str = "-----END PGP PUBLIC KEY BLOCK-----";

fn parse_key(text: &str) -> Result<SignedPublicKey, String> {
    let text = text.trim();
    let armored = if text.starts_with(BEGIN) {
        text.to_owned()
    } else {
        // Bare base64: give it the armor the parser expects.
        format!("{BEGIN}\n\n{text}\n{END}\n")
    };
    SignedPublicKey::from_string(&armored)
        .map(|(key, _)| key)
        .map_err(|e| format!("the registry's public key cannot be read: {e}"))
}
