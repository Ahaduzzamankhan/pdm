# Changelog

All notable changes to PDM are documented here. This project follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.9.1] - 2026-12-19

Patch release: fixes the Windows MSI install error shipped in 0.9.0 and
polishes the floating download dock. Builds remain unsigned by owner
decision, with documented first-launch warnings and SHA-256 checksums.

### Fixed

- Windows MSI error 2613: `ForceClosePdm` now runs immediately before
  `InstallInitialize`, so `RemoveExistingProducts` is the first scripted
  action and major upgrades install cleanly ([`63abdf8`](https://github.com/Ahaduzzamankhan/pdm/commit/63abdf8)).
- Floating overlay frost strengthened with a theme-aware translucent fill,
  softer inner rows, and blurred color glows behind the glass ([`3052497`](https://github.com/Ahaduzzamankhan/pdm/commit/3052497)).

## [0.9.0] - 2026-12-18

Last pre-1.0 release: 0.9.0 ratifies the 0.6.0 feature set ahead of the
1.0.0 stable release. Builds remain unsigned by owner decision, with
documented first-launch warnings (Windows SmartScreen, macOS Gatekeeper)
and SHA-256 checksums per release. Known limitation: the system tray is
Windows-only (Linux/macOS close exits cleanly; no tray parity yet).

### Added

- Delta updates on Windows, Linux, and macOS: the updater downloads only
  changed files, verifies them, and applies them in-app (with the full
  setup as fallback) ([`fd26a9f`](https://github.com/Ahaduzzamankhan/pdm/commit/fd26a9f), [`b293985`](https://github.com/Ahaduzzamankhan/pdm/commit/b293985), [`961ab23`](https://github.com/Ahaduzzamankhan/pdm/commit/961ab23)).

### Fixed

- Dashboard navigation icon: replaced the Gauge glyph, which rendered as a
  clipped-looking partial arc at 16px, with the Lucide layout-dashboard
  icon in the sidebar and toolbar ([`13cbccb`](https://github.com/Ahaduzzamankhan/pdm/commit/13cbccb)).
- MCP server reaps stale same-parent servers and exits when its parent
  dies, preventing orphaned `pdm-cli mcp` processes after client
  reconnects/restarts ([`ea674d9`](https://github.com/Ahaduzzamankhan/pdm/commit/ea674d9), [`dac8409`](https://github.com/Ahaduzzamankhan/pdm/commit/dac8409)).

## [0.6.0] - 2026-12-18

### Added

- Shared `pdm-headless` UI-free core behind `pdm-android-bridge`, scriptable `pdm-cli` and MCP surfaces, plus browser extension per-site auto-capture pause and recent captures ([`52b497b`](https://github.com/Ahaduzzamankhan/pdm/commit/52b497b)).
- Frosted download overlay showing up to ten active downloads ([`8cd723f`](https://github.com/Ahaduzzamankhan/pdm/commit/8cd723f)), moved to `app/ui/overlay.rs` ([`d72fd31`](https://github.com/Ahaduzzamankhan/pdm/commit/d72fd31)), detached as an always-on-top movable popup window ([`3f136f7`](https://github.com/Ahaduzzamankhan/pdm/commit/3f136f7)), and enhanced into a draggable compact pill / desktop-pet mode ([`d5c38ab`](https://github.com/Ahaduzzamankhan/pdm/commit/d5c38ab), [`3495c1b`](https://github.com/Ahaduzzamankhan/pdm/commit/3495c1b)).
- Release, prerelease, beta, and alpha update channels ([`c0f1d5b`](https://github.com/Ahaduzzamankhan/pdm/commit/c0f1d5b)).

### Changed

- Polished app UI with hover tooltips on buttons and controls, unified radii, selected hover states, and update messages ([`7a59ea6`](https://github.com/Ahaduzzamankhan/pdm/commit/7a59ea6)).

### Fixed

- Sidebar active indicator overlap (`nav_item`), light-mode close-button hover icon color, toolbar search sizing, list header/row column alignment, button size consistency, text input clipping and scrolled hit-testing, overlay/notice positioning above the status bar, and dashboard card polish ([`ad0fb6a`](https://github.com/Ahaduzzamankhan/pdm/commit/ad0fb6a)).
- Detached floating overlay stability and responsiveness: snapshot rendering on first frame to prevent startup popup crash ([`131497f`](https://github.com/Ahaduzzamankhan/pdm/commit/131497f)), boxed loaded settings and window handle copy ([`125f581`](https://github.com/Ahaduzzamankhan/pdm/commit/125f581)), auto-resize and modal click blocking ([`091a4e6`](https://github.com/Ahaduzzamankhan/pdm/commit/091a4e6)), immediate collapse/expand updates ([`8b62d81`](https://github.com/Ahaduzzamankhan/pdm/commit/8b62d81)), and clippy/type-inference cleanup ([`acde465`](https://github.com/Ahaduzzamankhan/pdm/commit/acde465), [`2728dd1`](https://github.com/Ahaduzzamankhan/pdm/commit/2728dd1)).
- Blocked IPv6 loopback hosts in automatic-fetch guard ([`72ccc8d`](https://github.com/Ahaduzzamankhan/pdm/commit/72ccc8d)).
- Retried inbox writes after transient Windows file locks ([`141bf9c`](https://github.com/Ahaduzzamankhan/pdm/commit/141bf9c)).

## [0.4.1] - 2026-12-16

### Fixed

- `pdm-cli` liveness check spawns `tasklist` with `CREATE_NO_WINDOW` like
  the app does, and both pid checks now match the pid as a whole output
  token instead of a substring (a pid could match inside another column) ([`979e9db`](https://github.com/Ahaduzzamankhan/pdm/commit/979e9db)).
- Pausing or removing a video download now aborts its yt-dlp subprocess
  (previously only cancel did); a respawned video task aborts its
  predecessor instead of orphaning it ([`979e9db`](https://github.com/Ahaduzzamankhan/pdm/commit/979e9db)).
- Browser captures are only acknowledged after the inbox write succeeds,
  so a failed write no longer makes the extension cancel its download
  into the void; capture filenames gained a sequence suffix ([`979e9db`](https://github.com/Ahaduzzamankhan/pdm/commit/979e9db)).
- Mirror requests no longer leak `Referer`, `Authorization`, or API-key
  headers (only `Cookie` was stripped), including probes of suggested
  third-party mirrors; mirrors must report a known matching size ([`8657425`](https://github.com/Ahaduzzamankhan/pdm/commit/8657425)).
- FTP: percent-decoded CR/LF/NUL in paths/credentials can no longer
  inject control commands, PASV reply fields are range-checked instead
  of overflowing `u16`, and multiline replies are bounded ([`8657425`](https://github.com/Ahaduzzamankhan/pdm/commit/8657425)).
- Segment table: a failed steal claim no longer orphans the slot, empty
  resources split to zero ranges, inverted/over-claimed persisted rows
  fail resume validation, and segment lengths cannot underflow ([`8657425`](https://github.com/Ahaduzzamankhan/pdm/commit/8657425)).
- `unique_destination` also avoids names whose `.pdm-part` is in flight;
  long filenames are re-trimmed after truncation ([`8657425`](https://github.com/Ahaduzzamankhan/pdm/commit/8657425)).
- Percent-decoding no longer slices strings at non-char boundaries ([`8657425`](https://github.com/Ahaduzzamankhan/pdm/commit/8657425)).
- Probes report no total for 206 responses without a usable
  `Content-Range` instead of the 1-byte range length; HTTP/3 rejects a
  200 body for any non-trivial range request ([`8657425`](https://github.com/Ahaduzzamankhan/pdm/commit/8657425)).
- MCP tool results wrap non-object payloads so strict MCP clients accept them ([`946f9c0`](https://github.com/Ahaduzzamankhan/pdm/commit/946f9c0)).
- Updater manifests must use plain asset filenames with non-zero size,
  and Windows setup execution requires the `-setup.exe` suffix ([`979e9db`](https://github.com/Ahaduzzamankhan/pdm/commit/979e9db)).
- Settings normalize clears a relative download directory and requires
  the proxy to parse with a host (case-insensitive scheme) ([`979e9db`](https://github.com/Ahaduzzamankhan/pdm/commit/979e9db)).
- `pdm-core` filename sanitizer also strips bidi/format controls and
  caps length, matching the engine sanitizer ([`8657425`](https://github.com/Ahaduzzamankhan/pdm/commit/8657425)).
- Automatic fetches to local/metadata hosts are blocked, and archive
  extraction rejects link members that could escape the output folder ([`b7e5e16`](https://github.com/Ahaduzzamankhan/pdm/commit/b7e5e16)).

## [0.4.0] - 2026-12-16

### Added

- Dashboard is the default page with a live download overview; queued
  downloads count toward the Active section ([`57c3c8c`](https://github.com/Ahaduzzamankhan/pdm/commit/57c3c8c), [`5bd5b7d`](https://github.com/Ahaduzzamankhan/pdm/commit/5bd5b7d)).
- Keyboard page shortcuts, initial dialog focus, and modal focus
  trapping: main-window actions stay gated while a dialog is open ([`a58018d`](https://github.com/Ahaduzzamankhan/pdm/commit/a58018d), [`12fa9ca`](https://github.com/Ahaduzzamankhan/pdm/commit/12fa9ca)).
- Localization groundwork (i18n module and string plumbing) ([`a58018d`](https://github.com/Ahaduzzamankhan/pdm/commit/a58018d)).
- `pdm-cli` gains an MCP stdio server, so the same exe serves terminal
  commands and MCP clients ([`834c89c`](https://github.com/Ahaduzzamankhan/pdm/commit/834c89c)).
- Release setups force-close a running PDM (Inno, MSI, DEB, RPM, PKG)
  and register `pdm-cli` on PATH ([`e483759`](https://github.com/Ahaduzzamankhan/pdm/commit/e483759)).
- Linux video parity: static ffmpeg is provisioned on amd64/arm64 ([`e9300a4`](https://github.com/Ahaduzzamankhan/pdm/commit/e9300a4)).
- Animated sidebar collapse and theme fade on the 60 FPS vsync scroll
  loop; softened light theme (warm paper, no pure-white glare) ([`afd77cc`](https://github.com/Ahaduzzamankhan/pdm/commit/afd77cc), [`63c3d47`](https://github.com/Ahaduzzamankhan/pdm/commit/63c3d47)).

### Performance

- Progress-event CPU cut: lean snapshots, throttled UI forwarding,
  clone-free animator, opt-in segment loading (`include_segments`), no
  duplicate list sort in the header ([`c8e8e48`](https://github.com/Ahaduzzamankhan/pdm/commit/c8e8e48), [`75204f4`](https://github.com/Ahaduzzamankhan/pdm/commit/75204f4), [`2e11ed9`](https://github.com/Ahaduzzamankhan/pdm/commit/2e11ed9)).
- Adaptive idle tick and saturating progress totals ([`ee8b03a`](https://github.com/Ahaduzzamankhan/pdm/commit/ee8b03a)).

### Fixed

- Stuck video downloads: yt-dlp routing and merged-file adoption fixed,
  plus a yt-dlp stall watchdog ([`df0d6f8`](https://github.com/Ahaduzzamankhan/pdm/commit/df0d6f8), [`bc1399b`](https://github.com/Ahaduzzamankhan/pdm/commit/bc1399b)).
- Dashboard nav bounce-back and the select-all handler after the header
  visible-indices change ([`5bd5b7d`](https://github.com/Ahaduzzamankhan/pdm/commit/5bd5b7d), [`1e82445`](https://github.com/Ahaduzzamankhan/pdm/commit/1e82445)).
- Bidi control characters stripped from download filenames ([`ee8b03a`](https://github.com/Ahaduzzamankhan/pdm/commit/ee8b03a)).
- Security hardening: strict redirect policy for updater and tool
  downloads, yt-dlp checksum verification, capped tool downloads,
  archive-member validation, hardened embedded-payload parsing, capped
  installer text responses ([`a5833ab`](https://github.com/Ahaduzzamankhan/pdm/commit/a5833ab), [`a08c80e`](https://github.com/Ahaduzzamankhan/pdm/commit/a08c80e), [`d7ff2fb`](https://github.com/Ahaduzzamankhan/pdm/commit/d7ff2fb)).
- Setup script fixes across Inno/WiX (ForceClose sequencing,
  `SystemFolder` declaration, WPARAM typing, Pascal `Result` naming) ([`67c311d`](https://github.com/Ahaduzzamankhan/pdm/commit/67c311d), [`d3c1fa4`](https://github.com/Ahaduzzamankhan/pdm/commit/d3c1fa4), [`dc50fd9`](https://github.com/Ahaduzzamankhan/pdm/commit/dc50fd9), [`b72bd42`](https://github.com/Ahaduzzamankhan/pdm/commit/b72bd42)).

## [0.3.2] - 2026-12-15

### Added

- Complete animation system: smooth mouse-wheel scrolling (trackpads keep
  native momentum), smoothed download progress/speed display with
  completion pulses and row entrances, updater spinner/indeterminate
  states with smoothed progress, toast exit animations, settings section
  transitions, animated checkboxes and nav indicator. New Smooth scrolling
  setting; reduced motion snaps everything instantly ([`01768ba`](https://github.com/Ahaduzzamankhan/pdm/commit/01768ba)).
- Windows MSI installer (`pdm-<version>-windows-<arch>.msi`, WiX v3,
  per-user) built by the release workflow alongside the Inno Setup
  installer ([`7250a18`](https://github.com/Ahaduzzamankhan/pdm/commit/7250a18)).
- Custom SVG icon set in pdm-ui (cloud download/upload, tray arrows,
  spinner arc) on top of the Lucide assets ([`01768ba`](https://github.com/Ahaduzzamankhan/pdm/commit/01768ba)).

### Performance

- Download checkpoints now write progress, status and the segment map in
  one SQLite transaction with a bulk segment upsert (a few statements
  instead of one statement per segment every two seconds) ([`fcb8103`](https://github.com/Ahaduzzamankhan/pdm/commit/fcb8103)).
- Reliability watchdog only loads active, queued and failed rows instead of
  every completed download and its segment map ([`fcb8103`](https://github.com/Ahaduzzamankhan/pdm/commit/fcb8103)).
- Engine write buffers are 128 KiB per connection instead of 1 MiB, and the
  per-chunk stall watchdog reuses one timer ([`fcb8103`](https://github.com/Ahaduzzamankhan/pdm/commit/fcb8103)).
- UI list sorting and search lowercase each field once, selection counts
  allocate nothing, and segment details are only copied while the details
  panel is open ([`fd8f031`](https://github.com/Ahaduzzamankhan/pdm/commit/fd8f031)).
- Looping pulse dots and indeterminate bars render in small child views, so
  animation frames no longer rebuild the whole app view at 60 FPS ([`fcb8103`](https://github.com/Ahaduzzamankhan/pdm/commit/fcb8103)).

### Fixed

- Selection Clear button now uses the shared Button control and reliably
  clears checked rows, focus and the context menu. The search clear button
  also resets its scroll position ([`f798273`](https://github.com/Ahaduzzamankhan/pdm/commit/f798273)).
- Scroll shaking in lists and panels fixed: trackpad deltas are no longer
  intercepted, wheel-event clock resets removed, and controllers reconcile
  with GPUI's own scroll clamping. Wheel events no longer bleed from
  dialogs to the main window underneath ([`0b0ea2b`](https://github.com/Ahaduzzamankhan/pdm/commit/0b0ea2b)).
- Settings/Batch dialogs no longer overflow their card (bounded flex
  height chain); Cancel/Save footer stays pinned and visible ([`f806ffd`](https://github.com/Ahaduzzamankhan/pdm/commit/f806ffd)).
- Browser panel now reports "Host missing" when pdm-native-host is absent
  next to pdm.exe instead of a permanent "Needs repair", and no longer
  rewrites registration when running from a temporary folder ([`a964e62`](https://github.com/Ahaduzzamankhan/pdm/commit/a964e62)).

## [0.3.1] - 2026-12-15

### Added

- Minimalist premium desktop redesign: neutral charcoal surfaces, thin
  borders, compact title bar, toolbar, sidebar, rows, dialogs, menus and
  notices ([`54815aa`](https://github.com/Ahaduzzamankhan/pdm/commit/54815aa)).
- Automatic browser extension install. Settings → Browser → Install
  extension + host registers the native host and starts installed Chrome,
  Edge, Brave or Chromium with the bundled extension loaded ([`1cce701`](https://github.com/Ahaduzzamankhan/pdm/commit/1cce701)).
- Manual extension fallback. When PDM cannot load the extension, it opens
  the website extension page for a manual download. Settings also has a
  Manual install (website) button ([`1cce701`](https://github.com/Ahaduzzamankhan/pdm/commit/1cce701)).
- Batch URL intake, clipboard link detection, download rules, profiles,
  bandwidth schedules, smart media routing and reliability recovery ([`c89cc46`](https://github.com/Ahaduzzamankhan/pdm/commit/c89cc46)).

### Fixed

- Search clear button clears the text and keeps focus ([`cc6fad2`](https://github.com/Ahaduzzamankhan/pdm/commit/cc6fad2)).
- Selected-row Clear button clears the selection and closes details ([`cc6fad2`](https://github.com/Ahaduzzamankhan/pdm/commit/cc6fad2)).

## [0.2.6] - 2026-12-12

### Added

- Torrent files and all protocol schemes in the Add flow: local
  `.torrent` files, `magnet:` links and `torrent:` sources now route
  through the BitTorrent adapter end to end (probe, queue, resume) ([`87d7dce`](https://github.com/Ahaduzzamankhan/pdm/commit/87d7dce)).

### Fixed

- Torrent scheme detection: `magnet:`, `torrent:` and local
  `.torrent` files (`file:` URLs) are identified consistently across
  the app, engine and CLI ([`87d7dce`](https://github.com/Ahaduzzamankhan/pdm/commit/87d7dce), [`16a4c01`](https://github.com/Ahaduzzamankhan/pdm/commit/16a4c01)).

## [0.2.5] - 2026-12-12

### Fixed

- "Open folder" now reveals the downloaded file in its own folder, also
  when the saved path is stale. "Open file" finds the file again in the
  current download folder and repairs the saved path before opening it ([`2e63f00`](https://github.com/Ahaduzzamankhan/pdm/commit/2e63f00)).
- Input boxes accept a click again and focus the field. The value text is
  centered in the box instead of sitting on its lower edge ([`2e63f00`](https://github.com/Ahaduzzamankhan/pdm/commit/2e63f00)).
- YouTube downloads use a bundled Deno runtime, so the full format list is
  available instead of only low resolutions. The probe shows the best
  quality and the approximate size, and the quality picker offers 1080p,
  1440p and 2160p ([`2e63f00`](https://github.com/Ahaduzzamankhan/pdm/commit/2e63f00)).
- Removed the invalid merge-output-format value that made yt-dlp fail to
  merge video and audio ([`2e63f00`](https://github.com/Ahaduzzamankhan/pdm/commit/2e63f00)).
- The details panel no longer covers the list columns, the settings number
  fields keep equal widths, and the Clear button clears the selection ([`eb52aa9`](https://github.com/Ahaduzzamankhan/pdm/commit/eb52aa9)).
- Column captions in the download list now sit above their own columns
  instead of shifted right of them ([`eb52aa9`](https://github.com/Ahaduzzamankhan/pdm/commit/eb52aa9)).
- The Clear button in the selection bar clears the selection again ([`eb52aa9`](https://github.com/Ahaduzzamankhan/pdm/commit/eb52aa9)).
- Video downloads report the real size, speed and ETA while they run. The
  size no longer jumps when yt-dlp moves from the video to the audio
  stream, and the average speed works ([`eb52aa9`](https://github.com/Ahaduzzamankhan/pdm/commit/eb52aa9)).
- Quit from the system tray closes PDM fully. No copy keeps running in the
  background ([`eb52aa9`](https://github.com/Ahaduzzamankhan/pdm/commit/eb52aa9)).

## [0.2.3] - 2026-12-11

### Fixed

- YouTube/video downloads no longer leave separate video and audio
  fragments that players report as corrupt. ffmpeg extraction now uses the
  Windows bsdtar with a PowerShell fallback, the binary is checked before
  use, merged output is MP4, and leftover fragments are removed ([`22c9d51`](https://github.com/Ahaduzzamankhan/pdm/commit/22c9d51), [`ad4fff6`](https://github.com/Ahaduzzamankhan/pdm/commit/ad4fff6)).
- Maximize/restore caption button works again on Windows ([`22c9d51`](https://github.com/Ahaduzzamankhan/pdm/commit/22c9d51)).
- Open file / reveal in folder use an absolute path, so Explorer no longer
  opens a different folder ([`22c9d51`](https://github.com/Ahaduzzamankhan/pdm/commit/22c9d51)).

## [0.2.2] - 2026-12-11

Changes since v0.2.1.

### Added

- Redesigned interface (from the new UI prototype): version chip and
  theme toggle in the title bar, `Ctrl+F` hint in search, engine telemetry
  popover, category pill and selection bar in the list header, working
  select-all checkbox, tinted status pills, category • domain meta line,
  relative "Added" times, Reset-filters empty state, Change-limit chip in
  the status bar, and quick-fill preset URLs in the Add dialog ([`5527de1`](https://github.com/Ahaduzzamankhan/pdm/commit/5527de1), [`b2faff7`](https://github.com/Ahaduzzamankhan/pdm/commit/b2faff7)).
- Sidebar icon-rail collapse mode (icons remain, labels hide) ([`4bdcbb6`](https://github.com/Ahaduzzamankhan/pdm/commit/4bdcbb6)).
- New obsidian (dark) / daylight (light) themes with a blue primary,
  replacing the previous palettes ([`b2faff7`](https://github.com/Ahaduzzamankhan/pdm/commit/b2faff7)).

### Changed

- Under the hood: migrated from gpui-kit to upstream gpui 0.2.2 with
  hand-written `pdm-ui` (button, text input, icons, theme) and `pdm-tray`
  crates. No premade component kit ([`d1b624b`](https://github.com/Ahaduzzamankhan/pdm/commit/d1b624b)).
- Tray lifecycle: closing the window minimizes to the tray (downloads keep
  running, tray Quit exits, left-click shows the window) ([`b2faff7`](https://github.com/Ahaduzzamankhan/pdm/commit/b2faff7), [`c928b3a`](https://github.com/Ahaduzzamankhan/pdm/commit/c928b3a)).

### Fixed

- Minimize/close caption buttons (including minimize after maximize) ([`afbfa86`](https://github.com/Ahaduzzamankhan/pdm/commit/afbfa86)).
- SVG icon tinting: icons render in their intended colors in both themes
  instead of flat black/mono ([`5527de1`](https://github.com/Ahaduzzamankhan/pdm/commit/5527de1)).
- Long text in input fields now scrolls inside the box instead of
  overflowing it ([`6632100`](https://github.com/Ahaduzzamankhan/pdm/commit/6632100)).

## [0.2.1] - 2026-12-10

Changes since v0.2.0.

### Added

- **Browser extension capture** for Chrome, Edge and Firefox: send browser
  downloads to PDM automatically or via right-click ("Download with PDM"),
  including cookies/referer for login-walled links ([`a747b0c`](https://github.com/Ahaduzzamankhan/pdm/commit/a747b0c)).
- **Dedicated `pdm-native-host` binary** shipped next to the app (browsers
  launch native hosts with no arguments, so the GUI binary could never
  answer) ([`aae51bd`](https://github.com/Ahaduzzamankhan/pdm/commit/aae51bd)).
- **Bundled extension**: the extension now ships inside the app. On first
  launch it is extracted to the app-data folder and the native host is
  auto-registered; Settings → Browser copies the folder path and opens your
  browser's extensions page for the unpacked load ([`c4e23d9`](https://github.com/Ahaduzzamankhan/pdm/commit/c4e23d9)).
- **Legacy-download fallback**: if PDM cannot take a captured download, the
  browser download simply continues; if a captured download later fails in
  PDM, the extension restarts it as a browser download automatically ([`c4e23d9`](https://github.com/Ahaduzzamankhan/pdm/commit/c4e23d9)).
- **Custom tray popup**: left-clicking the tray icon opens a small PDM-styled
  panel (live speed, active/queued/paused counts, Pause all / Resume all /
  Show PDM / Quit PDM). Closing the window (X, Alt+F4, or the titlebar close)
  always minimizes to the tray so downloads keep running; Quit from the tray
  is the exit. The native right-click menu remains as fallback ([`5d219b2`](https://github.com/Ahaduzzamankhan/pdm/commit/5d219b2)).
- **Collapsible sidebar** (Ctrl/Cmd+B, list-header panel button, or the
  sidebar header button) ([`753e2c6`](https://github.com/Ahaduzzamankhan/pdm/commit/753e2c6)).
- **Fast-start downloads**: workers burst to the full connection count
  after the first throughput sample instead of ramping up one worker every
  few seconds; speed meter reports the measured 1-second rate directly ([`cb9d31d`](https://github.com/Ahaduzzamankhan/pdm/commit/cb9d31d)).
- Windows release installer: per-user Inno Setup build (portable zip and
  other platform packages unchanged) ([`9a3c3a6`](https://github.com/Ahaduzzamankhan/pdm/commit/9a3c3a6)).

### Changed

- Existing installs migrate to faster defaults (32 connections per file,
  64-connection total budget) via a one-time settings migration ([`309af39`](https://github.com/Ahaduzzamankhan/pdm/commit/309af39)).
- Segment connections force HTTP/1.1 (HTTP/2 multiplexing collapsed
  per-connection throttling on some servers) ([`0f72568`](https://github.com/Ahaduzzamankhan/pdm/commit/0f72568)).
- Titlebar action buttons moved into the toolbar, Add download first ([`4d19a35`](https://github.com/Ahaduzzamankhan/pdm/commit/4d19a35), [`2dfd0b9`](https://github.com/Ahaduzzamankhan/pdm/commit/2dfd0b9)).
- UI polish: consistent button radius, header alignment, search field and
  file icon sizes, status-bar typography ([`ba2e54d`](https://github.com/Ahaduzzamankhan/pdm/commit/ba2e54d)).
- Idle efficiency: the UI repaints only when service events arrive (no
  more 8×/second idle re-renders), list rendering no longer deep-clones
  download data per frame, and the service runtime is capped at 4 worker
  threads ([`4ec55e2`](https://github.com/Ahaduzzamankhan/pdm/commit/4ec55e2)).

### Fixed

- Pause accounting (bytes/flush on pause) and small-text blur from a theme
  font-size override ([`7ba3d6b`](https://github.com/Ahaduzzamankhan/pdm/commit/7ba3d6b)).
- yt-dlp video downloads: no console window flashes on Windows
  (CREATE_NO_WINDOW), ffmpeg is auto-provisioned on first use when missing
  so merged video+audio formats download instead of failing, and progress
  updates stream live from piped output ([`77dd88c`](https://github.com/Ahaduzzamankhan/pdm/commit/77dd88c)).
- Download search (filename/URL/destination) and the theme segmented
  control's selected state ([`a747b0c`](https://github.com/Ahaduzzamankhan/pdm/commit/a747b0c)).
- Browser extension ID mismatch in the native-host allowlist (the pinned
  manifest key derives a different ID than the one that was registered, so
  Chrome always refused the connection) ([`a55ebfb`](https://github.com/Ahaduzzamankhan/pdm/commit/a55ebfb)).
- List layout squeeze when the details panel is open (Name column could
  collapse to one character per line); the list area now scrolls
  horizontally with a minimum content width, the Added column hides while
  details are open, and Destination/URL render as stacked copyable blocks ([`753e2c6`](https://github.com/Ahaduzzamankhan/pdm/commit/753e2c6)).
- Download creation probe now sends captured headers, so cookie-walled
  links no longer fail with HTTP 404 at probe time ([`b19782e`](https://github.com/Ahaduzzamankhan/pdm/commit/b19782e)).
- Worker-pool counter race (count incremented after spawn), burst-spawn
  churn risk, capture-failures file take race, and native-host registration
  check that ignored a deleted registry key ([`b19782e`](https://github.com/Ahaduzzamankhan/pdm/commit/b19782e)).
- Extension injection: startup registration now also verifies the native-host
  manifest allows the pinned extension ID, so stale manifests from older
  builds are rewritten instead of silently blocking the browser connection;
  the extensions-page opener tries Chrome install locations before
  Edge/Brave/Firefox ([`906f05b`](https://github.com/Ahaduzzamankhan/pdm/commit/906f05b)).

[Unreleased]: https://github.com/Ahaduzzamankhan/pdm/compare/v0.3.1...HEAD
[0.3.1]: https://github.com/Ahaduzzamankhan/pdm/compare/v0.2.6...v0.3.1
[0.2.6]: https://github.com/Ahaduzzamankhan/pdm/compare/v0.2.5...v0.2.6
[0.2.3]: https://github.com/Ahaduzzamankhan/pdm/compare/v0.2.2...v0.2.3
[0.2.2]: https://github.com/Ahaduzzamankhan/pdm/compare/v0.2.1...v0.2.2
[0.2.1]: https://github.com/Ahaduzzamankhan/pdm/compare/v0.2.0...v0.2.1
