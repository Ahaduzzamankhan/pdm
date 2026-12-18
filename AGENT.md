# AGENT.md — PDM context for AI agents

> **Purpose.** This file is the complete working context for PDM
> (Public Download Manager): what the product is, which technology and
> which crate/API is used for what, how the pieces talk to each other,
> and the hard rules that must never be broken. Read it before changing
> anything. When reality and this file disagree, trust the code and
> update this file in the same commit.
>
> **Audience.** AI agents (and humans) working in this repository with
> no prior session memory. Every section is written to be sufficient on
> its own: you should never need to guess why something is shaped the
> way it is.

---

## Table of contents

1. Product overview
2. Golden rules (non-negotiable)
3. Tech stack in depth
4. Workspace map — crate by crate
5. Architecture, threading and data flow
6. Internal APIs (engine, service commands, UI events)
7. File protocols (inbox, CLI commands, native host)
8. Database schema reference
9. Settings reference (every field)
10. Browser extension deep dive
11. Installer and release system
12. Website deep dive
13. `pdm-cli` reference
14. Build, test and CI
15. Data directories and on-disk layout
16. Agent workflow rules
17. Known traps and troubleshooting
18. Glossary

---

## 1. Product overview

**PDM (Public Download Manager)** is a fast, free, open-source (MIT)
desktop download manager for **Windows, Linux and macOS**, written in
Rust on the **GPUI** framework (the UI framework from Zed Industries).

### 1.1 What it does

- Downloads files over up to **32 parallel connections**, with
  **segment stealing** (work from stalled segments is reassigned),
  **mirror rotation** (least-loaded mirror wins), and a **stall
  watchdog** that drops dead connections instantly.
- **Byte-exact resume**: segment maps are persisted as downloads
  progress, so after a crash, restart or proxy change the file resumes
  exactly where it stopped — and the result is verified, never silently
  corrupted or overwritten.
- Protocols: **HTTP/HTTPS/HTTP3** (Alt-Svc upgrade with TCP fallback),
  **FTP**, **FTPS**, **SFTP**, **BitTorrent**, and **YouTube/video**
  downloads via a provisioned yt-dlp subprocess.
- **Android frontend** (`apps/android`): React Native + TypeScript over
  the shared `pdm-headless` session core through `pdm-android-bridge`
  (UniFFI). Kotlin is only the platform layer: foreground service,
  notifications, storage and the native module. See §2.11 and Appendix
  D.5/D.6.
- Browsing integration: a Manifest V3 browser extension captures
  downloads (with cookies/referer scoped to the primary host), supports
  per-site auto-capture pause and recent captures, and sends captures
  to PDM through a native-messaging host.
- Full terminal control: **`pdm-cli`** can add downloads (including
  batch URL files and `wait`), pause/resume/cancel/remove/open/reveal/
  change settings/quit the running app.
- Everything is local: one SQLite database in the per-user data dir, no
  account, no ads, no telemetry. Updates are checksum-verified and
  never auto-install.

### 1.2 Current status

- Release line: **0.9.x** (workspace version in root `Cargo.toml`); 1.0.0
  stable is a later milestone, not yet tagged.
- Windows artifacts are **unsigned** (no Authenticode signing in
  `release.yml`, §11.4); macOS is likewise unsigned/notarized-less. The
  website documents first-launch warnings honestly.
- Windows ships with an **Inno Setup** installer; a custom GPUI
  installer exists in-tree but is **not shipped**.
- Windows has a native system-tray implementation; macOS/Linux tray is
  a graceful stub (close exits cleanly — never hides without a tray).
- The detached download overlay uses frosted translucency by explicit
  owner direction (scoped exception to §1.3.5).

### 1.3 Design principles

1. **Native and small.** One self-contained executable per platform
   (~6–22 MB depending on platform). No Electron, no bundled runtime.
2. **Speed with honesty.** A download is only "Completed" when the
   bytes on disk are verified as the expected media/file — a webpage
   saved under a media name must fail loudly, never fake success.
3. **User data is sacred.** Upgrades and uninstalls never delete or
   overwrite user data (DB, settings, inbox, partial files).
4. **Local first.** No accounts, no cloud, no telemetry. The only
   network calls are the downloads themselves, update checks against
   GitHub Releases, and one-time tool provisioning (yt-dlp/ffmpeg).
5. **Flat, quiet UI.** Obsidian (dark) / daylight (light) token palettes,
   hairline borders, Space Mono for numeric values. No gradients, no
   neon, no glassmorphism, no heavy shadows in both app and website.

---

## 2. Golden rules (non-negotiable)

These were each learned the hard way. Do not relitigate them without
the repo owner.

### 2.1 No gpui-kit, ever

Use **upstream crates.io `gpui = "=0.2.2"`** plus the hand-written
`crates/pdm-ui` widget crate only. gpui-kit (the old component kit) was
removed deliberately; reintroducing it (or Tauri/Electron/React/Svelte)
is a regression, not an upgrade. Hand-write widgets in `pdm-ui` instead.

### 2.2 Engine independence

`download-engine` and everything below it (`pdm-core`, `pdm-network`,
`pdm-protocol`, `pdm-scheduler`, `pdm-storage`, the five
`pdm-transport-*` crates) must **never** depend on GPUI or `pdm-app`.
The engine runs headless inside `pdm-cli`'s future uses and in tests
without a display. If engine code needs something from the app, move
the shared type *down*, never import *up*.

### 2.3 Single EXE by design (no DLL split)

Ship one self-contained `pdm.exe` (plus the small
`pdm-native-host` companion binary). Splitting the Rust workspace into
DLLs was evaluated and rejected: Rust `dylib` linking requires the
exact same compiler version everywhere (so updates stay monolithic
anyway), and per-crate DLLs would need C-ABI facades — large churn for
zero user benefit at this size. Do not propose or perform a DLL split
without explicit owner direction.

### 2.4 User data preservation

- Upgrades must be **data-preserving**: `pdm.db`, settings, inbox queue,
  partial (`.part`) files and segment maps survive every update.
- Uninstall removes binaries only. Deleting user data requires explicit
  consent in the UI.
- A completed download destination must never silently overwrite an
  existing user file — pick a unique name (`unique_destination`).
- Engine must refuse to start a download whose destination already
  exists (see `DownloadSpec`).

### 2.5 Pinned extension identities

- Chrome extension ID: **`gknaoeiegfefelnoiojnmmjejlafmiam`** — pinned
  by the `key` field in `extension/manifest.json`. Never regenerate
  the key; the native-host registry allowlist
  (`EXTENSION_ID` in `services/native_host.rs`) depends on it.
- Firefox ID: **`download@pdm.app`** (`browser_specific_settings.gecko.id`).
- Native host name: **`app.pdm.desktop`** everywhere (manifests in the
  registry/JSON the app writes, extension `HOST` constant, CLI inbox).

### 2.6 Capture hygiene

- Cookies/referer from a browser capture are sent **only to the primary
  host URL** — never to mirror URLs (the engine enforces this even if
  the caller forgets; see `DownloadSpec::headers` docs).
- The extension must **never** import restored/history downloads:
  `background.js` keeps a session baseline timestamp and ignores
  downloads started before it (Chrome re-fires `onCreated` for restored
  downloads after a restart).
- Grab-all media: real media/file links only (extension/mime match),
  deduplicated, **max 50 items**.
- Auto-capture must cancel the browser copy **only after PDM accepts**
  the capture (`response.ok` from the native host). If PDM is
  unreachable, the browser download simply continues.

### 2.7 Update integrity

- Every release ships `checksums.txt` (SHA-256 for all assets) and
  `update-manifest.json`. The in-app updater **always** verifies
  SHA-256; Ed25519 signature verification runs only when
  `PDM_UPDATE_SIGNING_KEY` was present at build time (public half via
  `PDM_UPDATE_PUBKEY_HEX`). Never weaken this.
- Updates never auto-install; the user confirms, then the verified
  setup asset (name ends in `-setup.exe` on Windows) is staged and run.
- Windows artifacts ship unsigned (§11.4). Never claim a build is signed,
  and never claim signing removes SmartScreen warnings.

### 2.8 Subprocess hygiene

All child processes (yt-dlp, ffmpeg/ffprobe, `reg`, `tasklist`, shell
open/reveal helpers) spawn with `CREATE_NO_WINDOW` on Windows
(`0x0800_0000`) — see `ytdlp::quiet_command` / `quiet_std_command`.
A flashing console window is treated as a bug.

### 2.9 Secrets and accounts

- Secrets exist only as GitHub Actions variables
  (`PDM_UPDATE_PUBKEY_HEX`, `PDM_UPDATE_SIGNING_KEY`). Never commit
  keys, tokens or passwords; never print them into logs.
- Never create accounts, post to external sites, or spend money
  (paid launch boosts, certificates) without explicit per-site owner
  confirmation in the current conversation.

### 2.10 Releases

- Releases publish **only** from a pushed tag whose version equals the
  workspace Cargo version (`release.yml` enforces this and fails the
  build otherwise).
- The publish job uploads with `--clobber` to the existing release and
  may overwrite the release body with a generated changelog — always
  re-apply curated notes (`gh release edit … --notes-file`) afterwards.
- Bump checklist (see §14.4): root `Cargo.toml` workspace version,
  `crates/pdm-ui/Cargo.toml` (pinned separately), `website/package.json`,
  `Cargo.lock` (refreshed by dependency resolution only, never by a
  local build — see §2.11), tag `vX.Y.Z`.

### 2.11 No local builds or tests — CI only (GPUI UI and Android especially)

**Forbidden locally, no exceptions — not even a "quick check":**

- **GPUI UI crates:** never compile, check, test, clippy, or run
  `pdm-app`, `pdm-ui`, or `installer-ui` on the development machine
  (no `cargo build/check/test/clippy/run` for them, in any profile).
- **Android:** never build or test `apps/android/` locally — no Gradle
  (`gradlew`/`gradle assemble*`), no `npm install`/Metro/`tsc`, no
  `cargo-ndk`, no Android-target `cargo build`, no emulator/device
  builds, and no local UniFFI binding generation. Android is built
  **only** by `.github/workflows/android.yml` in CI.
- In general: **do not build or test locally at all.** Verification is
  a push plus polling the relevant CI workflow (`ci.yml`,
  `installer-ci.yml`, `android.yml`, `pages.yml`, `fuzz.yml`,
  `security.yml`) to a conclusion on
  the current HEAD (§16 rule 5). If CI is red, read `--log-failed`,
  fix, and re-push — never fall back to a local compile.
- The only local commands allowed are non-compiling ones: reading
  files, `git`, `cargo fmt` (formatting only, §14.1), and
  dependency-resolution-only lockfile updates (`cargo metadata` /
  `cargo tree`) when a new crate must enter `Cargo.lock` for `--locked`
  CI. Resolution is not a build; never refresh the lockfile by
  compiling GPUI or Android targets.

### 2.12 Comments — at most 20 words per block (strict)

**No exceptions, no grandfathering. Every code comment block in this
repo must contain at most 20 words:**

- Applies to every comment form in every code file: `//`, `///`, `//!`,
  `/* */`, `/** */`, `#` (shell, PowerShell, YAML, TOML), CSS, JS/TS/TSX.
  A block is consecutive comment lines; blank comment lines (`//`, `#`)
  inside it belong to the block. Count words after stripping comment
  markers. Code fences, URLs, and example snippets inside a comment
  count too.
- A trailing (same-line) comment is its own block and counts the same
  way. Never dodge the limit by moving excess words inline.
- If a comment would exceed 20 words: shorten it until it fits, split
  the explanation across the relevant code sites, or delete it. Never
  exceed the limit, and never relitigate it per-instance.
- Filler is forbidden: section banners (`====`, `----` dividers),
  restating the next line of code, and history comments ("used to …")
  must be deleted, not preserved.
- In-tree `vendor/` copies and generated-file headers obey this too:
  trim generated headers to ≤20 words.
- **Before every commit:** scan `git diff` — every added or changed
  comment block ≤20 words. When touching a file, compress any
  pre-existing over-limit blocks in that file in the same commit.
- Prose docs (`.md`) are not code comments; this rule governs comments
  in code files (`.rs`, `.js`, `.ts`, `.tsx`, `.css`, `.sh`, `.ps1`,
  `.yml`, `.yaml`, `.toml`, `.astro`, …).

---

## 3. Tech stack in depth

### 3.1 Language and toolchain

- Rust, workspace `edition = "2021"`; `pdm-app` overrides to **2024**
  for let-chains and newer idioms. Match the edition of the crate you
  are editing.
- CI pins `RUST_TOOLCHAIN = "1.100.1"` in `release.yml` env (the exact
  patch level only matters for reproducibility of release builds).
- Release profile (root `Cargo.toml`): `lto = true`,
  `codegen-units = 1`, `opt-level = "s"`, `strip = true` — small
  binaries over last-drop speed.

### 3.2 UI layer

| Piece | Choice | Why |
|---|---|---|
| Framework | GPUI 0.2.2 (crates.io, `=0.2.2` pin) | Same framework as Zed; native, GPU-rendered |
| Widgets | Hand-written `pdm-ui` | gpui-kit removed; full control, zero extra deps beyond gpui + unicode-segmentation |
| Theme | `pdm-ui::Theme` (obsidian dark / daylight light tokens) | App and website share the same token values |
| Icons | Embedded Lucide SVGs (`pdm-ui/assets/icons/`) via `gpui::svg()` | Tinted rendering (colored per-state) |
| Assets | `EmbeddedAssets` AssetSource | Icon PNG (tray/titlebar) + bundled browser extension files |
| Windowing | Custom-drawn titlebar (`WindowControlArea` drag zones + client-area caption buttons) | Native decorations hidden; see traps in §17 |

The vendored **`vendor/xattr`** patch exists because gpui's dep chain
(`zed-async-tar` → `xattr 0.2.3`) referenced `libc::ENOATTR`, removed in
libc ≥ 0.2.190 on Linux/Android. The vendored copy resolves it to
`ENODATA` on those targets. Remove the patch only when the gpui chain
upgrades xattr itself.

### 3.3 Networking and protocols

| Concern | Crate(s) | Notes |
|---|---|---|
| HTTP client (engine) | reqwest | `pdm-network` config; HTTP/1.1-only segment client for predictable range behavior |
| HTTP/3 | h3 + h3-quinn + quinn + rustls | Alt-Svc upgrade from HTTP/1.1/2 probe; falls back to TCP cleanly |
| FTP | tokio + percent-encoding (hand-rolled in `pdm-transport-ftp`) | Active/passive, resume via size checks |
| FTPS | suppaftp + tokio-rustls + webpki-roots | Explicit FTPS |
| SFTP | russh + russh-sftp | Key/password auth |
| BitTorrent | librqbit | Adapter behind the same `ProtocolAdapter` trait |
| TLS roots | webpki-roots (bundled) | No dependency on OS store quirks |

Every protocol sits behind one trait:
`pdm_protocol::ProtocolAdapter` (`async-trait`, byte-stream downloads).
Adapters never see GPUI, SQLite, or settings — they move bytes and
report `DownloadSnapshot`s.

### 3.4 Async and threading

- **Tokio** multi-thread runtime (4 workers) owns the service thread
  and all engine tasks; downloads are network-bound so few workers
  suffice and idle footprint stays small.
- **std mpsc channels** bridge the GPUI thread and the service thread
  (`Command` → service, `UiEvent` → view). The view drains events on a
  120 ms timer tick and only repaints when something arrived.
- **Blocking work** (file hashing, subprocess reads, DB work in
  `spawn_blocking` wrappers) never runs on the UI thread.

### 3.5 Persistence

- **SQLite via sqlx** (`runtime-tokio`, `sqlite`, `macros` features).
  WAL-friendly defaults set in `database::connect` (journal mode,
  synchronous). All SQL lives in `crates/pdm-app/src/database/`.
- Settings are a flat key/value table (plain-text scalars) so migrations
  are never needed for new settings — `AppSettings::apply` ignores
  unknown keys, `normalize()` clamps everything.
- Segment maps (`download_segments`) are checkpointed during downloads
  (`checkpoint_interval`) so resume survives `kill -9`.

### 3.6 Media (yt-dlp / ffmpeg)

- `yt-dlp` standalone binary is **auto-provisioned** on first use into
  `<data-dir>/tools/` (never bundled in the installer — keeps setup
  ~6–9 MB). `ffmpeg` likewise (gyan.dev primary, yt-dlp FFmpeg-Builds
  fallback), verified with `ffmpeg -version` before being trusted.
