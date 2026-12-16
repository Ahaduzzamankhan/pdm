//! Asset streaming download to staging: .part first, atomic rename only
//! on completion (no plausible partials).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use futures_util::StreamExt;
use tokio::io::AsyncWriteExt;

use super::{Result, UpdateError};

const CHUNK_TIMEOUT: Duration = Duration::from_secs(30);

/// Download url→dest with (downloaded,total) progress (total 0 unknown);
/// cancel checked pre-request/between chunks.
pub async fn download<F>(
    url: &str,
    dest: &Path,
    max_bytes: u64,
    cancel: &AtomicBool,
    mut on_progress: F,
) -> Result<PathBuf>
where
    F: FnMut(u64, u64),
{
    if cancel.load(Ordering::Relaxed) {
        return Err(UpdateError::Cancelled);
    }
    if !url.starts_with("https://") {
        return Err(UpdateError::InvalidManifest(
            "update asset URL is not HTTPS".to_string(),
        ));
    }
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }

    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .redirect(pdm_network::redirect_policy(10))
        .user_agent("PDM-Updater")
        .build()
        .map_err(|err| UpdateError::Network(err.to_string()))?;
    let response = client
        .get(url)
        .header("User-Agent", "PDM-Updater")
        .send()
        .await
        .map_err(|err| UpdateError::Network(err.to_string()))?;
    if !response.status().is_success() {
        return Err(UpdateError::Http(response.status().as_u16()));
    }
    let total = response.content_length().unwrap_or(0);
    if max_bytes > 0 && total > max_bytes {
        return Err(UpdateError::InvalidManifest(
            "update asset exceeds manifest size".to_string(),
        ));
    }

    let part_path = {
        let mut name = dest
            .file_name()
            .map(|value| value.to_string_lossy().into_owned())
            .unwrap_or_else(|| "update".to_string());
        name.push_str(".part");
        dest.with_file_name(name)
    };

    let result = download_to_part(
        response,
        &part_path,
        total,
        max_bytes,
        cancel,
        &mut on_progress,
    )
    .await;
    match result {
        Ok(()) => {
            if dest.exists() {
                let _ = tokio::fs::remove_file(dest).await;
            }
            tokio::fs::rename(&part_path, dest).await?;
            Ok(dest.to_path_buf())
        }
        Err(err) => {
            let _ = tokio::fs::remove_file(&part_path).await;
            Err(err)
        }
    }
}

async fn download_to_part<F>(
    response: reqwest::Response,
    part_path: &Path,
    total: u64,
    max_bytes: u64,
    cancel: &AtomicBool,
    on_progress: &mut F,
) -> Result<()>
where
    F: FnMut(u64, u64),
{
    let mut file = tokio::fs::File::create(part_path).await?;
    let mut stream = response.bytes_stream();
    let mut downloaded: u64 = 0;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(UpdateError::Cancelled);
        }
        let chunk = match tokio::time::timeout(CHUNK_TIMEOUT, stream.next()).await {
            Ok(Some(chunk)) => chunk,
            Ok(None) => break,
            Err(_) => {
                return Err(UpdateError::Network(
                    "timed out waiting for update data".to_string(),
                ));
            }
        };
        let chunk = chunk.map_err(|err| UpdateError::Network(err.to_string()))?;
        if max_bytes > 0 && downloaded + chunk.len() as u64 > max_bytes {
            return Err(UpdateError::Network(
                "download exceeded expected asset size".to_string(),
            ));
        }
        file.write_all(&chunk).await?;
        downloaded += chunk.len() as u64;
        on_progress(downloaded, total);
    }
    file.flush().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    #[tokio::test]
    async fn cancelled_download_fails_before_any_request() {
        let cancel = AtomicBool::new(true);
        let dest = std::env::temp_dir().join("pdm-update-test-cancelled.bin");
        let result = download(
            "https://example.invalid/asset",
            &dest,
            1024,
            &cancel,
            |_, _| {},
        )
        .await;
        assert!(matches!(result, Err(UpdateError::Cancelled)));
    }

    #[tokio::test]
    async fn non_https_urls_are_rejected() {
        let cancel = AtomicBool::new(false);
        let dest = std::env::temp_dir().join("pdm-update-test-http.bin");
        let result = download(
            "http://example.invalid/asset",
            &dest,
            1024,
            &cancel,
            |_, _| {},
        )
        .await;
        assert!(matches!(result, Err(UpdateError::InvalidManifest(_))));
    }
}
