# PDM for Android

React Native + TypeScript frontend over the **shared Rust engine** — the same
`download-engine` crate family that powers the desktop app. Kotlin is limited
to the platform layer (foreground service, notifications, storage and the
UniFFI bridge).

## Architecture

```
React Native screens (TypeScript)
        │  PdmEngine NativeModule (JSON + promises, batched events)
React Native Android app (Kotlin platform glue)
        │  UniFFI  (crates/pdm-android-bridge)
Shared Rust engine (download-engine, pdm-transport-*, pdm-core)
```

- `src/` — screens, components, navigation, theme, store and the typed
  `services/engine.ts` bridge. No download logic lives here.
- `android/app/src/main/java/com/pdm/android/engine/` — `PdmEngineHolder`
  (owns the one engine, the task list and persistence), `PdmDownloadService`
  (foreground service + notification) and `PdmEngineModule` (React Native
  module).
- `crates/pdm-android-bridge` — the UniFFI crate. Events arrive as
  `EngineObserver` callbacks on a Tokio thread; the holder batches them to one
  UI update per 250 ms.

## Background downloads

The engine lives in `PdmEngineHolder`, not in React Native. A foreground
service keeps the process alive while transfers run, so closing the screen or
the whole UI does not stop a download. Notifications show live progress and a
tap reopens the app.

## Build (CI only)

Nothing is built on a developer machine. Pushes touching `apps/android/**` or
the engine crates run `.github/workflows/android.yml`, which:

1. Installs the JavaScript dependencies and typechecks the UI (`tsc --noEmit`).
2. Cross-compiles the Rust bridge for `arm64-v8a`, `armeabi-v7a` and `x86_64`
   with cargo-ndk.
3. Generates the Kotlin UniFFI bindings from the host-built library.
4. Assembles `:app:assembleDebug` (per-ABI splits + universal APK) and uploads
   `pdm-android-debug-apk`.

## Scope

- Every task in the list comes from a real user action. There is no sample
  data.
- Protocols: HTTP/HTTPS, FTP, FTPS, SFTP, magnet links and `torrent:` URLs.
  The engine downloads the first file of a torrent.
- Downloads go to the app-specific external folder
  (`Android/data/com.pdm.android/files/Download`). Scoped storage means no
  broad storage permission is requested.
- Pause/resume keeps the bytes already on disk. After the process is killed a
  paused task restarts from zero, because the engine's in-memory segment map
  is gone; the UI says so.
- The Wi-Fi-only policy is checked when a transfer starts.
