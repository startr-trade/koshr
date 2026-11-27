//! Splitting a raw git commit or tag into the bytes git signed and the signature.

/// Which kind of git object the raw bytes are.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ObjectKind {
    Commit,
    Tag,
}

/// A signature found in an object: the armored block, its kind decided by the armor's first line.
#[derive(Debug, PartialEq, Eq)]
pub enum RawSignature {
    Ssh(String),
    OpenPgp(String),
    X509(String),
}

/// An object split into the payload git signed, its signature if any, and its parent count.
#[derive(Debug)]
pub struct SignedObject {
    pub payload: Vec<u8>,
    pub signature: Option<RawSignature>,
    pub parents: usize,
}

/// The raw bytes are not a commit or tag this library can read.
#[derive(Debug)]
pub enum ParseError {
    NotAnObject(&'static str),
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ParseError::NotAnObject(why) => write!(f, "not a git object: {why}"),
        }
    }
}

impl std::error::Error for ParseError {}

const SSH_ARMOR: &[u8] = b"-----BEGIN SSH SIGNATURE-----";
const PGP_ARMOR: &[u8] = b"-----BEGIN PGP SIGNATURE-----";
const X509_ARMOR: &[u8] = b"-----BEGIN SIGNED MESSAGE-----";

/// Splits a raw commit or tag (the bytes after git's `<type> <size>\0` header) into the signed
/// payload and the signature.
///
/// A commit's signature is its `gpgsig` (or `gpgsig-sha256`) header, whose continuation lines
/// each start with one space; the payload is the object with that whole header removed. A tag's
/// signature is the trailing armored block; the payload is every byte before it.
pub fn split(kind: ObjectKind, raw: &[u8]) -> Result<SignedObject, ParseError> {
    let header_end = find(raw, b"\n\n").ok_or(ParseError::NotAnObject("no header block"))?;
    if header_end == 0 {
        return Err(ParseError::NotAnObject("no header block"));
    }
    // The header lines, each with its newline; the last header line's newline is the first byte
    // of the "\n\n" separator.
    let headers = &raw[..header_end + 1];
    let parents = lines(headers)
        .filter(|(_, line)| line.starts_with(b"parent "))
        .count();
    match kind {
        ObjectKind::Commit => split_commit(raw, headers, parents),
        ObjectKind::Tag => split_tag(raw),
    }
}

fn split_commit(raw: &[u8], headers: &[u8], parents: usize) -> Result<SignedObject, ParseError> {
    let mut found: Option<(usize, usize, Vec<u8>)> = None; // (start, end, value)
    let mut iter = lines(headers).peekable();
    while let Some((start, line)) = iter.next() {
        let value = line
            .strip_prefix(b"gpgsig ")
            .or_else(|| line.strip_prefix(b"gpgsig-sha256 "));
        let Some(first) = value else { continue };
        let mut sig = first.to_vec();
        sig.push(b'\n');
        let mut end = start + line.len() + 1;
        while let Some((cstart, cont)) = iter.peek().copied() {
            let Some(rest) = cont.strip_prefix(b" ") else {
                break;
            };
            sig.extend_from_slice(rest);
            sig.push(b'\n');
            end = cstart + cont.len() + 1;
            iter.next();
        }
        found = Some((start, end, sig));
        break;
    }
    let Some((start, end, sig)) = found else {
        return Ok(SignedObject {
            payload: raw.to_vec(),
            signature: None,
            parents,
        });
    };
    let mut payload = Vec::with_capacity(raw.len() - (end - start));
    payload.extend_from_slice(&raw[..start]);
    payload.extend_from_slice(&raw[end..]);
    Ok(SignedObject {
        payload,
        signature: Some(classify(&sig)?),
        parents,
    })
}

fn split_tag(raw: &[u8]) -> Result<SignedObject, ParseError> {
    let start = lines(raw)
        .filter(|(_, line)| {
            line.starts_with(SSH_ARMOR)
                || line.starts_with(PGP_ARMOR)
                || line.starts_with(X509_ARMOR)
        })
        .map(|(start, _)| start)
        .last();
    let Some(start) = start else {
        return Ok(SignedObject {
            payload: raw.to_vec(),
            signature: None,
            parents: 0,
        });
    };
    Ok(SignedObject {
        payload: raw[..start].to_vec(),
        signature: Some(classify(&raw[start..])?),
        parents: 0,
    })
}

fn classify(sig: &[u8]) -> Result<RawSignature, ParseError> {
    let text = String::from_utf8(sig.to_vec())
        .map_err(|_| ParseError::NotAnObject("signature is not UTF-8"))?;
    if sig.starts_with(SSH_ARMOR) {
        Ok(RawSignature::Ssh(text))
    } else if sig.starts_with(PGP_ARMOR) {
        Ok(RawSignature::OpenPgp(text))
    } else if sig.starts_with(X509_ARMOR) {
        Ok(RawSignature::X509(text))
    } else {
        Err(ParseError::NotAnObject("unknown signature armor"))
    }
}

