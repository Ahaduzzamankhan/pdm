//! Facade checks for the protocol adapter layer.

use std::sync::Arc;

use pdm_core::Protocol;

use crate::{Engine, EngineConfig, NullSink};

#[test]
fn adapters_are_registered_at_startup() {
    let engine = Engine::new(EngineConfig::default(), Arc::new(NullSink)).expect("engine");
    for protocol in [
        Protocol::Http,
        Protocol::Ftp,
        Protocol::Ftps,
        Protocol::Sftp,
        Protocol::BitTorrent,
    ] {
        assert!(
            engine.supported_protocols().contains(&protocol),
            "{protocol:?} must have an adapter"
        );
    }
    assert!(engine.adapter_for_url("https://example.com/file").is_ok());
    assert!(engine.adapter_for_url("ftp://example.com/file").is_ok());
    assert!(engine.adapter_for_url("sftp://example.com/file").is_ok());
    assert!(engine.adapter_for_url("ftps://example.com/file").is_ok());
    assert!(engine
        .adapter_for_url("magnet:?xt=urn:btih:0000000000000000000000000000000000000000")
        .is_ok());
}
