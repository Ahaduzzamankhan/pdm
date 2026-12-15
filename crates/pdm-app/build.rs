//! Embed app icon into Windows exe; Linux/macOS use runtime/bundle icons,
//! no build step.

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
