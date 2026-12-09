# PDM — Public Download Manager

PDM is a cross-platform desktop download manager. It splits a file across
several HTTP connections, keeps partial data safe on disk, and resumes after
a pause or a crash. The interface is a dense, native desktop window built
with GPUI (Rust), not a web page in a frame.

> Status: early development (0.1.0). The core download path works, but expect
> changes to the database schema and the service surface.

## Features

- Multi-connection downloads over HTTP/HTTPS, using `Range` requests when the
  server supports them and exactly one stream when it does not.
- A total connection budget across all running downloads, so three parallel
  downloads cannot open three times the per-file maximum.
- Pause, resume and cancel. Partial data lives in a `<file>.pdm-part` file,
  so a pause never loses bytes.
- Crash recovery: downloads that were active when the app closed come back as
  paused and can be resumed.
- Retry with exponential backoff and jitter for temporary network and server
  errors, plus `Retry-After` support for HTTP 429 and 503.
- Queue with a concurrency limit, plus scheduled start times.
- Global speed limit with a shared token bucket.
- Strict response validation: a `206` must start and end at the planned
  offsets and match the recorded size. A `200` for a finite range is an error,
  never a write.
- Content-length checks before the part file is renamed to the final name.
- Never overwrites an existing file silently.
- SQLite storage for downloads, segments, queue, history, settings and
  categories.
- Search, filters, sorting, multi-select with range selection, a details
  panel with per-partition progress, and an Add URL dialog with server probe.
- Light and dark themes (system, light, or dark).
- Keyboard shortcuts: `Ctrl/Cmd+N` add download, `Ctrl/Cmd+F` search,
  `Ctrl/Cmd+,` settings, `Ctrl+P` pause, `Delete` remove, `Ctrl+A` select
  visible, `Ctrl+I` details, `F5` refresh, `Esc` close dialog.

## Architecture

| Layer        | Choice                                                        |
| ------------ | ------------------------------------------------------------- |
| Shell        | GPUI via [`gpui-kit`](https://crates.io/crates/gpui-kit) 0.13 |
| Backend      | Rust, Tokio, Reqwest, SQLx, Serde                             |
| Icons        | Lucide (bundled by GPUI Kit assets)                           |
| Storage      | SQLite (WAL)                                                  |

The download engine is a separate crate (`crates/download-engine`) with no
UI dependency, so it can be tested and reused on its own. The GPUI
application (`crates/pdm-app`) owns the window, a background service thread
(Tokio runtime owning the database, queue scheduler and engine), and a
channel-based command/event bridge: the view sends commands, the service
replies with snapshots, and engine progress events are coalesced into
repaints by a 120 ms timer drain before reaching the UI thread.

The window uses a custom-drawn GPUI title bar (dragging, double-click zoom,
and platform window controls) with the application icon from
`crates/pdm-app/assets/icons/`.

## Requirements

- Windows 10 or 11 (x86_64, MSVC toolchain), macOS 15+ (ARM64), or Linux
  (x86_64, Wayland or X11)
- Rust 1.100.1 or newer (GPUI Kit 0.13 requires it)
- On Linux, GPUI's build needs system development packages, for example on
  Ubuntu 24.04:

  ```bash
  sudo apt-get install gcc g++ clang pkg-config libfontconfig-dev \
    libwayland-dev libwebkit2gtk-4.1-dev libxkbcommon-x11-dev \
    libx11-xcb-dev libssl-dev libzstd-dev libasound2-dev \
    vulkan-validationlayers libvulkan1
  ```

## Getting started

```bash
cargo run -p pdm-app
```

Downloads default to your system's Downloads folder (`~/Downloads/PDM`)
and can be changed in Settings. Application data (SQLite database and
logs) lives in the platform data directory under `app.pdm.desktop`, the
same location used by earlier builds, so existing data is picked up.

## Build

```bash
cargo build --release -p pdm-app
```

The binary is written to `target/release/pdm` (`pdm.exe` on Windows).
GitHub Actions builds release artifacts for Windows x86_64, Linux x86_64
and macOS ARM64 on every push; see the workflow artifacts of a CI run.
The Windows job also builds an Inno Setup installer
(`installer/pdm.iss`, artifact `pdm-windows-setup`).

## Tests and checks

All checks run in CI (`.github/workflows/ci.yml`):

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo test --workspace
cargo clippy --workspace --all-targets
cargo build --release -p pdm-app
```

## Performance

`cargo run --release -p download-engine --bin bench` starts a local HTTP/1.1
server, downloads a 64 MiB file with 1, 2, 4, 8 and 16 connections, and
checks every byte. (See the engine crate for details; adaptive connection
control exists but is off by default because measured runs tied a fixed
count at best.)

## License

MIT
