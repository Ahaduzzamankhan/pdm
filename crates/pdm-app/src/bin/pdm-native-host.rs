//! Native-messaging host: browsers launch directly, length-prefixed JSON
//! on stdio; never stray stdout, never a window (GUI separate).

// GUI subsystem: invisible host launch; console subsystem would flash
// cmd window per capture.
#![windows_subsystem = "windows"]

fn main() {
    std::process::exit(pdm_app::services::native_host::run_native_host());
}
