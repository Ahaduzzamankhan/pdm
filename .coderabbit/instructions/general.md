---
id: general
name: General engineering standards
---

PDM is a Rust/GPUI desktop download manager. `AGENT.md` (repo root) is the
authoritative architecture and rules document; `.coderabbit/instructions.md`
is the condensed review standard. Follow both.

- Idiomatic Rust, explicit error handling, no panics on untrusted input.
- Smallest correct change; no speculative abstractions or drive-by refactors.
- Evidence-backed defects only, with impact and minimal remediation.
  No style feedback that rustfmt/clippy already enforces.
- Preserve user data across upgrades; never overwrite completed files.
- Comments: max 20 words per block, no filler/history (AGENT.md §2.12).
- Engine crates never depend on GPUI/`pdm-app`; `pdm-app`/`pdm-ui` are
  CI-verified only (never request local builds of them).
- Security: parameterized SQL only; subprocesses via argument arrays;
  sanitize every network-derived file name; redact credentials in logs;
  update verification (SHA-256, signature when configured) never weakens.
- Performance: no needless cloning in progress/render hot paths, no
  blocking work on UI/async threads, near-zero idle CPU by design.