/// Each line with its start offset, without its newline.
fn lines(bytes: &[u8]) -> impl Iterator<Item = (usize, &[u8])> {
    let mut pos = 0;
    std::iter::from_fn(move || {
        if pos >= bytes.len() {
            return None;
        }
        let start = pos;
        let len = bytes[start..]
            .iter()
            .position(|&b| b == b'\n')
            .unwrap_or(bytes.len() - start);
        pos = start + len + 1;
        Some((start, &bytes[start..start + len]))
    })
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SSH_COMMIT: &[u8] = include_bytes!("../tests/fixtures/ssh-commit.raw");
    const SSH_TAG: &[u8] = include_bytes!("../tests/fixtures/ssh-tag.raw");
    const SSH_MERGE: &[u8] = include_bytes!("../tests/fixtures/ssh-merge.raw");
    const GPG_COMMIT: &[u8] = include_bytes!("../tests/fixtures/gpg-commit.raw");
    const UNSIGNED: &[u8] = include_bytes!("../tests/fixtures/unsigned-commit.raw");

    fn sig_text(s: &RawSignature) -> &str {
        match s {
            RawSignature::Ssh(t) | RawSignature::OpenPgp(t) | RawSignature::X509(t) => t,
        }
    }

    #[test]
    fn ssh_commit_splits_into_payload_and_ssh_signature() {
        let o = split(ObjectKind::Commit, SSH_COMMIT).unwrap();
        let sig = o.signature.as_ref().unwrap();
        assert!(matches!(sig, RawSignature::Ssh(_)));
        let t = sig_text(sig);
        assert!(t.starts_with("-----BEGIN SSH SIGNATURE-----\n"));
        assert!(t.ends_with("-----END SSH SIGNATURE-----\n"));
        assert!(!t.contains("\n "), "continuation spaces removed");
        assert!(find(&o.payload, b"gpgsig").is_none());
        assert!(find(&o.payload, b"SSH SIGNATURE").is_none());
        assert_eq!(o.parents, 1);
        // Only the header was removed: payload + header length = raw length.
        assert!(o.payload.len() < SSH_COMMIT.len());
        assert!(o.payload.starts_with(b"tree "));
        assert!(o.payload.ends_with(b"ssh signed commit\n"));
        assert!(find(&o.payload, b"committer ").is_some());
        assert!(find(&o.payload, b"+0000\n\nssh signed commit").is_some());
    }

    #[test]
    fn gpg_commit_gives_openpgp_signature() {
        let o = split(ObjectKind::Commit, GPG_COMMIT).unwrap();
        let sig = o.signature.unwrap();
        assert!(matches!(sig, RawSignature::OpenPgp(_)));
        assert!(sig_text(&sig).ends_with("-----END PGP SIGNATURE-----\n"));
        assert!(find(&o.payload, b"gpgsig").is_none());
    }

    #[test]
    fn merge_commit_counts_two_parents() {
        let o = split(ObjectKind::Commit, SSH_MERGE).unwrap();
        assert_eq!(o.parents, 2);
        assert!(matches!(o.signature, Some(RawSignature::Ssh(_))));
    }

    #[test]
    fn tag_signature_is_the_trailing_block() {
        let o = split(ObjectKind::Tag, SSH_TAG).unwrap();
        let sig = o.signature.unwrap();
        assert!(matches!(sig, RawSignature::Ssh(_)));
        assert_eq!(o.payload.len() + sig_text(&sig).len(), SSH_TAG.len());
        assert!(o.payload.ends_with(b"ssh signed tag\n"));
        assert_eq!(o.parents, 0);
    }

    #[test]
    fn unsigned_commit_has_no_signature_and_unchanged_payload() {
        let o = split(ObjectKind::Commit, UNSIGNED).unwrap();
        assert!(o.signature.is_none());
        assert_eq!(o.payload, UNSIGNED);
        assert_eq!(o.parents, 0);
    }

    #[test]
    fn sha256_header_is_read_too() {
        let raw = b"tree aa\nauthor a\ngpgsig-sha256 -----BEGIN PGP SIGNATURE-----\n \n abc\n -----END PGP SIGNATURE-----\n\nmsg\n";
        let o = split(ObjectKind::Commit, raw).unwrap();
        assert_eq!(
            o.signature,
            Some(RawSignature::OpenPgp(
                "-----BEGIN PGP SIGNATURE-----\n\nabc\n-----END PGP SIGNATURE-----\n".into()
            ))
        );
        assert_eq!(o.payload, b"tree aa\nauthor a\n\nmsg\n");
    }

    #[test]
    fn x509_armor_is_classified() {
        let raw = b"tree aa\ngpgsig -----BEGIN SIGNED MESSAGE-----\n abc\n -----END SIGNED MESSAGE-----\n\nmsg\n";
        let o = split(ObjectKind::Commit, raw).unwrap();
        assert!(matches!(o.signature, Some(RawSignature::X509(_))));
    }

    #[test]
    fn malformed_input_is_an_error_not_a_panic() {
        for raw in [
            &b""[..],
            b"\n\n",
            b"tree aa",
            b"tree aa\nno blank line\n",
            b"tree aa\ngpgsig garbage\n\nmsg\n",
            b"tree aa\ngpgsig -----BEGIN SSH SIGNATURE-----\n \xff\xfe\n\nmsg\n",
        ] {
            assert!(split(ObjectKind::Commit, raw).is_err(), "{raw:?}");
        }
        assert!(split(ObjectKind::Tag, b"object aa").is_err());
        // A tag with no armor is unsigned, not an error.
        let o = split(ObjectKind::Tag, b"object aa\ntype commit\n\nmsg\n").unwrap();
        assert!(o.signature.is_none());
    }
}
