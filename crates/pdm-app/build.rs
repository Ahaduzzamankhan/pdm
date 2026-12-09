//! Embed the application icon into the Windows executable.
//!
//! On other platforms there is no build-time resource step: Linux uses the
//! runtime `WindowOptions::icon`, and macOS takes its icon from the app
//! bundle when one is produced.

#[cfg(windows)]
fn main() {
    println!("cargo:rerun-if-changed=assets/icons/icon.ico");
    if let Err(err) = winresource::WindowsResource::new()
        .set_icon("assets/icons/icon.ico")
        .compile()
    {
        eprintln!("warning: failed to embed Windows icon: {err}");
    }
}

#[cfg(not(windows))]
fn main() {}
