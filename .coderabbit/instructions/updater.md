---
id: updater
name: Updater and installers
paths:
  - "crates/pdm-app/src/update/**"
  - "installer/**"
  - ".github/workflows/release.yml"
---

Review for update/install integrity — treat with maximum scrutiny:

- Every release ships `checksums.txt` (SHA-256) and
  `update-manifest.json`; the in-app updater must always verify SHA-256
  and must run Ed25519 verification whenever a build-time public key is
  present. Any weakening (skipping, ignoring mismatches, trusting
  server-provided hashes without the release checksum cross-check) is
  critical.
- Updates never auto-install: user confirmation required before staging
  and launching the verified setup asset.
- Channel admission (release/prerelease/beta/alpha) must be by semver
  tier with the GitHub prerelease flag as fallback; a stable-channel user
  must never be offered a prerelease-tier build, and drafts are excluded.
- Staging/backup rotation must be data-preserving: updates and uninstalls
  never delete `pdm.db`, settings, inbox queues, partials, or segment
  maps; rollback must never leave a half-installed tree.
- Installer payload handling: manifest hash verification before copy,
  path-traversal guards (`is_safe_relative_path` semantics), no writes
  outside the per-user install root, no privilege elevation.
- Release workflow: version must equal the workspace Cargo version;
  checksums/manifest generated from actual assets; artifacts uploaded
  with `--clobber` to the intended tag only.
- Windows artifacts are unsigned and macOS builds unnotarized — flag any
  change that claims otherwise.
