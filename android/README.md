# PDM for Android

Kotlin + Jetpack Compose UI over the **shared Rust engine** — the same
`download-engine` crate family that powers the desktop app, exposed to
Kotlin through the `pdm-android-bridge` UniFFI crate.

## Build (CI only)

Nothing is built on a developer machine. Pushes touching `android/**` or
`crates/pdm-android-bridge/**` run `.github/workflows/android.yml`, which:

1. Cross-compiles the Rust bridge for `arm64-v8a`, `armeabi-v7a` and
   `x86_64` with cargo-ndk into `app/src/main/jniLibs/`. The app targets
   the latest Android (API 36), supports Android 9+ (API 28), and ships
   per-ABI split APKs plus a universal APK.
2. Generates the Kotlin UniFFI bindings from the host-built library into
   `app/build/generated/bindings/`.
3. Generates the Gradle wrapper and runs `:app:assembleDebug`.
4. Uploads `pdm-android-debug.apk` as a workflow artifact.

## Layout

- `app/src/main/java/com/pdm/android/MainActivity.kt` — entry point.
- `Screens.kt` — the six screens (Downloads, Add, Details, History,
  Settings, First run), ported from the HTML prototype.
- `PdmViewModel.kt` — list state; polls engine snapshots once a second.
- `bridge/RustBridge.kt` — thin typed wrapper over the generated UniFFI
  bindings (`uniffi.pdm_android_bridge`).
- `Model.kt`, `Theme.kt`, `UiCommon.kt` — models/formatting, PDM tokens
  (obsidian/daylight), shared components.

## Honest scope (start milestone)

- The download list starts **empty** — no sample data anywhere. Rows only
  appear when the user adds a download.
- Add → Download starts a **real** engine download into the app-specific
  folder; Pause/Cancel call the engine; Probe is the real engine probe.
- Folder picking (SAF), persisted resume, the foreground service, and
  transport protocols beyond what the engine facade already routes are
  later milestones — the UI says so instead of faking it.
