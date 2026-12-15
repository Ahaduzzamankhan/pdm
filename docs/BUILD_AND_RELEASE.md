# Build, CI and release

PDM has one authoritative builder: GitHub Actions. No developer machine
compiles, packages, signs or publishes a release. This document explains how
that pipeline works, what the signing steps require, and how to get a build.

## 1. The rule

Local machines are for editing, `git`, and `cargo fmt`. They are **not** for
`cargo build`, `cargo check`, `cargo test`, `cargo clippy`, packaging, signing
or publishing. There is no "quick check" exception.

Why: release binaries must come from one reproducible environment, and
signing keys must never touch a workstation. CI also builds targets a
developer may not have (ARM64 Windows, Apple silicon, Linux packages).

Allowed locally:

```bash
cargo fmt --all                       # formatting only
bash tools/check-versions.sh          # reads manifests, compiles nothing
git ...
gh run view / gh run download         # read CI results, fetch artifacts
```

## 2. Workflows

| Workflow | Trigger | What it does |
| --- | --- | --- |
| `ci.yml` | every push and pull request | version consistency, dependency audit, `cargo fmt --check`, Linux check + test + clippy (`-D warnings`), Windows/macOS check + test, full-workspace release builds, artifact upload |
| `installer-ci.yml` | installer paths, manual | installer crate tests, packager/runtime CLIs, `installer-ui` compile per target, install/uninstall smoke test |
| `android.yml` | Android or engine paths | TypeScript check, Rust bridge, UniFFI bindings, `cargo-ndk`, Gradle APK splits |
| `pages.yml` | website/extension changes on main | Astro build, extension zip, GitHub Pages deploy |
| `release.yml` | tag `v*` or manual dispatch | 5-target builds, packaging (Inno Setup + WiX MSI installers, portable archives, deb/rpm/tar.zst/DMG), Windows Authenticode sign + verify, checksums, update manifest, GitHub Release, AppImage, Universal DMG/PKG |

Pull requests never see signing secrets: `release.yml` is the only workflow
with access to them, and it only runs on a tag or a manual dispatch by a
maintainer.

## 3. Trigger a validation build

Push a branch and open a pull request, or dispatch it:

```bash
git push origin my-branch
gh workflow run ci.yml --ref my-branch
gh run list --workflow ci.yml --limit 5
```

Get the binaries CI built (no local compile):

```bash
gh run list --workflow ci.yml --limit 1
gh run download <run-id> -n pdm-windows-x86_64 -D ./ci-out
```

`ci.yml` uploads `pdm-windows-x86_64`, `pdm-linux-x86_64` and
`pdm-macos-aarch64`. Use these for testing.

## 4. Release steps

1. Bump the version in every manifest (they must agree):
   - root `Cargo.toml` → `[workspace.package] version`
   - `crates/pdm-ui/Cargo.toml` → `package.version`
   - `website/package.json` → `version`
   - `Cargo.lock` (dependency resolution only, never a local build)
2. Update `CHANGELOG.md`.
3. Commit, push, and let `ci.yml` pass.
4. Tag and push the tag:

   ```bash
   git tag v0.2.7
   git push origin v0.2.7
   ```

5. `release.yml` checks tag == workspace version, builds every target, signs
   and verifies the Windows artifacts, then publishes.
6. Watch it and collect the result:

   ```bash
   gh run list --workflow release.yml --limit 1
   gh run watch <run-id>
   gh release view v0.2.7
   gh release download v0.2.7 -D ./release-out
   ```

7. Re-apply curated release notes if the publish job replaced the body:
   `gh release edit v0.2.7 --notes-file notes.md`.

Manual dispatch (no tag) is for testing the pipeline:

```bash
gh workflow run release.yml -f tag=v0.2.7
```

A dispatch without a certificate produces explicitly unsigned artifacts and
does **not** publish a GitHub release.

## 5. Supported targets

| Platform | Runner | Rust target | Assets |
| --- | --- | --- | --- |
| Windows x86-64 | `windows-2022` | `x86_64-pc-windows-msvc` | `pdm-<v>-windows-x86_64.exe`, `pdm-cli-…`, `pdm-native-host-…`, `…-setup.exe`, `pdm-<v>-windows-x86_64.msi`, `…-portable.zip`, installer manifest |
| Windows ARM64 | `windows-11-arm` | `aarch64-pc-windows-msvc` | same set with `windows-arm64` |
| Linux x86-64 | `ubuntu-24.04` | `x86_64-unknown-linux-gnu` | binary, `.deb`, `.rpm`, `.tar.zst`, AppImage, installer manifest |
| macOS Intel | `macos-latest` | `x86_64-apple-darwin` | DMG, installer manifest |
| macOS Apple silicon | `macos-latest` | `aarch64-apple-darwin` | DMG, installer manifest |
| macOS universal | `macos-latest` | lipo of both | universal DMG + PKG |