- Merged formats need ffmpeg; without it the engine falls back to a
  single complete file instead of leaving corrupt fragments.
- Merge container is a preference list (`mp4/mkv/webm`), never forced
  MP4 — AV1/VP9+Opus remuxed into MP4 plays as "corrupt" in many players.

### 3.7 Cryptography and integrity

- **SHA-256** (`sha2` crate) everywhere: release checksums, installer
  manifests (`installer-core::hash`), in-app update verification,
  inspector checksum computation.
- **Ed25519** (`ed25519-dalek`) for update-manifest signatures — only
  when `PDM_UPDATE_SIGNING_KEY` is set at build time.
- Segment/file verification on resume compares size/etag against the
  persisted record before trusting partial bytes.

### 3.8 Browser integration

- Manifest V3 extension (vanilla JS, no build step) +
  `pdm-native-host` binary (stdio length-prefixed JSON, Chrome native
  messaging format) writing atomic JSON into the inbox folder.
- The app **auto-extracts the bundled extension** and auto-registers
  the native host on first run (Windows registry keys for
  Chrome/Edge/Brave/Chromium plus Firefox; JSON manifests on
  Linux/macOS), repairing stale origins left by older installs.
- `services/browsers.rs` detects installed Chrome, Edge, Firefox, Brave
  and Chromium from program paths, reports per-browser state in
  Settings → Browser, and repairs a registration whose manifest points
  at a previous install path (e.g. after an update). It writes only
  per-user configuration and never touches browser files or settings.
  Flatpak/Snap browsers keep separate profile sandboxes; install the
  extension inside the sandbox instead (documented in Settings).

### 3.9 Distribution

- **Windows:** Inno Setup (`installer/inno/pdm.iss`) and a WiX v3 MSI
  (`installer/windows/pdm.wxs`, built by `release.yml` on both Windows
  legs), per-user install to `%LOCALAPPDATA%\Programs\PDM`; Inno accepts
  `x64compatible or arm64`.
- **Portable:** `.zip` (Windows), `.tar.zst` (Linux) from the same
  staging manifests the custom installer system consumes.
- **Linux:** `.deb` (dpkg-deb), `.rpm` (rpmbuild + `installer/linux/pdm.spec`),
  AppImage (linuxdeploy, post-publish job).
- **macOS:** per-arch DMG (hand-built `.app` bundle), Universal DMG/PKG
  (lipo-merged, post-publish job).

---

## 4. Workspace map — crate by crate

Workspace members (root `Cargo.toml`, resolver 2): `download-engine`,
`pdm-app`, `pdm-android-bridge`, `pdm-cli`, `pdm-core`, `pdm-headless`,
`pdm-network`, `pdm-protocol`, `pdm-scheduler`, `pdm-storage`,
`pdm-transport-bittorrent`, `pdm-transport-ftp`,
`pdm-transport-ftps`, `pdm-transport-http`, `pdm-transport-sftp`,
`pdm-ui`, `installer-core`, `installer-packager`,
`installer-platform`, `installer-runtime`, `installer-ui`.

Dependency direction (never invert):

```
pdm-app ──▶ download-engine ──▶ pdm-transport-* (×5)
   │              │                    │
   │              ├──▶ pdm-protocol ──▶ pdm-core
   │              ├──▶ pdm-network ────▶ pdm-core
   │              ├──▶ pdm-scheduler ──▶ pdm-core
   │              └──▶ pdm-storage ────▶ pdm-core
   ├──▶ pdm-ui ──▶ gpui
   └──▶ sqlx, reqwest, tokio, sha2, ed25519-dalek, …

pdm-headless ──▶ download-engine
pdm-android-bridge ──▶ pdm-headless (UniFFI adapter)
pdm-cli ──▶ (no workspace deps; talks to the app via files + SQLite)
installer-ui ──▶ pdm-ui, installer-core, installer-runtime
installer-runtime ──▶ installer-core, installer-platform
installer-packager ──▶ installer-core
```

### 4.1 `crates/pdm-app` — the desktop app

The only crate that knows about windows, the tray, the database and
the user. Two binaries:

- **`pdm`** (`src/main.rs` → `lib.rs::run`) — the GUI. Entry order:
  `--native-host` short-circuit, single-instance pid guard, logging
  init, stale-update backup cleanup, service thread spawn, GPUI window
  creation with saved theme/bounds (clamped to the primary display).
- **`pdm-native-host`** (`src/bin/pdm-native-host.rs`) — tiny stdio
  broker for the browser extension; writes capture JSON into the inbox
  and answers `ping`/`open`/`failures`. Must stay dependency-light and
  allocation-lean; it is spawned per native-messaging connection.

Module map (`src/`):

| Module | Responsibility |
|---|---|
| `lib.rs` | Process entry: assets (`EmbeddedAssets`), panic hook, startup settings read, window options (custom titlebar, min size 880×560, saved bounds clamped), single-instance guard |
| `main.rs` | Thin binary shell calling `lib::run` |
| `bin/pdm-native-host.rs` | Native-messaging host binary (see §7.3) |
| `app.rs` | The whole view state machine (~5k lines): `PdmApp` struct, `Command`/`UiEvent` handling, actions/keybindings, lists/rows/details/dialogs rendering, settings drafts, download submit/probe flows |
| `app/ui/palette.rs` | `Palette` mapped from the active `pdm_ui::Theme` |
| `app/ui/widgets.rs` | Row helpers: inputs, `progress_bar`, `icon_element`, `mono_element`, `text_element`, `field_row`, `domain_of`, `file_icon`, `status_rank` |
| `app/ui/titlebar.rs` | Custom titlebar (drag zones, caption buttons, Win32 maximize/restore + work-area clamp), toolbar (search, actions, telemetry popover), sidebar nav items |
| `app/ui/sidebar.rs` | Library/category sidebar, list header (title, selection pill, sort chips on the title row, column captions, select-all) |
| `models.rs` | DTOs + `AppSettings` (see §9): `DownloadDto`, `SegmentDto`, `ProbeDto`, `VideoProbeDto`, `CategoryDto`, `QueueInfo`, `HistoryDto`, `AppInfo`; settings `entries()`/`apply()`/`normalize()` |
| `format.rs` | Byte/speed/ETA/date formatting, `progress_of`, `progress_label`, `is_active`/`can_resume`, `status_label` |
| `media.rs` | URL media classification: plain file, HLS (`.m3u8`), DASH (`.mpd`), known video-site page, or torrent. Decides whether a link uses the yt-dlp pipeline. Pure logic with unit tests |
| `profiles.rs` | Download profiles: named connection/speed/folder/category presets matched by host (JSON in one settings key). Pure logic with unit tests |
| `rules.rs` | Download rules: ordered matchers (domain, extension, URL text, file name) that set folder, name template and category at add time, plus a bounded JSONL activity log. Pure logic with unit tests |
| `batch.rs` | Batch URL intake: parses pasted text, `.txt` lists and CSV rows into candidate URLs, flags invalid entries and duplicates, summarizes, and returns the selected URLs. Pure logic with unit tests; no network, no UI, no DB |
| `error.rs` | `AppError` (thiserror) shared by app crates |
| `services/mod.rs` | Service thread: `Command`/`UiEvent` enums, run loop, command dispatcher, browser-inbox watcher, CLI command watcher, scheduled pause/resume, update-check scheduling |
| `services/session.rs` | `AppSession`: owns engine + DB pool; `list_dtos`, `settings_snapshot`, `save_settings`, `queue_info`, `apply_engine_event`, `emit_queue`, backup export/import, `live_forget`, `now_iso` |
| `services/queue_service.rs` | Queue operations on the session: `create`, `pump`, `pause`, `resume`, `cancel`, `remove`, `move_to_top`, `suggested_mirrors`, `resolve_file`, `download_video`/`run_video_download` (yt-dlp subprocess management), fragment cleanup |
| `services/native_host.rs` | Native-host registration (registry/JSON manifests per OS), extension extraction, origin repair, pid file + `gui_running`, inbox dir, capture-failure records |
| `services/reliability.rs` | Automatic recovery watchdog: retries failed downloads with exponential backoff (`RetryPolicy`, unit-tested) and restarts transfers that move no bytes for `stall_timeout_secs`. Uses only the normal pause/resume paths; deletes nothing |
| `services/browsers.rs` | Zero-configuration browser integration: detects Chrome/Edge/Firefox/Brave/Chromium from program paths, reports per-browser registration state to Settings, and repairs stale registrations at startup (e.g. after an update moved the binaries). Writes only per-user config; never browser files |
| `services/ytdlp.rs` | yt-dlp + ffmpeg provisioning (download, extract, verify), `probe_video`, `quiet_command` (CREATE_NO_WINDOW) |
| `services/tray.rs` | Windows-native tray controller (hidden message window, tooltip, balloons, menu) + non-Windows stub; close/hide/exit state atomics |
| `services/system.rs` | Open/reveal files and folders per OS |
| `services/paths.rs` | `AppPaths::resolve` — data dir, DB path, log dir, downloads dir (see §15) |
| `services/logging.rs` | tracing setup (rotating file appender) |
| `database/mod.rs` | Schema DDL (see §8.2), `connect()` (WAL, synchronous), category seeds |
| `database/downloads.rs` | Download/segment/history CRUD (`DownloadRow`, `SegmentRow`, `NewDownload`) |
| `database/queue.rs` | `download_queue` rows: enqueue/remove/list/count/scheduled_at |
| `database/settings.rs` | Settings load/save via `AppSettings::entries/apply` |
| `database/categories.rs` | Category list/get + `match_extension` |
| `update/mod.rs` | Update types + staging dir helpers |
| `update/checker.rs` | GitHub Releases "latest" check (daily cache via `last_update_check`) |
| `update/downloader.rs` | Verified asset download with progress/cancel |
| `update/verifier.rs` | SHA-256 + optional Ed25519 verification |
| `update/installer.rs` | Staging, backup rotation, launching setup, stale-backup cleanup |
| `update/manifest.rs` | `ReleaseManifest`/`ManifestAsset`, `parse_version`, `is_newer`, `select_asset`, `signing_payload` |

Key dependencies: `gpui`, `pdm-ui`, `download-engine`, `sqlx`
(sqlite), `reqwest`, `tokio`, `serde`/`serde_json`, `sha2`,
`ed25519-dalek`, `rfd` (native file dialogs), `pollster` (block_on
dialogs from the service thread), `uuid`, `url`, `chrono`, `image`
(PNG icon decode for the tray), `windows-sys`
(`Win32_UI_WindowsAndMessaging`, `Win32_Graphics_Gdi`) and
`raw-window-handle` on Windows, `winresource` build-dep (icon/version
resource for `pdm.exe`).

Settings UI contract: edits happen on **draft fields**
(`settings_theme`, `settings_*` bools/strings, input entities) synced
at load/open/submit; only explicit **Save** persists. Bounds and theme
toggles write immediately by design (documented in the dialog copy).

### 4.2 `crates/pdm-ui` — hand-written widgets

GPUI-only, no other workspace deps. Modules:

- `theme.rs` — `Theme` global (obsidian dark / daylight light tokens:
  background, sidebar, list, primary, accent, chart colors…). The app
  maps it to its own `Palette`; the website mirrors the same values.
- `button.rs` — `Button` (variants primary/ghost/secondary/danger;
  sizes Default 32px/16px icon, Small 28/14, XSmall 24/12; `compact`,
  `disabled` at 0.45 opacity with no handler, `selected`, `loading`,
  `tooltip`, `on_click`). Disabled buttons get **no** click handler.
- `input.rs` — `InputState` entity + `Input` wrapper + `TextElement`.
  Features: horizontal scroll-follow (cursor stays visible), marked
  (IME) range clamp, `set_value` emits `InputEvent::Change` (the clear
  × button relies on this), `cleanable` clear button wired to
  `on_mouse_up` + `stop_propagation`, leading icon, bordered/appearance
  variants. `bind_text_input_keys` binds editing actions in the
  `TextInput` key context.
- `icon.rs` — `IconName` enum + `Icon` element rendering embedded
  Lucide SVGs (stroke-based, tinted via `text_color`).
- `assets.rs` — `EmbeddedAssets` (`AssetSource`): serves the bundled
  icon catalog and the PDM app icon.

### 4.3 `crates/pdm-cli` — terminal control

Binary-only crate (no lib). Talks to PDM **only** through files + the
DB (§7): inbox drops for `add`, read-only SQLite for views, command
queue for control. Hand-rolled arg parsing (no clap); ANSI colors via
a tiny `Paint` helper (TTY-detected, `NO_COLOR`/`--no-color`/`--json`
aware). ID arguments are unique **prefixes** resolved against the DB
(`resolve_ids`). See §13 for the full reference.

### 4.4 `crates/download-engine` — the engine facade

Public API (`src/lib.rs` exports): `Engine`, `EngineConfig`,
`DownloadSpec`, `default_spec`, `DownloadSnapshot`, `EngineEvent`,
`EventSink`/`NullSink`, `SpeedLimiter`, `RemoteProbe`, `HttpClient`,
`HttpClientConfig`, `Scheduler`/`SchedulerConfig`, `QueueCandidate`,
segment types, `ResumeRecord`, `ResumeVerdict`, `part_path`,
`unique_destination`, `file_name_of`, `sanitize_file_name`, `Protocol`
(enum with `as_str`/`from_str`/`is_active`/`is_terminal`/`is_resumable`),
plus re-exports of the five transport adapters and `pdm_core` /
`pdm_protocol` as `protocol_types` / `protocol`.

Key types:

- **`DownloadSpec`** — `id`, `url`, `urls` (mirrors; probed at start,
  kept only if size/etag match the primary), `headers` (Cookie only
  ever to the primary), `destination` (engine **refuses** if it exists),
  `connections` (clamped by engine), `speed_limit`, `max_retries`,
  `resume: Option<ResumeRecord>`.
- **`EngineConfig`** — `http: HttpClientConfig`, `default_connections`
  (8), `min_connections` (2), `max_connections` (clamped to
  `MAX_CONNECTIONS` = 32), `adaptive_connections`, `max_retries`,
  retry backoff bounds, `global_speed_limit`, `progress_interval`,
  `checkpoint_interval`.
- **`Engine`** (`manager.rs`) — `new(config, sink)`, `set_global_speed_limit`,
  `probe`/`probe_with_headers`, `supported_protocols`,
  `adapter_for_url`, `inspect_with_adapter`, `start` (async, returns
  snapshot), `pause`, `cancel`, `release`, `contains`, `snapshot(s)`,
  `active_count`, `active_connections`, `shutdown`.

Internals: `manager.rs` (download lifecycle, segment assignment,
stealing, watchdog), `client.rs` (reqwest config + range probe),
`segments.rs` (segment math/state), `scheduler.rs` (queue admission
policy), `resume.rs` (resume records, `.part` naming, unique
destination, filename sanitizing), `bin/` (small engine-only binaries).

Defaults that matter: per-file connections default 8 in the raw engine
but the **app** defaults to 32/file and 64 total (settings), concurrent
downloads default 3 (settings, clamped 1–16).

### 4.5 `crates/pdm-headless` — shared headless session core

UI-free client facade over `download-engine` for Android and future
clients. Owns one Tokio runtime, the engine, listener slot and saved
specs per id; exposes `HeadlessCore` (`new`/`with_config`, `probe_url`,
`start_download`, `resume_download`, `snapshot(s)`, `pause_download`,
`cancel_download`, `remove_download`, speed limit, active counts),
plain serde DTOs (`EngineInfo`, `ProbeInfo`, `SnapshotInfo`,
`HeadlessEvent`) and `HeadlessObserver`. `pdm-android-bridge` is a thin
UniFFI adapter over it; future mobile clients can reuse the same API
without GPUI or UniFFI.

### 4.6 `crates/pdm-core`

Shared foundational types for the engine stack (ids, protocol enum
shared surface, common errors). Kept dependency-light (serde, tokio,
url) so adapters can share types without cycles. When a type is needed
by two engine crates, it belongs here.

### 4.7 `crates/pdm-network`

Network client configuration and probing helpers on reqwest
(`HttpClientConfig`: connect 15s, read 30s, pool idle 60s timeouts).
The transport-http crate builds its range/segment client on this +
its own reqwest instance; `pdm-network` is the shared config/probe home.

### 4.8 `crates/pdm-protocol`

The adapter contract: `ProtocolAdapter` trait (async-trait) — probe,
download ranges as byte streams, resume negotiation — plus shared
wire types (`bytes`, `futures-core`). Every transport crate implements
exactly this trait; the manager picks adapters via `adapter_for_url`.

