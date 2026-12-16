/**
 * Single source of truth for everything rendered on the landing page.
 * Edit copy here; components only handle markup/layout.
 */

export const SITE = {
  name: "PDM",
  productName: "PDM — Public Download Manager",
  tagline: "Public Download Manager",
  description:
    "PDM is a fast, native desktop download manager for Windows, Linux and macOS. Multi-connection downloads, resume, queues, speed limits and automatic updates.",
  ogDescription:
    "Fast native desktop download manager for Windows, Linux and macOS. Up to 32 parallel connections per file, resume, multi-mirror, stall watchdog, browser capture. Free and open source.",
  url: "https://ahaduzzamankhan.github.io/pdm/",
  repoUrl: "https://github.com/Ahaduzzamankhan/pdm",
  releasesUrl: "https://github.com/Ahaduzzamankhan/pdm/releases/latest",
  discordUrl: "https://discord.gg/6qgtqcX6BM",
  productHuntUrl: "https://www.producthunt.com/products/pdm?launch=pdm",
  version: "0.3.2",
  googleVerification: "co4eDeR_xoEHNPvgNxjqI43YikPYq_dEGciWQKcMcYw",
} as const;

export const NAV_LINKS = [
  { label: "Features", href: "/features" },
  { label: "Download", href: "/download" },
  { label: "Changelog", href: "/changelog" },
  { label: "Roadmap", href: "/roadmap" },
  { label: "Blog", href: "/blogs" },
  { label: "More", href: "/more" },
] as const;

export interface Feature {
  title: string;
  body: string;
  /** Inner SVG markup (paths/circles), stroke-based 24x24 line icon. */
  icon: string;
  /** Small flat UI mock shown on the showcase card (decorative). */
  visual: string;
}

/** Segment-map mock: done/on/pending blocks. */
const segBar = (done: number, on: number, total = 12): string =>
  '<i class="done"></i>'.repeat(done) +
  '<i class="on"></i>'.repeat(on) +
  '<i></i>'.repeat(Math.max(0, total - done - on));

const DOWNLOAD_ICON =
  '<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><path d="m7 10 5 5 5-5"/><path d="M12 15V3"/>';
const REFRESH_ICON =
  '<path d="M21 12a9 9 0 1 1-2.64-6.36"/><path d="M21 3v6h-6"/>';
const LAYERS_ICON =
  '<path d="m12 2 9 5-9 5-9-5 9-5Z"/><path d="m3 12 9 5 9-5"/><path d="m3 17 9 5 9-5"/>';
const COMPASS_ICON =
  '<circle cx="12" cy="12" r="10"/><path d="m12 6 3 4.5 2 1.5-1 2-4-2-4 2-1-2 2-1.5Z"/><path d="M12 12 12 14"/>';
const ZAP_ICON = '<path d="M13 2 3 14h7l-1 8 10-12h-7l1-8z"/>';
const SHIELD_ICON =
  '<path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"/><path d="m9 12 2 2 4-4"/>';
const TRAY_ICON =
  '<path d="M12 13v-8"/><path d="m8 9 4-4 4 4"/><path d="M3 17v2a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2v-2"/>';
const UPDATE_ICON =
  '<path d="M21 12a9 9 0 1 1-2.64-6.36"/><path d="M21 3v6h-6"/><path d="m9 12 2 2 4-4"/>';
const KEYBOARD_ICON =
  '<path d="M4 14.9A7.2 7.2 0 0 1 9.5 7h5A7.2 7.2 0 0 1 20 14.9"/><path d="m8.5 16 4 2.5 4-2.5"/><path d="M12 18.5v-14"/>';

