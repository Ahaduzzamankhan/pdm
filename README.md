<p align="center">
  <img src="readme-banner.png" alt="PDM — Public Download Manager" width="980">
</p>

# PDM — Public Download Manager

A fast, free desktop download manager for **Windows, Linux and macOS**.
PDM downloads files over many parallel connections, resumes exactly where it
stopped, and keeps everything in one compact window — no account, no ads,
no browser clutter.

<p align="center">
  <a href="https://github.com/Ahaduzzamankhan/pdm/actions/workflows/ci.yml">
    <img alt="CI workflow status" src="https://badgecrafts.vercel.app/api/v1/badge/github/workflow/Ahaduzzamankhan/pdm/ci.yml.svg?label=CI&amp;icon=circle-check">
  </a>
  <a href="https://github.com/Ahaduzzamankhan/pdm/releases/latest">
    <img alt="Latest release" src="https://badgecrafts.vercel.app/api/v1/badge/github/version/Ahaduzzamankhan/pdm.svg?label=release&amp;icon=tag&amp;color=%232563eb">
  </a>
  <a href="https://github.com/Ahaduzzamankhan/pdm/releases">
    <img alt="Release downloads" src="https://badgecrafts.vercel.app/api/v1/badge/github/downloads/Ahaduzzamankhan/pdm.svg?label=downloads&amp;icon=download&amp;color=%237c3aed">
  </a>
  <a href="https://pdmdesktop.vercel.app/">
    <img alt="Website: pdmdesktop.vercel.app" src="https://badgecrafts.vercel.app/api/v1/badge/custom.svg?label=website&amp;value=pdmdesktop.vercel.app&amp;icon=globe&amp;color=%230e7490">
  </a>
  <a href="https://discord.gg/6qgtqcX6BM">
    <img alt="Discord community" src="https://badgecrafts.vercel.app/api/v1/badge/discord/members/6qgtqcX6BM.svg?label=discord&amp;icon=message-circle&amp;color=%235865f2">
  </a>
  <a href="LICENSE">
    <img alt="License: MIT" src="https://badgecrafts.vercel.app/api/v1/badge/custom.svg?label=license&amp;value=MIT&amp;icon=scale&amp;color=%2315803d">
  </a>
  <img alt="Platforms: Windows, Linux, macOS" src="https://badgecrafts.vercel.app/api/v1/badge/custom.svg?label=platforms&amp;value=Windows%20%7C%20Linux%20%7C%20macOS&amp;icon=rocket&amp;color=%23dc2626">
  <img alt="Built with Rust" src="https://badgecrafts.vercel.app/api/v1/badge/custom.svg?label=built%20with&amp;value=Rust&amp;icon=code&amp;color=%23dea584&amp;valueTextColor=%231c1917">
</p>

## Download

