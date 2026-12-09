# PDM — Public Download Manager

PDM is a Windows-first desktop download manager. It splits a file across several
HTTP connections, keeps partial data safe on disk, and resumes after a pause or
a crash. The interface is a dense, native-looking desktop window, not a web page
in a frame.

Built with Rust, Tauri 2 and Svelte 5.

> Status: early development (0.1.0). The core download path works, but expect
> changes to the database schema and the IPC surface.

## Features

- Multi-connection downloads over HTTP/HTTPS, using `Range` requests when the
  server supports them and exactly one stream when it does not.
- Adaptive connection control exists in the engine, but it is off by default:
  every measured run tied a fixed count at best (see Performance).
- A total connection budget across all running downloads, so three parallel
  downloads cannot open three times the per-file maximum.
- Closing the window while a download runs keeps PDM in the system tray and
  the transfer going. The tray menu shows the window again or quits.
- Pause, resume and cancel. Partial data lives in a `<file>.pdm-part` file, so a
  pause never loses bytes.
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
- Search, filters, sorting, multi-select, resizable columns and a details panel
  with per-partition progress.
- Light and dark themes.

## Tech stack

| Layer      | Choice                                  |
| ---------- | --------------------------------------- |
| Shell      | Tauri 2 (WebView2 on Windows)           |
| Backend    | Rust, Tokio, Reqwest, SQLx, Serde       |
| Frontend   | Svelte 5, TypeScript, Vite              |
| Icons      | Lucide                                  |
| Storage    | SQLite (WAL)                            |

The download engine is a separate crate (`crates/download-engine`) with no Tauri
dependency, so it can be tested and reused on its own.

## Requirements

- Windows 10 or 11 with the WebView2 runtime (installed by default on Windows 11)
- Rust 1.80 or newer with the MSVC toolchain
- Visual Studio Build Tools with the C++ workload
- [Bun](https://bun.sh) 1.2 or newer

## Getting started

```bash
bun install
bun run tauri dev
```

To work on the interface alone, run the Vite dev server:

```bash
bun run dev
```

In a plain browser PDM uses a small mock backend (`src/services/mock.ts`) with
fake downloads, so layout work needs no Rust build. The real app always talks to
Rust.

## Build

```bash
bun run tauri build
```

Installers are written to:

- `target/release/bundle/nsis/PDM_<version>_x64-setup.exe`
- `target/release/bundle/msi/PDM_<version>_x64_en-US.msi`

## Tests and checks

```bash
cargo test --workspace     # engine and app unit tests
cargo check --workspace --all-targets
bun run check              # svelte-check
bun run build              # production frontend build
```

## Performance

`cargo run --release -p download-engine --bin bench` starts a local HTTP/1.1
server, downloads a 64 MiB file with 1, 2, 4, 8 and 16 connections, and checks
every byte. Measured on one Windows x64 machine over loopback:

```
Unthrottled loopback (fixed connections)
conns   time (s)   avg (MB/s)  peak (MB/s)  segments       ok
   1       1.04         61.3         62.3         1      yes
   2       1.06         60.1         61.3         2      yes
   4       1.05         61.1         62.3         4      yes
   8       1.06         60.3         61.4         8      yes
  16       1.29         49.8         63.2        16      yes

Per-connection cap ~14 MB/s (a link one socket cannot fill)
conns   time (s)   avg (MB/s)  peak (MB/s)  segments       ok
   1       5.16         12.4         15.9         1      yes
   2       2.06         31.1         32.2         2      yes
   4       1.03         61.9         63.0         4      yes
   8       1.07         60.0         61.0         8      yes
  16       1.30         49.3         63.1        16      yes
```

What the numbers say:

- On a fast loopback link the server, not the engine, is the limit: extra
  connections do not help, and 16 is slower than 4.
- When one socket cannot fill the link, going from 1 to 4 connections takes the
  transfer from 12.4 to 61.9 MB/s (about 5x). Above 4 there is nothing left.
- Buffering writes in 256 KiB blocks moved a single connection from 49.8 to
  61.3 MB/s and removed a false 248 MB/s speed spike.

### Adaptive connection control

`./target/release/bench compare` runs adaptive against fixed counts three times
each. The run uses 256 MiB (long enough for a few one-second control windows)
and a server that caps one socket near 14 MB/s:

```
mode          conns   cap      runs        min     median        max  workers
fixed             2     2         3       30.7       31.5       31.6        2
fixed             4     4         3       62.1       62.7       62.9        4
fixed             8     8         3      122.9      124.3      124.4        8
fixed            16    16         3      114.6      124.3      246.5       16
adaptive          8     8         3      111.6      124.4      124.4        8
adaptive          8    16         3       61.1      124.4      125.0        9
```

Every run verified byte for byte.

- Adaptive starting at 8 with no headroom (`cap 8`, what the app can ask for)
  is equal to fixed 8 in the median and never better: the controller has no
  spare worker to add, so it has nothing to decide.
- Adaptive with room to grow (`cap 16`) needed about three seconds per added
  worker, so it reached 9 workers, not 16, before the file was done. Its median
  is a tie and its worst run is half speed, because a probe that looks good for
  one second can cost more than it gains.
- Fixed 8 and fixed 16 have the same median, but 16 is far less predictable
  (114 to 246 MB/s). More connections do not make a link faster than it is.

Conclusion: the controller is off by default (`adaptive_connections: false` in
`src-tauri/src/services/session.rs`). It no longer has the old failure where
one retirement caused the next, but it has not shown a gain on this machine, so
it does not get to touch a user's download. The engine setting stays so a long
fast-link transfer can be measured again later.

These are local numbers. They do not measure the internet, and they are not a
comparison against another product.

## Project layout

```
crates/download-engine/   HTTP client, segment planning, resume, scheduler, workers
src-tauri/                Tauri app: commands, services, database, events
  src/commands/           IPC surface
  src/services/           session, queue, paths, logging
  src/database/           SQLx queries and schema
src/                      Svelte 5 interface
  components/             title bar, toolbar, sidebar, status bar, dialogs
  features/downloads/     table, details panel, column model
  stores/                 downloads, settings, UI state
  services/               typed API, events, formatting, mock backend
scripts/                  icon generation
crates/download-engine/tests/transfer.rs   server-backed transfer tests
```

## Data locations

- Database: `%APPDATA%\app.pdm.desktop\pdm.db`
- Logs: `%LOCALAPPDATA%\app.pdm.desktop\logs`
- Default download folder: `%USERPROFILE%\Downloads\PDM`

## Contributing

Read [CONTRIBUTING.md](CONTRIBUTING.md) before you open a pull request. This
project follows the [Contributor Covenant](CODE_OF_CONDUCT.md).

## Security

Please report vulnerabilities as described in [SECURITY.md](SECURITY.md).

## License

MIT. See [LICENSE](LICENSE).
