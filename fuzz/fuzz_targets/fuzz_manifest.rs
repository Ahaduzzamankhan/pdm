#![no_main]

use std::path::Path;

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let _ = installer_core::manifest::is_safe_relative_path(&text);
    if let Ok(manifest) = serde_json::from_slice::<installer_core::Manifest>(data) {
        if manifest.validate().is_ok() {
            for file in &manifest.files {
                assert!(installer_core::manifest::is_safe_relative_path(&file.path));
                let joined = installer_core::join_relative(Path::new("base"), &file.path);
                assert!(joined.starts_with("base"));
            }
        }
    }
    let _ = installer_core::Manifest::from_json(&text);
});