Get the latest version from the
[**PDM download page**](https://pdmdesktop.vercel.app/)
or directly from
[**GitHub Releases**](https://github.com/Ahaduzzamankhan/pdm/releases/latest):

- **Windows:** `pdm-*-windows-x86_64-setup.exe` installer, `pdm-*-windows-x86_64.msi`, or the portable `pdm-*-windows-x86_64.exe`
- **Linux:** `pdm-*-linux-x86_64.deb` package (or the bare binary)
- **macOS:** `pdm-*-macos-aarch64.dmg` (Apple silicon) / `pdm-*-macos-x86_64.dmg` (Intel)

> ⚠️ **First-launch notes:** Windows builds are unsigned, so SmartScreen
> may warn on first launch. Every release carries `checksums.txt`
> (SHA-256) so you can verify your download before running it.
> On macOS the app is not notarized yet: **right-click the app → Open**
> (or *System Settings → Privacy & Security → Open Anyway*).

## Community

Questions, ideas and help: join the
[PDM Discord server](https://discord.gg/6qgtqcX6BM).

## Support the project

PDM is free and open source. If it saves you time, consider supporting
development (certificates, hosting, tools) on
[SupportKori](https://www.supportkori.com/ahaduzzaman) — bKash, Nagad,
Rocket and cards accepted.

## What PDM does

- **Fast downloads** — files are split across up to 32 parallel connections.
  If one segment crawls, idle workers steal its remaining bytes instead of
  waiting. Long stalls are detected and retried automatically.
- **Resume anything** — pause, crash, reboot: progress is saved continuously,
  and resuming continues byte-for-byte where you left off.
- **Queues & schedules** — run up to 16 downloads at once (configurable),
  queue the rest, or schedule a download to start later.
- **Mirror support** — if the same file lives on several servers, add the
  mirror URLs and PDM spreads segments across the fastest one.
- **Categories** — Videos, Music, Images, Programs and more are sorted
  automatically by file type.
- **Speed limit & retries** — cap bandwidth globally when you need to, and
  transient network errors are retried automatically.
- **Resume & recovery** — quit or restart mid-download and your place is
  kept: partial files stay on disk and interrupted downloads resume where
  they left off.
- **Batch downloads** — paste a list, import a `.txt`/`.csv` file, review the
  parsed links with duplicates and invalid entries marked, then add the ones
  you pick. Probes run three at a time, so a large list never floods a server.
- **Browser extension** — capture downloads from Chrome/Edge/Firefox straight
  into PDM (see below).
- **Automatic updates** — PDM checks for new releases on startup and only
  installs after you confirm; updates are checksum-verified before installing.

> Honest note: no download manager can beat your internet connection or a
> server's per-user speed cap. PDM wins where servers throttle *per
> connection*, a single segment stalls, or mirrors are available.

## Getting started

1. Install PDM (links above) and launch it.
2. Press **Ctrl+N** (⌘N on macOS) or click **Add download**.
3. Paste a download link — PDM checks the file name and size with the server.
4. Optional: set a file name, folder, mirror URLs, connection count,
   schedule, or start paused. Click **Add download**.

Downloads go to your system's **Downloads/PDM** folder by default
(changeable in Settings). Partial files use a `.pdm-part` suffix until
complete, and PDM never overwrites an existing file silently — it picks a
free name like `file (1).zip` instead.

## Browser extension

Send browser downloads to PDM instead of the browser's own downloader:

1. In PDM, open **Settings → Browser** and click **Install extension + host**.
   PDM registers the native host and starts installed Chrome, Edge, Brave or
   Chromium with the bundled extension loaded. Close the browser first if it
   is already open.
2. If PDM cannot load the extension automatically (a running browser,
   Firefox, or Chrome 137+), the extension page on the PDM website opens for
   a manual download. Unzip it and load the folder unpacked in your browser,
   or use **Manual install (website)** in Settings.
3. Click the PDM icon in the browser toolbar to confirm it says
   **PDM connected**.

Then either turn on **Capture browser downloads** in the popup (browser
downloads go straight to PDM), or right-click any link/video/image →
**Download with PDM**.

If PDM cannot take a download, your browser simply keeps it; if a
captured download later fails in PDM, the extension restarts it in the
browser automatically.

## Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| `Ctrl+N` | Add download |
| `Ctrl+F` | Search downloads |
| `Ctrl+P` | Pause selected |
| `Delete` | Remove selected |
| `Ctrl+A` | Select all visible |
| `Ctrl+I` | Show/hide details panel |
| `Ctrl+B` | Show/hide sidebar |
| `Ctrl+,` | Settings |
| `F5` | Refresh |
| `Esc` | Close dialog |

macOS: use `⌘` instead of `Ctrl` where shown.

## Tips

- **Slow download?** Open the download's details panel: *Ranges* shows whether
  the server allows parallel connections, and *Connections* shows how many are
  actually active. In Settings you can raise *Connections per file* (max 32)
  and the *Total connection budget*.
- **Download stuck at one speed in every app?** That's your line or the
  server's cap, not the manager.
- **Files everywhere?** Everything lands in `Downloads/PDM` (or your chosen
  folder), sorted into categories only inside the app — your folder stays tidy.

## Privacy

PDM runs 100% locally. Your downloads, queue and settings stay on your
machine (SQLite database in your per-user app data folder). The only network
requests are to the servers you download from and, if enabled, GitHub's
release API to check for updates.

## Links

- 🌐 Website: https://pdmdesktop.vercel.app/
- ⬇️ Download: https://github.com/Ahaduzzamankhan/pdm/releases/latest
- 🐛 Report a problem: https://github.com/Ahaduzzamankhan/pdm/issues

---

*For contributing, see [CONTRIBUTING.md](CONTRIBUTING.md). All builds, tests
and releases run in CI — see [docs/BUILD_AND_RELEASE.md](docs/BUILD_AND_RELEASE.md).*

MIT License.
