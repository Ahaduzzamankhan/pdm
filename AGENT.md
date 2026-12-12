# AGENT.md — PDM context for AI agents

Read this first. It is the canonical context for working on PDM with an
AI agent: what the product is, which crate does what, which APIs and
file protocols exist, and the hard rules that must not be broken.

## What PDM is

**PDM (Public Download Manager)** — a fast, free, open-source (MIT)
desktop download manager for Windows, Linux and macOS, written in Rust.
GPUI (the framework from Zed) for the UI, a custom multi-protocol engine
underneath, a companion browser extension, and a full terminal client
(`pdm-cli`). Current release line: **0.2.x** (see root `Cargo.toml`).

Core promises: up to 32 parallel connections per file, segment stealing,
byte-exact resume (partial files are verified against saved segment maps;
user files are **never** silently overwritten), mirror rotation, stall
watchdog, works headless via `pdm-cli`, and everything stored locally
(SQLite) — no account, no ads, no telemetry.

## Golden rules (do not break)

1. **No gpui-kit.** Upstream crates.io `gpui = "=0.2.2"` only, plus the
   hand-written `crates/pdm-ui` widget crate. Never reintroduce gpui-kit
   or Tauri/Electron/React dependencies.
2. **Engine independence.** `download-engine` and below must never depend
   on GPUI or `pdm-app`. The engine is used headless by `pdm-cli` too.
3. **Single EXE by design.** Ship one self-contained `pdm.exe` (+
   `pdm-native-host` companion). No DLL splitting — decided, do not
   revisit without owner approval.
4. **User data is sacred.** Upgrades/uninstall must never delete or
   overwrite `%APPDATA%`-equivalent data (DB, settings, inbox queue,
   partial files). Uninstall removes binaries only; data removal needs
   explicit user consent. Path-traversal and hash-mismatch protection
   everywhere a filename comes from the network.
5. **Extension IDs are pinned forever:** Chrome
   `gknaoeiegfefelnoiojnmmjejlafmiam` (from the manifest `key`),
   Firefox `download@pdm.app`, native host name `app.pdm.desktop`.
   Changing the key breaks the native-host allowlist.
6. **Capture hygiene:** browser-extension captures send cookies/referer
   **only to the primary host** (never to mirrors). Never import
   restored/history browser downloads (baseline guard in
   `background.js`). Grab-all = real media/file links only, max 50.
7. **Updates:** SHA-256 always; Ed25519 signature only when
   `PDM_UPDATE_SIGNING_KEY` is configured (public half via
   `PDM_UPDATE_PUBKEY_HEX`). Updates never auto-install. Builds are
   **unsigned** (no certs configured) — never claim signing/notarization.
8. **Subprocesses** (yt-dlp, ffmpeg, reg, tasklist…) always spawn with
   `CREATE_NO_WINDOW` on Windows (see `ytdlp::quiet_command`).
9. **Secrets** live only in GitHub Actions vars
   (`PDM_UPDATE_PUBKEY_HEX`, `PDM_UPDATE_SIGNING_KEY`). Never commit
   credentials; never create accounts or post to external sites without
   explicit per-site owner confirmation.
10. **Releases only via tag** matching the workspace Cargo version
    (`release.yml`). Publish job may overwrite notes — re-apply notes
    after publish if needed.

## Tech stack

| Layer | Choice |
|---|---|
| Language | Rust (workspace edition 2021; `pdm-app` overrides to 2024) |
| UI | GPUI 0.2.2 from crates.io (upstream only) + hand-written `pdm-ui` |
| Async/runtime | Tokio (service thread), std mpsc channels across threads |
| DB | SQLite via sqlx (`runtime-tokio`, `sqlite`, `macros`) |
| HTTP | reqwest (HTTP/1.1 segment client) + h3/quinn (HTTP/3 via Alt-Svc) |
| Protocols | HTTP/HTTPS/HTTP3, FTP (tokio), FTPS (suppaftp+rustls), SFTP (russh), BitTorrent (librqbit) |
| Video | yt-dlp subprocess (auto-provisioned), ffmpeg auto-provisioned |
| Installer (shipped) | Inno Setup (Windows), portable zip/tar.zst, .deb/.rpm, AppImage, DMG/PKG/Universal |
| Website | Astro + GitHub Pages (`.github/workflows/pages.yml`) |
| Extension | Manifest V3, vanilla JS, no build step |

