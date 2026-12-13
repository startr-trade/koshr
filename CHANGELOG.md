# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.2.1] - 2026-12-13

### Fixed

- The container image was not published for v0.2.0: its base stage now takes the Alpine branch's security fixes, so the release scan passes and the image is pushed (DEF-004)

## [0.2.0] - 2026-12-12

### Added

- Commit verification library: SSH and GPG signatures resolved to a live Sigillr identity (FTR-002)
- Pre-receive hook: any git server refuses pushes not signed by live Sigillr identities (FTR-003)
- CI check: koshr verify on a commit range, for GitHub and GitLab where server hooks are not available (FTR-004)
- koshr merge: a person merges a pull request with one signed command (FTR-005)
- Installer scripts: install.sh and install.ps1 that download koshr and check its checksum (FTR-006)
- Container image: a hardened koshr image on ghcr.io (FTR-007)

### Changed

- Secret scanning: gitleaks before a push and in CI (MNT-002)
- The verify gate checked end to end against a running Sigillr registry (MNT-003)

### Fixed

- koshr cannot be published while koshr-verify is not on crates.io (DEF-002)

## [0.1.0] - 2026-11-28

### Added

- The `koshr` command-line binary, answering `--version` and `--help`.
- Release archives for Linux (x86_64 and arm64), macOS (Intel and Apple silicon) and Windows, each with a SHA-256 file, a build attestation and a bill of materials; the crate on crates.io.
- A user guide (mdBook) under `docs/guide`.
- The Cargo workspace, MIT OR Apache-2.0 licences, CONTRIBUTING, SECURITY, CODE_OF_CONDUCT and CONTRIBUTORS.
- `make ci`, matching the GitHub Actions pipeline on Linux, macOS and Windows, with dependency checks, a build that needs no C compiler, and a release workflow that publishes only after CI is green on the tagged commit.
- Brand assets and the README.
- A check that product text names no agent vendor.
