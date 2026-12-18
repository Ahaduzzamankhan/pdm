//! GitHub Releases client: fetch the channel's newest release and manifest.

use std::collections::HashMap;
use std::time::Duration;

use serde::Deserialize;

use super::manifest::{ManifestAsset, ReleaseManifest, UpdateChannel};
use super::{REPO, Result, UpdateError, UpdateInfo, current_os_arch, current_version, manifest};

#[derive(Debug, Clone, Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    draft: bool,
    assets: Vec<GhAsset>,
}

#[derive(Debug, Clone, Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    #[allow(dead_code)]
    size: u64,
}

/// Payload of an available update (boxed in the enum to keep variants
/// similar in size).
#[derive(Debug, Clone)]
pub struct AvailableUpdate {
    pub manifest: ReleaseManifest,
    pub info: UpdateInfo,
}

/// Outcome of a version check.
#[derive(Debug, Clone)]
pub enum CheckOutcome {
    UpToDate { latest: String },
    Available(Box<AvailableUpdate>),
}

pub struct Checker {
    client: reqwest::Client,
}

impl Default for Checker {
    fn default() -> Self {
        Self::new()
    }
}

impl Checker {
    pub fn new() -> Self {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(20))
            .user_agent("PDM-Updater")
            .build()
            .unwrap_or_default();
        Self { client }
    }

    /// Fetch the newest release the stable channel admits.
    pub async fn check(&self) -> Result<CheckOutcome> {
        self.check_for(UpdateChannel::Release).await
    }

    /// Fetch the newest release `channel` admits; decide newer.
    pub async fn check_for(&self, channel: UpdateChannel) -> Result<CheckOutcome> {
        let manifest = self.fetch_manifest(channel).await?;
        if manifest.assets.is_empty()
            || !manifest::channel_admits(channel, &manifest.version, manifest.prerelease)
            || !manifest::is_newer(current_version(), &manifest.version)?
        {
            return Ok(CheckOutcome::UpToDate {
                latest: manifest.version.clone(),
            });
        }
        let (os, arch) = current_os_arch();
        let asset = manifest::select_asset(&manifest, os, arch)?.clone();
        let delta_asset = manifest::select_delta_asset(&manifest, os, arch).cloned();
        Ok(CheckOutcome::Available(Box::new(AvailableUpdate {
            info: UpdateInfo {
                version: manifest.version.clone(),
                tag: manifest.tag.clone(),
                notes: manifest.notes.clone().unwrap_or_default(),
                asset,
                delta_asset,
            },
            manifest,
        })))
    }

    /// Newest admitted release; stable channel keeps the /latest fast path.
    async fn fetch_candidate(&self, channel: UpdateChannel) -> Result<GhRelease> {
        let latest_url = format!("https://api.github.com/repos/{REPO}/releases/latest");
        if channel == UpdateChannel::Release {
            return self.fetch_release(&latest_url).await;
        }
        let list_url = format!("https://api.github.com/repos/{REPO}/releases?per_page=30");
        let releases = self.fetch_releases(&list_url).await?;
        let best = releases
            .into_iter()
            .filter(|release| !release.draft)
            .filter(|release| {
                manifest::channel_admits(channel, &release.tag_name, release.prerelease)
            })
            .filter_map(|release| {
                manifest::parse_version(&release.tag_name)
                    .ok()
                    .map(|version| (version, release))
            })
            .max_by_key(|(version, _)| version.clone());
        match best {
            Some((_, release)) => Ok(release),
            None => self.fetch_release(&latest_url).await,
        }
    }

    async fn fetch_manifest(&self, channel: UpdateChannel) -> Result<ReleaseManifest> {
        let release = self.fetch_candidate(channel).await?;

        // Preferred: the signed/checksummed manifest asset.
        if let Some(asset) = release
            .assets
            .iter()
            .find(|a| a.name == "update-manifest.json")
        {
            let bytes = self.fetch_bytes(&asset.browser_download_url).await?;
            return manifest::parse(&bytes);
        }

        // Fallback: derive the manifest from checksums.txt + release assets.
        if let Some(checksums_asset) = release.assets.iter().find(|a| a.name == "checksums.txt") {
            let text = self
                .fetch_bytes(&checksums_asset.browser_download_url)
                .await?;
            let text = String::from_utf8_lossy(&text);
            let checksums: HashMap<String, String> = text
                .lines()
                .filter_map(|line| {
                    let mut parts = line.split_whitespace();
                    let (hash, name) = (parts.next()?, parts.next()?);
                    Some((name.trim_start_matches('*').to_string(), hash.to_string()))
                })
                .collect();
            let version = release.tag_name.trim_start_matches('v').to_string();
            let assets: Vec<ManifestAsset> = release
                .assets
                .iter()
                .filter(|a| a.name != "checksums.txt" && a.name != "update-manifest.json")
                .map(|a| ManifestAsset {
                    name: a.name.clone(),
                    sha256: checksums.get(&a.name).cloned().unwrap_or_default(),
                    size: a.size,
                    download_url: a.browser_download_url.clone(),
                })
                .collect();
            let manifest = ReleaseManifest {
                version,
                tag: release.tag_name.clone(),
                prerelease: release.prerelease,
                notes: release.body.clone(),
                assets,
                signature: None,
            };
            // Assets without a checksum entry fail validation with a
            // precise message instead of being silently trusted.
            manifest.validate()?;
            return Ok(manifest);
        }

        // Pre-updater releases lack assets: report tag+empty list, treated
        // up-to-date not metadata error.
        Ok(ReleaseManifest {
            version: release.tag_name.trim_start_matches('v').to_string(),
            tag: release.tag_name.clone(),
            prerelease: release.prerelease,
            notes: release.body.clone(),
            assets: Vec::new(),
            signature: None,
        })
    }

    async fn fetch_release(&self, url: &str) -> Result<GhRelease> {
        self.fetch_json(url).await
    }

    async fn fetch_releases(&self, url: &str) -> Result<Vec<GhRelease>> {
        self.fetch_json(url).await
    }

    async fn fetch_json<T: serde::de::DeserializeOwned>(&self, url: &str) -> Result<T> {
        let response = self
            .client
            .get(url)
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", "PDM-Updater")
            .send()
            .await
            .map_err(|err| UpdateError::Network(err.to_string()))?;
        if !response.status().is_success() {
            return Err(UpdateError::Http(response.status().as_u16()));
        }
        let bytes = response
            .bytes()
            .await
            .map_err(|err| UpdateError::Network(err.to_string()))?;
        serde_json::from_slice(&bytes).map_err(|err| UpdateError::InvalidManifest(err.to_string()))
    }

    async fn fetch_bytes(&self, url: &str) -> Result<Vec<u8>> {
        let response = self
            .client
            .get(url)
            .header("User-Agent", "PDM-Updater")
            .send()
            .await
            .map_err(|err| UpdateError::Network(err.to_string()))?;
        if !response.status().is_success() {
            return Err(UpdateError::Http(response.status().as_u16()));
        }
        response
            .bytes()
            .await
            .map(|bytes| bytes.to_vec())
            .map_err(|err| UpdateError::Network(err.to_string()))
    }
}