Vendored patch: `[patch.crates-io] xattr = vendor/xattr` — gpui's chain
(`zed-async-tar` → xattr 0.2.3) used `libc::ENOATTR`, removed in
libc ≥ 0.2.190 on Linux/Android; vendored copy maps it to `ENODATA`.
Remove only when the gpui dep chain upgrades xattr.

Release profile: `lto = true`, `codegen-units = 1`, `opt-level = "s"`,
`strip = true`.

## Workspace map (19 crates)

### App & UI
- **`pdm-app`** — the desktop app. Binaries: `pdm` (GUI) and
  `pdm-native-host` (browser-extension bridge, `--native-host` mode).
  Modules: `app` (GPUI view; `app/ui/{palette,widgets,titlebar,sidebar}`),
  `services` (service thread: `mod.rs` command loop, `session`,
  `queue_service`, `native_host`, `ytdlp`, `tray` (Windows-native tray),
  `paths`, `system`, `logging`), `database` (sqlx layer), `update`
  (checker/downloader/verifier/installer), `models`, `format`.
  Deps: gpui, download-engine, pdm-ui, sqlx, reqwest, tokio, sha2,
  ed25519-dalek, rfd, windows-sys (Win32 + Gdi), raw-window-handle.
- **`pdm-ui`** — hand-written GPUI widgets: `theme` (obsidian/daylight
  tokens), `button`, `input` (InputState/TextElement; horizontal
  scroll-follow, marked-range clamp, clear button on `on_mouse_up`),
  `icon` (Lucide SVGs in `assets/icons/`), `assets` (EmbeddedAssets).
- **`pdm-cli`** — terminal client (colorful, `--json`/`NO_COLOR` aware).
  Subcommands: `add` (inbox drop; `--dry-run`, `--wait`), `list`,
  `status`, `history`, `settings [set k=v…]`, `pause/resume/cancel/
  remove`, `open`, `reveal`, `quit`, `version`. Controls the running app
  through the commands dir (below); reads the DB read-only for views.

### Engine stack (no GPUI)
- **`download-engine`** — the engine facade: `Engine` (manager: `new`,
  `start`, `pause`, `cancel`, `probe`, `probe_with_headers`, `snapshot`,
  `snapshots`, `contains`, speed limiter), `DownloadSpec`/`default_spec`,
  `DownloadSnapshot`, `EngineEvent` + `EventSink` (use `NullSink` or
  forward events), `HttpClient` probe, scheduler, segment stealing.
  Re-exports protocol types/adapters.
- **`pdm-core`** — shared core types (ids, protocols, errors shared by
  engine crates).
- **`pdm-network`** — reqwest-based HTTP client config/probe helpers.
- **`pdm-protocol`** — `ProtocolAdapter` trait + shared protocol types
  (`async-trait`, bytes streams).
- **`pdm-scheduler`** — queue scheduling policy (concurrency, priority).
- **`pdm-storage`** — resume records / segment persistence helpers
  (serde + SHA-256).
- **`pdm-transport-http`** — HTTP/HTTPS/HTTP3 adapter (reqwest + h3/quinn,
  Alt-Svc upgrade to HTTP/3 with TCP fallback).
- **`pdm-transport-ftp`** / **`-ftps`** / **`-sftp`** — FTP, FTPS
  (suppaftp+rustls), SFTP (russh) adapters.
- **`pdm-transport-bittorrent`** — BitTorrent adapter (librqbit).

### Installer system (in-tree; custom UI not shipped)
- **`installer-core`** — manifest types, hashing (SHA-256), install plan.
- **`installer-packager`** — `pdm-packager` CLI: builds/verifies
  manifests for portable/installer payloads (used by `release.yml`).
- **`installer-platform`** — per-OS install paths/operations.
- **`installer-runtime`** — runtime lib + binary: embedded-payload stub
  (manual builds via `PDM_PAYLOAD_DIR`), manifest download/verify/extract.
- **`installer-ui`** — GPUI installer frontend (pdm-ui based). **Not
  shipped** in releases; Windows releases use Inno Setup. Do not ship
  installer binaries in portable/AppImage/DMG packages.

## Architecture & threading

- **Main thread:** GPUI app/window (view renders from drained events;
  event-driven repaint — idle windows do not busy-render).
- **Service thread** (`services/mod.rs::run`): owns a multi-thread Tokio
  runtime (4 workers) + `AppSession` (engine, DB pool). View sends
  `Command`s over std mpsc; results return as `UiEvent`s. Probes spawn
  (never block the loop); the browser-inbox watcher and the CLI command
  watcher also live here.
