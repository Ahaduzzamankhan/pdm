# Launch kit (owner posting checklist)

Everything here is draft copy — posting requires the owner's own
accounts/logins. Nothing is posted automatically.

## Before posting

- [ ] Latest release published (tag `v0.9.0`+) with all platform assets
      and `checksums.txt`
- [ ] Record a 15–25s screen capture: start a download in the browser →
      captured in PDM → progress → completes (GIF, muted)
- [ ] Upload social preview: repo Settings → General → Social preview →
      use `website/og-image.png`
- [ ] Confirm https://pdmdesktop.vercel.app/ shows the new version

## Show HN draft

Title: `Show HN: PDM – fast open-source download manager (Rust/GPUI, MCP server for AI agents)`

Body draft:

> I built PDM because download managers either cost money or bundle ads.
> It's free/MIT, runs on Windows/Linux/macOS, and is a single native Rust
> binary (GPUI, no Electron).
>
> Highlights: up to 32 parallel connections with segment stealing and
> byte-exact resume after crashes, yt-dlp video downloads, a browser
> extension that hands downloads to PDM mid-flight, and a built-in MCP
> server so AI agents (Claude Code, Codex, OpenCode…) can queue and
> control downloads directly. Updates are checksum-verified and support
> delta downloads (changed files only) on Windows/Linux/macOS.
>
> Honest notes: builds are unsigned for now (SmartScreen/Gatekeeper
> warnings on first launch; SHA-256 checksums provided), and the system
> tray is Windows-only so far.
>
> https://github.com/Ahaduzzamankhan/pdm — feedback very welcome.

## Product Hunt draft

- Name: PDM — Public Download Manager
- Tagline: Fast, free download manager for Windows, Linux & macOS
- Description: Multi-connection downloads (32 parallel), byte-exact
  resume, scheduling, media/yt-dlp downloads, browser capture, and a
  built-in MCP server for AI agents. Free and open source (MIT), no
  ads, no accounts. Unsigned builds — checksums provided.
- First comment: what broke while building resume/segment stealing,
  and the MCP-for-agents experiment; ask for feedback.
- Gallery: screenshot-dark, a second light-theme shot, the 20s GIF,
  og-image as cover.

## Short social post

> PDM 0.9 is out: the free, open-source download manager for
> Windows/Linux/macOS (Rust + GPUI). 32-connection grabs, crash-proof
> resume, browser capture, and an MCP server your AI agent can drive.
> No ads, no accounts: https://pdmdesktop.vercel.app/

## Communities (genuine participation only)

- r/selfhosted, r/opensource, r/rust: lead with what it does and what
  you learned, link once, answer questions. Follow each sub's
  self-promotion rules.

## Timing

- Weekday mornings (EU/US overlap) tend to perform best; stagger
  posts across days instead of all at once, and reply to every comment
  on day one (GitHub Trending rewards sustained same-day activity).