### 4.9 `crates/pdm-scheduler`

Queue admission policy: which queued downloads may start given
`max_concurrent`, priorities (`move_to_top` bumps), and scheduled
times. `SchedulerConfig` mirrors the settings the app passes in.
Wrong answers here look like "downloads stuck queued" — keep policy
pure and unit-tested.

### 4.10 `crates/pdm-storage`

Resume persistence primitives: `ResumeRecord` serialization,
segment-store helpers, SHA-256 helpers for verification. The app maps
DB rows (`download_segments`) to/from these records.

### 4.11 Transport crates (one protocol each)

All implement `pdm_protocol::ProtocolAdapter`; all are registered in
`download-engine`'s manager. Each is independently testable with
`adapter_tests.rs` in the engine crate.

| Crate | Protocol | Key deps | Notes |
|---|---|---|---|
| `pdm-transport-http` | HTTP/HTTPS/HTTP3 | reqwest, h3/h3-quinn/quinn, rustls, webpki-roots, base64 | Alt-Svc upgrade to HTTP/3 after TCP probe; segment requests rotate mirrors |
| `pdm-transport-ftp` | FTP | tokio, percent-encoding | Hand-rolled client; resume by size match |
| `pdm-transport-ftps` | FTPS | suppaftp, tokio-rustls, webpki-roots | Explicit FTPS |
| `pdm-transport-sftp` | SFTP | russh, russh-sftp | Password/key auth |
| `pdm-transport-bittorrent` | BitTorrent | librqbit | .torrent/magnet; pieces map to segments |

### 4.12 `crates/installer-core`

Shared installer types: `Manifest` (`schema_version`, `product`,
`version`, `os`, `arch`, `files: Vec<FileEntry>`), `FileEntry`
(`path`, `sha256`, `size`, `executable`), `validate()` (path-traversal
and schema checks), `is_safe_relative_path`, `join_relative`,
plan types (`plan.rs`), hashing (`hash.rs`, SHA-256). Pure logic, no
platform code — the packager writes these manifests, the runtime
consumes them.

### 4.13 `crates/installer-packager`

`pdm-packager` CLI used by `release.yml`: `manifest --stage <dir>
--out <file> --version <v> --os <os> --arch <arch>` (hashes a staged
tree into a manifest) and `verify --manifest <file> --stage <dir>`
(re-hashes and compares). Thin binary over `installer-core`.

### 4.14 `crates/installer-platform`

Per-OS install primitives (paths, privilege-free per-user installs).
Small on purpose: serde-free, thiserror + tempfile only. Windows
behavior is what the shipped Inno setup mirrors (per-user
`%LOCALAPPDATA%\Programs\PDM`).

### 4.15 `crates/installer-runtime`

The custom installer's engine: lib + `pdm-installer` binary +
embedded-payload stub (`embedded.rs`). Verifies manifest hashes,
guards path traversal, supports rollback (stage → verify → swap,
never leave a half-installed tree), and can fetch payloads over HTTP
(reqwest) with zip/flate2 extraction. **Not shipped** in current
releases (Inno Setup is), but kept working for manual builds via
`PDM_PAYLOAD_DIR`. Data preservation rules apply here with force:
history/settings/incomplete downloads are never touched; uninstall
removes binaries only unless the user explicitly consents to data
removal.

### 4.16 `crates/installer-ui`

GPUI frontend for the custom installer (pdm-ui widgets, installer-core
plans, installer-runtime execution). In-tree reference implementation;
Windows releases ship Inno instead. Same no-data-loss rules as the
runtime.

---

## 5. Architecture, threading and data flow

### 5.1 Process/thread map

```
┌──────────────────────── pdm.exe (one process) ────────────────────────┐
│  Main thread (GPUI)                                                    │
│    window render loop · view state · dialogs · tray menu callbacks     │
│         ▲ UiEvent (std mpsc)                │ Command (std mpsc)       │
│         │                                   ▼                          │
│  Service thread ─────────────────────────────── Tokio runtime (4 wk)   │
│    AppSession (engine + SQLite pool)                                   │
│      ├─ command loop (handle)                                          │
│      ├─ inbox watcher (2s)      → queue_service::create                │
│      ├─ CLI command watcher (1s)→ execute_cli_command → handle()       │
│      ├─ engine-event dispatcher → persistence + UI pump                │
│      ├─ update checker (daily-gated, 5s after start)                   │
│      └─ schedule pause/resume (20s tick)                               │
│         │                                                              │
│         ▼                                                              │
│    Engine (manager) ── adapters ── HTTP/FTP/SFTP/BT byte streams       │
│    yt-dlp subprocesses (video rows, progress parsed from stdout)       │
└────────────────────────────────────────────────────────────────────────┘
┌── pdm-native-host.exe ── stdio JSON ──► inbox/*.json (atomic rename) ──┘
┌── pdm-cli.exe ──► inbox/ (add) · DB read-only (list/status/…) ·
│                   commands/ + results/ (control) ──────────────────────┘
windows tray thread ──► hidden message window ──► Command channel
```

### 5.2 Request lifecycles

**Normal download:** View `Command::Add` → `queue_service::create`
(probe, unique destination, DB insert, queue row) → scheduler admits
(`pump`) → `Engine::start(DownloadSpec)` → adapters stream segments →
`EngineEvent` snapshots → dispatcher persists progress + segments →
UI updates rows. Completion runs Defender scan (Windows, if enabled),
auto-extract (if enabled), completion action, history push.

**Resume:** startup recovery (`recover_interrupted`) marks crashed
`downloading` rows `paused`; `resume` rebuilds `DownloadSpec` with the
persisted `ResumeRecord` (etag/size/segment map) — the engine verifies
size+etag match before trusting `.part` bytes.

**Browser capture:** extension auto-capture → native host →
`inbox/<uuid>.json` → watcher removes file, parses
`CaptureRequest`, calls `queue_service::create` with the
`CAPTURE_SOURCE_HEADER` marker (stripped before requests are sent by
the queue service, so mirrors never see capture cookies).

**Media routing:** `media::classify` marks HLS (`.m3u8`), DASH (`.mpd`) and
known video-site pages. `queue_service::create_or_video` sends those to
youtube-dl for every add path (dialog, browser capture, batch, clipboard);
plain files stay on the HTTP engine. Torrents keep their own adapter.

**Video download:** UI probe (`ProbeVideo`) → yt-dlp `--dump-json` →
chosen preset format → `run_video_download` spawns yt-dlp with piped
stdout/stderr, parses `[download] x% of …` lines into progress
snapshots, merges via ffmpeg when needed, then **validates** the
result (non-empty + container magic sniff) before marking Completed.

**CLI control:** `pdm-cli pause <prefix>` resolves full ids from the
DB, writes `commands/<uuid>.json`, polls `results/<uuid>.result.json`.
The watcher executes through the same `handle()` used by the GUI, so
persistence and UI events stay consistent.

### 5.3 UI rendering model

- The view drains **all** pending `UiEvent`s at the top of `render`
  (plus a 120 ms tick that only notifies when events arrived or a toast
  expires). Idle CPU is ~zero; progress repaints are throttled by the
  engine's `progress_interval`.
- Row rendering is clone-light: rows borrow `DownloadDto`s by index
  (`visible_indices()`), selections are `Vec<String>` of ids
  (`checked_count()` = checked rows that still exist — never the
  focused-row fallback used for keyboard actions).
- Dialogs (add/settings/history/confirm) are in-window overlays with
  scrim click-to-close and inner `stop_propagation`.

---

## 6. Internal APIs

### 6.1 Engine API (`download-engine`)

| Item | Signature / notes |
|---|---|
| `Engine::new(config, sink)` | `EngineConfig` + `Arc<dyn EventSink>` → `Result<Arc<Engine>>` |
| `Engine::start(spec)` | async; begins a download, returns initial `DownloadSnapshot` |
| `Engine::pause(id)` / `cancel(id)` | async; return snapshot |
| `Engine::release(id)` / `contains(id)` | forget finished downloads |
| `Engine::snapshot(id)` / `snapshots()` | live state reads |
| `Engine::probe(url)` / `probe_with_headers(url, headers)` | one-byte range probe → `RemoteProbe` (final URL, file name, content type, total, ranges, etag, last-modified) |
| `Engine::supported_protocols()` / `adapter_for_url(url)` | protocol routing |
| `Engine::inspect_with_adapter(…)` | adapter-level inspection (FTP/SFTP/BT listings) |
| `Engine::set_global_speed_limit(Option<u64>)` | global limiter at runtime |
| `SpeedLimiter::acquire(bytes)` | token-bucket acquire used by adapters |
| `default_spec(...)` | build a `DownloadSpec` with app defaults |
| `sanitize_file_name`, `unique_destination`, `part_path`, `file_name_of` | filename safety helpers (`resume.rs`) — **always** use these for anything derived from network input |

Events (`EngineEvent`): `Progress { snapshot }`, plus lifecycle
variants the session dispatcher persists. `DownloadSnapshot` carries
`status: DownloadStatus`, `total_bytes`, `downloaded_bytes`, `speed`,
`eta_secs`, `connections`, `active_connections`, `segments`, `error`.

### 6.2 Service commands (`services::Command`)

Sent view → service over std mpsc. Highlights:

| Command | Effect |
|---|---|
| `Load` | `send_loaded` (downloads + settings + categories + queue + info) |
| `Probe(url, seq)` / `ProbeVideo(url, seq)` | spawn + timeout (45s / bounded yt-dlp); result carries `seq` |
| `Add(AddRequest)` | probe + insert + queue (see `queue_service::create`) |
| `PickBatchFile` | native file picker for a `.txt`/`.csv` link list (≤8 MB); replies with `BatchFileText` |
| `AddBatch { urls, directory }` | adds many URLs through the same `create` path, at most 3 probes in flight, then `BatchProgress`/`BatchFinished` and a `Loaded` refresh |
| `Start/Pause/Cancel(ids)` | per-id engine ops via queue service |
| `PauseAll` / `ResumeAll` | bulk ops used by tray + CLI |
| `ShowStatus` | queue summary notice (tray) |
| `Remove { ids, delete_files }` | queue + DB delete, optional file deletion |
| `SaveSettings(AppSettings)` | normalize + persist + `SettingsSaved` + reload |
| `LoadHistory` | last 200 history rows |
| `PickDirectory { target, default }` | native folder picker (rfd via pollster) |
| `OpenFile(id)` / `Reveal(id)` / `RevealDirectory(path)` | OS open/reveal |
| `DownloadVideo { url, format, title }` | yt-dlp pseudo-download row (§5.2) |
| `MoveToTop(ids)` | queue priority bump |
| `ExportBackup` / `ImportBackup` | JSON backup of downloads+settings |
| `CheckUpdate` / `DownloadUpdate` / `CancelUpdate` / `InstallUpdate` | updater state machine (`UpdateUiEvent` back) |
| `InstallNativeHost` | (re)register native host + extract extension |
| `Exit` | flush engine (`shutdown()`), tray shutdown, `UiEvent::ExitRequested` |

### 6.3 UI events (`services::UiEvent`)

`Loaded { downloads, settings, categories, queue, info }`, `Engine(_)`,
`BatchFileText(Result<String, String>)`, `BatchProgress { done, total }`,
`BatchFinished { added, failed, first_error }`,
`Queue(QueueInfo)`, `ProbeResult(seq, Result<ProbeDto, String>)`,
`VideoProbe(seq, Result<VideoProbeDto, String>)`,
`AddResult(Result<DownloadDto, String>)`,
`SettingsSaved(Result<AppSettings, String>)`, `History(Vec<HistoryDto>)`,
`DirectoryPicked { target, path }`, `Notice(NoticeMsg)`,
`Update(UpdateUiEvent)`, `NativeHostResult(Result<String, String>)`,
`ExitRequested`. Helpers: `NoticeKind::{info,success,error}` constructors.

### 6.4 Session API (`services::session::AppSession`)

`new(ui_tx)`, `settings_snapshot()`, `save_settings(next)`
(normalizes, persists, returns saved copy), `touch_update_check()`,
`app_info()`, `list_dtos()` / `dto(id)` / `dtos_for(ids)`,
`queue_info()`, `take_receiver()` (engine events, once),
`apply_engine_event(&event)` (persistence + UI pump), `emit_queue()`,
`live_forget(id)`, `export_backup(path)` / `import_backup(path)`,
`ui_sender()`, `now_iso()`.

### 6.5 Queue service (`services::queue_service`)

`create`, `pump` (admit queued downloads up to concurrency),
`pause`, `resume`, `cancel`, `remove`, `move_to_top`,
`suggested_mirrors` (regional mirror discovery), `resolve_file`
(final path/dedup), `download_video`, `run_video_download` (private),
`remove_fragments`, `media_magic_ok` (private validation).

---

## 7. File protocols (agent/CLI integration)

All inter-process control goes through files in the per-user data dir —
no sockets, no ports. Same trust boundary as the browser extension.

### 7.1 Browser capture inbox

- **Dir:** `<data-dir>/inbox/` (created on demand).
- **Write:** one JSON file per capture, atomically (write
  `.agent-<uuid>.tmp`, rename to `<uuid>.json`); the watcher only reads
  `*.json` every 2 s, deletes the file *before* parsing (a failed
  import must never loop), imports via `queue_service::create` with the
  capture-source header marker.
- **Schema** (`native_host::CaptureRequest`, serde defaults everywhere):
  ```json
  { "type": "capture", "url": "https://…", "filename": "file.zip",
    "referer": "https://…", "cookies": "a=1; b=2",
    "partial_path": null, "partial_bytes": null }
  ```
  `partial_path`/`partial_bytes` resume a browser partial
  (`.crdownload`/`.part`) — the extension keeps those files on disk
  after cancelling its own download specifically so PDM can resume them.
- **User tooling:** `tools/agent-inbox.ps1` (PowerShell 5.1-compatible;
  `-File` bulk lists are `url<TAB>filename<TAB>referer` per line) and
  the workflow doc `tools/AGENT-INBOX.md`.

### 7.2 CLI command queue

- **Dirs:** `<data-dir>/commands/` (requests), `<data-dir>/results/`
  (responses). Both created by the app watcher and by `pdm-cli`.
- **Request:** `<uuid>.json` = `{ "id": "<uuid>", "action": "pause",
  "ids": ["…"], … }`, written atomically (`.tmp` → rename).
- **Actions:** `pause`, `resume`, `cancel`, `remove`
  (+`delete_files: bool`), `pause_all`, `resume_all`, `open_file`
  (exactly one id), `reveal` (exactly one id), `save_settings`
  (`settings: {key: "value"}` — values are setting strings applied via
  `AppSettings::apply` + `normalize`), `exit`.
- **Response:** `<uuid>.result.json` = `{"ok": true}` or
  `{"ok": false, "error": "<message>"}` (also atomic). The watcher
  removes the request file before executing; unknown actions and bad
  ids produce error results, never panics.
- **Stale files:** if PDM is not running, `pdm-cli` refuses control
  commands *before* writing (except `add`, which intentionally queues
  in the inbox for next launch).

### 7.3 Native host messages (extension ↔ `pdm-native-host`)

Chrome native messaging: 4-byte little-endian length prefix + UTF-8 JSON
per message, both directions. Host name `app.pdm.desktop`.

| Type | Direction | Payload | Response |
|---|---|---|---|
| `capture` | ext → host | inbox schema above (+ `type`) | `{ok:true}` once written to inbox |
| `ping` | ext → host | `{type:"ping"}` | `{ok:true}` |
| `open` | ext → host | `{type:"open"}` | `{ok:true}`; host signals the running GUI (pid-file process) to show its window |
| `failures` | ext → host | `{type:"failures"}` | `{failures:[{url, filename}]}` — captures PDM failed to deliver; extension restarts them as browser downloads (legacy fallback, polled every 30 s via alarms) |

Host registration (written by the app, repaired on every startup if
origins drift): Windows registry keys under `HKCU\Software\Google\Chrome\NativeMessagingHosts\app.pdm.desktop`
(+ Edge/Brave/Chromium equivalents), JSON manifest files on
Linux/macOS. The extension ID `gknaoeiegfefelnoiojnmmjejlafmiam` is in
the allowlist — see rule 2.5.

### 7.4 Update manifest (`update-manifest.json`, per release)

