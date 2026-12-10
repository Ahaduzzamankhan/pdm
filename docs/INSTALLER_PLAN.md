# PDM Installer & Distribution — Audit and Implementation Plan

Status key: **done** (in tree today) · **existing** (already shipped, kept) ·
**planned** (designed, not yet implemented — do not claim otherwise).

## 1. Repository audit (Phase 1 — done)

### Workspace today

| Crate | Role |
| --- | --- |
| `crates/download-engine` | UI-independent download engine (workers, segments, mirrors, resume). |
| `crates/pdm-app` | GPUI application: views (`app.rs`), services (session/queue/tray/native host), updater, database. Binaries: `pdm`, `pdm-native-host`. |

Workspace version lives in the root `Cargo.toml` (`workspace.package`);
the release tag must match it (`vX.Y.Z`, enforced in `release.yml`).

### Current distribution (existing, kept)

`release.yml` builds on native runners and publishes:

| Platform | Runner / target | Artifacts today |
| --- | --- | --- |
| Windows | `windows-2022`, `x86_64-pc-windows-msvc` | `pdm-<v>-windows-x86_64.exe` (portable binary), `pdm-<v>-windows-x86_64-setup.exe` (custom GPUI setup with compressed embedded payload, per-user `%LOCALAPPDATA%\Programs\PDM`, optional desktop shortcut, uninstall via recorded manifest), `pdm-native-host.exe` |
| Linux | `ubuntu-24.04`, `x86_64-unknown-linux-gnu` | `pdm-<v>-linux-x86_64` (bare binary), `pdm-<v>-linux-x86_64.deb` (manual `dpkg-deb` assembly, `installer/pdm.desktop`), `pdm-native-host` |
| macOS | `macos-15`, `aarch64-apple-darwin` + `x86_64-apple-darwin` | `pdm-<v>-macos-<arch>` binaries, `PDM.app` bundles in `.dmg` (`hdiutil`, unsigned) |

Plus: `pdm-<v>-browser-extension.zip`, `checksums.txt` (SHA-256),
`update-manifest.json` (consumed by the in-app updater; optional Ed25519
signature when secrets are configured).

**Not yet produced:** Windows ARM64, Linux ARM64, MSI, AppImage, RPM,
`tar.zst` portable, macOS Universal binary, `.pkg`, code signing /
notarization (builds are currently unsigned; the website documents the
SmartScreen/Gatekeeper first-run flow).

### User data (must survive upgrade; untouched by installers)

Resolved by `crates/pdm-app/src/services/paths.rs`:

- Database: `pdm.db` (SQLite: downloads, segments, settings, history) in
  the app-data dir — `%APPDATA%\app.pdm.desktop` (Windows),
  `~/Library/Application Support/app.pdm.desktop` (macOS),
  `$XDG_DATA_HOME/app.pdm.desktop` or `~/.local/share/app.pdm.desktop` (Linux).
- Logs: `<app-data>/logs`. Native-host inbox/extension staging also live
  under the app-data dir.
- Downloads: `~/Downloads/PDM` by default.

Current installers only write program files (setup install dir, deb `/usr/bin`,
DMG app bundle), so upgrades already preserve data. Any new installer must
keep that property and must never delete user data without explicit consent.

### UI conventions (for the future GPUI installer wizard)

The app design lives in `crates/pdm-app/src/app.rs` (private `Palette`
struct built from gpui-kit theme colors with PDM overrides: dark bg
`#262426`, light bg `#e3dbc5`, steel-blue primary, Space Mono accents,
6 px button radius, gpui-kit components). The installer UI (Phase 6) must
reuse these tokens — plan is to extract the palette/token definitions into
a small shared module/crate rather than copy-pasting values.

## 2. Architecture

New workspace crates (engine independent of GPUI):

| Crate | Responsibility | Status |
| --- | --- | --- |
| `installer-core` | Manifests (`Manifest`/`FileEntry`), SHA-256 hashing/verification, safe relative paths, install plans, atomic apply with backup/rollback journal, uninstall of exactly the recorded files. No GPUI/app deps. | **done** |
| `installer-packager` | `pdm-packager` CLI: `manifest` (hash a staging tree into a manifest) and `verify` (check a staging tree against a manifest). Used by CI per architecture. | **done** |
| `installer-config` | Manifest generation config. Folded into `installer-core::manifest` + packager flags for now; split out only if a second config surface appears. | **done (folded)** |
| `installer-platform` | OS integration behind a trait: Windows shortcuts/registry/uninstaller registration, Linux XDG desktop integration, macOS bundle handling. | **done** |
| `installer-runtime` | Standalone applier (`pdm-installer` CLI: install/uninstall/verify, silent-safe) built on `installer-core` + `installer-platform`; writes the uninstall record. | **done** |
| `installer-ui` | GPUI wizard (Welcome → Directory → Options → Progress → Done) mirroring PDM's palette/components; doubles as the silent CLI. Compiles in CI (not locally checked). | **done (CI-validation pending)** |