export const FEATURES: Feature[] = [
  {
    title: "Multi-connection engine",
    icon: DOWNLOAD_ICON,
    visual: `<div class="fv-row"><span class="grow">ubuntu-24.04.iso · 32 connections</span><span class="fv-chip">18.4 MB/s</span></div><div class="fv-seg">${segBar(5, 4)}</div><div class="fv-row"><span>idle workers steal stalled tails</span></div>`,
    body: "Up to 32 parallel connections per file (64 shared across downloads), split into small segments that workers claim dynamically. When one segment crawls, idle workers steal its remaining tail instead of waiting — the download never ends parked on a single slow range. Servers without ranges get a single safe stream.",
  },
  {
    title: "Resume after anything",
    icon: REFRESH_ICON,
    visual: `<div class="fv-row"><span class="grow">rust-1.100.msi</span><span class="fv-chip ok">checkpoint saved</span></div><div class="fv-bar"><i style="width:64%"></i></div><div class="fv-row"><span>pause, crash or reboot — resume picks up exactly here</span></div>`,
    body: "Progress is checkpointed to SQLite with a full segment map. Pause, crash, or reboot — resume picks up byte-exactly where it left off, and partial data never masquerades as a finished file.",
  },
  {
    title: "Queue, schedule, budget",
    icon: LAYERS_ICON,
    visual: `<div class="fv-row"><span class="fv-dot"></span><span class="grow">downloading — 2 of 3 slots busy</span></div><div class="fv-row"><span class="fv-dot mut"></span><span class="grow">queued · starts 14:00</span><span class="fv-chip">budget 64</span></div>`,
    body: "A concurrency-limited queue with scheduled start times and a shared connection budget, so parallel downloads never oversubscribe your network.",
  },
  {
    title: "Mirror-aware downloads",
    icon: COMPASS_ICON,
    visual: `<div class="fv-row"><span class="grow">mirror-1.example</span><span>12 MB/s</span></div><div class="fv-row"><span class="grow">mirror-2.example</span><span class="fv-chip ok">least loaded · 18 MB/s</span></div><div class="fv-row"><span class="grow">mirror-3.example</span><span>9 MB/s</span></div>`,
    body: "Host the same file on several servers? Add mirror URLs and PDM verifies each one (size + ETag) before rotating segment requests to the least-loaded mirror — a throttled primary stops being the bottleneck.",
  },
  {
    title: "Stall watchdog & adaptive workers",
    icon: ZAP_ICON,
    visual: `<div class="fv-row"><span class="fv-dot ok"></span><span class="grow">segment 12 · flowing</span></div><div class="fv-row"><span class="fv-dot warn"></span><span class="grow">segment 7 · silent 10s — dropped, retrying via mirror 2</span></div>`,
    body: "Any connection silent for 10 seconds is dropped and its remainder retried — possibly from another mirror. When a segment becomes the long tail, PDM races a hedged duplicate request against it — identical bytes, first finisher wins — so one slow range never parks the whole download. Files are split into finer segments (about 8× the connection count) with idle workers stealing stalled tails, pooled connections are reused across segments without new handshakes, and the worker pool hill-climbs: it adds workers while throughput improves and backs off when the server pushes back.",
  },
  {
    title: "Speed limit & retries",
    icon: COMPASS_ICON,
    visual: `<div class="fv-bar"><i style="width:38%"></i></div><div class="fv-row"><span class="grow">global cap</span><span class="fv-chip">12.0 MB/s · shared bucket</span></div><div class="fv-row"><span>429/503 → Retry-After respected, backoff with jitter</span></div>`,
    body: "Optional global speed limit with a shared token bucket, exponential backoff with jitter for transient errors, and Retry-After handling for HTTP 429/503.",
  },
  {
    title: "Verified & safe files",
    icon: SHIELD_ICON,
    visual: `<div class="fv-row"><span class="fv-chip ok">SHA-256 ok</span><span class="grow">sidecar verified after completion</span></div><div class="fv-row"><span class="fv-chip ok">ranges checked</span><span class="grow">length verified before finish · never silently overwrites</span></div>`,
    body: "Strict range validation, content-length checks before finishing, and PDM never overwrites an existing file silently — a free name is chosen instead.",
  },
  {
    title: "Resume & recovery",
    icon: TRAY_ICON,
    visual: `<div class="fv-row"><span class="grow">Interrupted download — resumed automatically</span></div><div class="fv-row"><span class="fv-chip ok">partial file kept</span><span class="grow">work continues where it stopped</span></div><div class="fv-row"><span>quit or restart mid-download — nothing is lost</span></div>`,
    body: "Close or restart PDM mid-download and your place is kept: partial files stay on disk, and interrupted downloads resume exactly where they left off.",
  },
  {
    title: "Automatic updates",
    icon: UPDATE_ICON,
    visual: `<div class="fv-row"><span class="fv-chip ok">v0.2.1 — SHA-256 verified</span></div><div class="fv-row"><span class="grow">checks GitHub Releases daily</span><span>never auto-installs</span></div>`,
    body: "PDM checks GitHub Releases on startup (daily cache, never auto-installs). Updates are SHA-256 verified — and signature-verified when the release is signed — before anything is installed.",
  },
  {
    title: "Keyboard-first",
    icon: KEYBOARD_ICON,
    visual: `<div class="fv-row"><span><kbd>Ctrl+N</kbd> add</span><span><kbd>Ctrl+F</kbd> search</span><span><kbd>Ctrl+P</kbd> pause</span></div><div class="fv-row"><span>search, filters, sorting and multi-select built in</span></div>`,
    body: "Add, search, pause, remove and inspect without touching the mouse. Search, filters, sorting and multi-select with range selection are built in.",
  },
];

export const SHORTCUTS: { keys: string; action: string }[] = [
  { keys: "Ctrl+N", action: "Add download" },
  { keys: "Ctrl+F", action: "Search downloads" },
  { keys: "Ctrl+P", action: "Pause selected" },
  { keys: "Delete", action: "Remove selected (asks about deleting files)" },
  { keys: "Ctrl+A", action: "Select all visible" },
  { keys: "Ctrl+I", action: "Toggle details panel" },
  { keys: "Ctrl+,", action: "Settings" },
  { keys: "F5", action: "Refresh" },
  { keys: "Esc", action: "Close dialog / panel" },
];

