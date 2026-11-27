#!/usr/bin/env bash
# Makes the koshr-verify test fixtures: signed git objects and the public halves of their keys.
#
# Needs git >= 2.34, ssh-keygen and gpg. Every key is made in a temporary directory (with a
# throwaway GNUPGHOME) that is deleted on exit, so no private key ever reaches the repository.
# Re-runnable: each run makes fresh keys and overwrites every output.
#
# Outputs, beside this script:
#   ssh-commit.raw      a commit signed by SSH key 1
#   ssh-tag.raw         an annotated tag signed by SSH key 1
#   ssh-merge.raw       a two-parent commit signed by SSH key 2
#   gpg-commit.raw      a commit signed by the OpenPGP key
#   unsigned-commit.raw a commit with no signature
#   ssh-key.fp          ssh:<lower hex SHA-256 of key 1's wire-format blob>
#   ssh-key2.fp         the same for key 2
#   gpg-key.fp          gpg:<lower hex OpenPGP fingerprint>
#   gpg-key.asc         the OpenPGP public key, armored, with its user ID
set -euo pipefail

out="$(cd "$(dirname "$0")" && pwd)"
work="$(mktemp -d)"
trap 'gpgconf --homedir "$work/gnupg" --kill all >/dev/null 2>&1 || true; rm -rf "$work"' EXIT

export GNUPGHOME="$work/gnupg"
mkdir -m 700 "$GNUPGHOME"
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
export GIT_AUTHOR_NAME="Fixture Author" GIT_AUTHOR_EMAIL="author@example.invalid"
export GIT_COMMITTER_NAME="Fixture Author" GIT_COMMITTER_EMAIL="author@example.invalid"
export GIT_AUTHOR_DATE="2026-01-01T00:00:00Z" GIT_COMMITTER_DATE="2026-01-01T00:00:00Z"

ssh_fp() {
    # The second field of a .pub line is the base64 wire-format blob.
    printf 'ssh:%s\n' "$(awk '{print $2}' "$1" | base64 -d | sha256sum | awk '{print $1}')"
}

ssh-keygen -q -t ed25519 -N '' -C fixture-key-1 -f "$work/key1"
ssh-keygen -q -t ed25519 -N '' -C fixture-key-2 -f "$work/key2"
ssh_fp "$work/key1.pub" >"$out/ssh-key.fp"
ssh_fp "$work/key2.pub" >"$out/ssh-key2.fp"

gpg --batch --quiet --pinentry-mode loopback --passphrase '' \
    --quick-generate-key "Fixture Signer <signer@example.invalid>" ed25519 sign never
gpg_fpr="$(gpg --batch --with-colons --fingerprint signer@example.invalid | awk -F: '$1 == "fpr" {print $10; exit}')"
printf 'gpg:%s\n' "$(printf '%s' "$gpg_fpr" | tr 'A-F' 'a-f')" >"$out/gpg-key.fp"
gpg --batch --armor --export "$gpg_fpr" >"$out/gpg-key.asc"

repo="$work/repo"
git init -q -b main "$repo"
cd "$repo"
git config commit.gpgsign false
git config tag.gpgsign false

echo one >file
git add file
git commit -q -m "unsigned commit"
git cat-file commit HEAD >"$out/unsigned-commit.raw"
base="$(git rev-parse HEAD)"

echo two >file
git -c gpg.format=ssh -c user.signingkey="$work/key1" commit -q -a -S -m "ssh signed commit"
git cat-file commit HEAD >"$out/ssh-commit.raw"
side="$(git rev-parse HEAD)"

git -c gpg.format=ssh -c user.signingkey="$work/key1" tag -s -m "ssh signed tag" v1
git cat-file tag v1 >"$out/ssh-tag.raw"

git checkout -q -b other "$base"
echo three >other
git add other
git commit -q -m "other side"
git -c gpg.format=ssh -c user.signingkey="$work/key2" merge -q -S --no-edit -m "ssh signed merge" "$side"
git cat-file commit HEAD >"$out/ssh-merge.raw"

echo four >>other
git -c gpg.format=openpgp -c user.signingkey="$gpg_fpr" commit -q -a -S -m "gpg signed commit"
git cat-file commit HEAD >"$out/gpg-commit.raw"

echo "fixtures written to $out"