Data-preservation rules (enforced by `installer-core`):

- Plans only write under the chosen program directory; destinations are
  built from validated relative paths (no absolute, drive, `..`, backslash,
  or duplicate entries — see `manifest::is_safe_relative_path`).
- Every copied file is hash-verified staged, then renamed into place;
  replaced files are backed up and restored on any failure (rollback).
- Uninstall removes only files recorded at install time and prunes empty
  directories up to the install root. User data removal is a separate,
  explicitly consented step owned by the caller, never part of
  `installer-core::uninstall`.

## 3. Phased roadmap

- **Phase 1 — Audit (done):** this document.
- **Phase 2 — Core (done):** `installer-core` + `pdm-packager` with unit
  tests (manifest validation, hash mismatch rollback, overwrite refusal,
  uninstall scope). Locally validated; CI validation on commit.
- **Phase 3 — Windows (implemented, CI-validation pending):** custom compressed wizard setup (UPX-packed GPUI wizard; downloads and
  verifies the payload zip at install time — the portable zip remains the
  offline option; embedded-payload stub remains supported for manual
  builds via `PDM_PAYLOAD_DIR`) and portable binary kept; portable `.zip` staged
  from the same tree that `pdm-packager` hashes into
  `pdm-installer-manifest-windows-x86_64.json`;
  MSI via WiX v3 (`installer/windows/pdm.wxs`, per-user, MajorUpgrade,
  unsigned; stable UpgradeCode GUID). Windows ARM64 only after a
  `windows-11-arm` runner build of GPUI is proven — not claimed until then.
- **Phase 4 — Linux (implemented, CI-validation pending):** `.deb` kept;
  portable `.tar.zst`, RPM (`installer/linux/pdm.spec` + `rpmbuild`), and
  an AppImage job (linuxdeploy, post-publish upload) added to `release.yml`.
  Linux ARM64 via `ubuntu-24.04-arm` runner once GPUI arm64 Linux builds
  are verified in CI.
- **Phase 5 — macOS (implemented, CI-validation pending):** post-publish
  `universal-macos` job `lipo`-merges both arch builds into a Universal
  DMG and an unsigned `.pkg` (`pkgbuild`, installs to `/Applications`).
  Signing/notarization only when Apple credentials are provided as CI
  secrets — never faked.
- **Phase 6 — GPUI installer (implemented, CI-compile pending):**
  `installer-runtime` (`pdm-installer install/uninstall/verify`, silent-safe)
  plus the `installer-ui` wizard mirroring PDM palette/components:
  disk-space check, directory entry, options (desktop shortcut, uninstaller
  registration, overwrite), progress with cancel (rollback on cancel),
  completion screen with Launch. Upgrade-in-place works via core backups;
  uninstall reads the recorded `uninstall-record.json`. The wizard binary
  also forwards any CLI args to the runtime, so one binary serves both.
- **Phase 7 — Release automation (implemented, CI-validation pending):**
  `release.yml` builds `installer-packager`/`installer-runtime`/
  `installer-ui` per target, generates and verifies
  `pdm-installer-manifest-<os>-<arch>.json` per target, and uploads new
  artifacts (`pdm-*.msi`, `*-portable.zip`, `*.tar.zst`, `*.rpm`,
  `*.AppImage`, `*-macos-universal.dmg/.pkg`) through the existing
  `pdm-*` publish globs. `checksums.txt`/`update-manifest.json` formats are
  unchanged (in-app updater depends on them). Note: AppImage and Universal
  upload after the publish job, so they are not listed in that release's
  `checksums.txt` — verify those via GitHub's asset digests.
- **Phase 8 — Testing (core done; CI matrix pending):** unit/integration
  tests cover manifest validation, traversal rejection, tamper rollback,
  cancel rollback, overwrite refusal, and uninstall scope (user data
  preserved by default, explicit data-dir deletion only on request).
  Still pending first CI run: upgrade matrix over an existing `pdm.db`,
  silent-install smoke tests per OS, MSI/RPM/AppImage/PKG installs.

## 4. Non-goals / honesty rules

- No silent browser-extension injection, no fake “installed” claims —
  artifacts are listed only when the workflow actually produces them.
- No signing identities are invented; unsigned builds keep the documented
  first-run warnings until real certificates are configured as secrets.
- The download engine and app updater formats (`update-manifest.json`,
  `checksums.txt`) stay stable; installer manifests are additive.
