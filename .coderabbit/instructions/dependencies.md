---
id: dependencies
name: Dependency supply chain
paths:
  - "Cargo.toml"
  - "crates/*/Cargo.toml"
  - "fuzz/Cargo.toml"
---

Review dependency changes as supply-chain changes:

- Justify every new dependency: why the standard library or an existing
  workspace dependency cannot do the job. Prefer fewer, well-maintained
  crates; flag abandoned or single-maintainer high-risk additions
  (especially crypto, TLS, parsing of untrusted input).
- Upgrades to networking/TLS/crypto/transports are high risk (see merge
  risk instructions); call out MSRV/toolchain implications — CI pins
  `RUST_TOOLCHAIN` in `release.yml`/`ci.yml` env.
- `Cargo.lock` is excluded from review by path filters, but lockfile
  changes in the diff must still be sanity-checked: no surprise major
  bumps, no new crates appearing without a manifest change.
- Vendored patches (`vendor/`) need explicit justification and tests;
  never suggest vendoring around a security fix upstream.
- Feature flags matter: flag enabling dangerous/default features
  (e.g. TLS without verification, insecure macros) in transport/crypto
  dependencies.
- The fuzz crate resolves independently: its lockfile must be seeded
  from the workspace lock so fuzz builds tested versions, not newest.
