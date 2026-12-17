---
id: ui
name: UI responsiveness and rendering
paths:
  - "crates/pdm-app/src/app/**"
  - "crates/pdm-ui/**"
  - "crates/installer-ui/**"
---

Review for responsiveness, rendering cost, and platform behavior:

- No blocking work (disk, network, subprocess waits) on the GPUI thread;
  long work belongs on the service thread with results via `UiEvent`.
- Rendering must stay clone-light: borrow DTOs by index, lease no
  per-frame allocations of download lists/segments, and repaint only when
  events arrive (idle CPU ≈ 0). Flag per-frame cloning in render paths.
- Animations must respect the reduced-motion setting and settle (no
  perpetual request-animation-frame loops); scroll handling must not
  busy-loop on idle.
- Virtualization/list changes must preserve selection and focus semantics
  (`checked_count` vs focused-row fallback are distinct concepts).
- Dialogs: modal focus gates must hold (background actions blocked while a
  dialog is open); initial focus goes to the safe choice.
- Cross-platform: custom titlebar drag/caption behavior per OS, tray
  differences (Windows native; Linux/macOS stub where close exits — never
  hide without a tray), and display clamping for saved window bounds.
- Theme tokens come from `pdm-ui::Theme` (obsidian/daylight); do not
  hardcode colors that break the light palette. Flat, quiet UI is the
  design baseline.
- `pdm-app`/`pdm-ui` are CI-verified only: verify via CI conclusions,
  never request local GPUI builds (AGENT.md §2.11).
