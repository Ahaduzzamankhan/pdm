#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    if let Ok(url) = pdm_network::validate_url(text) {
        assert!(matches!(
            url.scheme(),
            "http" | "https" | "ftp" | "ftps" | "sftp" | "magnet" | "torrent"
        ));
        if url.scheme() != "magnet" {
            assert!(url.host_str().is_some());
        }
        let _ = pdm_network::is_blocked_automatic_host(&url);
        let _ = pdm_network::redirect_decision(&[], &url, 10);
    }
    let redacted = pdm_network::redact_url(text);
    assert!(redacted == "<invalid URL>" || url::Url::parse(&redacted).is_ok());
});