- **Engine:** `Engine` runs protocol adapters per download; progress
  flows back as `EngineEvent::Progress` snapshots, persisted off the
  transfer path by the dispatcher.
- **Windows tray thread** (`services/tray.rs`): owns a hidden Win32
  message window + notify icon; posts `Command`s (PauseAll, ResumeAll,
  ShowStatus, Exit). Non-Windows: tray is a stub (close = exit path via
  `handle_close_request` only hides when a tray is initialized).
- **Single instance:** pid file (`pdm.pid`) + liveness check; second
  launch restores the existing window on Windows instead of duplicating.

### Service commands (`services::Command`)
`Load`, `Probe(url, seq)`, `ProbeVideo(url, seq)`, `Add(AddRequest)`,
`Start/Pause/Cancel(Vec<id>)`, `PauseAll`, `ResumeAll`, `ShowStatus`,
`Remove { ids, delete_files }`, `SaveSettings(AppSettings)`,
`LoadHistory`, `PickDirectory`, `OpenFile`, `Reveal`, `RevealDirectory`,
`DownloadVideo { url, format, title }`, `ExportBackup`, `ImportBackup`,
`MoveToTop`, `CheckUpdate`, `DownloadUpdate`, `CancelUpdate`,
`InstallUpdate`, `InstallNativeHost`, `Exit`.
Probe results carry a sequence number — stale results (cancelled or
superseded probes) must be ignored in the view.

## File protocols (agent/CLI integration)

### 1. Browser capture inbox
`<data-dir>/inbox/*.json`, one capture per file, imported within ~2s by
the running app (queued if closed). Written atomically (`.tmp` → rename).
Schema (`services::native_host::CaptureRequest`):
`{ "type": "capture"?, "url": string, "filename"?: string,
   "referer"?: string, "cookies"?: string,
   "partial_path"?: string, "partial_bytes"?: number }`
User-facing dropper: `tools/agent-inbox.ps1` (see `tools/AGENT-INBOX.md`).

### 2. CLI command queue
`<data-dir>/commands/<uuid>.json` →
`<data-dir>/results/<uuid>.result.json` (`{"ok":bool,"error"?}`).
Actions: `pause`, `resume`, `cancel`, `remove` (+`delete_files`),
`pause_all`, `resume_all`, `open_file`, `reveal`,
`save_settings` (`settings: {key: value}` applied via
`AppSettings::apply` + `normalize`), `exit`. Executed through the normal
`Command` handlers (`execute_cli_command` in `services/mod.rs`).

### 3. Native host messages (extension → `pdm-native-host`)
Chrome `sendNativeMessage("app.pdm.desktop", …)` length-prefixed JSON.
Types: `capture` (inbox schema above), `ping` → `{ok:true}`,
`open` (restore window), `failures` → `{failures:[{url,filename}]}` for
the legacy browser-fallback poller.

### 4. Database (SQLite, `pdm.db`)
Tables: `downloads` (id, url, final_url, mirrors, headers, speed_limit,
file_name, destination, category_id, total_bytes, downloaded_bytes,
etag, last_modified, supports_ranges, connections, status, error,
created_at, started_at, completed_at), `download_segments`,
`download_queue`, `download_history`, `settings` (key/value),
`categories`. All SQL lives in `crates/pdm-app/src/database/`.
Status strings: `connecting`, `downloading`, `queued`, `paused`,
`canceled`, `completed`, `failed`.

## Data directories

