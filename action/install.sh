#!/bin/sh
# Downloads the released koshr binary for this runner and checks its SHA-256 before anything runs.
#
#   KOSHR_VERSION      the release to install, e.g. 0.2.0 or v0.2.0 (required)
#   KOSHR_INSTALL_DIR  where the binary goes (default: $HOME/.koshr/bin)
#
# On GitHub Actions the folder is added to GITHUB_PATH; elsewhere add it to PATH yourself.
# Linux and macOS runners only.
set -eu

repo="https://github.com/startr-trade/koshr"

fail() {
    echo "koshr install: $*" >&2
    exit 1
}

version="${KOSHR_VERSION:-}"
version="${version#v}"
case "$version" in
    '') fail "no version: set the action's version input (or KOSHR_VERSION) to a koshr release such as 0.2.0" ;;
    [0-9]*.[0-9]*.[0-9]*) ;;
    *) fail "\"$version\" is not a koshr release version: set the version input to one, such as 0.2.0" ;;
esac

case "$(uname -s)" in
    Linux) os="unknown-linux-musl" ;;
    Darwin) os="apple-darwin" ;;
    *) fail "this runner's system ($(uname -s)) is not supported: use a Linux or macOS runner" ;;
esac
case "$(uname -m)" in
    x86_64 | amd64) arch="x86_64" ;;
    aarch64 | arm64) arch="aarch64" ;;
    *) fail "this runner's processor ($(uname -m)) is not supported: use an x86_64 or aarch64 runner" ;;
esac

name="koshr-${version}-${arch}-${os}"
asset="${name}.tar.gz"
url="${repo}/releases/download/v${version}"
dest="${KOSHR_INSTALL_DIR:-$HOME/.koshr/bin}"

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

curl --proto '=https' --tlsv1.2 -fsSL -o "$tmp/$asset" "$url/$asset" ||
    fail "cannot download $url/$asset"
curl --proto '=https' --tlsv1.2 -fsSL -o "$tmp/$asset.sha256" "$url/$asset.sha256" ||
    fail "cannot download $url/$asset.sha256"

expected="$(cut -d ' ' -f 1 < "$tmp/$asset.sha256")"
if command -v sha256sum > /dev/null 2>&1; then
    actual="$(sha256sum "$tmp/$asset" | cut -d ' ' -f 1)"
else
    actual="$(shasum -a 256 "$tmp/$asset" | cut -d ' ' -f 1)"
fi
[ -n "$expected" ] && [ "$expected" = "$actual" ] ||
    fail "checksum mismatch for $asset: the release says ${expected:-nothing}, the download is $actual; nothing was installed"

tar -xzf "$tmp/$asset" -C "$tmp"
mkdir -p "$dest"
cp "$tmp/$name/koshr" "$dest/koshr"
chmod 755 "$dest/koshr"

if [ -n "${GITHUB_PATH:-}" ]; then
    echo "$dest" >> "$GITHUB_PATH"
fi
echo "koshr install: koshr $version in $dest"
