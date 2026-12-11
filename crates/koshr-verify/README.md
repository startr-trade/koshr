# koshr-verify

The library behind `koshr verify`: it decides whether a git commit or tag is signed, with SSH
(SSHSIG) or OpenPGP, by a key bound to a live identity in a [Sigillr](https://github.com/startr-trade/sigillr)
registry, and whether the repository's signer policy (`.koshr/signers.toml`) lets that identity
sign for the ref. Callers hand it raw object bytes; it runs no program and opens no connection of
its own. Identities come through the `Resolver` trait.

Features:

- `sigillr`: `SigillrResolver`, the resolver on `sigillr-client` (online or from a mirror, with
  the client's bounded cache and optional TLS key pins).
- `testing`: `MapResolver` and `FileResolver`, test doubles. Never enable it in a release build.

koshr's guide describes the hook and the CI check built on it: <https://github.com/startr-trade/koshr>.

Licensed under MIT OR Apache-2.0, at your option.
