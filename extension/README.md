# PDM Browser Extension

Capture downloads from Chrome, Edge, Brave or Firefox straight into
[PDM](../README.md) instead of the browser's download manager.

## Setup (one time)

1. **Install the native host in PDM.** Open PDM → **Settings → Browser** →
   **Install browser host**. This registers `app.pdm.desktop` with your
   browsers (registry keys on Windows, JSON manifests on Linux/macOS)
   pointing at the running `pdm` binary.
2. **Install this extension, unpacked:**
   - Chrome / Edge / Brave: download `pdm-<version>-browser-extension.zip`
     from the [latest release](https://github.com/Ahaduzzamankhan/pdm/releases/latest),
     unzip it, open `chrome://extensions` (or `edge://extensions`), enable
     **Developer mode**, then **Load unpacked** and pick the unzipped folder.
   - Firefox: unzip, open `about:debugging` → **This Firefox** →
     **Load Temporary Add-on…** and pick `manifest.json` inside the folder
     (note: temporary add-ons are removed when Firefox closes; for a
     permanent install the extension needs to be signed by Mozilla).
3. Click the PDM toolbar icon — it should say **PDM connected**.

## What it does

- **Auto-capture (toggle in the popup, on by default):** when the browser
  starts a download, the extension cancels it and hands the URL — plus the
  page referrer and your cookies for that site, when permitted — to PDM,
  which queues the download immediately (starting PDM if needed).
- **Right-click → "Download with PDM":** send any link, video, audio or
  image to PDM without starting a browser download.
- **Site rules:** in the popup, pause auto-capture for the current site
  with one click. Other sites keep capturing, and right-click sending
  still works on the paused site.
- **Recent captures:** the popup lists the latest captures with host
  and time, and has a **Clear** button. The list stays local to the
  browser extension.
- **Popup:** toggle auto-capture, see connection status, open PDM, and
  **review page media before sending**: scan the current tab, filter by
  video/audio/images/files, tick exactly what you want (up to 50 items),
  then send the selection to PDM in one click.

Downloads are imported through the same engine as everything else —
multi-connection, resume, mirrors and the stall watchdog all apply.
Captured cookies are only sent to the original host, never to mirrors.

## Development

The extension is plain Manifest V3 (no build step): `manifest.json`,
`background.js` (service worker), `popup.html`/`popup.js`, `icons/`.
The pinned `key` in the manifest fixes the Chrome extension ID
(`gknaoeiegfefelnoiojnmmjejlafmiam`) so the native host allowlist in
`crates/pdm-app/src/services/native_host.rs` (`EXTENSION_ID`) stays valid.
If you regenerate the key, update both places together.
