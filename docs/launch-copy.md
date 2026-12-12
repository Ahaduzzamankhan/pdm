# PDM launch copy pack

Canonical copy for product listings (Hacker News, DevHunt, Peerlist,
Indie Hackers, AlternativeTo, SaaSHub, SourceForge, Fazier, MicroLaunch).
Keep facts in sync across sites; only titles/formatting differ per site.

## Universal fields

- **Name:** PDM — Public Download Manager
- **Tagline:** Fast, free, open-source download manager for Windows, Linux and macOS
- **Website:** https://ahaduzzamankhan.github.io/pdm/
- **Repository:** https://github.com/Ahaduzzamankhan/pdm
- **Releases:** https://github.com/Ahaduzzamankhan/pdm/releases/latest
- **License:** MIT
- **Platforms:** Windows 10/11 (x86_64 + ARM64), Linux (x86_64), macOS 15+ (Apple silicon + Intel)
- **Screenshot:** `docs/screenshot.png` in the repo; hero screenshot on the website

## One-liner

PDM splits files across up to 32 parallel connections, steals work from
stalled segments, rotates mirrors, and resumes byte-exact — in a single
native Rust + GPUI window. No account, no ads, no tracking.

## Short description (directories, ~160 chars)

Fast open-source download manager (Rust/GPUI) with 32-connection downloads,
segment stealing, exact resume, queues, mirrors, YouTube/FTP/SFTP/BitTorrent
support and a browser extension. Free for Windows, Linux and macOS.

## Long description

PDM is a fast, free and open-source download manager for Windows, Linux and
macOS, written in Rust with the GPUI framework — one small native binary, no
Electron, no account, no ads.

It downloads a file over up to 32 parallel connections, steals work from
stalled segments, rotates across mirror servers, and resumes byte-exact
after crashes or restarts (partial files are verified against saved segment
maps, so nothing is ever silently corrupted or overwritten). A stall
watchdog drops dead connections and retries instantly.

Beyond plain HTTP/HTTPS (with HTTP/3 via Alt-Svc), PDM speaks FTP, FTPS,
SFTP and BitTorrent, downloads video/audio with yt-dlp (ffmpeg is
provisioned automatically), captures browser downloads through a companion
extension + native host, and can be fully driven from the terminal with
`pdm-cli` (add/list/pause/resume/cancel/remove/settings/quit).

Everything runs locally: settings, queue and history live in one SQLite
database in the user data dir, updates are checksum-verified and never
install without confirmation.

## Feature bullets

- Up to 32 parallel connections per file with segment stealing + stall watchdog
- Byte-exact resume after crashes/restarts; partial files verified, never silent overwrites
- Multi-mirror downloads (least-loaded mirror wins), per-download speed limits
- HTTP/HTTPS + HTTP/3 (Alt-Svc), FTP/FTPS, SFTP, BitTorrent
- YouTube/video downloads via yt-dlp (auto-provisioned ffmpeg), audio MP3 extraction
- Browser extension (Chrome/Edge/Brave/Firefox) captures downloads into PDM with cookies/referer
- Queues, schedules, categories, bandwidth graph, SHA-256 verification
- `pdm-cli` — full terminal control (add/list/pause/resume/cancel/remove/settings/quit)
- Single-instance, system tray on Windows, saved window geometry
- MIT licensed, signed-checksum releases, portable builds available

## Tags / keywords

download-manager, rust, gpui, windows, macos, linux, open-source, yt-dlp,
ftp, sftp, bittorrent, http3, resume, internet-download-manager-alternative

## Per-site drafts

### Hacker News — Show HN
- **Title:** Show HN: PDM – an open-source download manager in Rust with 32 parallel connections
- **URL:** https://github.com/Ahaduzzamankhan/pdm
- **Text:**
  Hi HN, I built PDM, a download manager in Rust using GPUI (the framework
  from Zed). It splits a file across up to 32 connections, steals segments
  from stalled peers, rotates mirrors, and resumes byte-exact after crashes
  using saved segment maps. It also does FTP/SFTP/BitTorrent and YouTube
  downloads via yt-dlp, and ships a small terminal client (`pdm-cli`) that
  controls the running app. Everything is local (SQLite in the user data
  dir), MIT licensed, and updates are checksum-verified. I'd love feedback
  on the segment-stealing and resume design in particular.

### DevHunt / Peerlist / Fazier / MicroLaunch (launch boards)
- **Title:** PDM — fast open-source download manager for Windows, Linux, macOS
- **Pitch:** 32-connection downloads with segment stealing and byte-exact
  resume, in a single Rust/GPUI binary. YouTube, FTP/SFTP and BitTorrent
  included, plus a browser extension and a full CLI.

### Indie Hackers
- **Product name:** PDM (Public Download Manager)
- **Tagline:** I built a fast, free download manager in Rust. No Electron, no ads — just speed.
- **Description:** long description above, shortened to ~2 paragraphs.

### Dev.to (excluded for now)
- Skipped per owner selection.

### AlternativeTo
- **Application:** PDM
- **Description:** short description above.
- **License:** Open Source (MIT)
- **Platforms:** Windows, Linux, macOS
- **Alternatives to list under:** Internet Download Manager, Free Download Manager, JDownloader, EagleGet

### SaaSHub
- **Product:** PDM
- **Tagline:** Fast open-source download manager for Windows, Linux and macOS
- **Category:** Download Managers / Utilities
- **Description:** short description above.

### SourceForge
- **Project summary:** Fast, free, open-source download manager for Windows,
  Linux and macOS. 32 parallel connections, segment stealing, byte-exact
  resume, mirrors, YouTube/FTP/SFTP/BitTorrent support, browser extension
  and a full CLI. Written in Rust with GPUI.
- **License:** MIT License
