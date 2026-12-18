# Changelog

All notable changes to PDM are documented here. This project follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.9.0] - 2026-12-18

Last pre-1.0 release: 0.9.0 ratifies the 0.6.0 feature set ahead of the
1.0.0 stable release. Builds remain unsigned by owner decision, with
documented first-launch warnings (Windows SmartScreen, macOS Gatekeeper)
and SHA-256 checksums per release. Known limitation: the system tray is
Windows-only (Linux/macOS close exits cleanly; no tray parity yet).

### Fixed

- Dashboard navigation icon: replaced the Gauge glyph, which rendered as a
  clipped-looking partial arc at 16px, with the Lucide layout-dashboard
  icon in the sidebar and toolbar ([`13cbccb`](https://github.com/Ahaduzzamankhan/pdm/commit/13cbccb)).

### Documentation

- Documented the CodeRabbit review configuration in AGENT.md section 14 and
  clarified that scoped guidance files are separate partial documents, not
  copies of `.coderabbit/instructions.md` ([#3](https://github.com/Ahaduzzamankhan/pdm/pull/3)).

## [0.6.0] - 2026-12-18

### Added

- Shared `pdm-headless` UI-free core behind `pdm-android-bridge`, scriptable `pdm-cli` and MCP surfaces, plus browser extension per-site auto-capture pause and recent captures ([`52b497b`](https://github.com/Ahaduzzamankhan/pdm/commit/52b497b)).
- Frosted download overlay showing up to ten active downloads ([`8cd723f`](https://github.com/Ahaduzzamankhan/pdm/commit/8cd723f)), moved to `app/ui/overlay.rs` ([`d72fd31`](https://github.com/Ahaduzzamankhan/pdm/commit/d72fd31)), detached as an always-on-top movable popup window ([`3f136f7`](https://github.com/Ahaduzzamankhan/pdm/commit/3f136f7)), and enhanced into a draggable compact pill / desktop-pet mode ([`d5c38ab`](https://github.com/Ahaduzzamankhan/pdm/commit/d5c38ab), [`3495c1b`](https://github.com/Ahaduzzamankhan/pdm/commit/3495c1b)).
- Release, prerelease, beta, and alpha update channels ([`c0f1d5b`](https://github.com/Ahaduzzamankhan/pdm/commit/c0f1d5b)).
- OpenCode, Claude Code, Antigravity, and Codex MCP setup tutorials on the website ([`9f1f229`](https://github.com/Ahaduzzamankhan/pdm/commit/9f1f229)).
- Nightly fuzz targets (`fuzz_url`, `fuzz_filename`, `fuzz_segments`, `fuzz_manifest`) ([`9ab5c71`](https://github.com/Ahaduzzamankhan/pdm/commit/9ab5c71)), CodeQL/secret scanning with CI test backtraces ([`d711114`](https://github.com/Ahaduzzamankhan/pdm/commit/d711114)), and CodeRabbit configuration/guidelines ([`6732b6f`](https://github.com/Ahaduzzamankhan/pdm/commit/6732b6f)).

### Changed

- Polished app UI with hover tooltips on buttons and controls, unified radii, selected hover states, and update messages ([`7a59ea6`](https://github.com/Ahaduzzamankhan/pdm/commit/7a59ea6)).
- Switched README badges to live Badgecraft badges with brand colors ([`06c3a73`](https://github.com/Ahaduzzamankhan/pdm/commit/06c3a73), [`e49b296`](https://github.com/Ahaduzzamankhan/pdm/commit/e49b296)) and revised README presentation ([`b2dc58d`](https://github.com/Ahaduzzamankhan/pdm/commit/b2dc58d)).

### Fixed

- Sidebar active indicator overlap (`nav_item`), light-mode close-button hover icon color, toolbar search sizing, list header/row column alignment, button size consistency, text input clipping and scrolled hit-testing, overlay/notice positioning above the status bar, and dashboard card polish ([`ad0fb6a`](https://github.com/Ahaduzzamankhan/pdm/commit/ad0fb6a)).
- Detached floating overlay stability and responsiveness: snapshot rendering on first frame to prevent startup popup crash ([`131497f`](https://github.com/Ahaduzzamankhan/pdm/commit/131497f)), boxed loaded settings and window handle copy ([`125f581`](https://github.com/Ahaduzzamankhan/pdm/commit/125f581)), auto-resize and modal click blocking ([`091a4e6`](https://github.com/Ahaduzzamankhan/pdm/commit/091a4e6)), immediate collapse/expand updates ([`8b62d81`](https://github.com/Ahaduzzamankhan/pdm/commit/8b62d81)), and clippy/type-inference cleanup ([`acde465`](https://github.com/Ahaduzzamankhan/pdm/commit/acde465), [`2728dd1`](https://github.com/Ahaduzzamankhan/pdm/commit/2728dd1)).
- Blocked IPv6 loopback hosts in automatic-fetch guard ([`72ccc8d`](https://github.com/Ahaduzzamankhan/pdm/commit/72ccc8d)).
- Retried inbox writes and isolated MCP test directories ([`141bf9c`](https://github.com/Ahaduzzamankhan/pdm/commit/141bf9c)), seeded empty DB in MCP list test ([`bb6df27`](https://github.com/Ahaduzzamankhan/pdm/commit/bb6df27)), formatted MCP test arguments ([`859cc9f`](https://github.com/Ahaduzzamankhan/pdm/commit/859cc9f)), and moved CLI tests to EOF in `main.rs` for clippy ([`b730706`](https://github.com/Ahaduzzamankhan/pdm/commit/b730706)).
- Allowed GitHub API in website CSP and cached release assets for download cards ([`a549c45`](https://github.com/Ahaduzzamankhan/pdm/commit/a549c45)).
- Fuzz workflow and lockfile hygiene ([`a894c5c`](https://github.com/Ahaduzzamankhan/pdm/commit/a894c5c), [`6d125f8`](https://github.com/Ahaduzzamankhan/pdm/commit/6d125f8), [`98ce938`](https://github.com/Ahaduzzamankhan/pdm/commit/98ce938)).
## [0.4.1] - 2026-12-16

### Fixed

- `pdm-cli` liveness check spawns `tasklist` with `CREATE_NO_WINDOW` like
  the app does, and both pid checks now match the pid as a whole output
  token instead of a substring (a pid could match inside another column).
- Pausing or removing a video download now aborts its yt-dlp subprocess
  (previously only cancel did); a respawned video task aborts its
  predecessor instead of orphaning it.
- Browser captures are only acknowledged after the inbox write succeeds,
  so a failed write no longer makes the extension cancel its download
  into the void; capture filenames gained a sequence suffix.
- Mirror requests no longer leak `Referer`, `Authorization`, or API-key
  headers (only `Cookie` was stripped), including probes of suggested
  third-party mirrors; mirrors must report a known matching size.
- FTP: percent-decoded CR/LF/NUL in paths/credentials can no longer
  inject control commands, PASV reply fields are range-checked instead
  of overflowing `u16`, and multiline replies are bounded.
- Segment table: a failed steal claim no longer orphans the slot, empty
  resources split to zero ranges, inverted/over-claimed persisted rows
  fail resume validation, and segment lengths cannot underflow.
- `unique_destination` also avoids names whose `.pdm-part` is in flight;
  long filenames are re-trimmed after truncation.
- Percent-decoding no longer slices strings at non-char boundaries.
- Probes report no total for 206 responses without a usable
  `Content-Range` instead of the 1-byte range length; HTTP/3 rejects a
  200 body for any non-trivial range request.
- Updater manifests must use plain asset filenames with non-zero size,
  and Windows setup execution requires the `-setup.exe` suffix.
- Settings normalize clears a relative download directory and requires
  the proxy to parse with a host (case-insensitive scheme).
- `pdm-core` filename sanitizer also strips bidi/format controls and
  caps length, matching the engine sanitizer.
- Automatic fetches to local/metadata hosts are blocked, and archive
  extraction rejects link members that could escape the output folder.
- Website responses carry Vercel security headers (CSP, nosniff, frame
  denial).

## [0.4.0] - 2026-12-16

### Added

- Dashboard is the default page with a live download overview; queued
  downloads count toward the Active section.
- Keyboard page shortcuts, initial dialog focus, and modal focus
  trapping: main-window actions stay gated while a dialog is open.
- Localization groundwork (i18n module and string plumbing).
- `pdm-cli` gains an MCP stdio server, so the same exe serves terminal
  commands and MCP clients.
- Release setups force-close a running PDM (Inno, MSI, DEB, RPM, PKG)
  and register `pdm-cli` on PATH.
- Linux video parity: static ffmpeg is provisioned on amd64/arm64.
- Animated sidebar collapse and theme fade on the 60 FPS vsync scroll
  loop; softened light theme (warm paper, no pure-white glare).
- Website: live CI/release/download badges, Discord community links,
  designed social-preview/OG assets, links pointed at
  pdmdesktop.vercel.app.

### Performance

- Progress-event CPU cut: lean snapshots, throttled UI forwarding,
  clone-free animator, opt-in segment loading (`include_segments`), no
  duplicate list sort in the header.
- Adaptive idle tick and saturating progress totals.

### Fixed

- Stuck video downloads: yt-dlp routing and merged-file adoption fixed,
  plus a yt-dlp stall watchdog.
- Dashboard nav bounce-back and the select-all handler after the header
  visible-indices change.
- Bidi control characters stripped from download filenames.
- Security hardening: strict redirect policy for updater and tool
  downloads, yt-dlp checksum verification, capped tool downloads,
  archive-member validation, hardened embedded-payload parsing, capped
  installer text responses.
- Setup script fixes across Inno/WiX (ForceClose sequencing,
  `SystemFolder` declaration, WPARAM typing, Pascal `Result` naming).

## [0.3.2] - 2026-12-15

### Added

- Complete animation system: smooth mouse-wheel scrolling (trackpads keep
  native momentum), smoothed download progress/speed display with
  completion pulses and row entrances, updater spinner/indeterminate
  states with smoothed progress, toast exit animations, settings section
  transitions, animated checkboxes and nav indicator. New Smooth scrolling
  setting; reduced motion snaps everything instantly.
- Windows MSI installer (`pdm-<version>-windows-<arch>.msi`, WiX v3,
  per-user) built by the release workflow alongside the Inno Setup
  installer and Authenticode-signed with the other Windows artifacts.
- Custom SVG icon set in pdm-ui (cloud download/upload, tray arrows,
  spinner arc) on top of the Lucide assets.
- Website redesign after the Scalar Astro template (announcement bar,
  centered hero, compatibility panel, dark CTA band) on the existing
  PDM color tokens, with a code-built app preview instead of screenshots.

### Performance

- Download checkpoints now write progress, status and the segment map in
  one SQLite transaction with a bulk segment upsert (a few statements
  instead of one statement per segment every two seconds).
- Reliability watchdog only loads active, queued and failed rows instead of
  every completed download and its segment map.
- Engine write buffers are 128 KiB per connection instead of 1 MiB, and the
  per-chunk stall watchdog reuses one timer.
- UI list sorting and search lowercase each field once, selection counts
  allocate nothing, and segment details are only copied while the details
  panel is open.
- Looping pulse dots and indeterminate bars render in small child views, so
  animation frames no longer rebuild the whole app view at 60 FPS.

### Fixed

- Android: the foreground service always calls `startForeground` before it
  can stop, guards background-start restrictions, and the native engine is
  loaded off the main thread. This fixes the force-stop crash.
- Selection Clear button now uses the shared Button control and reliably
  clears checked rows, focus and the context menu. The search clear button
  also resets its scroll position.
- Scroll shaking in lists and panels fixed: trackpad deltas are no longer
  intercepted, wheel-event clock resets removed, and controllers reconcile
  with GPUI's own scroll clamping. Wheel events no longer bleed from
  dialogs to the main window underneath.
- Settings/Batch dialogs no longer overflow their card (bounded flex
  height chain); Cancel/Save footer stays pinned and visible.
- Browser panel now reports "Host missing" when pdm-native-host is absent
  next to pdm.exe instead of a permanent "Needs repair", and no longer
  rewrites registration when running from a temporary folder.
- Android releases no longer become GitHub's "Latest" release (which hid
  the desktop binaries on the website and confused the updater); the
  website also falls back to the newest release carrying desktop builds.
- Website CSS/JS/images now load correctly on Vercel (root base instead of
  the GitHub Pages `/pdm` prefix).
- Release signing handles self-signed test certificates explicitly
  (runner-local trust for verification, honestly labelled in
  signing-status.json), and a dispatch naming a nonexistent tag now fails
  fast with a clear message.

## [0.3.1] - 2026-12-15

### Added

- Minimalist premium desktop redesign: neutral charcoal surfaces, thin
  borders, compact title bar, toolbar, sidebar, rows, dialogs, menus and
  notices.
- Automatic browser extension install. Settings → Browser → Install
  extension + host registers the native host and starts installed Chrome,
  Edge, Brave or Chromium with the bundled extension loaded.
- Manual extension fallback. When PDM cannot load the extension, it opens
  the website extension page for a manual download. Settings also has a
  Manual install (website) button.
- Batch URL intake, clipboard link detection, download rules, profiles,
  bandwidth schedules, smart media routing and reliability recovery.

### Fixed

- Search clear button clears the text and keeps focus.
- Selected-row Clear button clears the selection and closes details.
- Android Gradle build resolves the React Native Gradle plugin.

### Android

- PDM for Android 0.0.1 release APKs (arm64-v8a, armeabi-v7a, x86_64 and
  universal).

## [0.2.6] - 2026-12-12

### Added

- Torrent files and all protocol schemes in the Add flow: local
  `.torrent` files, `magnet:` links and `torrent:` sources now route
  through the BitTorrent adapter end to end (probe, queue, resume).
- SupportKori support widget on the website and a GitHub Sponsor
  button linking to the author's support page.
- `AGENT.md` — complete architecture/API context for contributors and
  AI agents, plus a launch copy pack in `docs/launch-copy.md`.

### Fixed

- Torrent scheme detection: `magnet:`, `torrent:` and local
  `.torrent` files (`file:` URLs) are identified consistently across
  the app, engine and CLI.
- GitHub Sponsor button displays correctly (ASCII-only
  `FUNDING.yml`).

### Website

- Restyled after zed.dev with dedicated pages (features, download,
  changelog, blog, CLI, security, privacy, terms, license), an
  all-variants downloads grid with correct Windows architecture
  delivery, and tighter spacing throughout.

### Internal

- Repo tooling configs: allowlist `.gitignore`, `.gitattributes`,
  `.editorconfig`, `rustfmt.toml`, `tombi.toml`, `.cargo/config.toml`.

## [0.2.5] - 2026-12-12

### Fixed

- "Open folder" now reveals the downloaded file in its own folder, also
  when the saved path is stale. "Open file" finds the file again in the
  current download folder and repairs the saved path before opening it.
- Input boxes accept a click again and focus the field. The value text is
  centered in the box instead of sitting on its lower edge.
- YouTube downloads use a bundled Deno runtime, so the full format list is
  available instead of only low resolutions. The probe shows the best
  quality and the approximate size, and the quality picker offers 1080p,
  1440p and 2160p.
- Removed the invalid merge-output-format value that made yt-dlp fail to
  merge video and audio.
- The details panel no longer covers the list columns, the settings number
  fields keep equal widths, and the Clear button clears the selection.
- Column captions in the download list now sit above their own columns
  instead of shifted right of them.
- The Clear button in the selection bar clears the selection again.
- Video downloads report the real size, speed and ETA while they run. The
  size no longer jumps when yt-dlp moves from the video to the audio
  stream, and the average speed works.
- Quit from the system tray closes PDM fully. No copy keeps running in the
  background.

## [0.2.3] - 2026-12-11

### Fixed

- YouTube/video downloads no longer leave separate video and audio
  fragments that players report as corrupt. ffmpeg extraction now uses the
  Windows bsdtar with a PowerShell fallback, the binary is checked before
  use, merged output is MP4, and leftover fragments are removed.
- Maximize/restore caption button works again on Windows.
- Open file / reveal in folder use an absolute path, so Explorer no longer
  opens a different folder.

## [0.2.2] - 2026-12-11

Changes since v0.2.1.

### Added

- Redesigned interface (from the new UI prototype): version chip and
  theme toggle in the title bar, `Ctrl+F` hint in search, engine telemetry
  popover, category pill and selection bar in the list header, working
  select-all checkbox, tinted status pills, category • domain meta line,
  relative "Added" times, Reset-filters empty state, Change-limit chip in
  the status bar, and quick-fill preset URLs in the Add dialog.
- Sidebar icon-rail collapse mode (icons remain, labels hide).
- New obsidian (dark) / daylight (light) themes with a blue primary,
  replacing the previous palettes.

### Changed

- Under the hood: migrated from gpui-kit to upstream gpui 0.2.2 with
  hand-written `pdm-ui` (button, text input, icons, theme) and `pdm-tray`
  crates. No premade component kit.
- Tray lifecycle: closing the window minimizes to the tray (downloads keep
  running, tray Quit exits, left-click shows the window).

### Fixed

- Minimize/close caption buttons (including minimize after maximize).
- SVG icon tinting: icons render in their intended colors in both themes
  instead of flat black/mono.
- Long text in input fields now scrolls inside the box instead of
  overflowing it.

## [0.2.1] - 2026-12-10

Changes since v0.2.0.

### Added

- **Browser extension capture** for Chrome, Edge and Firefox: send browser
  downloads to PDM automatically or via right-click ("Download with PDM"),
  including cookies/referer for login-walled links.
- **Dedicated `pdm-native-host` binary** shipped next to the app (browsers
  launch native hosts with no arguments, so the GUI binary could never
  answer).
- **Bundled extension**: the extension now ships inside the app. On first
  launch it is extracted to the app-data folder and the native host is
  auto-registered; Settings → Browser copies the folder path and opens your
  browser's extensions page for the unpacked load.
- **Legacy-download fallback**: if PDM cannot take a captured download, the
  browser download simply continues; if a captured download later fails in
  PDM, the extension restarts it as a browser download automatically.
- **Custom tray popup**: left-clicking the tray icon opens a small PDM-styled
  panel (live speed, active/queued/paused counts, Pause all / Resume all /
  Show PDM / Quit PDM). Closing the window (X, Alt+F4, or the titlebar close)
  always minimizes to the tray so downloads keep running; Quit from the tray
  is the exit. The native right-click menu remains as fallback.
- **Collapsible sidebar** (Ctrl/Cmd+B, list-header panel button, or the
  sidebar header button).
- **Fast-start downloads**: workers burst to the full connection count
  after the first throughput sample instead of ramping up one worker every
  few seconds; speed meter reports the measured 1-second rate directly.
- Website: rebuilt with Astro (structured components/content), Product Hunt
  launch popup, real app screenshots (dark/light), SEO meta/Open
  Graph/JSON-LD, FAQ section, `robots.txt` and `sitemap.xml`.
- Windows release installer: per-user Inno Setup build (portable zip and
  other platform packages unchanged).

### Changed

- Existing installs migrate to faster defaults (32 connections per file,
  64-connection total budget) via a one-time settings migration.
- Segment connections force HTTP/1.1 (HTTP/2 multiplexing collapsed
  per-connection throttling on some servers).
- Titlebar action buttons moved into the toolbar, Add download first.
- UI polish: consistent button radius, header alignment, search field and
  file icon sizes, status-bar typography.
- Idle efficiency: the UI repaints only when service events arrive (no
  more 8×/second idle re-renders), list rendering no longer deep-clones
  download data per frame, and the service runtime is capped at 4 worker
  threads.

### Fixed

- Pause accounting (bytes/flush on pause) and small-text blur from a theme
  font-size override.
- yt-dlp video downloads: no console window flashes on Windows
  (CREATE_NO_WINDOW), ffmpeg is auto-provisioned on first use when missing
  so merged video+audio formats download instead of failing, and progress
  updates stream live from piped output.
- Download search (filename/URL/destination) and the theme segmented
  control's selected state.
- Browser extension ID mismatch in the native-host allowlist (the pinned
  manifest key derives a different ID than the one that was registered, so
  Chrome always refused the connection).
- List layout squeeze when the details panel is open (Name column could
  collapse to one character per line); the list area now scrolls
  horizontally with a minimum content width, the Added column hides while
  details are open, and Destination/URL render as stacked copyable blocks.
- Download creation probe now sends captured headers, so cookie-walled
  links no longer fail with HTTP 404 at probe time.
- Worker-pool counter race (count incremented after spawn), burst-spawn
  churn risk, capture-failures file take race, and native-host registration
  check that ignored a deleted registry key.
- Extension injection: startup registration now also verifies the native-host
  manifest allows the pinned extension ID, so stale manifests from older
  builds are rewritten instead of silently blocking the browser connection;
  the extensions-page opener tries Chrome install locations before
  Edge/Brave/Firefox.

[Unreleased]: https://github.com/Ahaduzzamankhan/pdm/compare/v0.3.1...HEAD
[0.3.1]: https://github.com/Ahaduzzamankhan/pdm/compare/v0.2.6...v0.3.1
[0.2.6]: https://github.com/Ahaduzzamankhan/pdm/compare/v0.2.5...v0.2.6
[0.2.3]: https://github.com/Ahaduzzamankhan/pdm/compare/v0.2.2...v0.2.3
[0.2.2]: https://github.com/Ahaduzzamankhan/pdm/compare/v0.2.1...v0.2.2
[0.2.1]: https://github.com/Ahaduzzamankhan/pdm/compare/v0.2.0...v0.2.1
