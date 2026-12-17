---
id: engine
name: Download engine
paths:
  - "crates/download-engine/**"
  - "crates/pdm-core/**"
  - "crates/pdm-protocol/**"
  - "crates/pdm-scheduler/**"
  - "crates/pdm-storage/**"
---

Review for download integrity, concurrency, and reliability:

- Segment plans must cover the file contiguously (no gaps/overlaps) for any
  total size and connection count, including zero, tiny, and
  near-`u64::MAX` totals. Flag overflow-prone arithmetic on byte counts;
  prefer checked/saturating math.
- Resume safety: persisted segment maps and etag/size validators must be
  verified before partial bytes are trusted; a size/etag mismatch must
  restart cleanly, never append blindly.
- Scheduler changes must preserve admission fairness, priority handling,
  and scheduled-time gating; unbounded concurrency is a defect.
- Mirror handling: probe and keep only mirrors whose size/etag match the
  primary; capture headers (cookies) go to the primary host only.
- Stall watchdog and retry/backoff changes must not spin, busy-loop, or
  resurrect cancelled downloads; cancellation must be prompt and final.
- Completion integrity: a download is complete only when verified bytes
  match the expected media/file; partials must never masquerade as finals.
- Deadlock/race review around shared engine state and event sinks; async
  tasks must be cancellable and not leak connections or file handles.
- This crate must stay GPUI-free and display-free (engine independence).
