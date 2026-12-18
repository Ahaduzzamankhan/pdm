//! Release manifest: version/tag/prerelease/notes/assets(name,sha256,size,url),
//! optional Ed25519 signature over signing payload.

use serde::Deserialize;

use super::{Result, UpdateError};

#[derive(Debug, Clone, Deserialize)]
pub struct ReleaseManifest {
    pub version: String,
    pub tag: String,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub notes: Option<String>,
    pub assets: Vec<ManifestAsset>,
    #[serde(default)]
    pub signature: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ManifestAsset {
    pub name: String,
    pub sha256: String,
    pub size: u64,
    pub download_url: String,
}

pub fn parse(bytes: &[u8]) -> Result<ReleaseManifest> {
    let manifest: ReleaseManifest = serde_json::from_slice(bytes)
        .map_err(|err| UpdateError::InvalidManifest(err.to_string()))?;
    manifest.validate()?;
    Ok(manifest)
}

impl ReleaseManifest {
    pub fn validate(&self) -> Result<()> {
        parse_version(&self.version)?;
        if self.assets.is_empty() {
            return Err(UpdateError::InvalidManifest(
                "manifest contains no assets".to_string(),
            ));
        }
        for asset in &self.assets {
            if asset.name.trim().is_empty() {
                return Err(UpdateError::InvalidManifest(
                    "manifest contains an asset with an empty name".to_string(),
                ));
            }
            if asset.name.contains(['/', '\\', ':']) || asset.name == "." || asset.name == ".." {
                return Err(UpdateError::InvalidManifest(format!(
                    "asset name {:?} is not a plain file name",
                    asset.name
                )));
            }
            if asset.size == 0 {
                return Err(UpdateError::InvalidManifest(format!(
                    "asset {} has a zero size",
                    asset.name
                )));
            }
            if asset.sha256.len() != 64 || !asset.sha256.chars().all(|c| c.is_ascii_hexdigit()) {
                return Err(UpdateError::InvalidManifest(format!(
                    "asset {} has an invalid SHA-256 checksum",
                    asset.name
                )));
            }
            if !asset.download_url.starts_with("https://") {
                return Err(UpdateError::InvalidManifest(format!(
                    "asset {} does not use an HTTPS download URL",
                    asset.name
                )));
            }
        }
        Ok(())
    }
}

/// Parse a semver, tolerating a leading `v` (`v1.2.3` and `1.2.3`).
pub fn parse_version(value: &str) -> Result<semver::Version> {
    let trimmed = value.trim().trim_start_matches('v');
    semver::Version::parse(trimmed)
        .map_err(|err| UpdateError::InvalidManifest(format!("invalid version {value:?}: {err}")))
}

/// True when `latest` is a newer stable-or-prerelease semver than `current`.
/// Standard semver ordering applies (`1.0.0-beta.1 < 1.0.0`).
pub fn is_newer(current: &str, latest: &str) -> Result<bool> {
    Ok(parse_version(latest)? > parse_version(current)?)
}

/// Update channels ordered by maturity; alpha admits every tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateChannel {
    Alpha,
    Beta,
    Prerelease,
    Release,
}

impl UpdateChannel {
    pub fn from_setting(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "alpha" => Self::Alpha,
            "beta" => Self::Beta,
            "prerelease" => Self::Prerelease,
            _ => Self::Release,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Alpha => "alpha",
            Self::Beta => "beta",
            Self::Prerelease => "prerelease",
            Self::Release => "release",
        }
    }

    /// Lowest admitted tier rank (alpha admits all tiers).
    fn floor(self) -> u8 {
        match self {
            Self::Alpha => 0,
            Self::Beta => 1,
            Self::Prerelease => 2,
            Self::Release => 3,
        }
    }
}

/// Release tier from semver suffix; GitHub flag is the fallback.
pub fn release_tier(version: &str, prerelease_flag: bool) -> UpdateChannel {
    let suffix = parse_version(version)
        .map(|parsed| parsed.pre.as_str().to_ascii_lowercase())
        .unwrap_or_default();
    let head = suffix.split('.').next().unwrap_or("");
    match head {
        "alpha" | "dev" | "nightly" | "snapshot" => UpdateChannel::Alpha,
        "beta" => UpdateChannel::Beta,
        "" if prerelease_flag => UpdateChannel::Prerelease,
        "" => UpdateChannel::Release,
        _ => UpdateChannel::Prerelease,
    }
}

/// True when `channel` admits this release version/flag pair.
pub fn channel_admits(channel: UpdateChannel, version: &str, prerelease_flag: bool) -> bool {
    release_tier(version, prerelease_flag).floor() >= channel.floor()
}