Generated by the publish job from the actual release assets:
`{ version, tag, prerelease, notes?, assets: [{name, sha256, size,
download_url}], signature? }` (`update::manifest::ReleaseManifest`).
The checker fetches the GitHub *latest release* (not this file) for
version discovery, then prefers this manifest's asset list+hashes for
download/verification (`select_asset` picks the platform/arch setup
asset). `signing_payload()` canonicalizes the manifest for Ed25519.

### 7.5 Installer manifests (`pdm-installer-manifest-<platform>.json`)

`installer_core::Manifest`: `{ schema_version, product, version, os,
arch, files: [{path, sha256, size, executable}] }` — relative paths
only (`is_safe_relative_path` rejects `..`/absolute), hashes verified
by `pdm-packager verify` in CI and by the runtime at install time.

---

## 8. Database schema reference

SQLite, created by `database::SCHEMA` (all `IF NOT EXISTS`; safe to
re-run). Access only through `crates/pdm-app/src/database/`.

### 8.1 `downloads`

| Column | Type | Notes |
|---|---|---|
| `id` | TEXT PK | UUID |
| `url` | TEXT NOT NULL | original URL |
| `final_url` | TEXT | after redirects/probe |
| `mirrors` | TEXT `[]` | JSON array of mirror URLs |
| `headers` | TEXT `[]` | JSON array of `[name, value]` pairs (capture headers incl. the capture-source marker) |
| `speed_limit` | INTEGER | bytes/sec, nullable |
| `file_name` | TEXT NOT NULL | display/stored name (updated from the actual file at video completion) |
| `destination` | TEXT NOT NULL | final absolute path |
| `category_id` | INTEGER FK | → `categories.id` ON DELETE SET NULL |
| `total_bytes` | INTEGER | nullable (unknown until probe/progress) |
| `downloaded_bytes` | INTEGER NOT NULL DEFAULT 0 | persisted progress |
| `etag`, `last_modified` | TEXT | resume validators |
| `supports_ranges` | INTEGER 0/1 | from probe |
| `connections` | INTEGER DEFAULT 1 | requested connections (video rows: 0) |
| `status` | TEXT NOT NULL | see status list below |
| `error` | TEXT | last error message |
| `created_at` | TEXT NOT NULL | RFC3339 |
| `started_at`, `completed_at` | TEXT | RFC3339 nullable |

Indexes: `idx_downloads_status`, `idx_downloads_created`.
Statuses: `connecting`, `downloading`, `queued`, `paused`,
`canceled`, `completed`, `failed`. On startup, rows stuck in
`downloading`/`connecting` are recovered to `paused`
(`recover_interrupted`) — they never silently restart into duplicates.

### 8.2 `download_segments`

`(download_id FK→downloads ON DELETE CASCADE, idx, start_byte,
end_byte, downloaded)` PK `(download_id, idx)`. The resume source of
truth: engine checkpoints write here (`replace_segments`), resume
reads (`segments`, `segments_by_download`).

### 8.3 `download_queue`

`(download_id PK FK CASCADE, position, priority, scheduled_at,
added_at)` — FIFO by position, `bump_priority` for move-to-top,
`scheduled_at` (RFC3339) gates admission.

### 8.4 `download_history`

`(id, download_id, file_name, url, destination, total_bytes, status,
occurred_at)` — append-only audit trail (`push_history` on
complete/fail/cancel), read by `history(limit)`.

### 8.5 `settings`

`(key TEXT PK, value TEXT NOT NULL)` — see §9. Unknown keys are
ignored on load (forward/backward compatible).

### 8.6 `categories`

`(id, name UNIQUE, extensions CSV, directory)` seeded:
Documents, Music, Video, Programs, Compressed, Images, Other.
`match_extension` maps a filename to a category at insert time.

### 8.7 Key repository functions

- `downloads`: `insert`, `list`, `get`, `set_destination`,
  `set_file_name`, `set_status`, `set_progress`, `mark_started`,
  `mark_completed`, `replace_segments`, `segments`,
  `segments_by_download`, `push_history`, `history`, `delete`,
  `recover_interrupted`.
- `queue`: `enqueue`, `bump_priority`, `remove`, `list`, `count`,
  `scheduled_at`.
- `settings`: `load`, `save`. `categories`: `list`, `get`,
  `match_extension`. `mod`: `connect` (pool + schema + seeds).

---

## 9. Settings reference (`AppSettings`)

Single source of truth: `crates/pdm-app/src/models.rs`.
Persisted as plain-text key/values (`entries()`); booleans are `"1"`/`"0"`,
`None` numeric options are `""`. `apply()` ignores unknown keys;
`normalize()` clamps after every load/apply.

| Key | Type | Default | Rule / meaning |
|---|---|---|---|
| `download_directory` | string | `""` → platform Downloads | destination root for new downloads |
| `max_concurrent` | usize | `3` | clamped 1–16 |
| `max_connections` | u32 | `32` | per-file ceiling, clamped 1…`MAX_CONNECTIONS` (32) |
| `max_total_connections` | u32 | `64` | socket budget across all downloads; clamped ≥ `max_connections` (≥2), ≤ workspace total cap |
| `global_speed_limit` | u64 opt | `None` (empty) | bytes/sec; `0`/empty ⇒ unlimited |
| `theme` | string | `"system"` | `system` \| `light` \| `dark` (anything else → system) |
| `reduce_motion` | bool | `false` | collapse every non-essential transition to one frame; download progress is unaffected |
| `start_queued_automatically` | bool | `true` | admit next queued download when a slot frees |
| `notifications_enabled` | bool | `true` | in-app toasts (errors always shown) |
| `auto_check_updates` | bool | `true` | daily-gated check shortly after startup |
| `update_channel` | string | `"release"` | `release` \| `prerelease` \| `beta` \| `alpha` (anything else → release; `stable` alias accepted). Checker admits tiers at/above the channel floor by semver suffix |
| `download_overlay` | bool | `true` | frosted corner bubble (≤10 in-progress downloads); pops out as a fully draggable always-on-top window that also has a movable compact pill mode |
| `overlay_x`, `overlay_y` | int opt | `None` | last floating overlay position on the desktop |
| `last_update_check` | RFC3339 opt | `None` | written by the checker |
| `proxy` | string | `""` | `http://`/`https://`/`socks5://`/`socks5h://`; empty = direct. Changing needs an app restart to apply everywhere |
| `clipboard_capture` | bool | `false` | offer a copied link with a quiet notice; Ctrl+N opens it prefilled. The text never leaves the machine |
| `clipboard_capture_hosts` | string | `""` | comma-separated hosts/suffixes a clipboard link may come from; empty = any. Matched by `detect::ClipboardRules` |
| `clipboard_capture_extensions` | string | `""` | comma-separated extensions a clipboard link must end in; empty = any. Links without an extension are rejected while set |
| `download_rules` | string | `""` | ordered download rules as JSON (`rules::RuleSet`). First enabled match sets folder, name and category at add time. Activity goes to `rules-activity.jsonl` in the data folder |
| `download_profiles` | string | `""` | profiles as JSON (`profiles::ProfileBook`). First host match supplies connections, speed limit, folder and category; empty text gives one catch-all `Default` |
| `auto_retry` | bool | `true` | retry failed downloads automatically through `services/reliability.rs` |
| `retry_max_attempts` | u32 | `3` | tries per download, first try included (1–10). Waits double from 10 s, capped at 5 min |
| `stall_timeout_secs` | u32 | `45` | restart a transfer that moves no bytes for this long. 0 disables stall recovery |
| `bandwidth_schedule` | string | `""` | bandwidth windows `HH:MM-HH:MM=KB/s`, comma separated (`0` = unlimited). The service ticker applies the active window with `Engine::set_global_speed_limit` and restores `global_speed_limit` outside it. Parsed by `schedule::BandwidthSchedule` |
| `completion_action` | string | `"none"` | `none` \| `open_folder` \| `open_file` \| `shutdown` |
| `auto_extract` | bool | `false` | unzip archives after completion |
| `scan_after_download` | bool | `false` | Windows Defender scan hook (Windows only) |
| `schedule_pause_time` | `HH:MM` | `""` | daily auto-pause (empty = off) |
| `schedule_resume_time` | `HH:MM` | `""` | daily auto-resume (empty = off) |
| `window_x/y/width/height` | i64 opt | `None` | last window geometry; width clamped 880–7680, height 560–4320 |
| `minimize_to_tray` | bool | `true` | close hides to tray (Windows w/ tray init; otherwise exits) |
| `start_minimized_to_tray` | bool | `false` | start hidden in tray (applied after settings load) |
| `tray_notifications` | bool | `true` | tray balloons for completed/failed |
| `tray_progress` | bool | `false` | include progress in tray balloons |
| `start_with_windows` | bool | `false` | per-user Run key (Windows registry via `tray::autostart`) |

Legacy keys may exist in old databases (e.g. `close_behavior`,
`window_maximized` from earlier builds) — `apply()` ignores them;
never re-add a key without reading §2.10's bump checklist.

---

## 10. Browser extension deep dive (`extension/`)

Plain Manifest V3, no build step, no dependencies. Shipped three ways:
bundled inside the app (auto-extracted to `<data-dir>/extension` on
first run), as `pdm-<version>-browser-extension.zip` in releases, and
as `pdm-extension.zip` on the website (generated by the Pages workflow
from this folder).

| File | Role |
|---|---|
| `manifest.json` | MV3 manifest. **Pinned `key`** (Chrome ID `gknaoeiegfefelnoiojnmmjejlafmiam`), `browser_specific_settings.gecko.id = download@pdm.app`, permissions: downloads, storage, contextMenus, cookies, nativeMessaging, alarms, activeTab, scripting; host_permissions all URLs |
| `background.js` | Service worker: auto-capture (`downloads.onCreated`) with per-site pause check, context menus, failure polling (alarms, 30 s), badge counter, capture baseline guard, fallback-download memory, recent-capture history |
| `popup.html` / `popup.js` | Obsidian-token popup: auto-capture toggle, per-site pause row, connection status (`ping`), Open PDM, page-media picker (scan → filter chips → checkboxes → send selection), recent captures (clear button), badge reset on open |
| `icons/icon.png` | All icon sizes alias this one PNG |

Behavioral contracts (do not weaken):

- **Auto-capture:** on `onCreated`, if enabled and the download is not
  a restored/pre-existing one (session baseline = worker start − 30 s
  grace) and not a known fallback restart, send `{capture}` to the
  native host with base filename (never a full local path), referrer,
  cookies for that URL, and `.crdownload/.part` partial info when
  present. Cancel the browser download and erase it **only** after
  `response.ok`; keep partial files on disk for PDM resume.
- **Context menus:** "Download with PDM" on links and on
  video/audio/image; "Download all media with PDM" on pages.
- **`collectMedia()`** (duplicated verbatim in `background.js` and
  `popup.js` — keep them identical): scans `video/audio/source` tags,
  images ≥120×80, and anchors with `download` attr or media/file
  extensions; classifies `video|audio|image|file`; includes filename
  hint + page referer; dedupes by URL; caps at **50**.
- **Fallback:** captures PDM reports as failed (`{type:"failures"}`)
  are restarted as plain browser downloads after 30 s polling, marked
  in storage (`fallbackUrls`, 10 min TTL) so they are never re-captured.
- **Badge:** counts successful captures in `storage.local`
  (`captured`), shown via `action.setBadgeText`; popup open resets it.
- **Site pause + recent captures:** `pausedSites` in `storage.local`
  holds hostnames where auto-capture is skipped (right-click menus
  still send). Successful captures store the last 25 entries in
  `recentCaptures`; popup shows newest 5 with Clear.
- Cookies are fetched per-URL at capture time and sent only inside
  that capture payload (host enforces primary-host-only use downstream).

## 11. Installer and release system

### 11.1 What ships (per `release.yml`)

| Artifact | Source |
|---|---|
| `pdm-<v>-windows-<arch>-setup.exe` | Inno Setup (`installer/inno/pdm.iss`), stage = `pdm.exe` + `pdm-native-host.exe` + `pdm-cli.exe` + README + LICENSE |
| `pdm-<v>-windows-<arch>.msi` | WiX v3 (`installer/windows/pdm.wxs`), per-user, MajorUpgrade; stage = `pdm.exe` + `pdm-native-host.exe` + `pdm-cli.exe`. ARM64 leg tries `candle -arch arm64`, falls back to `-arch x64` (ARM64 payload, x64-declared package) on candle builds that reject `arm64` |
| `pdm-<v>-windows-<arch>-portable.zip` | staged dir compressed; manifest generated + verified by `pdm-packager` |
| `pdm-<v>-windows-<arch>.exe` | raw app binary |
| `pdm-<v>-linux-x86_64` (+ `.deb`, `.rpm`, `.tar.zst`, `.AppImage`) | binary + dpkg-deb / rpmbuild (spec in `installer/linux/pdm.spec`) / tar.zst portable / linuxdeploy AppImage post-job |
| `pdm-<v>-macos-<arch>[.dmg]`, `pdm-<v>-macos-universal.{dmg,pkg}` | hand-built `.app` bundle → DMG; universal via `lipo` post-job |
| `pdm-cli-<v>-<platform>[.exe]` | standalone CLI binaries (all 5 targets) |
| `pdm-native-host-<platform>[.exe]` | native host binaries |
| `pdm-<v>-browser-extension.zip` | `extension/` with manifest version rewritten to the tag |
| `pdm-installer-manifest-<platform>.json` | `installer-core` manifests (packager-verified) |
| `checksums.txt`, `update-manifest.json` | generated by the publish job from the merged assets |

Matrix: `windows-2022` (x86_64-pc-windows-msvc), `windows-11-arm`
(aarch64-pc-windows-msvc), `ubuntu-24.04` (x86_64-unknown-linux-gnu),
`macos-latest` ×2 (aarch64-apple-darwin, x86_64-apple-darwin).
Asset suffixes: `windows-x86_64`, `windows-arm64`, `linux-x86_64`,
`macos-aarch64`, `macos-x86_64`. Windows packaging branches must match
**all** `windows-*` suffixes (a bare `windows-x86_64` equality check
once broke the ARM64 leg).

### 11.2 Publish job

Downloads all `release-*` artifacts merged, adds the extension zip,
generates `checksums.txt` + `update-manifest.json` (SHA-256 per
`pdm-*` asset), creates/updates the GitHub Release and uploads with
`--clobber`. It may overwrite the release body with a generated
changelog — **always re-apply curated notes afterwards**:
`gh release edit vX.Y.Z --notes-file <path>`. Watch for stale assets
from a previous publish of the same tag (delete obsolete ones, e.g.
unsuffixed native-host names after a rename).

### 11.3 Custom installer (in-tree, not shipped)

`installer-core` (manifests/plans/hashes) → `installer-packager`
(creates/verifies manifests) → `installer-runtime` (verify + stage +
swap with rollback, path-traversal and hash-mismatch protection) →
`installer-ui` (GPUI frontend). Manual builds can embed a payload
(`PDM_PAYLOAD_DIR`); portable zip/tar.zst outputs from the packager
are the same formats CI builds. Hard rules: never overwrite user data
files, never delete history/settings/partials on upgrade or uninstall
without explicit consent, refuse unsafe relative paths
(`is_safe_relative_path`).

### 11.4 Windows signing

Windows artifacts are **unsigned**: `release.yml` has no Authenticode
step and needs no certificate secrets. Integrity comes from
`checksums.txt` (SHA-256 per asset) and the update verifier (§2.7).
SmartScreen first-launch warnings are expected and documented on the
website; never claim a Windows build is signed.

Ed25519 update-manifest signing is separate and still dormant until
`PDM_UPDATE_SIGNING_KEY`/`PDM_UPDATE_PUBKEY_HEX` are configured.
Full setup, secrets and release steps: `docs/BUILD_AND_RELEASE.md`.

---

## 12. Website deep dive (`website/`)

Astro + GitHub Pages (`.github/workflows/pages.yml` → deploys on main
pushes touching the site). Live at
`https://pdmdesktop.vercel.app/`.

- **Content source of truth:** `src/content/site.ts` — `SITE`,
  `NAV_LINKS`, `FEATURES`, `SHORTCUTS`, `REQUIREMENTS`,
  `COMPARE_COLUMNS`/`COMPARISON`, `FAQ`. Components are thin renderers.
- **Components:** `TopBar` (announcement bar + sticky blurred bar),
  `Hero` (download buttons, stats, unsigned-build warning), `Preview`
  (code-built app mock in Astro markup using theme tokens — follows
  `data-theme`, no screenshots), `CompatBand` (protocol panel),
  `CtaBand` (always-obsidian closing band), `Downloads` (2×2 all-variants grid,
  JS-filled from the latest release), `Features` (scroll-driven pinned
  showcase), `Compare`, `Shortcuts`, `Requirements`, `Faq`,
  `Extension`, `PhBanner`, `Footer`.