| OS | Data dir (`app.pdm.desktop` suffix) |
|---|---|
| Windows | `%APPDATA%\app.pdm.desktop\` |
| macOS | `~/Library/Application Support/app.pdm.desktop/` |
| Linux | `$XDG_DATA_HOME/app.pdm.desktop/` or `~/.local/share/app.pdm.desktop/` |

Layout: `pdm.db`, `pdm.pid`, `inbox/`, `commands/`, `results/`,
`extension/` (bundled extension copy), `tools/` (yt-dlp/ffmpeg
auto-provisioned), `updates/` (staged verified updates), `logs/`.
Default download dir: `%USERPROFILE%\Downloads` (Windows) or the
platform downloads dir, overridable in Settings.

## Browser extension (`extension/`)

Manifest V3, vanilla JS, no build step. `background.js` (service worker:
auto-capture with restored-download baseline guard, context menus,
failure polling), `popup.html/js` (auto-capture toggle, connection
status, page-media picker with kind filters), `icons/icon.png`.
`collectMedia()` exists in **both** `background.js` and `popup.js` —
keep the two copies identical. Grab-all: real media/file links only,
deduplicated, max 50. Release zip version is rewritten from the tag by
`release.yml`; the website zip is generated by the Pages workflow.

## Installer & releases

- **Windows shipped installer:** Inno Setup (`installer/inno/pdm.iss`,
  per-user `%LOCALAPPDATA%\Programs\PDM`). Stage dir must contain
  `pdm.exe`, `pdm-native-host.exe`, `pdm-cli.exe`, README, LICENSE.
- **Custom installer** (`installer-*` crates): retained in-tree, not
  shipped. Embedded-payload stub supported for manual builds
  (`PDM_PAYLOAD_DIR`).
- **Release matrix** (`release.yml`): windows-2022 x86_64,
  windows-11-arm arm64, ubuntu-24.04 x86_64, macos-latest ×2
  (aarch64 + x86_64) + Universal DMG/PKG + AppImage post-jobs.
  Publishes checksums.txt, `update-manifest.json`, per-platform
  `pdm-installer-manifest-*.json`, setup/portable/deb/rpm/tar.zst/DMG
  assets, `pdm-cli-<version>-<platform>` binaries, native-host binaries,
  and the browser-extension zip.
- **Updater** matches assets ending in `-setup.exe`; SHA-256 always
  verified (checksums.txt / manifest), Ed25519 only if signing key set.
- **Version bump checklist for a release:** root `Cargo.toml`
  `[workspace.package] version`, `crates/pdm-ui/Cargo.toml` (pinned
  separately), `website/package.json`, refresh `Cargo.lock`
  (`cargo build` does it), tag `vX.Y.Z` == workspace version, push tag,
  poll the release run, re-apply notes if publish overwrote the body.
  `vendor/xattr` version is upstream's — never bump it.

## Website (`website/`)

Astro project; GitHub Pages via Actions. Theme tokens mirror the app
(obsidian `#121317`/daylight). Hero download buttons are JS-driven from
the latest GitHub release (`src/scripts/site.ts`): OS/arch detection via
`navigator.userAgentData` (architecture), architecture-explicit asset
matching (x86_64 vs ARM64 — never a bare `setup` match). Pages workflow
also generates `public/pdm-extension.zip` from `extension/`.
Design rule: flat, hairline borders, no gradients/neon/glass.

## Build / test / CI

```bash
cargo fmt --all
cargo check --locked --workspace          # CI: Linux check/test/clippy
cargo test -p download-engine             # engine tests run locally too
cargo build -p pdm-cli                    # CLI builds/tests locally OK
cargo build --locked --release -p pdm-app -p pdm-cli   # release binaries
```

Workflows: `ci.yml` (fmt, Linux check/test/clippy, mac/win tests,
full-workspace release builds), `installer-ci.yml`, `pages.yml`,
`release.yml` (tag-triggered). **Do not compile-check `pdm-app`
locally** (owner rule — CI validates the GPUI app per platform);
engine/CLI/installer (non-GPUI) crates may be built and tested locally.
Clippy runs with warnings denied in CI — keep it clean.

## Known traps (paid for in CI cycles)

- GPUI `flex_grow()`/`flex_shrink()` are **zero-arg** fluent setters;
  custom values go through `style().flex_grow = Some(2.5)`.
- `Pixels.0` is private upstream — use `f32::from(px_value)`.
- Upstream Windows `zoom_window()` only ever maximizes; un-maximizing
  goes through Win32 (`SW_RESTORE`) in `app/ui/titlebar.rs`. Caption
  buttons must `stop_propagation()` in their click handlers or the
  platform NC-mouse handling double-acts (restore re-maximizes).
- GPUI never stops propagation after `on_click` listeners by itself.
- macOS GitHub runners cancel intermittently — `gh run rerun --failed`
  fixes it when code is unchanged; publish handles existing releases.
- `window_min_size` 880×560; persisted bounds must be clamped to the
  primary display at startup (saved bounds may come from a disconnected
  monitor) and to the work area on restore.
- yt-dlp `--js-runtimes` takes repeated flags (`deno`, `node`
  separately) — comma form is ignored with a warning.
- Forced `--merge-output-format mp4` remuxes VP9/AV1+Opus into
  containers many players reject — use `mp4/mkv/webm` preference lists.
- PowerShell 5.1 has no `??` operator — scripts under `tools/` must be
  5.1-compatible.
