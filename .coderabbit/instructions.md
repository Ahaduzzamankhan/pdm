# PDM Review Guidelines

PDM (Public Download Manager) is a cross-platform desktop download manager
(Windows, Linux, macOS) written in Rust on GPUI. **`AGENT.md` at the repo root
is the authoritative architecture and rules document** — read it before
reviewing; where this file and `AGENT.md` disagree, `AGENT.md` wins. This file
is the condensed review standard; `.coderabbit/instructions/` holds scoped
guidance documents per subsystem. These are separate partial documents, not
copies: update this file for general rules and the scoped file for
subsystem-specific guidance.

## Repository shape (verify paths, do not assume)

- Workspace crates live under `crates/`: `download-engine`, `pdm-core`,
  `pdm-network`, `pdm-protocol`, `pdm-scheduler`, `pdm-storage`, five
  `pdm-transport-*` crates, `pdm-app` (GPUI desktop app + native host),
  `pdm-ui` (hand-written widgets), `pdm-cli` (terminal control + MCP stdio
  server), and `installer-core` / `installer-packager` / `installer-platform`
  / `installer-runtime` / `installer-ui`.
- Engine crates (`download-engine` and below) must never depend on GPUI or
  `pdm-app`. App code may depend downward only.
- Browser extension in `extension/` (Manifest V3, vanilla JS), Android app in
  `apps/android/` (React Native shell over the Rust engine via UniFFI),
  website in `website/` (Astro), installers in `installer/`, fuzz targets in
  `fuzz/`.

## General engineering standards

- Idiomatic modern Rust; explicit error handling; no panics on untrusted
  input paths (`unwrap`/`expect` on network, filesystem, or parse results is
  a finding unless proven unreachable).
- No unnecessary abstractions, speculative generality, or drive-by refactors.
  Prefer the smallest change that fixes the defect.
- Avoid speculative findings. Report real defects with evidence, technical
  impact, and actionable remediation. No style-only feedback when CI
  (rustfmt, clippy `-D warnings`) already enforces style.
- Preserve existing architecture: GPUI 0.2.2 + hand-written `pdm-ui` only
  (never reintroduce gpui-kit/Tauri/Electron); single-exe shipping model;
  engine independence (see above).
- Code comments: max 20 words per comment block, no filler/history comments
  (AGENT.md §2.12). Flag violations.
- User data is sacred: upgrades/uninstalls must never delete `pdm.db`,
  settings, inbox queues, or partial files. Completed downloads must never
  silently overwrite existing files.
- Settings are a flat key/value table applied via `AppSettings::apply` +
  `normalize()`; unknown keys are ignored. Never suggest migrations for new
  scalar settings, and never weaken `normalize()` clamps.
- GPUI app code (`pdm-app`, `pdm-ui`, `installer-ui`) is verified in CI only
  — never ask for a local build/run of those crates as a fix verification
  step (AGENT.md §2.11). Pure-logic crates follow normal test conventions.

## Security

Treat all external input as untrusted: URLs, redirects, response headers,
server-controlled file names/sizes, archive members, yt-dlp/ffmpeg output,
browser-extension captures, inbox/command JSON files, CLI/MCP arguments, and
update manifests.

Review especially for:

- Path traversal and arbitrary file writes (destinations derived from
  network input must go through `sanitize_file_name` /
  `unique_destination`; archive extraction must validate member names and
  reject link members).
- SSRF, including open redirects to loopback/private/link-local/cloud
  metadata addresses in automatic fetches; TLS must stay verified; redirect
  policy must stay bounded with no HTTPS downgrade.
- Command injection: subprocesses (yt-dlp, ffmpeg, shell helpers) must use
  argument arrays, `--` before untrusted URLs, and `CREATE_NO_WINDOW` on
  Windows. Never build shell strings from input.
- SQL injection: all queries parameterized (sqlx binds / QueryBuilder);
  string-built SQL is a critical finding.
- Credential leakage: URLs with passwords, cookies, and Authorization
  headers must be redacted before logging; capture cookies/referers go only
  to the primary host, never mirrors.
- Insecure update mechanisms: SHA-256 verification is mandatory, Ed25519
  signature verification when a build-time key is present, updates never
  auto-install (confirmation required). Never suggest weakening this.
- Insecure temporary files (predictable names in shared temp locations),
  improper permissions on written config/registry/manifest files, and
  sensitive information in logs or error messages.
- Pinned extension identities must not change: Chrome extension ID
  `gknaoeiegfefelnoiojnmmjejlafmiam` (pinned by the `key` field in
  `extension/manifest.json`), Firefox `download@pdm.app`, native host name
  `app.pdm.desktop` (see AGENT.md §2.5 — flag any drift).

For every security finding: affected component, attack preconditions,
potential impact, evidence (file/line + data flow), remediation. Distinguish
exploitable defects from theoretical concerns.

## Performance

- Flag unnecessary allocations/cloning in hot paths (progress snapshots,
  segment maps, render lists), excessive CPU/memory, unbounded concurrency,
  blocking work on async/UI threads, lock contention, and unnecessary
  background polling (the app is designed for near-zero idle CPU; the UI
  drains events on a tick and repaints only on change).
- Streaming downloads must stay memory-bounded regardless of file size;
  sidecar/auxiliary fetches must cap response sizes.
- Never sacrifice reliability or correctness for performance; reject
  optimizations that weaken verification (checksums, resume validation).

## Download engine

Scrutinize: HTTP/HTTPS handling, range requests and segment planning,
byte-exact resume (etag/size/segment-map validation before trusting partial
bytes), retry/backoff and stall-watchdog logic, connection management
(per-file and global ceilings), mirror handling (capture headers only to the
primary), file integrity on completion (never mark a webpage-as-file
"completed"), partial-download recovery after crashes, concurrent scheduling
fairness, large-file memory efficiency, and redirect/response-header
handling (content-length, content-disposition, etag).

## Cross-platform compatibility

Check Windows and Linux behavior separately (macOS third where the code is
shared). Watch for: filesystem case sensitivity and reserved names, path
separator handling, permissions/executable bits, process management
(`CREATE_NO_WINDOW`, taskkill fallbacks), tray behavior (Windows-native;
Linux/macOS graceful stub — close must exit cleanly, never hide without a
tray), platform APIs behind `cfg`, and installer/update mechanisms per OS
(Inno/MSI on Windows, DEB/RPM/AppImage on Linux, DMG/PKG on macOS).

## Rust quality

Flag unnecessary `unsafe`, ownership/borrowing mistakes, deadlocks and race
conditions (especially around the service thread, engine events, and
settings application), async cancellation leaks, mutex misuse (locking
across awaits), panic-prone indexing/arithmetic on untrusted values (prefer
checked/saturating arithmetic for byte totals), unnecessary dependencies,
and swallowed errors that hide failures from the user. Error propagation
should reach the UI as an actionable message, not a silent drop (outside
documented best-effort paths).

## Review standards

- Real defects only, with evidence. Consider surrounding code and existing
  defenses before reporting; if a defense already exists (validation,
  allowlist, parameterized query), do not re-report its absence.
- No duplicate comments on the same issue; group related findings.
- Explain technical impact in plain terms; give the minimal fix.
- Do not claim vulnerabilities without a concrete exploit path.
- Do not ask for reformatting that rustfmt/clippy would catch, and do not
  waste review cycles on taste.
