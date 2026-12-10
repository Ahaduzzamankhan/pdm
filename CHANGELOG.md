# Changelog

All notable changes to PDM are documented here. This project follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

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

[Unreleased]: https://github.com/Ahaduzzamankhan/pdm/compare/v0.2.1...HEAD
[0.2.1]: https://github.com/Ahaduzzamankhan/pdm/compare/v0.2.0...v0.2.1
