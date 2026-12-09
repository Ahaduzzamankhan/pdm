//! Integrity verification: SHA-256 checksums always, Ed25519 signature
//! when the build embeds a trusted public key (`PDM_UPDATE_PUBKEY_HEX`)
//! and the release manifest carries a signature.

use std::io::Read;
use std::path::Path;

use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use sha2::{Digest, Sha256};

use super::manifest::{self, ReleaseManifest};
use super::{Result, UpdateError};

pub fn sha256_of_file(path: &Path) -> Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex_encode(&hasher.finalize()))
}

pub fn verify_sha256(path: &Path, expected: &str) -> Result<()> {
    let actual = sha256_of_file(path)?;
    if actual.eq_ignore_ascii_case(expected) {
        Ok(())
    } else {
        Err(UpdateError::ChecksumMismatch {
            expected: expected.to_ascii_lowercase(),
            actual,
        })
    }
}

/// Verify the manifest signature against the build-configured trusted key.
/// Builds without a configured key accept unsigned manifests (integrity
/// then relies on HTTPS + SHA-256 from the same release) but reject signed
/// manifests they cannot authenticate.
pub fn verify_signature(manifest: &ReleaseManifest) -> Result<()> {
    let payload = manifest::signing_payload(manifest);
    match option_env!("PDM_UPDATE_PUBKEY_HEX") {
        None => {
            if manifest.signature.is_some() {
                return Err(UpdateError::Signature(
                    "manifest is signed but this build has no trusted update key configured"
                        .to_string(),
                ));
            }
            Ok(())
        }
        Some(public_key_hex) => {
            let Some(signature_hex) = &manifest.signature else {
                return Err(UpdateError::Signature(
                    "manifest is unsigned but this build requires signed updates".to_string(),
                ));
            };
            verify_signature_with_key(&payload, signature_hex, public_key_hex)
        }
    }
}

pub fn verify_signature_with_key(
    payload: &str,
    signature_hex: &str,
    public_key_hex: &str,
) -> Result<()> {
    let key_bytes = hex_decode(public_key_hex)
        .map_err(|err| UpdateError::Signature(format!("invalid trusted key: {err}")))?;
    let key_array: [u8; 32] = key_bytes
        .as_slice()
        .try_into()
        .map_err(|_| UpdateError::Signature("trusted key must be 32 bytes".to_string()))?;
    let verifying_key = VerifyingKey::from_bytes(&key_array)
        .map_err(|err| UpdateError::Signature(err.to_string()))?;
    let signature_bytes = hex_decode(signature_hex)
        .map_err(|err| UpdateError::Signature(format!("invalid signature encoding: {err}")))?;
    let signature_array: [u8; 64] = signature_bytes
        .as_slice()
        .try_into()
        .map_err(|_| UpdateError::Signature("signature must be 64 bytes".to_string()))?;
    let signature = Signature::from_bytes(&signature_array);
    verifying_key
        .verify(payload.as_bytes(), &signature)
        .map_err(|err| UpdateError::Signature(err.to_string()))
}

pub fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

pub fn hex_decode(value: &str) -> std::result::Result<Vec<u8>, String> {
    let value = value.trim();
    if !value.len().is_multiple_of(2) {
        return Err("odd-length hex string".to_string());
    }
    let mut out = Vec::with_capacity(value.len() / 2);
    let bytes = value.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let hi = hex_value(bytes[i])?;
        let lo = hex_value(bytes[i + 1])?;
        out.push((hi << 4) | lo);
        i += 2;
    }
    Ok(out)
}

fn hex_value(byte: u8) -> std::result::Result<u8, String> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => Err("invalid hex character".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    fn write_temp(name: &str, contents: &[u8]) -> std::path::PathBuf {
        let path =
            std::env::temp_dir().join(format!("pdm-updater-test-{name}-{}", std::process::id()));
        std::fs::write(&path, contents).expect("write temp file");
        path
    }

    #[test]
    fn sha256_matches_known_vector() {
        let path = write_temp("abc", b"abc");
        // SHA-256("abc") from FIPS 180-4 examples.
        let expected = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(sha256_of_file(&path).unwrap(), expected);
        assert!(verify_sha256(&path, &expected.to_uppercase()).is_ok());
        assert!(matches!(
            verify_sha256(&path, &"0".repeat(64)),
            Err(UpdateError::ChecksumMismatch { .. })
        ));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn signature_round_trip_and_tamper_detection() {
        let signing = SigningKey::from_bytes(&[7u8; 32]);
        let public_hex = hex_encode(&signing.verifying_key().to_bytes());
        let payload = "pdm-0.2.0-linux-x86_64 abc 123\n";
        let signature_hex = hex_encode(&signing.sign(payload.as_bytes()).to_bytes());
        assert!(verify_signature_with_key(payload, &signature_hex, &public_hex).is_ok());
        // Tampered payload must fail.
        assert!(verify_signature_with_key("tampered", &signature_hex, &public_hex).is_err());
        // Wrong key must fail.
        let other = SigningKey::from_bytes(&[9u8; 32]);
        let other_hex = hex_encode(&other.verifying_key().to_bytes());
        assert!(verify_signature_with_key(payload, &signature_hex, &other_hex).is_err());
    }

    #[test]
    fn hex_round_trip_and_rejects_garbage() {
        assert_eq!(hex_decode("00ff10").unwrap(), vec![0, 255, 16]);
        assert!(hex_decode("zz").is_err());
        assert!(hex_decode("abc").is_err());
    }
}
