# Installing

On Linux and macOS, one line installs the latest release into `~/.koshr/bin`:

```sh
curl -fsSL https://github.com/startr-trade/koshr/releases/latest/download/install.sh | sh
```

On Windows, in PowerShell, into `%LOCALAPPDATA%\koshr\bin`:

```powershell
irm https://github.com/startr-trade/koshr/releases/latest/download/install.ps1 | iex
```

Both scripts check the archive's SHA-256 against the release's `.sha256` file before they unpack
anything, and install nothing on a mismatch. Set `KOSHR_VERSION` (or pass `-Version`) for a
specific release, and `KOSHR_INSTALL_DIR` (or `-InstallDir`) for another folder. They never use
elevated rights; if the folder is not on your `PATH`, they print the line to add.

With a Rust toolchain installed, you can instead install the released crate. `cargo install koshr`
needs Rust 1.99 or newer:

```sh
cargo install koshr
```

Or download a release archive from the
[releases page](https://github.com/startr-trade/koshr/releases). Each release carries one archive
per platform, named `koshr-<version>-<target>`, and a `.sha256` file beside each:

| Platform | Target | Archive |
|---|---|---|
| Linux x86_64 | `x86_64-unknown-linux-musl` | `.tar.gz` |
| Linux arm64 | `aarch64-unknown-linux-musl` | `.tar.gz` |
| macOS Intel | `x86_64-apple-darwin` | `.tar.gz` |
| macOS Apple silicon | `aarch64-apple-darwin` | `.tar.gz` |
| Windows x86_64 | `x86_64-pc-windows-msvc` | `.zip` |

Check the download before you unpack it, then put `koshr` on your `PATH`:

```sh
sha256sum -c koshr-<version>-<target>.tar.gz.sha256
tar -xzf koshr-<version>-<target>.tar.gz
```

The Linux binaries are static, so they run on any distribution.

## As a container image

Each release also publishes a container image for `linux/amd64` and `linux/arm64`:

```sh
docker pull ghcr.io/startr-trade/koshr:<version>
docker run --rm ghcr.io/startr-trade/koshr:<version> --version
```

`:latest` names the newest release; pin a version in CI. The image holds the same static binary
as the release archives (scanned for fixable high and critical findings before it is pushed, with
build provenance attested), on a pinned Alpine with `git` and `ssh-keygen`, which koshr runs. It
runs as user 10001 with `koshr` as the entrypoint and `/work` as the working directory, so mount a
repository there: `docker run --rm -v "$PWD:/work" ghcr.io/startr-trade/koshr:<version> verify <range>`.
To build it locally, run `make image`.

Check the install:

```sh
koshr --version
```