/// Pick platform asset: prefer Windows setup, then bare OS/arch binaries.
pub fn select_asset<'a>(
    manifest: &'a ReleaseManifest,
    os: &str,
    arch: &str,
) -> Result<&'a ManifestAsset> {
    fn score(name: &str, os: &str, arch: &str) -> Option<i32> {
        let lower = name.to_ascii_lowercase();
        let os_token = os;
        if !lower.contains(os_token) {
            return None;
        }
        let mut score = 50;
        if lower.contains(arch) {
            score += 40;
        }
        if os == "windows" && lower.contains("setup") && lower.ends_with(".exe") {
            score += 10;
        }
        if lower.ends_with(".deb") || lower.ends_with(".dmg") {
            // Packaged installers win over bare binaries on Linux/macOS.
            score += 20;
        }
        Some(score)
    }

    manifest
        .assets
        .iter()
        .filter_map(|asset| score(&asset.name, os, arch).map(|s| (s, asset)))
        .max_by_key(|(s, _)| *s)
        .map(|(_, asset)| asset)
        .ok_or_else(|| UpdateError::NoAsset {
            os: os.to_string(),
            arch: arch.to_string(),
        })
}

/// Delta bundle (changed portable files only), if published for this OS/arch.
pub fn select_delta_asset<'a>(
    manifest: &'a ReleaseManifest,
    os: &str,
    arch: &str,
) -> Option<&'a ManifestAsset> {
    // Asset labels use arm64 where std ARCH reports aarch64 (Windows).
    let label = match (os, arch) {
        ("windows", "aarch64") => "arm64",
        _ => arch,
    };
    manifest.assets.iter().find(|asset| {
        let name = asset.name.to_ascii_lowercase();
        name.contains(os) && name.contains(label) && name.ends_with("-delta.zip")
    })
}