- **Download logic** (`src/scripts/site.ts`): fetches
  `repos/Ahaduzzamankhan/pdm/releases/latest`, detects OS
  (`navigator.platform`/UA) and architecture (`userAgentData`
  high-entropy `architecture`: `x86`→x86_64, `arm`→aarch64), then
  matches assets **architecture-explicitly** (a bare `/setup/` match
  once delivered the ARM64 installer labeled as x86_64 — assets are
  returned ARM64-first by the API). Labels always describe the asset
  actually linked. `renderAllDownloads()` fills the 2×2 grid (Windows/
  macOS/Linux/Extras), highlights the suggested build, and rewrites
  the checksums link.
- **Widget:** SupportKori floating button (`widget.js`, data-id
  `ahaduzzaman`) loaded in `BaseLayout` end-of-body (all pages).
- **Design tokens** in `src/styles/global.css` mirror the app:
  obsidian `#121317/#16181E/#262A33`, primary `#3B82F6` dark /
  `#2563EB` light, Space Mono for numbers. Flat, hairline borders —
  no gradients/neon/glass (a 3D experiment was reverted; keep it flat).
- Pages workflow also generates `public/pdm-extension.zip` from
  `extension/` for the website download button.

---

## 13. `pdm-cli` reference

Binary `pdm-cli` (crate `crates/pdm-cli`). Data dir resolution mirrors
the app's (§15); `--data-dir <path>` overrides everywhere.
Global flags (anywhere): `--json`, `--no-color`, `--data-dir`.
Exit codes: `0` ok, `1` runtime error, `2` usage error.
Colors auto-disable when stdout is not a TTY, `NO_COLOR` is set, or
`--json` is given.

| Command | Behavior |
|---|---|
| `add <url>… [--filename N] [--referer U] [--cookies S] [--from-file P\|-] [--dry-run] [--wait] [--json]` | Drops capture JSON(s) into the inbox (atomic `.tmp`→`.json`). Derives filename from URL path when omitted; sanitizes separators. `--from-file` adds one URL per line, skipping blanks and `#` comments (`-` reads stdin). `--wait` polls until PDM imports (inbox empties). `--json` emits queued items/status. Works offline-queued when PDM is closed |
| `list [--status s] [--search text] [--limit n]` | Table from `pdm.db` (read-only): ID prefix, name, colored status, progress bar + %, size. Failed rows show the error. `--json` for machines |
| `status` | Running pid, counts by status, total downloaded, limit, queue settings (concurrent/connections/budget) |
| `pause/resume/cancel <id-prefix…\|all>` | Resolves unique id prefixes against the DB, writes a command file, waits ≤8 s for the app result. `all` = PauseAll/ResumeAll, or cancel-all-active/queued |
| `wait <id…> [--timeout secs]` | Polls `pdm.db` until all selected downloads are completed, failed or canceled. Default timeout 300 s; `--json` returns final rows; failed/canceled or timeout exits 1 |
| `remove <id…> [--delete-files]` | Same path; files deleted only with the flag |
| `open <id>` / `reveal <id>` | Open completed file / show in file manager (single id) |
| `settings` | Prints stored key/value pairs from the DB |
| `settings set k=v …` | Sends `save_settings` command (app applies + normalizes + persists + refreshes UI), prints applied pairs |
| `history [--limit n]` | Recent `download_history` rows |
| `quit` | Sends `exit` (orderly engine flush → app quits) |
| `version` | CLI version + data dir + running status |

Error model: control commands refuse to write anything when PDM is not
running (a queued command would otherwise execute unexpectedly at next
launch); `add` is the exception by design (inbox semantics).
Ambiguous id prefixes error with candidate names; unknown ids error
before anything is queued.

### MCP server (`pdm-cli mcp`)

The same binary is also an MCP (Model Context Protocol) stdio server for
AI agents — one shipped exe, two faces, no extra binary or packaging:

```json
{ "mcpServers": { "pdm": { "command": "pdm-cli", "args": ["mcp"] } } }
```

Tools (newline-delimited JSON-RPC on stdio; responses only on stdout):
`pdm_add` (urls ≤50, optional filename/referer — no cookies param),
`pdm_list`, `pdm_status`, `pdm_pause`, `pdm_resume`, `pdm_cancel`,
`pdm_remove` (destructiveHint; `delete_files` opt-in), `pdm_open`,
`pdm_reveal`, `pdm_history`, `pdm_settings`, `pdm_settings_set`
(save_settings via running app), `pdm_wait` (poll until terminal, ≤300 s).
Backends are the §7 file protocols (`write_inbox`, command+result queue,
read-only DB), so the engine/GUI trust boundary is unchanged.
Implemented in `crates/pdm-cli/src/mcp.rs` reusing `main.rs` helpers.

---

## 14. Build, test and CI

### 14.1 Everyday commands

```bash
cargo fmt --all              # formatting only (not a build) — allowed locally
bash tools/check-versions.sh  # reads manifests only — allowed locally
# FORBIDDEN locally (§2.11): cargo build/check/test/clippy/run for GPUI
# crates (pdm-app, pdm-ui, installer-ui) and everything Android
# (Gradle, cargo-ndk, Android-target cargo). Push and poll CI instead:
#   ci.yml · installer-ci.yml · android.yml · pages.yml · release.yml
#   fuzz.yml (nightly cargo-fuzz, weekly long runs) · security.yml (CodeQL + gitleaks)
#
# Signing, packaging and publishing are release.yml only. Setup, secrets
# and the trigger/retrieve steps: docs/BUILD_AND_RELEASE.md
```

**Owner rule (§2.11):** no local builds or tests at all — GPUI UI and
Android especially. CI validates the GPUI app on Windows/macOS/Linux
runners and builds the Android APKs (arm64-v8a / armeabi-v7a / x86_64
splits + universal) in `android.yml`. There is no "compile-check it
quickly on this machine" exception.

**CodeRabbit:** PR reviews are configured in `.coderabbit.yaml` (V2 schema,
`chill` profile, auto + incremental reviews) with guidelines in
`.coderabbit/instructions.md` and scoped guidance documents in
`.coderabbit/instructions/*.md` (separate partial documents per subsystem,
not copies — edit `instructions.md` for general rules and the scoped file
for subsystem rules). Treat its findings
like any review: verify against the code and AGENT.md before acting, and
never let it override the golden rules in §2.

### 14.2 Workflows

| Workflow | Trigger | Jobs |
|---|---|---|
| `ci.yml` | push/PR to main | Format check (`cargo fmt --check`); Linux: check + test + clippy (`-D warnings`); macOS/Windows: tests + full-workspace release-mode builds |
| `installer-ci.yml` | installer paths | installer crates check/test incl. `installer-ui` GPUI check per target |
| `pages.yml` | main pushes touching website/extension | Astro build, extension zip generation, GitHub Pages deploy |
| `android.yml` | apps/android + engine-path pushes | `npm install` → TypeScript typecheck → Rust host lib (unstripped dev profile — §17/Appendix D.5) → UniFFI Kotlin bindings → cargo-ndk arm64-v8a/armeabi-v7a/x86_64 → Gradle `assembleDebug` (per-ABI splits + universal APK) artifact |
| `release.yml` | tag `v*` (or manual) | `tag-check` gate, 5-target matrix builds (app + cli + installer tools), asset packaging (Inno/MSI/portable/deb/rpm/tar.zst/DMG/manifests/cli/native-host), publish job (checksums + update manifest + GitHub Release), AppImage + Universal post-jobs |

Notes: `release.yml` pins `RUST_TOOLCHAIN` and requires
`TAG == workspace version`. macOS runners cancel intermittently —
`gh run rerun --failed` is the fix when code is unchanged. A newer
push cancels queued CI runs (concurrency) — always poll the run for
the **current HEAD**, not a superseded one.

### 14.3 Polling pattern for agents

```powershell
gh run list --branch main --limit 3                 # find current run id
gh run view <id> --json jobs                        # per-job conclusions
gh run view <id> --log-failed                       # failing step logs
```

### 14.4 Version bump checklist (release)

1. Root `Cargo.toml` `[workspace.package] version` → `X.Y.Z`
2. `crates/pdm-ui/Cargo.toml` `version` → same (pinned separately)
3. `website/package.json` `version` → same
4. `Cargo.lock` updated by dependency resolution only (`cargo metadata`/`cargo tree`) and committed — never refreshed by compiling locally (§2.11)
5. Extension manifest version is independent (packaging rewrites it
   from the tag for the release zip; website zip uses the repo value)
6. Tag `vX.Y.Z` (must equal workspace version), push branch + tag
7. Poll the release run; verify assets (setup/cli/native-host/
   checksums/manifests per platform); delete stale assets from any
   earlier publish of the same tag; re-apply curated notes

---

## 15. Data directories and on-disk layout

### 15.1 Appdata (user data — survives updates and uninstalls)

```
app.pdm.desktop/
├── pdm.db (+ -wal/-shm while running)   downloads, segments, queue, history, settings
├── pdm.pid                              running GUI pid (single-instance, pdm-cli liveness)
├── inbox/                               browser/agent capture JSONs waiting to import
├── commands/                            pdm-cli command files (<uuid>.json)
├── results/                             pdm-cli command results (<uuid>.result.json)
├── extension/                           bundled browser extension (auto-extracted)
├── tools/                               yt-dlp(.exe), ffmpeg(.exe), ffprobe(.exe) — auto-provisioned
├── updates/<version>/                   staged verified update assets (+ backups of previous)
└── logs/                                rotating app log + panic.log
```

