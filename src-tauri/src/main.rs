// Hide the console window in release builds; keep it for dev diagnostics.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    pdm_lib::run();
}
