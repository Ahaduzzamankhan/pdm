//! `pdm-installer` headless installer CLI (silent install/uninstall/verify).
//! The GPUI wizard binary (`installer-ui`) forwards CLI invocations here.

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(installer_runtime::run_cli(&args));
}
