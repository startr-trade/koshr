#!/bin/sh
# koshr installer for Linux and macOS.
#
#   curl -fsSL https://github.com/startr-trade/koshr/releases/latest/download/install.sh | sh
#
#   KOSHR_VERSION      the release to install, e.g. 0.2.0 or v0.2.0 (default: the latest release)
#   KOSHR_INSTALL_DIR  where the binary goes (default: $HOME/.koshr/bin)
#   KOSHR_BASE_URL     where releases are downloaded from, as <base>/v<version>/<asset>
#                      (default: https://github.com/startr-trade/koshr/releases/download;
#                      a file:// folder works too, for tests)
#
# The archive's SHA-256 is checked before anything is unpacked; on a mismatch nothing is installed.
# On GitHub Actions the folder is added to GITHUB_PATH. Never uses elevated rights.
set -eu

base="${KOSHR_BASE_URL:-https://github.com/startr-trade/koshr/releases/download}"
dest="${KOSHR_INSTALL_DIR:-${HOME:-}/.koshr/bin}"

fail() {
    echo "koshr install: $*" >&2
    exit 1
}

[ -n "$dest" ] || fail "no install folder: set KOSHR_INSTALL_DIR or HOME"

case "$(uname -s)/$(uname -m)" in
    Linux/x86_64 | Linux/amd64) target="x86_64-unknown-linux-musl" ;;
    Linux/aarch64 | Linux/arm64) target="aarch64-unknown-linux-musl" ;;
    Darwin/x86_64) target="x86_64-apple-darwin" ;;
    Darwin/arm64 | Darwin/aarch64) target="aarch64-apple-darwin" ;;
    *) fail "no koshr release for this machine ($(uname -s) $(uname -m)): see https://github.com/startr-trade/koshr/releases" ;;
esac

# Only https, except for a file:// base (tests).
case "$base" in
    file://*) proto='=file' ;;
    *) proto='=https' ;;
esac

# fetch <url> <dest>
fetch() {
    if command -v curl > /dev/null 2>&1; then
        curl --proto "$proto" --fail -sSL -o "$2" "$1" || fail "cannot download $1"
    elif command -v wget > /dev/null 2>&1 && [ "$proto" = '=https' ]; then
        wget -q -O "$2" "$1" || fail "cannot download $1"
    else
        fail "curl or wget is required to download $1"
    fi
}

version="${KOSHR_VERSION:-}"
if [ -z "$version" ]; then
    # The latest release: the tag at the end of GitHub's releases/latest redirect.
    case "$base" in
        file://*) fail "set KOSHR_VERSION with a file:// KOSHR_BASE_URL" ;;
    esac
    command -v curl > /dev/null 2>&1 || fail "curl is required to find the latest release: set KOSHR_VERSION instead"
    latest="${base%/download}/latest"
    final="$(curl --proto '=https' --tlsv1.2 --fail -sSL -o /dev/null -w '%{url_effective}' "$latest")" ||
        fail "cannot find the latest release at $latest"
    version="${final##*/}"
fi
version="${version#v}"
case "$version" in
    [0-9]*.[0-9]*.[0-9]*) ;;
    *) fail "\"$version\" is not a koshr release version: set KOSHR_VERSION to one, such as 0.2.0" ;;
esac

name="koshr-${version}-${target}"
asset="${name}.tar.gz"
url="${base}/v${version}"

tmp="$(mktemp -d)" || fail "cannot create a temporary folder"
trap 'rm -rf "$tmp"' EXIT

fetch "$url/$asset" "$tmp/$asset"
fetch "$url/$asset.sha256" "$tmp/$asset.sha256"

expected="$(cut -d ' ' -f 1 < "$tmp/$asset.sha256" | head -n 1)"
if command -v sha256sum > /dev/null 2>&1; then
    actual="$(sha256sum "$tmp/$asset" | cut -d ' ' -f 1)"
elif command -v shasum > /dev/null 2>&1; then
    actual="$(shasum -a 256 "$tmp/$asset" | cut -d ' ' -f 1)"
else
    fail "neither sha256sum nor shasum is available to check the download; nothing was installed"
fi
[ -n "$expected" ] && [ "$expected" = "$actual" ] ||
    fail "checksum mismatch for $asset: the release says ${expected:-nothing}, the download is $actual; nothing was installed"

mkdir "$tmp/x"
tar -xzf "$tmp/$asset" -C "$tmp/x" || fail "cannot unpack $asset"
[ -f "$tmp/x/$name/koshr" ] || fail "$asset does not contain koshr"
mkdir -p "$dest" || fail "cannot create $dest"
cp "$tmp/x/$name/koshr" "$dest/koshr" || fail "cannot install into $dest"
chmod 755 "$dest/koshr"

if [ -n "${GITHUB_PATH:-}" ]; then
    echo "$dest" >> "$GITHUB_PATH"
fi
echo "koshr install: koshr $version in $dest"
case ":${PATH:-}:" in
    *":$dest:"*) ;;
    *) echo "koshr install: $dest is not on your PATH; add it with: export PATH=\"$dest:\$PATH\"" ;;
esac
