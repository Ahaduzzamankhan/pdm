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
  server supports them and a single stream when it does not.
- Pause, resume and cancel. Partial data lives in a `<file>.pdm-part` file, so a
  pause never loses bytes.
- Crash recovery: downloads that were active when the app closed come back as
  paused and can be resumed.
- Retry with backoff for temporary network and server errors.
- Queue with a concurrency limit, plus scheduled start times.
- Global speed limit with a shared token bucket.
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
