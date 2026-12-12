# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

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