export interface RequirementCard {
  os: string;
  items: string[];
}

export const REQUIREMENTS: RequirementCard[] = [
  {
    os: "Windows",
    items: [
      "Windows 10 or 11, 64-bit (x86_64)",
      "Installer (PDM-Setup-*.exe) or portable pdm-*.exe",
      "Per-user install, no admin rights required",
    ],
  },
  {
    os: "Linux",
    items: [
      "x86_64, Wayland or X11 desktop",
      "Single static binary — chmod +x and run",
      "Tray needs a StatusNotifier/AppIndicator host",
    ],
  },
  {
    os: "macOS",
    items: [
      "macOS 15 or newer",
      "Apple silicon (aarch64) or Intel (x86_64) builds",
      "Unsigned build — right-click → Open on first launch if needed",
    ],
  },
];

export const COMPARE_COLUMNS = [
  { key: "pdm", label: "PDM" },
  { key: "idm", label: "IDM" },
  { key: "abdm", label: "AB DM" },
  { key: "gopeed", label: "Gopeed" },
  { key: "xdm", label: "XDM" },
  { key: "motrix", label: "Motrix" },
  { key: "persepolis", label: "Persepolis" },
] as const;

export type CompareKey = (typeof COMPARE_COLUMNS)[number]["key"];

export interface CompareRow extends Record<CompareKey, string> {
  feature: string;
}

/** Top-10 rows from the full PDM-vs-competitors comparison. "Verify" =
 *  not confirmed when the comparison was written. */
export const COMPARISON: CompareRow[] = [
  { feature: "Open source", pdm: "Yes", idm: "No", abdm: "Yes", gopeed: "Yes", xdm: "Yes", motrix: "Yes", persepolis: "Yes" },
  { feature: "Price", pdm: "Free", idm: "Trial/paid", abdm: "Free", gopeed: "Free", xdm: "Free", motrix: "Free", persepolis: "Free" },
  { feature: "Cross-platform (Win/Linux/macOS)", pdm: "Yes", idm: "Windows only", abdm: "Yes", gopeed: "Yes", xdm: "Yes", motrix: "Yes", persepolis: "Yes" },
  { feature: "Multi-connection HTTP", pdm: "Yes", idm: "Yes", abdm: "Yes", gopeed: "Yes", xdm: "Yes", motrix: "Yes", persepolis: "Yes" },
  { feature: "Segment stealing", pdm: "Yes", idm: "Dynamic splitting", abdm: "Verify", gopeed: "Verify", xdm: "Verify", motrix: "aria2", persepolis: "aria2" },
  { feature: "Resume support", pdm: "Yes", idm: "Yes", abdm: "Yes", gopeed: "Yes", xdm: "Yes", motrix: "Yes", persepolis: "Yes" },
  { feature: "Mirror downloads", pdm: "Yes", idm: "Limited", abdm: "Verify", gopeed: "Verify", xdm: "Verify", motrix: "Yes (aria2)", persepolis: "Yes (aria2)" },
  { feature: "Browser extension", pdm: "Yes", idm: "Yes", abdm: "Yes", gopeed: "Yes", xdm: "Yes", motrix: "Yes", persepolis: "Yes" },
  { feature: "Automatic interception", pdm: "Yes", idm: "Yes", abdm: "Yes", gopeed: "Yes", xdm: "Yes", motrix: "Yes", persepolis: "Yes" },
  { feature: "Speed limiting", pdm: "Yes", idm: "Yes", abdm: "Verify", gopeed: "Yes", xdm: "Yes", motrix: "Yes", persepolis: "Yes" },
];

export const FAQ: { q: string; a: string }[] = [
  {
    q: "Is PDM free?",
    a: "Yes. PDM is free and open source under the MIT license — no account, no ads, no bundled offers. You download the installer or portable build from the official GitHub releases.",
  },
  {
    q: "Which platforms does PDM support?",
    a: "Windows 10/11 (64-bit), Linux (x86_64) and macOS 15 or newer (Apple silicon and Intel). Each download is a single native binary; there is nothing else to install.",
  },
  {
    q: "How is PDM different from my browser or IDM?",
    a: "Browsers download over a single connection; PDM opens up to 32 parallel connections per file, steals work from stalled segments, rotates across mirror servers, and detects stalled transfers automatically. Honest caveat: no download manager can beat your internet connection or a server's per-user speed cap — PDM wins where servers throttle per connection, segments stall, or mirrors exist.",
  },
  {
    q: "Can PDM resume interrupted downloads?",
    a: "Yes. Progress is saved continuously, so pausing, crashing or rebooting resumes byte-for-byte where the download stopped — provided the server supports resume (Range requests), which PDM checks automatically.",
  },
  {
    q: "Does PDM work with Chrome, Edge or Firefox?",
    a: "Yes. The bundled browser extension captures downloads into PDM, or you can right-click any link and choose “Download with PDM”. If PDM cannot take a download, the browser simply keeps it; if a captured download later fails in PDM, the extension restarts it in the browser automatically.",
  },
];