/// Signed payload: {name} {sha256} {size} lines sorted by name; workflow
/// signs, verifier rebuilds.
pub fn signing_payload(manifest: &ReleaseManifest) -> String {
    let mut assets: Vec<&ManifestAsset> = manifest.assets.iter().collect();
    assets.sort_by(|a, b| a.name.cmp(&b.name));
    let mut payload = String::new();
    for asset in assets {
        payload.push_str(&format!(
            "{} {} {}\n",
            asset.name,
            asset.sha256.to_ascii_lowercase(),
            asset.size
        ));
    }
    payload
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_manifest() -> ReleaseManifest {
        parse(
            br#"{
                "version": "0.2.0",
                "tag": "v0.2.0",
                "prerelease": false,
                "notes": "Bug fixes.",
                "assets": [
                    { "name": "pdm-0.2.0-windows-x86_64.exe", "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "size": 10, "download_url": "https://example.invalid/a.exe" },
                    { "name": "pdm-0.2.0-windows-x86_64-setup.exe", "sha256": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", "size": 11, "download_url": "https://example.invalid/setup.exe" },
                    { "name": "pdm-0.2.0-linux-x86_64", "sha256": "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc", "size": 12, "download_url": "https://example.invalid/linux" },
                    { "name": "pdm-0.2.0-macos-aarch64", "sha256": "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd", "size": 13, "download_url": "https://example.invalid/mac-arm" },
                    { "name": "pdm-0.2.0-macos-x86_64", "sha256": "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee", "size": 14, "download_url": "https://example.invalid/mac-intel" },
                    { "name": "pdm-0.2.0-linux-x86_64.deb", "sha256": "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff", "size": 15, "download_url": "https://example.invalid/linux-deb" },
                    { "name": "pdm-0.2.0-macos-aarch64.dmg", "sha256": "1111111111111111111111111111111111111111111111111111111111111111", "size": 16, "download_url": "https://example.invalid/mac-dmg" }
                ]
            }"#,
        )
        .expect("sample manifest parses")
    }

    #[test]
    fn version_comparison_is_semver() {
        assert!(is_newer("0.1.0", "0.2.0").unwrap());
        assert!(is_newer("v0.1.0", "v0.1.1").unwrap());
        assert!(is_newer("1.0.0-beta.1", "1.0.0").unwrap());
        assert!(!is_newer("0.2.0", "0.2.0").unwrap());
        assert!(!is_newer("0.3.0", "0.2.9").unwrap());
        assert!(is_newer("0.1.0", "0.2.0-rc.1").unwrap());
    }

    #[test]
    fn channel_admission_matrix() {
        assert!(channel_admits(UpdateChannel::Alpha, "0.5.0-alpha.1", true));
        assert!(!channel_admits(UpdateChannel::Beta, "0.5.0-alpha.1", true));
        assert!(channel_admits(UpdateChannel::Beta, "0.5.0-beta.2", true));
        assert!(!channel_admits(
            UpdateChannel::Prerelease,
            "0.5.0-beta.2",
            true
        ));
        assert!(channel_admits(
            UpdateChannel::Prerelease,
            "0.5.0-rc.1",
            true
        ));
        assert!(channel_admits(UpdateChannel::Release, "0.5.0", false));
        assert!(!channel_admits(UpdateChannel::Release, "0.5.0-rc.1", true));
        assert!(!channel_admits(UpdateChannel::Release, "0.5.0", true));
        assert!(channel_admits(UpdateChannel::Prerelease, "0.5.0", false));
        assert_eq!(UpdateChannel::from_setting("beta"), UpdateChannel::Beta);
        assert_eq!(UpdateChannel::from_setting("bogus"), UpdateChannel::Release);
        assert_eq!(UpdateChannel::Alpha.as_str(), "alpha");
    }

    #[test]
    fn delta_asset_selection_by_platform() {
        let mut manifest = sample_manifest();
        for name in [
            "pdm-0.3.0-windows-x86_64-delta.zip",
            "pdm-0.3.0-windows-arm64-delta.zip",
            "pdm-0.3.0-linux-x86_64-delta.zip",
            "pdm-0.3.0-macos-aarch64-delta.zip",
        ] {
            manifest.assets.push(ManifestAsset {
                name: name.to_string(),
                sha256: "c".repeat(64),
                size: 42,
                download_url: "https://example.invalid/delta.zip".to_string(),
            });
        }
        let win = select_delta_asset(&manifest, "windows", "x86_64").expect("win delta");
        assert!(win.name.contains("windows-x86_64"));
        let arm = select_delta_asset(&manifest, "windows", "aarch64").expect("arm delta");
        assert!(arm.name.contains("windows-arm64"), "{}", arm.name);
        let linux = select_delta_asset(&manifest, "linux", "x86_64").expect("linux delta");
        assert!(linux.name.contains("linux-x86_64"));
        let mac = select_delta_asset(&manifest, "macos", "aarch64").expect("mac delta");
        assert!(mac.name.contains("macos-aarch64"));
        assert!(select_delta_asset(&manifest, "macos", "x86_64").is_none());
        // Full setup still wins the primary asset selection.
        let primary = select_asset(&manifest, "windows", "x86_64").unwrap();
        assert!(primary.name.ends_with("-setup.exe"), "{}", primary.name);
    }

    #[test]
    fn invalid_versions_are_rejected() {
        assert!(parse_version("not-a-version").is_err());
        assert!(is_newer("0.1.0", "banana").is_err());
    }

    #[test]
    fn selects_platform_assets() {
        let manifest = sample_manifest();
        let win = select_asset(&manifest, "windows", "x86_64").unwrap();
        assert!(
            win.name.ends_with("-setup.exe"),
            "prefers the installer: {}",
            win.name
        );
        assert_eq!(
            select_asset(&manifest, "linux", "x86_64").unwrap().name,
            "pdm-0.2.0-linux-x86_64.deb"
        );
        assert_eq!(
            select_asset(&manifest, "macos", "aarch64").unwrap().name,
            "pdm-0.2.0-macos-aarch64.dmg"
        );
        assert_eq!(
            select_asset(&manifest, "macos", "x86_64").unwrap().name,
            "pdm-0.2.0-macos-x86_64"
        );
        assert!(matches!(
            select_asset(&manifest, "freebsd", "x86_64"),
            Err(UpdateError::NoAsset { .. })
        ));
    }

    #[test]
    fn manifest_validation_rejects_bad_metadata() {
        // Bad checksum length.
        let bad_sha = br#"{"version":"0.2.0","tag":"v0.2.0","assets":[{"name":"a.exe","sha256":"xyz","size":1,"download_url":"https://example.invalid/a"}]}"#;
        assert!(parse(bad_sha).is_err());
        // Non-HTTPS download URL.
        let http = br#"{"version":"0.2.0","tag":"v0.2.0","assets":[{"name":"a.exe","sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","size":1,"download_url":"http://example.invalid/a"}]}"#;
        assert!(parse(http).is_err());
        // Not JSON at all.
        assert!(parse(b"nope").is_err());
        // No assets.
        let empty = br#"{"version":"0.2.0","tag":"v0.2.0","assets":[]}"#;
        assert!(parse(empty).is_err());
        // Path traversal in an asset name must not escape staging.
        let traversal = br#"{"version":"0.2.0","tag":"v0.2.0","assets":[{"name":"../../evil.exe","sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","size":1,"download_url":"https://example.invalid/a"}]}"#;
        assert!(parse(traversal).is_err());
        // Zero size disables the download cap; reject it.
        let zero = br#"{"version":"0.2.0","tag":"v0.2.0","assets":[{"name":"a.exe","sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","size":0,"download_url":"https://example.invalid/a"}]}"#;
        assert!(parse(zero).is_err());
    }

    #[test]
    fn signing_payload_is_sorted_and_canonical() {
        let manifest = sample_manifest();
        let payload = signing_payload(&manifest);
        let lines: Vec<&str> = payload.lines().collect();
        assert_eq!(lines.len(), 7);
        let mut sorted = lines.to_vec();
        sorted.sort();
        assert_eq!(lines, sorted);
        assert!(lines[0].starts_with("pdm-0.2.0-linux-x86_64 cccc"));
    }
}
