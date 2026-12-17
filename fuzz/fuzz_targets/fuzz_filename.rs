#![no_main]

use std::path::Path;

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let clean = download_engine::resume::sanitize_file_name(&text);
    assert!(!clean.is_empty());
    for ch in clean.chars() {
        assert!(!matches!(
            ch,
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'
        ));
        assert!((ch as u32) >= 0x20 && ch != '\u{7f}');
        assert!(!matches!(
            ch,
            '\u{200b}'..='\u{200f}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2066}'..='\u{2069}'
                | '\u{feff}'
        ));
    }
    let path = Path::new(text.as_ref());
    assert!(!download_engine::resume::file_name_of(path).is_empty());
    let _ = download_engine::resume::part_path(path);
});
