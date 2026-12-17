---
id: integrations
name: CLI, extension, Android integrations
paths:
  - "crates/pdm-cli/**"
  - "extension/**"
  - "apps/android/**"
---

Review for trust-boundary correctness at every local IPC surface:

- Treat CLI arguments, MCP tool arguments, inbox/command files, and
  native-host messages as untrusted input (same trust boundary as the
  browser extension). Validate schemes, bound sizes (message caps,
  URL-count caps), and fail closed with tool errors — never panic.
- `pdm-cli mcp`: tool results must satisfy strict MCP clients
  (`structuredContent` always an object); destructive tools
  (remove with file deletion) must be clearly guarded.
- Browser extension: never import restored/history downloads from a
  previous session; cancel the browser download only after PDM accepts
  the capture; grab-all only over real media/file links, deduplicated,
  max 50 items; DOM rendering of page-derived data via `textContent`
  only (no `innerHTML` with page data, no `eval`).
- Pinned identities must not drift: Chrome ID
  `gknaoeiegfefelnoiojnmmjejlafmiam`, Firefox `download@pdm.app`,
  native host `app.pdm.desktop` (AGENT.md §2.5).
- Android: Kotlin is only the platform layer (foreground service,
  notifications, storage, UniFFI bridge); download logic stays in Rust.
  Flag business logic leaking into Kotlin/TS, and any local-build
  instructions (Android is CI-only, AGENT.md §2.11).
- Capture hygiene: cookies/referer only to the primary host; never read
  cookies from browser profiles.
