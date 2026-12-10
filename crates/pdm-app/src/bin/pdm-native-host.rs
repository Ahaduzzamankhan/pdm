//! Browser native-messaging host entry point.
//!
//! Browsers launch this binary directly (no CLI arguments) with the
//! length-prefixed JSON protocol on stdio. It must never print to stdout
//! outside the protocol, and it must never open a window — the GUI is a
//! separate binary (`pdm`) spawned on demand.

// GUI subsystem: browsers launch this host invisibly; a console
// subsystem binary would flash a black cmd window on every capture.
#![windows_subsystem = "windows"]

fn main() {
    std::process::exit(pdm_app::services::native_host::run_native_host());
}