Per-OS roots: Windows `%APPDATA%\app.pdm.desktop\`; macOS
`~/Library/Application Support/app.pdm.desktop/`; Linux
`$XDG_DATA_HOME/app.pdm.desktop/` or `~/.local/share/app.pdm.desktop/`.
`services::paths::AppPaths::resolve` is the only resolver — app, CLI
and native host must all agree with it.

### 15.2 Install directory (replaced on update)

Windows (Inno, per-user): `%LOCALAPPDATA%\Programs\PDM\` containing
`pdm.exe`, `pdm-native-host.exe`, `pdm-cli.exe`, `README.md`, `LICENSE`.
Linux: `/usr/bin/pdm`, `/usr/bin/pdm-native-host`, `/usr/bin/pdm-cli`.
macOS: `/Applications/PDM.app/Contents/MacOS/{pdm, pdm-native-host, pdm-cli}`.
Portable archives mirror the same three binaries (+ docs/desktop file
on Linux). **No DLLs** — see §2.3.

### 15.3 Default download directory

Platform Downloads folder (`%USERPROFILE%\Downloads` on Windows),
overridable per-download in the Add dialog and globally in Settings
(`download_directory`, empty = platform default).

---

## 16. Agent workflow rules

1. **Read before editing.** Open the module you will touch and its
   callers. This file tells you where things live; the code is truth.
2. **Scope discipline.** Match the requested change only. Drive-by
   refactors of the GPUI view are how CI cycles get burned — keep
   diffs small and compilable per commit.
3. **Format first.** `cargo fmt --all` before every commit; CI's
   format check is authoritative.
4. **Verify in CI only — never locally (§2.11).** No local builds or
   tests, especially GPUI UI (`pdm-app`, `pdm-ui`, `installer-ui`) and
   Android (`apps/android/`, Gradle, Metro/tsc, cargo-ndk): forbidden
   without exception. Push and poll the relevant workflow (`ci.yml`,
   `installer-ci.yml`, `android.yml`, `pages.yml`) to a conclusion on
   the current HEAD, and say in reports what CI verified vs what
   remains unverified. Website: verify on the deployed Pages site.
   Extension JS: no local tooling needed — owner loads it unpacked.
5. **Poll CI to a conclusion** on the current HEAD after every push;
   diagnose failures from `--log-failed`, fix, re-push. Never report
   success from a queued/superseded run.
6. **External posting needs per-site confirmation.** Research first,
   present the list, post only where the owner confirmed. Never create
   accounts, solve captchas, click paid boosts, or use a maintainer's
   credentials. Login walls are the owner's step; forms after login
   are the agent's job.
7. **Secrets:** never print, commit, or paste tokens/keys. Refer to
   env var *names* only.
8. **User data:** test downloads must use tiny throwaway files and be
   called out by name in the report so the owner can delete them.
9. **Commit hygiene:** one logical change per commit; include the
   `Cargo.lock` refresh when versions/deps move; never commit build
   artifacts (`target/` is gitignored — verify with `git status`).
10. **Handoff reports** state: what changed, how it was verified
    (local vs CI vs browser), and what remains unverified.
11. **Comment limit (§2.12, strict):** ≤20 words per comment block, no
    exceptions. Check the diff before committing; compress over-limit
    blocks in any file you touch.

---

## 17. Known traps and troubleshooting

| Symptom | Cause | Fix / location |
|---|---|---|
| `flex_grow(2.5)` does not compile | GPUI fluent setters are zero-arg | `style().flex_grow = Some(2.5)` after `flex_1()` |
| `Pixels.0` inaccessible | field is `pub(crate)` upstream | `f32::from(px_value)` |
| Maximize button appears stuck | upstream Windows `zoom()` only maximizes; caption double-action via NC mouse-up | Win32 `SW_RESTORE`/`SW_MAXIMIZE` + `stop_propagation()` in caption handlers (`titlebar.rs`) |
| Restored window larger than screen, caption buttons unreachable | maximized rect persisted as restore size; stale multi-monitor bounds | persist `rcNormalPosition`; clamp at startup + on restore (`clamp_window_to_work_area`) |
| Probe spins for minutes | yt-dlp binary download (600 s client timeout) + 180 s command timeout, no cancel | bounded 60 s/60 s, 2-min failure backoff, sequence-guarded results, Cancel button (§5.2) |
| Whole app stalls during probe | regular probe awaited inline in service loop | spawn probe tasks (45 s timeout) in `services/mod.rs` |
| Converted MP4 "corrupt" | VP9/AV1+Opus force-remuxed into MP4 | `--merge-output-format mp4/mkv/webm`; presets prefer mp4-native pairs |
| HTML saved as `.mp4`, marked Completed | completion scan trusted yt-dlp exit 0 | `media_magic_ok` sniff (ftyp/EBML/ID3/OggS/RIFF/fLaC + HTML reject) before Completed |
| Size shows "—" after video download | total never finalized | completion sets progress + total to actual file length, updates stored file name |
| Every video download stalls ~5 min first | ffmpeg (~80 MB) provisioning attempted unconditionally | provision only when a merge needs it; otherwise `ffmpeg_ready()` check |
| `--js-runtimes deno,node` warns "unsupported" | comma form is one (invalid) runtime name | repeat the flag: `--js-runtimes deno --js-runtimes node` |
| Selection counts disagree ("1 selected" after Clear) | focused-row fallback in `effective_selection()` | counters/toolbar use `checked_count()`; Clear also drops focus |
| macOS release leg "cancelled" | runner pool instability | `gh run rerun --failed` (code unchanged) |
| Release body replaced by stub | publish job generates changelog body | re-apply curated notes after publish (§14.4) |
| Stale assets on a re-pushed tag | publish uploads `--clobber` by name only | list assets via API, delete obsolete names |
| PowerShell script parse error on `??` | Windows PowerShell 5.1 lacks null-coalescing | avoid PS7-only syntax in `tools/*.ps1` |
| GitHub Sponsor button missing | invalid `FUNDING.yml` (encoding) and/or repo Sponsorships feature toggle off | ASCII-only YAML + repo Settings → General → Features → Sponsorships ON |
| Website delivers ARM64 setup to x86_64 PCs | bare `/windows.*setup/` match returns first API asset (arm64 sorts first) | architecture-explicit matching in `website/src/scripts/site.ts` |
| Linux build breaks on `ENOATTR` | libc ≥0.2.190 removed the alias | vendored `xattr` patch (root `Cargo.toml`) |
| Inbox JSON ignored by PDM | partial write raced the 2 s watcher | always write `.tmp` then rename to `.json` |
| CLI control timed out | running PDM predates command watcher, or not running | check pid liveness; needs a build with the watcher (§7.2) |

---

## 18. Glossary

- **Segment** — a byte range of one file assigned to one connection;
  stealing reassigns the *tail* of stalled segments to idle workers.
- **Mirror** — alternate URL for the same file; probed for size/etag
  equality, then rotated least-loaded-first. Capture cookies never go
  to mirrors.
- **Capture** — a browser download handed to PDM via the native host
  + inbox (as opposed to a manual Add).
- **Pseudo-download row** — a `downloads` row driven by the yt-dlp
  subprocess instead of the engine (video downloads; connections = 0).
- **Command queue** — the `commands/` + `results/` file protocol
  between `pdm-cli` and the running app (§7.2).
- **Fact sheet / manifest** — `installer-core` JSON describing a
  staged tree by SHA-256; generated by `pdm-packager` in CI.
- **Staged update** — a verified downloaded setup asset kept under
  `updates/<version>/` until the user confirms install.

---

---

## 19. Engine internals deep dive

### 19.1 Download lifecycle (manager.rs)

1. `Engine::start(spec)` validates the destination (must not exist),
   probes the primary URL (size, etag, range support, final URL), and
   probes each mirror — mirrors whose size/etag disagree are dropped.
2. The file is split into segments (`segments.rs`); with range support
   the segment count targets ~4× the connection count so stealing has
   granularity, capped by `max_connections` live sockets.
3. Workers claim segments (including **stolen tails** of slow
   segments), stream ranges through the matching protocol adapter,
   and report progress through the `EventSink`.
4. A **stall watchdog** abandons chunks that stop moving
   (`CHUNK_STALL_TIMEOUT` in the HTTP transport; probe send is bounded
   by a 10 s timeout at `manager.rs:1629` from diagnostics history)
   and retries them elsewhere with exponential backoff
   (`retry_base_delay` → `retry_max_delay`, `max_retries`).
5. **Adaptive connections:** workers start conservatively and burst
   toward the cap as throughput proves out (fast-start), then shrink
   when throughput collapses — this is why the first second of a
   download ramps instead of spiking.
6. Completion verifies size (and etag when known) before the snapshot
   reports `Completed`; the session then persists finals + history.

Non-range servers degrade to a single stream per connection slot with
the same retry/resume-by-redownload semantics; the UI shows them as
"Single stream" via `supports_ranges = false`.

### 19.2 Scheduler interaction

The engine itself is admission-agnostic: the **app's queue service**
decides what runs (`download_queue` rows + `max_concurrent`), and
`pdm-scheduler` encapsulates that policy (priority bumps from
move-to-top, `scheduled_at` gating). `pump()` runs after every
completion, resume, schedule tick and startup, admitting queued rows
while `active < max_concurrent` and their schedule time has passed.

### 19.3 Mirrors

`DownloadSpec::urls` carries mirrors. At start each mirror is probed;
only size/etag-identical mirrors survive. Segment requests rotate
across survivors (least-loaded first). **Cookies/headers from a
browser capture are sent only to `urls[0]`** (the primary) — mirrors
get header-stripped requests. `suggested_mirrors` in the queue
service discovers regional mirrors for well-known CDNs at Add time.

### 19.4 Resume records

`ResumeRecord` (pdm-storage) persists: total size, etag/last-modified,
per-segment `(start, end, downloaded)`. The app maps DB
`download_segments` rows to records on resume and writes them back on
checkpoint intervals and on pause/cancel/shutdown. Resume verdicts
(`ResumeVerdict`) distinguish: full resume, restart-from-scratch
(etag/size changed), and unusable (destination missing) — the UI never
silently restarts a changed file without the record saying so.

### 19.5 HTTP specifics

- Segment client is **HTTP/1.1-only** by design (predictable Range
  behavior across CDNs); the probe may still negotiate HTTP/2/3.
- **HTTP/3:** `pdm-transport-http` speaks h3/quinn after an Alt-Svc
  upgrade signal, with automatic TCP fallback on any QUIC failure.
- The probe is a one-byte range request (`Range: bytes=0-0`,
  `Accept-Encoding: identity`); the body is dropped, never consumed.
- Proxy from settings (`http://`, `https://`, `socks5://`,
  `socks5h://`) applies to engine clients; changing it may require an
  app restart to take effect everywhere (documented in Settings copy).

---

## 20. Session and queue-service deep dive

### 20.1 `AppSession` (services/session.rs)

Owns: the `Engine` (`Arc`), the SQLite pool, the UI sender, the
video-task registry (`video_tasks: id → AbortHandle`), and cached
settings snapshots. Key flows:

- **`apply_engine_event`** — the persistence hot path: writes progress
  (`set_progress`), checkpoints segments, transitions statuses, pushes
  history/fires completion actions, updates tray tooltip. Engine
  events arrive via the dispatcher task, never from worker threads
  directly to the DB.
- **`list_dtos` / `dto` / `dtos_for`** — DB rows merged with live
  engine snapshots (speed, ETA, active connections) for the view.
  Live-only fields (speed) exist only here — the DB has no speed
  column (see `pdm-cli list` showing `—`).
- **`save_settings`** — normalize → persist all `entries()` → return
  the saved copy; the view then applies theme/tray side effects.
- **`export_backup` / `import_backup`** — JSON backup of downloads +
  settings for migration; imports are additive (unique destinations).
- **`emit_queue`** — recompute `QueueInfo` (pending/active/max/limit)
  and push `UiEvent::Queue` to the view.
- **`live_forget(id)`** — drop in-memory engine state after removal.

### 20.2 Queue service (services/queue_service.rs)

- **`create`** — resolves destination (unique name in the target dir),
  filename (from probe or user input, sanitized), category (extension
  match), inserts the row + queue entry, then `pump()`.
- **`pump`** — admission loop: scheduled-time check → concurrency
  check → `Engine::start`. Called on insert, completion, resume,
  settings change (concurrency edits), and schedule ticks.
- **`pause`/`resume`/`cancel`** — engine op + DB status + queue row
  hygiene; cancel also aborts yt-dlp video tasks (`video_tasks`).
- **`remove`** — optionally deletes files (completed destination or
  `.part`), deletes segments/queue rows, forgets live state.
- **`move_to_top`** — priority bump (`queue::bump_priority`).
- **`resolve_file`** — final unique destination for explicit save-as.
- **`download_video` / `run_video_download`** — the yt-dlp pipeline:
  unique-stem template (concurrent same-title downloads can never
  share a template/.part), preset or fallback format selection,
  ffmpeg provisioning **only when a merge needs it**, `--merge-output-format
  mp4/mkv/webm` preference list, progress parsing
  (`parse_yt_progress`: `[download] 42.1% of 1.23MiB at …` lines),
  fragment cleanup (`remove_fragments`), completion scan + **media
  validation** (`media_magic_ok`: size > 0, HTML-head reject, container
  magic per extension) before anything is marked Completed, and final
  size/name persistence (`set_progress` + `set_destination` +
  `set_file_name`).

### 20.3 Status transitions (the contract)

```
queued ──pump──▶ connecting ──▶ downloading ──▶ completed
   │                    │             │
   ├─pause(n/a)         ├─pause──────▶ paused ──resume──▶ downloading
   └─cancel─────────────┴────────────▶ canceled
failed   (probe errors, HTTP errors after retries, yt-dlp failures,
          validation failures) — `error` column carries the message
```

`connecting` is a real DB status (engine start in flight), not just a
UI state. Startup recovery moves `connecting`/`downloading` → `paused`.

---

## 21. Windows tray and window-state deep dive

### 21.1 Tray controller (`services/tray.rs`, Windows)

- One hidden Win32 message window on a dedicated thread; one notify
  icon per process (`init` is idempotent — re-init only updates the
  stored main HWND, so duplicate icons cannot appear).
- Icon: resource id 1 (embedded via winresource) with
  `IDI_APPLICATION` fallback. `TaskbarCreated` broadcast re-adds the
  icon after Explorer restarts.
- Menu (`TrackPopupMenu` + `SetForegroundWindow` for dismiss-on-
  click-outside): **Open PDM** → `show_main()` (restore if iconic,
  show if hidden, foreground); **Pause All Downloads** / **Resume All
  Downloads** (shows window, then sends the command); **Show Download
  Status** (shows window + `ShowStatus`); **Exit PDM** (request_exit +
  `Command::Exit`).
- Left-click / double-click on the icon → `show_main()`. Right-click →
  menu. Tray service is driven by the view tick: tooltip text is
  `"<n> active · <speed> · <q> queued"` maintained by the app when a
  tray stats item exists.
- Balloons (`notify`) for completed/failed when
  `settings.tray_notifications` (progress line when `tray_progress`).
- **Close behavior:** `handle_close_request()` hides the window only
  when `settings.minimize_to_tray` (mirrored into the `CLOSE_HIDES`
  atomic via `sync_tray_settings`) **and** the tray initialized
  successfully (`INITIALIZED` atomic). Hiding uses `SW_HIDE` — the
  process, engine and service thread keep running; downloads continue.
  Exiting goes through `Command::Exit` → engine `shutdown()` (flush +
  segment checkpoint) → `UiEvent::ExitRequested` → view captures
  bounds, drops the tray, `cx.quit()`.
- `activate_existing()` (second-launch restore): `FindWindowW("PDM")`,
  restore/show, topmost round-trip to defeat foreground restrictions,
  then foreground. Used by the single-instance guard in `lib.rs`.
- Autostart: `tray::autostart::set_start_with_windows` writes/removes
  `HKCU\...\Run\PDM` = quoted exe path (per-user, no elevation).

### 21.2 Custom titlebar window-state handling

- Window created with GPUI `TitlebarOptions` (transparent), custom
  drag zones (`WindowControlArea::Drag`), and **client-area** caption
  buttons (minimize / maximize / close) whose click handlers always
  `stop_propagation()` — the platform NC-mouse caption path
  double-acts (restore immediately re-maximizes) and must stay unused.
- Maximize/redraw: upstream Windows `zoom()` only issues
  `SW_MAXIMIZE`; toggling goes through Win32 `ShowWindowAsync`
  (`SW_NORMAL`/`SW_MAXIMIZE`, chosen by `IsZoomed`) in
  `titlebar::toggle_maximize`. No synchronous `ShowWindow` from input
  callbacks (reentrancy).
- After a maximize→restore transition the view clamps the normal rect
  into the monitor work area (`clamp_window_to_work_area`:
  `MonitorFromWindow` + `GetMonitorInfoW` rcWork + `SetWindowPos`,
  skipped while zoomed/iconic). Startup bounds are clamped to the
  primary display in `lib.rs` and once more in the view constructor.
- `capture_window_bounds` persists the **normal** rect: while maximized
  GPUI reports the maximized rect, so capture substitutes
  `WINDOWPLACEMENT.rcNormalPosition` (windows) or the last saved
  normal bounds (other OSes). Called from the custom X button and on
  exit; OS-initiated closes (Alt+F4) go through the always-registered
  `on_window_should_close` → tray/exit decision (bounds then keep
  their last saved values).

---

## 22. Update system deep dive (`services/update/`)

1. **Check** (`checker.rs`): GET `repos/Ahaduzzamankhan/pdm/releases/latest`
   from the GitHub API, gated to at most once/day
   (`auto_check_updates` + `last_update_check`), shortly after startup.
   Parses version with semver (`parse_version`, `is_newer`).
2. **Manifest** (`manifest.rs`): prefers the release's
   `update-manifest.json` (per-asset SHA-256 + size + URL);
   `validate()` rejects malformed entries; `select_asset()` picks the
   asset matching current OS/arch (Windows: name ends `-setup.exe`).
3. **Download** (`downloader.rs`): streams to the staging dir with
   progress + cancellation flag (`update_cancel` atomic).
4. **Verify** (`verifier.rs`): SHA-256 always; Ed25519 signature over
   `signing_payload()` only when a public key was compiled in
   (`PDM_UPDATE_PUBKEY_HEX`). Mismatch ⇒ refuse, keep old version.
5. **Install** (`installer.rs`): checksum re-check, disk-space check,
   previous-install backup rotation (`cleanup_stale_backups` at
   startup), launch the staged setup, `RestartRequired` to the view.
   The app never installs silently — the user clicks
   "Install and restart" in Settings → About.

Failure surfaces as `UpdateUiEvent::Failed` with the error in the
About section; the running version is untouched on any failure.

---

## 23. Native host and extension flows deep dive

### 23.1 Registration and repair (`services/native_host.rs`)

- `install_native_host()` writes per-OS registrations pointing at the
  **current exe path** (so dev builds register themselves): Windows
  registry keys for Chrome/Edge/Brave/Chromium, JSON manifest files on
  Linux/macOS. Firefox uses the same host name with its own manifest
  location.
- `ensure_embedded_extension()` extracts the bundled extension files
  (embedded via `include_bytes!`) to `<data-dir>/browser-extension/` on
  first run / version change, then registers the host against that copy.
- `browsers::install_browser_integration()` (Settings → Browser button)
  runs `install_native_host()`, then launches each installed
  Chromium-family browser that is not already running with
  `--load-extension=<extracted dir>` so the unpacked extension is loaded
  automatically. Chrome 137+ blocks that flag on Windows and is skipped
  by detecting the version folder next to `chrome.exe`. Firefox cannot be
  loaded automatically. When any browser fails (or none is installed),
  `services::system::open_url` opens `EXTENSION_FALLBACK_URL`
  (`https://pdmdesktop.vercel.app/#extension`) so the user can
  download the zip manually; Settings also has a Manual install button.
- `native_host_registered()` verifies the manifest exists *and* its
  origin/path still matches the running binary — stale origins from
  older installs (moved exe) are detected and repaired by re-install.
  The Settings → Browser status row reads exactly this function.
- `gui_running()` + `pid_alive()` + `write_pid_file()` implement the
  single-instance guard shared with `pdm-cli` (pid file in data dir).

### 23.2 Capture failure fallback

When PDM cannot deliver a captured download (dead link, mirror
mismatch), `record_capture_failure(url, filename)` queues it;
`take_capture_failures()` hands them to the extension's 30-second
alarm poller, which restarts them as ordinary browser downloads
(legacy fallback) and marks them (`fallbackUrls`) so auto-capture
never re-captures the fallback copy.

### 23.3 Extension auto-capture decision tree

`downloads.onCreated` → enabled? → http/https? → fallback-marked? →
started-before-baseline (restored)? → `capture()`:
`sendNativeMessage(capture)` with base filename, page referrer,
per-URL cookies, partial-file info. On `response.ok`: bump badge,
cancel browser download, erase it **unless** it is a `.crdownload`/
`.part` file (PDM resumes those bytes). On failure: leave the browser
download running untouched.

---

---

## 24. Startup sequence (`lib.rs::run`, step by step)

1. `--native-host` in argv → enter stdio native-messaging mode and
   exit with its code (must precede logging — stdio is the protocol
   channel).
2. Single-instance guard: if `gui_running()` (pid file + liveness),
   Windows tries `tray::activate_existing()` and exits quietly;
   non-Windows exits with a warning.
3. `write_pid_file()` (data dir), log dir creation, panic hook →
   `panic.log`, tracing init (rotating file appender).
4. `update::installer::cleanup_stale_backups()` — removes aged
   pre-update backups from the staging dir.
5. Channels created; `services::spawn_service` starts the service
   thread (extension extraction + native-host registration checks run
   there, then the Tokio runtime and session).
6. GPUI `Application::new().with_assets(AppAssets)`:
   - default dark theme global (flash avoidance), text-input key
     bindings, Space Mono fonts (regular/bold/italic) registered,
     app keybindings (`bind_keys`, Appendix A);
   - **saved settings read synchronously** (`saved_startup_settings`:
     short-lived blocking runtime, read-only SQLite) so theme and
     window geometry are correct on the first frame;
   - window options: transparent custom titlebar ("PDM", traffic-light
     offset for macOS), saved bounds **clamped to the primary display**
     or centered 1280×800, minimum size 880×560;
   - `cx.open_window` builds `PdmApp`, whose constructor registers the
     always-on `on_window_should_close` (tray/exit decision), applies
     the work-area clamp + maximize availability, subscribes inputs,
     spawns the 120 ms event tick, applies the saved theme, and sends
     the initial `Command::Load`.

## 25. Settings dialog map

Sidebar sections (left rail, right content; explicit Save, draft-then-
persist per §4.1): **General** (download folder + browse, auto-start
queued, clipboard capture, tray/OS-integration toggles synced via
`sync_tray_settings`), **Downloads** (concurrency, per-file/total
connections, global speed limit, daily pause/resume times,
auto-extract, Defender scan), **Appearance** (theme segmented
System/Light/Dark), **Browser** (extension explanation, native-host
registered status dot via `native_host_registered()`, Install button
→ `Command::InstallNativeHost` + extensions page opener),
**Notifications** (toast toggle + completion action), **Advanced**
(proxy field + diagnostics paths: database/log locations),
**About** (version/OS, update check state machine, auto-check toggle,
licenses). Every field maps 1:1 to an `AppSettings` key in §9;
unknown/legacy keys in the DB are ignored on load.

## 26. Protocol adapter contract

Every transport implements the same lifecycle against
`pdm_protocol::ProtocolAdapter`:

1. **Probe** — resolve final URL, size, validators (etag /
   last-modified), range support. One-byte range for HTTP; equivalent
   stat calls for FTP/SFTP; metadata exchange for BitTorrent.
2. **Inspect** — richer listing where meaningful (SFTP/FTP directory
   entries, torrent file lists) via `inspect_with_adapter`.
3. **Stream ranges** — byte streams per segment; the manager owns
   scheduling, stealing, retries and rate limiting, adapters own wire
   details (auth, QUIC vs TCP, piece picking).
4. **Resume negotiation** — adapters report whether a partial file is
   trusted (`ResumeVerdict`); mismatched validators restart that
   segment instead of corrupting the file.

Adapters must never touch the DB, settings files, or UI. Credentials
for FTP/SFTP come from the URL/userinfo or explicit headers supplied
per download — there is no global credential store yet (roadmap §17).

## 27. Extension permission rationale

| Permission | Why it exists |
|---|---|
| `downloads` | Observe/cancel browser downloads on capture; restart fallbacks |
| `storage` | autoCapture setting, badge counter, fallback marks, session baseline |
| `contextMenus` | "Download with PDM" link/media + page-media menus |
| `cookies` | Per-URL cookie header for the capture payload (primary host only) |
| `nativeMessaging` | Talk to `app.pdm.desktop` host |
| `alarms` | 30-second failure-feedback poller |
| `activeTab` + `scripting` | Run `collectMedia()` in the active tab on demand (popup scan / page menu) |
| `host_permissions: <all_urls>` | Cookies + scripting on any site the user downloads from |

## 28. Troubleshooting playbook

- **Download stuck `queued`** → check `max_concurrent`, the row's
  `scheduled_at`, and PDM actually running (`pdm-cli status`).
  Proxy changes need a restart to take full effect.
- **Resume restarts from zero** → etag/size changed on the server;
  by design (record verdict) — not data loss of *other* files.
- **Probe spins** → bounded now (45 s regular / 60 s video); if it
  still times out, check connection + YouTube reachability, then
  retry. Cancel button stops waiting immediately.
- **Video marked failed with "not a valid media file"** → the saved
  bytes failed the magic sniff (usually a watch page). Retry; if it
  repeats, the extractor is being bot-blocked on your IP.
- **Extension shows "not connected"** → PDM → Settings → Browser →
  Install browser host; confirm the manifest origin matches the
  *current* exe path (moved exe = stale origin, repair by reinstall).
- **CLI control times out** → PDM not running, or running a build
  older than the command watcher (§7.2). `add` still queues safely.
- **Tray icon missing but app "running"** → init failed (see log);
  close-to-tray auto-disables when no tray is initialized.
- **Update check fails silently in About** → GitHub API rate limits
  (unauthenticated) or offline; retry later — downloads are unaffected.
- **Windows shortcut missing after update** → Inno per-user install
  path unchanged; check `%LOCALAPPDATA%\Programs\PDM`.

---

---

## 29. Service-layer deep dives

### 29.1 `session.rs` flows

- **Construction** (`new`): opens the DB pool (migrations = `SCHEMA`
  + seeds), builds the `Engine` with a forwarding sink, runs
  `recover_interrupted`, loads settings snapshot, extracts/registers
  the browser extension (via native_host helpers), and returns the
  session + engine-event receiver (`take_receiver`, once).
- **`apply_engine_event`** is the single writer of transfer progress:
  progress snapshots update `downloaded_bytes`/segments; terminal
  snapshots run completion side-effects (Defender scan hook,
  auto-extract, completion action, history push, queue pump, tray
  tooltip refresh).
- **Settings snapshot** is cached in memory; `save_settings` is the
  only write path (normalize → DB → cache) so the UI, scheduler and
  engine limits (global limiter re-applied via
  `Engine::set_global_speed_limit`) never diverge.
- **Backups**: `export_backup` writes one JSON document (downloads +
  settings + segments sufficient to resume); `import_backup` merges
  additively through unique-destination resolution — importing never
  overwrites existing files.

### 29.2 `queue_service.rs` flows

- **`create`**: derive filename (explicit name → probe final URL →
  URL path), sanitize, pick unique destination in the chosen
  directory, match category by extension, insert download + queue
  rows, then `pump`. Browser captures arrive here with the
  capture-source header marker already applied by the inbox watcher.
- **`pump`**: while active count < `max_concurrent` and the head of
  the queue is due (`scheduled_at` passed), start it: build the
  `DownloadSpec` (mirrors from `suggested_mirrors` + stored mirrors,
  headers with primary-host cookie scoping, resume record from DB
  segments) and call `Engine::start`.
- **`pause`/`resume`/`cancel`/`remove`**: engine op first, then DB
  status + queue hygiene + `emit_queue`. Cancel of a video row aborts
  the yt-dlp task handle (`video_tasks`) — the subprocess is killed
  via `kill_on_drop`.
- **`download_video`**: inserts a pseudo-row (`connections = 0`,
  status `downloading`), spawns `run_video_download`, registers the
  abort handle. See §5.2 for the validation contract.

### 29.3 `system.rs`

Platform open/reveal only: reveal a file in the OS file manager,
open a file with its default app, reveal/open a directory. Pure
process-launch wrappers (CREATE_NO_WINDOW where applicable); all
path validation happens before launch (existing-file checks in the
queue layer).

### 29.4 `logging.rs`

`tracing` with a rotating file appender in `<data-dir>/logs/` plus
the panic hook (`panic.log`) installed in `lib.rs` before anything
else — release builds have no console, so the panic hook is the only
crash evidence. The diagnostics paths in Settings → Advanced point
here and at `pdm.db`.

---

## 30. Website deep dive (implementation notes)

### 30.1 Script sections (`src/scripts/site.ts`, single module)

1. **Theme** — `applyTheme` syncs icon visibility; the inline head
   script in `BaseLayout` sets `data-theme` pre-paint (stored choice
   wins, else `prefers-color-scheme`); toggle persists to
   `localStorage["pdm-theme"]`.
2. **Product Hunt banner** — hidden until scrollY > 480 or 20 s;
   dismissal persists (`pdm-ph-dismissed`); never covers the hero CTA.
3. **Downloads** — `detectOs()` (platform/UA), `arch` from
   `userAgentData.getHighEntropyValues(["architecture"])`
   (`x86`→x86_64, `arm`→aarch64, re-render on arrival), GitHub API
   latest-release fetch with one 3 s retry, cached tag in
   `localStorage["pdm-latest-version"]` for instant paint.
   `renderDownloads()` picks per-OS primary + other-platform links;
   `renderAllDownloads()` fills the 2×2 grid (grouping, verify-file
   exclusion, suggested-row highlight, detected-card outline,
   checksums link rewrite).
4. **Scroll reveal** — one `IntersectionObserver` (threshold 0.12)
   over `.reveal`, staggered flush every 110 ms. Without JS (no
   `html.js` class) everything is simply visible.
5. **Feature showcase** — pinned scroll sequence: `--n` segments of
   85vh track, sticky stage, scroll progress crossfades slides
   (opacity/translateY/scale), dots navigate by scroll position.
   Skipped under reduced-motion (stacked list fallback in CSS).

### 30.2 Responsive behavior

- ≤1080px: brand subtitle hidden. ≤900px: nav gaps tighten.
- ≤760px: nav links hidden, stats 2-col, section padding shrinks.
- ≤560px: download buttons full width, tables stack/scroll,
  showcase segments shorten (78vh), badges shrink.
- ≤420px: version chip hidden, banner inset adjustments.
- `prefers-reduced-motion`: all transitions/animations off, reveals
  forced visible. The site has **no canvas/WebGL** by design.

### 30.3 Release-asset naming (website matching rules)

```
pdm-<ver>-windows-x86_64-setup.exe      Inno installer (primary)
pdm-<ver>-windows-arm64-setup.exe
pdm-<ver>-windows-x86_64-portable.zip   portable zip (exe inside)
pdm-<ver>-windows-arm64-portable.zip
pdm-<ver>-windows-<arch>.exe            raw app binary
pdm-<ver>-linux-x86_64[.deb|.rpm|.tar.zst|.AppImage]
pdm-<ver>-macos-aarch64[.dmg]           raw binary / DMG
pdm-<ver>-macos-x86_64[.dmg]
pdm-<ver>-macos-universal.{dmg,pkg}
pdm-cli-<ver>-<platform>[.exe]          standalone CLI
pdm-native-host-<platform>[.exe]        native host binaries
pdm-<ver>-browser-extension.zip         extension bundle
pdm-installer-manifest-<platform>.json  installer manifests
checksums.txt  update-manifest.json     integrity (not user builds)
```

Website matchers must always include the architecture token for
Windows/macOS assets (API order is alphabetical — arm64/aarch64
first), and DMG preference over raw macOS binaries.

---

---

## 31. Testing map

| Area | Where tests live | Where verified (§2.11: never locally) |
|---|---|---|
| Engine adapters & segment math | `download-engine` (`adapter_tests.rs`, module tests) | CI only (`ci.yml`: `cargo test -p download-engine`) |
| Settings round-trip / normalization | `pdm-app` `models.rs` tests, `database/settings.rs` (`settings_round_trip`) | CI only (GPUI app crate — forbidden locally) |
| Formatting (bytes/speed/ETA) | `pdm-app` `format.rs` tests | CI only |
| CLI | none yet (smoke-tested manually: version/status/list/settings/add --dry-run) | CI build; manual smoke against a real data dir by the owner |
| Extension | no automated tests (plain JS) | manual: owner loads unpacked, capture + picker flows |
| Website | no test suite | Pages build (CI) + browser check of the deployed site |
| Android | `apps/android/` React Native app + `pdm-android-bridge` | CI only (`android.yml`: `tsc --noEmit` + APK build) — local builds forbidden |

Change-type checklists:

- **Engine/protocol changes** → engine tests + a real download per
  affected protocol (range, resume, mirror, stall) before release.
- **Settings/model changes** → round-trip test (entries→apply→
  normalize) in `models.rs`; DB rows from older builds must load.
- **Video pipeline changes** → one real yt-dlp download per preset
  (Best/720p/360p/Audio) + magic validation; never mark unverified
  successes as Completed.
- **UI changes** → CI compile on all platforms is the gate. Local
  GPUI/Android builds are forbidden (§2.11) — never "just check it
  compiles" on this machine; keep changes build-safe by construction
  (check GPUI API signatures in the vendored 0.2.2 sources when
  unsure) and let CI prove it.
- **Extension changes** → syntax sanity, then manual capture + picker
  test in Chrome and Firefox (owner loads it unpacked).
- **Website changes** → Pages build green (CI) + visual pass on the
  deployed site (hero, downloads grid, mobile widths). No local dev
  server needed (§2.11).

---

## Appendix A — Keyboard shortcuts (app)

Source of truth: `bind_keys` in `crates/pdm-app/src/app.rs`
(context `PDM` on the root view; text inputs keep their own context).

| Keys | Action |
|---|---|
| Ctrl/Cmd+N | Add download |
| Ctrl/Cmd+F | Focus search |
| Ctrl/Cmd+, | Open settings |
| Ctrl+P | Pause selected |
| Ctrl+A / Cmd+A | Select all visible |
| Ctrl+I | Toggle details inspector |
| Ctrl+B / Cmd+B | Toggle sidebar |
| F5 | Refresh list |
| ↑ / ↓ | Move row focus (scrolls into view; ignored while typing) |
| Space | Toggle focused row selection (ignored while typing/dialog open) |
| Delete / Backspace | Remove selected (opens confirm) |
| Esc | Close top dialog / context menu |

## Appendix B — Source inventory (selected)

```
crates/pdm-app/src/
  lib.rs main.rs bin/pdm-native-host.rs
  app.rs models.rs format.rs error.rs
  app/ui/{mod,palette,widgets,titlebar,sidebar}.rs
  services/{mod,session,queue_service,native_host,ytdlp,tray,paths,system,logging}.rs
  database/{mod,downloads,queue,settings,categories}.rs
  update/{mod,checker,downloader,verifier,installer,manifest}.rs
crates/download-engine/src/
  lib.rs manager.rs client.rs segments.rs scheduler.rs resume.rs error.rs
  bin/ adapter_tests.rs
crates/pdm-ui/src/  lib.rs theme.rs button.rs input.rs icon.rs assets.rs
crates/pdm-cli/src/ main.rs
crates/pdm-core/src/ lib.rs
crates/pdm-network/src/ lib.rs
crates/pdm-protocol/src/ lib.rs
crates/pdm-scheduler/src/ lib.rs
crates/pdm-storage/src/ lib.rs
crates/pdm-transport-http/src/ lib.rs      (+ adapter modules)
crates/pdm-transport-ftp/src/ lib.rs
crates/pdm-transport-ftps/src/ lib.rs
crates/pdm-transport-sftp/src/ lib.rs
crates/pdm-transport-bittorrent/src/ lib.rs
crates/installer-core/src/ lib.rs manifest.rs plan.rs hash.rs error.rs
crates/installer-packager/src/ main.rs
crates/installer-platform/src/ lib.rs
crates/installer-runtime/src/ lib.rs main.rs embedded.rs bin/
crates/installer-ui/src/ main.rs
extension/ manifest.json background.js popup.html popup.js icons/icon.png README.md
website/src/ layouts/ components/ content/site.ts scripts/site.ts styles/global.css
tools/ agent-inbox.ps1 AGENT-INBOX.md
installer/inno/pdm.iss installer/linux/pdm.spec
.github/workflows/{ci,installer-ci,pages,release}.yml
.github/FUNDING.yml
vendor/xattr/ (patched crates.io dep, see §3.2)
```

## Appendix C — Function inventories (selected)

### C.1 Database layer (`crates/pdm-app/src/database/`)

- `mod.rs`: `connect` (pool + schema + category seeds)
- `downloads.rs`: `insert`, `list`, `get`, `set_destination`,
  `set_file_name`, `set_status`, `set_progress`, `mark_started`,
  `mark_completed`, `replace_segments`, `segments`,
  `segments_by_download`, `push_history`, `history`, `delete`,
  `recover_interrupted`
- `queue.rs`: `enqueue`, `bump_priority`, `remove`, `list`, `count`,
  `scheduled_at`
- `settings.rs`: `load`, `save`
- `categories.rs`: `list`, `get`, `match_extension`

### C.2 Services (`crates/pdm-app/src/services/`)

- `mod.rs`: `spawn_service`, `run`, `handle`, `execute_cli_command`,
  `send_loaded`, `perform_check`, `update_check_due`, `NoticeKind`
  constructors (`info`/`success`/`error`)
- `session.rs`: `new`, `ui_sender`, `settings_snapshot`,
  `save_settings`, `touch_update_check`, `app_info`, `take_receiver`,
  `list_dtos`, `dtos_for`, `dto`, `queue_info`, `live_forget`,
  `emit_queue`, `apply_engine_event`, `export_backup`, `import_backup`,
  `now_iso`
- `queue_service.rs`: `create`, `pump`, `pause`, `resume`, `cancel`,
  `remove`, `move_to_top`, `suggested_mirrors`, `resolve_file`,
  `download_video` (+ private `run_video_download`,
  `remove_fragments`, `media_magic_ok`, `parse_yt_progress`)
- `native_host.rs`: `inbox_dir`, `write_pid_file`, `gui_running`,
  `pid_alive` (internal), `extension_dir`, `ensure_embedded_extension`,
  `record_capture_failure`, `take_capture_failures`,
  `native_host_registered`, `native_host_origin_ok` (internal),
  `install_native_host`, `run_native_host`
- `ytdlp.rs`: `binary_path`, `binary_name`, `tools_dir`, `ensure_ytdlp`,
  `ensure_ffmpeg_location`, `ffmpeg_on_path`, `ffmpeg_ready`,
  `probe_video`, `quiet_command`
- `tray.rs`: `exit_requested`, `set_exit_requested`, `request_exit`,
  `close_hides_to_tray`, `set_close_hides`, `handle_close_request`,
  `init`, `update_main_window`, `show_main`, `activate_existing`,
  `hide_main`, `set_tooltip`, `notify`, `shutdown`;
  `autostart::set_start_with_windows` (Windows; stub elsewhere)
- `system.rs`: `reveal`, `open_path`, `reveal_download`,
  `open_download_file`, `reveal_directory`
- `paths.rs`: `AppPaths::resolve`
- `logging.rs`: `init`

### C.3 Update (`crates/pdm-app/src/update/`)

- `checker.rs`: `Checker::new`, `check` → `CheckOutcome`
  (UpToDate / Available)
- `downloader.rs`: `download` (progress + cancel flag)
- `verifier.rs`: `verify_sha256`, `verify_signature`
- `installer.rs`: `install`, `check_disk_space`,
  `cleanup_stale_backups`, `staging_dir`
- `manifest.rs`: `ReleaseManifest::parse`, `validate`,
  `parse_version`, `is_newer`, `select_asset`, `signing_payload`

### C.4 Engine (`crates/download-engine/src/manager.rs`)

`Engine::new`, `default_connections`, `set_global_speed_limit`,
`global_speed_limit`, `probe`, `probe_with_headers`,
`supported_protocols`, `adapter_for_url`, `inspect_with_adapter`,
`start`, `pause`, `cancel`, `release`, `contains`, `snapshot`,
`snapshots`, `active_count`, `active_connections`, `shutdown`;
`SpeedLimiter::new/set_rate/rate/acquire`.

---

## Appendix D — Workflow job map

### D.1 `ci.yml` (push/PR to main)

- **Format check** — `cargo fmt --all --check`
- **Check, test and lint (Linux)** — `cargo check`, `cargo test`,
  `cargo clippy` with warnings denied (this is where pdm-cli lints
  and app lints surface)
- **Test (windows-2022) / Test (macos-latest)** — per-OS builds+tests
- **Release build (ubuntu/windows/macos)** — full-workspace
  release-mode builds (catches release-profile-only issues)

### D.2 `installer-ci.yml`

Installer-crate checks on Windows, including
`cargo check -p installer-ui --target x86_64-pc-windows-msvc
--all-targets` (the GPUI installer frontend still compiles in CI even
though it is not shipped).

### D.3 `pages.yml`

Astro build → `upload-pages-artifact` v4 → deploy-pages. Generates
`public/pdm-extension.zip` from `extension/` before upload. A past
failure mode was artifact-metadata flakiness (infra, not code) —
rerun once before debugging.

### D.4 `release.yml` (tag-triggered)

- **build** (5-leg matrix, §11.1): version gate (tag == workspace
  version) → build app+cli+installer tools → package assets →
  platform packaging (deb / tar.zst+RPM+manifest / DMG / Inno +
  portable zip) → upload `release-<suffix>` artifacts
- **publish**: merge artifacts, build extension zip, generate
  checksums + update manifest, create/update GitHub Release, upload
- **universal-macos** (post-publish): lipo app/native-host/cli →
  Universal DMG + PKG
- **appimage** (post-publish): linuxdeploy AppImage using the Linux
  artifacts

### D.5 `android.yml` (Android, CI-only builds — §2.11)

- **JavaScript** — Node 20, `npm install` in `apps/android`, then
  `npx tsc --noEmit` with `strict` on. A type error fails the job before
  any native work starts.
- **SDK/NDK** — sdkmanager installs `platforms;android-35`,
  `build-tools;35.0.0`, `ndk;27.0.12077973`, `cmake;3.22.1` directly
  (the `setup-android@v3` action is broken on current repos). The
  Android UI is React Native 0.75 with the legacy bridge; the new
  architecture is off in `gradle.properties`.
- **Host library for bindings** — `pdm-android-bridge` is a thin UniFFI
  adapter over the shared `pdm-headless` core; `cargo build -p
  pdm-android-bridge`
  in the **dev profile on purpose**: the workspace release profile has
  `strip = true`, which removes the ELF symbol table UniFFI
  library-mode discovery reads, silently generating zero bindings
- **Bindings** — `cargo run -p pdm-android-bridge --features uniffi/cli
  --bin uniffi-bindgen -- generate --library target/debug/libpdm_android_bridge.so
  --language kotlin --out-dir apps/android/android/app/src/main/java`
  (package pinned by `crates/pdm-android-bridge/uniffi.toml` →
  `uniffi.pdm_android_bridge`; generated dir is gitignored)
- **Native libs** — `cargo ndk -t arm64-v8a -t armeabi-v7a -t x86_64 -o
  apps/android/android/app/src/main/jniLibs build -p pdm-android-bridge --release`
- **APK** — Gradle wrapper generated in CI, `:app:assembleDebug`
  (minSdk 28 / Android 9, targetSdk 35, per-ABI splits + universal APK);
  JNA `@aar` dependency is required by the generated bindings.
  Artifact: `pdm-android-debug-apk`

### D.6 Android app layout (`apps/android`)

- **TypeScript UI** — `src/screens` (Downloads, Add, Details, Categories,
  eight settings screens), `src/components` (hand-drawn icon set,
  animated progress, bottom sheet, rows), `src/navigation`,
  `src/theme` (obsidian/daylight tokens), `src/store` (task and setting
  caches), `src/services/engine.ts` (the typed bridge).
- **Kotlin platform glue** — `android/app/src/main/java/com/pdm/android/`
  `MainActivity`/`MainApplication` (React Native host),
  `engine/PdmEngineHolder` (owns the one engine, task persistence, Wi-Fi
  policy), `engine/PdmDownloadService` (foreground service and
  notification), `engine/PdmEngineModule` (NativeModule, JSON +
  promises), `bridge/RustBridge` (UniFFI wrapper).
- **No download logic in Kotlin or TypeScript.** Probe, segments,
  retries, resume, protocols and integrity all come from the Rust crates.
- **Events** — the bridge registers an `EngineObserver`; the holder
  coalesces events for 250 ms and emits one `PDM_DOWNLOADS_CHANGED` list.

---

## Appendix E — Website component inventory

| Component | Purpose |
|---|---|
| `TopBar.astro` | Announcement bar (version → changelog) + sticky blurred bar: brand, version chip, section nav, Download button, theme toggle |
| `Hero.astro` | Centered Scalar-style hero: pill kicker, headline, lede, OS-aware download buttons + other-platform pills, detected-OS hint, stats strip, unsigned-build warning |
| `Preview.astro` | Code-built app mock (Astro markup + theme tokens, dark/light via `data-theme`): window bar, toolbar, sidebar, download rows with progress; caption chips below. No screenshot assets |
| `CompatBand.astro` | "Works out of the box with:" protocol panel (HTTP/3, FTP/S, SFTP, BitTorrent, video, capture, inbox, CLI) |
| `CtaBand.astro` | Always-obsidian closing band: Download / Source cards with checklists (homepage only, after `</main>`) |
| `Downloads.astro` | 2×2 all-variants grid (Windows/macOS/Linux/Extras), JS-filled from the latest release; static release-page links as no-JS fallback |
| `Features.astro` | Scroll-driven pinned showcase (one card at a time, dots navigation; stacked list under reduced-motion/no-JS) |
| `Compare.astro` | Honest comparison table vs IDM/FDM/JDownloader/etc. |
| `Shortcuts.astro` | Keyboard shortcut table (mirrors Appendix A) |
| `Requirements.astro` | Per-OS requirement cards |
| `Faq.astro` | FAQ accordion-style cards (static, no JS needed) |
| `Extension.astro` | Browser extension install steps + zip download button |
| `PhBanner.astro` | Product Hunt fixed banner (scroll-gated, dismissible, dismissal persisted) |
| `Footer.astro` | Brand, links, support link |

Scripts (`src/scripts/site.ts`, single module): theme
toggle/persistence → PH banner → release fetch + download buttons +
all-variants grid → scroll-reveal observer (staggered queue) →
feature-showcase scroll driver. Styling lives entirely in
`src/styles/global.css` (tokens, sections, responsive breakpoints at
1080/900/760/560/420px, `prefers-reduced-motion` reset). Flat by
design: hairline borders, 6px radii, Space Mono numerics, no
gradients/neon/glass.

---

## Appendix F — Settings storage encoding (complete key list)

`AppSettings::entries()` persists exactly these keys (snake_case);
the DB `settings` table may also contain legacy keys from older
builds, which `apply()` ignores:

`download_directory`, `max_concurrent`, `max_connections`,
`max_total_connections`, `global_speed_limit`, `theme`,
`start_queued_automatically`, `notifications_enabled`,
`auto_check_updates`, `last_update_check`, `proxy`,
`clipboard_capture`, `completion_action`, `auto_extract`,
`scan_after_download`, `schedule_pause_time`, `schedule_resume_time`,
`window_x`, `window_y`, `window_width`, `window_height`,
`minimize_to_tray`, `start_minimized_to_tray`, `tray_notifications`,
`tray_progress`, `start_with_windows`.

Encoding rules: booleans `"1"`/`"0"`; `None` options store `""`;
numbers store decimal strings; everything else stores raw text.
`normalize()` (applied after load and after every `apply` batch):
concurrency 1–16, per-file connections ≥1, total budget ≥ per-file
(and ≥2) and ≤ cap, theme whitelist, window size clamps
(880–7680 × 560–4320), speed limit filtered to `> 0`.

## Appendix G — Environment variables

| Variable | Used by | Purpose |
|---|---|---|
| `PDM_UPDATE_PUBKEY_HEX` | build (release.yml) | Ed25519 public key baked into the updater; empty = signature check skipped |
| `PDM_UPDATE_SIGNING_KEY` | publish job | Ed25519 private key signing `update-manifest.json` (secret, never in repo) |
| `PDM_PAYLOAD_DIR` | installer-runtime (manual builds) | embedded-payload directory override |
| `NO_COLOR` | pdm-cli | disables ANSI color (also `--no-color`) |
| `APPDATA` / `XDG_DATA_HOME` / `HOME` / `USERPROFILE` | paths.rs, pdm-cli | data-dir and downloads-dir resolution (§15) |
| `PATH` | ytdlp.rs | existing ffmpeg / node / deno discovery |

No other env vars are read by the app; there is no config file.

## Appendix H — Full enum listings

### H.1 `services::Command` (complete)

`Load` · `Probe(String, u64)` · `Add(AddRequest)` ·
`Start(Vec<String>)` · `Pause(Vec<String>)` · `Cancel(Vec<String>)` ·
`PauseAll` · `ResumeAll` · `ShowStatus` · `Exit` ·
`Remove { ids, delete_files }` · `SaveSettings(AppSettings)` ·
`LoadHistory` · `PickDirectory { target, default }` ·
`OpenFile(String)` · `Reveal(String)` · `RevealDirectory(String)` ·
`CheckUpdate` · `DownloadUpdate` · `InstallNativeHost` ·
`CancelUpdate` · `InstallUpdate` · `ProbeVideo(String, u64)` ·
`DownloadVideo { url, format, title }` · `ExportBackup` ·
`ImportBackup` · `MoveToTop(Vec<String>)`

### H.2 `services::UiEvent` (complete)

`Loaded { downloads, settings, categories, queue, info }` ·
`Engine(EngineEvent)` · `Queue(QueueInfo)` ·
`ProbeResult(u64, Result<ProbeDto, String>)` ·
`VideoProbe(u64, Result<VideoProbeDto, String>)` ·
`AddResult(Result<DownloadDto, String>)` ·
`SettingsSaved(Result<AppSettings, String>)` ·
`History(Vec<HistoryDto>)` · `DirectoryPicked { target, path }` ·
`Notice(NoticeMsg)` · `Update(UpdateUiEvent)` ·
`NativeHostResult(Result<String, String>)` · `ExitRequested`

### H.3 `UpdateUiEvent`

`Checking` · `UpToDate { latest }` · `Available { version, notes,
asset_name, size }` · `Progress { downloaded, total }` · `Verifying` ·
`ReadyToInstall { version, asset_name }` · `DownloadCancelled` ·
`RestartRequired` · `Failed { message }`

## Appendix I — Glossary

- **Segment stealing** — idle workers take over the unfinished tail
  of slow segments instead of waiting for them.
- **Stall watchdog** — per-chunk inactivity timeout; a silent chunk
  is abandoned and retried elsewhere.
- **Mirror** — an alternate URL for the identical file (size/etag
  verified at probe time); segment requests rotate across mirrors.
- **Capture** — a browser download handed to PDM (inbox file) as
  opposed to a manual Add.
- **Capture-source marker** — internal header stamped on captured
  downloads by the inbox watcher and stripped before any request is
  sent (so it can never leak to a server/mirror).
- **Pseudo-download row** — a `downloads` row driven by yt-dlp
  instead of the engine (video downloads; `connections = 0`).
- **Fact sheet / installer manifest** — `installer-core` JSON listing
  staged files with SHA-256 hashes (§7.5).
- **Staged update** — a verified downloaded setup asset under
  `updates/<version>/`, installed only on explicit user confirm.
- **Baseline guard** — extension session timestamp ignoring
  downloads that pre-date the browser session (restored downloads).
- **Alt-Svc** — HTTP Alternate Services header advertising HTTP/3;
  the engine upgrades opportunistically and falls back to TCP.
- **Unique destination** — `unique_destination()` naming that never
  overwrites an existing user file (`name (1).ext`, …).

## Appendix J — Dependency contract (why each major dep exists)

| Crate | External deps | Why |
|---|---|---|
| `gpui` (=0.2.2) | — | Windowing/rendering/text for app + installer-ui |
| `pdm-ui` | gpui, unicode-segmentation | Widgets; grapheme-aware text editing in `input.rs` |
| `tokio` | — | Service/engine async runtime everywhere |
| `sqlx` (sqlite) | — | Async SQLite: app DB, CLI read-only views, packager-adjacent tooling |
| `reqwest` | — | HTTP client for engine/probes/update checks (rustls via webpki-roots in transports) |
| `h3`, `h3-quinn`, `quinn` | — | HTTP/3 transport (`pdm-transport-http`) |
| `suppaftp`, `tokio-rustls` | — | FTPS client + TLS |
| `russh`, `russh-sftp` | — | SFTP client |
| `librqbit` | — | BitTorrent protocol |
| `serde`/`serde_json` | — | DB-adjacent DTOs, capture/command JSON, manifests, backups |
| `sha2` | — | SHA-256: installer manifests, update verification, inspector checksum |
| `ed25519-dalek` | — | Optional update-manifest signatures |
| `uuid` | — | Download/command/capture ids |
| `url` | — | URL parsing everywhere (probe, filename derivation, website-matching logic parity) |
| `chrono` | — | RFC3339 timestamps in DB rows |
| `rfd` + `pollster` | — | Native file dialogs off the UI thread (service side) |
| `image` | — | PNG decode for tray icon |
| `windows-sys`, `raw-window-handle` | — | Win32 window/tray/monitor APIs (Windows cfg) |
| `tracing`, `tracing-appender/subscriber` | — | Structured logs to `<data-dir>/logs/` |
| `flate2`, `zip` | — | Installer runtime extraction |
| `tempfile` | — | Tests + staging in engine/installer crates |

Rule of thumb: a new dependency needs a sentence in this table in the
same commit that adds it. Prefer workspace-proven crates; the lockfile
is curated by CI (`--locked` builds must pass).

## Appendix K — Repository tree (tracked, top level)

```
.github/            workflows (ci, installer-ci, pages, release),
                    FUNDING.yml (Sponsor button), ISSUE_TEMPLATE/, PR template
AGENT.md            this file
Cargo.toml          workspace members, workspace.package, xattr patch, release profile
Cargo.lock          locked dependency graph (CI builds --locked)
LICENSE             MIT
README.md           project readme (screenshot docs/screenshot.png, support section)
crates/             download-engine, pdm-app, pdm-android-bridge, pdm-cli, pdm-core,
                    pdm-headless, pdm-network,
                    pdm-protocol, pdm-scheduler, pdm-storage,
                    pdm-transport-{http,ftp,ftps,sftp,bittorrent},
                    pdm-ui, installer-{core,packager,platform,runtime,ui}
docs/               screenshot.png, launch-copy.md (listing drafts)
extension/          MV3 extension (manifest, background, popup, icons, README)
installer/          inno/pdm.iss, linux/pdm.spec (+ linux packaging assets)
tools/              agent-inbox.ps1, AGENT-INBOX.md (agent/CLI inbox workflow)
vendor/xattr/       patched xattr 0.2.3 (see §3.2) — do not bump its version
website/            Astro site (src/{components,content,layouts,pages,scripts,styles})
```