## 6. Windows Authenticode signing

Pipeline, all inside the Windows legs of `release.yml`:

```text
package assets → decode PFX from secret → import to Cert:\CurrentUser\My
→ signtool sign /fd SHA256 /tr <ts> /td SHA256 /sha1 <thumbprint> <file>
→ signtool verify /pa /v <file>
→ write signing-status.json → upload artifacts
```

`.github/scripts/sign-windows.ps1` does the signing and verification. Details:

- digests: SHA-256 for the file and SHA-256 for the timestamp response.
- timestamp: trusted RFC 3161 server (`WINDOWS_SIGNING_TIMESTAMP_URL`),
  default `http://timestamp.acs.microsoft.com` (Microsoft TSA — fast from
  Azure-hosted runners; the DigiCert endpoint took minutes per file).
- signed files: `pdm.exe`, `pdm-cli.exe`, `pdm-native-host.exe`, the Inno
  Setup `…-setup.exe`, and the WiX `….msi`.
- verification runs immediately after signing; any non-zero exit fails the
  job, so the publish job cannot run.
- the PFX is written only under `$RUNNER_TEMP`, removed in a `finally` block,
  and the imported certificate is deleted from the store afterwards.
- `signing-status.json` records `signed`, digest algorithms, timestamp URL,
  certificate thumbprint, file list and a UTC timestamp. It ships with the
  release assets.

Unsigned behavior:

| Situation | Result |
| --- | --- |
| Tag release, certificate configured | signed, verified, published |
| Tag release, no certificate | **build fails** (`REQUIRE_WINDOWS_SIGNING` unset or `true`) |
| Manual dispatch, no certificate | artifacts renamed `…-unsigned.exe` / `…-unsigned.msi` / `…-unsigned-portable.zip`, `signing-status.json` says `"signed": false`, no release published |
| Owner sets `REQUIRE_WINDOWS_SIGNING=false` | unsigned artifacts may publish, and the release body is marked **UNSIGNED** |

Never claim that a signature removes SmartScreen warnings. It shows the
publisher identity and tamper protection; reputation is separate.

### Required secrets

Set them on the repository (Settings → Secrets and variables → Actions), not
in the tree. Certificate format: base64 of a password-protected PFX.

```bash
base64 -w0 signing-cert.pfx > cert.b64         # macOS: base64 -i cert.pfx -o cert.b64
gh secret set WINDOWS_SIGNING_CERTIFICATE < cert.b64
gh secret set WINDOWS_SIGNING_CERTIFICATE_PASSWORD
gh secret set WINDOWS_SIGNING_TIMESTAMP_URL --body "http://timestamp.acs.microsoft.com"
rm cert.b64 signing-cert.pfx
```

Optional repository variables:

| Variable | Meaning |
| --- | --- |
| `REQUIRE_WINDOWS_SIGNING` | `false` allows unsigned development releases; unset means required |
| `PDM_UPDATE_PUBKEY_HEX` | Ed25519 public key embedded in builds |
| `PDM_UPDATE_SIGNING_KEY` (secret) | Ed25519 key that signs `update-manifest.json` |

Keep private keys out of the repository and out of artifacts. The workflow
never prints the certificate, the password or the PFX.

## 7. Integrity and metadata

- `checksums.txt` — SHA-256 for every `pdm-*` release asset, generated in the
  publish job.
- `update-manifest.json` — version, tag, asset list with SHA-256 and size;
  Ed25519-signed when `PDM_UPDATE_SIGNING_KEY` exists.
- `signing-status.json` — Windows Authenticode record (see above).
- `pdm-installer-manifest-<platform>.json` — per-file SHA-256 for the custom
  installer, verified by `pdm-packager verify` in the same job.
- Version consistency — `tools/check-versions.sh` runs in `ci.yml` and again
  in every release build; the tag must equal the workspace version.
- Dependency audit — `rustsec/audit-check` in `ci.yml`. Triage advisories in
  `audit.toml`; do not disable the check.

## 8. Limitations

- macOS builds are not signed or notarized. Gatekeeper still asks on first
  launch (right-click → Open).
- Linux packages are not GPG-signed; integrity comes from `checksums.txt`.
- Authenticode signing depends on a certificate the project must own; a
  self-signed certificate will not be trusted by other machines.
- Signing does not guarantee the absence of SmartScreen or antivirus
  warnings.
- `release.yml` may replace the generated release body; re-apply curated
  notes with `gh release edit`.
