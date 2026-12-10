//! End-to-end transfer tests against a local HTTP/1.1 server.
//!
//! The server is deliberately small but honest: it honours or ignores `Range`
//! on purpose, so the fallback, validation and retry paths are exercised the
//! same way a real server would exercise them.

use std::net::SocketAddr;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use download_engine::{
    part_path, DownloadSnapshot, DownloadSpec, Engine, EngineConfig, NullSink, ResumeRecord,
};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

#[derive(Clone)]
struct ServerConfig {
    body: Arc<Vec<u8>>,
    ranges: bool,
    unknown_length: bool,
    redirect: bool,
    /// `(chunk size, delay)` per body chunk; makes a transfer slow enough to pause.
    throttle: Option<(usize, Duration)>,
    fail_first: usize,
    rate_limit_first: usize,
    unsatisfiable: bool,
    etag: &'static str,
}

impl ServerConfig {
    fn new(size: usize) -> Self {
        let mut body = Vec::with_capacity(size);
        for index in 0..size {
            body.push((index % 251) as u8);
        }
        Self {
            body: Arc::new(body),
            ranges: true,
            unknown_length: false,
            redirect: false,
            throttle: None,
            fail_first: 0,
            rate_limit_first: 0,
            unsatisfiable: false,
            etag: "\"v1\"",
        }
    }
}

struct TestServer {
    addr: SocketAddr,
    hits: Arc<AtomicUsize>,
}

impl TestServer {
    async fn start(config: ServerConfig) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let hits = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&hits);
        let config = Arc::new(config);
        tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    break;
                };
                let config = Arc::clone(&config);
                let counter = Arc::clone(&counter);
                tokio::spawn(async move {
                    let _ = handle(stream, &config, &counter).await;
                });
            }
        });
        Self { addr, hits }
    }

    fn url(&self) -> String {
        format!("http://{}/file", self.addr)
    }

    fn hits(&self) -> usize {
        self.hits.load(Ordering::SeqCst)
    }
}

fn parse_range(value: &str) -> Option<(u64, Option<u64>)> {
    let rest = value.trim().strip_prefix("bytes=")?;
    let (start, end) = rest.split_once('-')?;
    let start = start.trim().parse::<u64>().ok()?;
    let end = end.trim();
    let end = if end.is_empty() {
        None
    } else {
        Some(end.parse::<u64>().ok()?)
    };
    Some((start, end))
}

async fn write_head(
    stream: &mut TcpStream,
    status: u16,
    headers: &[(String, String)],
) -> std::io::Result<()> {
    let reason = match status {
        200 => "OK",
        206 => "Partial Content",
        302 => "Found",
        416 => "Range Not Satisfiable",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        _ => "Unknown",
    };
    let mut head = format!("HTTP/1.1 {status} {reason}\r\n");
    for (name, value) in headers {
        head.push_str(name);
        head.push_str(": ");
        head.push_str(value);
        head.push_str("\r\n");
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).await
}

async fn handle(
    mut stream: TcpStream,
    config: &ServerConfig,
    hits: &AtomicUsize,
) -> std::io::Result<()> {
    let mut buffer = [0u8; 8192];
    let mut request = Vec::new();
    loop {
        let read = stream.read(&mut buffer).await?;
        if read == 0 {
            return Ok(());
        }
        request.extend_from_slice(&buffer[..read]);
        if request.windows(4).any(|window| window == b"\r\n\r\n") || request.len() > 16_384 {
            break;
        }
    }

    let text = String::from_utf8_lossy(&request).into_owned();
    let mut lines = text.split("\r\n");
    let request_line = lines.next().unwrap_or("");
    let path = request_line
        .split_whitespace()
        .nth(1)
        .unwrap_or("/")
        .to_string();
    let mut range = None;
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("range") {
                range = parse_range(value.trim());
            }
        }
    }

    let hit = hits.fetch_add(1, Ordering::SeqCst) + 1;
    // The first request is the probe; fault injection starts with the transfer.
    let attempt = hit.saturating_sub(1);

    if config.redirect && path != "/file" {
        return write_head(&mut stream, 302, &[("Location".into(), "/file".into())]).await;
    }
    if attempt <= config.fail_first && attempt > 0 {
        return write_head(
            &mut stream,
            500,
            &[
                ("Content-Length".into(), "0".into()),
                ("Connection".into(), "close".into()),
            ],
        )
        .await;
    }
    if attempt > config.fail_first && attempt <= config.fail_first + config.rate_limit_first {
        return write_head(
            &mut stream,
            429,
            &[
                ("Retry-After".into(), "0".into()),
                ("Content-Length".into(), "0".into()),
                ("Connection".into(), "close".into()),
            ],
        )
        .await;
    }
    if config.unsatisfiable {
        return write_head(
            &mut stream,
            416,
            &[
                (
                    "Content-Range".into(),
                    format!("bytes */{}", config.body.len()),
                ),
                ("Content-Length".into(), "0".into()),
                ("Connection".into(), "close".into()),
            ],
        )
        .await;
    }

    let total = config.body.len() as u64;
    let mut status = 200;
    let mut headers = vec![
        ("ETag".to_string(), config.etag.to_string()),
        ("Connection".to_string(), "close".to_string()),
    ];
    if config.ranges {
        headers.push(("Accept-Ranges".to_string(), "bytes".to_string()));
    }

    let mut start = 0u64;
    let mut end = total.saturating_sub(1);
    if let Some((from, to)) = range.filter(|_| config.ranges) {
        if from >= total {
            return write_head(
                &mut stream,
                416,
                &[
                    ("Content-Range".into(), format!("bytes */{total}")),
                    ("Content-Length".into(), "0".into()),
                    ("Connection".into(), "close".into()),
                ],
            )
            .await;
        }
        start = from;
        end = to.unwrap_or(total - 1).min(total - 1);
        if end < start {
            return write_head(
                &mut stream,
                416,
                &[
                    ("Content-Range".into(), format!("bytes */{total}")),
                    ("Content-Length".into(), "0".into()),
                    ("Connection".into(), "close".into()),
                ],
            )
            .await;
        }
        status = 206;
        headers.push((
            "Content-Range".to_string(),
            format!("bytes {start}-{end}/{total}"),
        ));
    }

    let body = &config.body[start as usize..=end as usize];
    // A range response always carries a length; only a full response may hide it.
    if !config.unknown_length || status == 206 {
        headers.push(("Content-Length".to_string(), body.len().to_string()));
    }

    write_head(&mut stream, status, &headers).await?;
    match config.throttle {
        Some((chunk, delay)) => {
            for piece in body.chunks(chunk.max(1)) {
                stream.write_all(piece).await?;
                tokio::time::sleep(delay).await;
            }
        }
        None => stream.write_all(body).await?,
    }
    stream.flush().await
}

fn make_engine(connections: u32, adaptive: bool) -> Arc<Engine> {
    Engine::new(
        EngineConfig {
            default_connections: connections,
            adaptive_connections: adaptive,
            ..Default::default()
        },
        Arc::new(NullSink),
    )
    .expect("engine")
}

fn spec(id: &str, url: &str, destination: &Path, connections: u32) -> DownloadSpec {
    DownloadSpec {
        id: id.to_string(),
        url: url.to_string(),
        urls: Vec::new(),
        headers: Vec::new(),
        destination: destination.to_path_buf(),
        connections,
        speed_limit: None,
        max_retries: 5,
        resume: None,
    }
}

async fn wait_done(engine: &Arc<Engine>, id: &str) -> DownloadSnapshot {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let snapshot = engine.snapshot(id).expect("snapshot");
        if !snapshot.status.is_active() {
            return snapshot;
        }
        assert!(
            Instant::now() < deadline,
            "download {id} did not finish: {:?}",
            snapshot.status
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn assert_file(path: &Path, expected: &[u8]) {
    let actual = std::fs::read(path).expect("download exists");
    assert_eq!(actual.len(), expected.len(), "file length");
    assert!(actual.as_slice() == expected, "file content differs");
}

#[tokio::test]
async fn no_range_server_downloads_a_single_stream() {
    let mut config = ServerConfig::new(1024 * 1024);
    config.ranges = false;
    let server = TestServer::start(config.clone()).await;
    let engine = make_engine(8, false);
    let dir = TempDir::new().unwrap();
    let destination = dir.path().join("payload.bin");

    engine
        .start(spec("no-range", &server.url(), &destination, 8))
        .await
        .expect("start");
    let snapshot = wait_done(&engine, "no-range").await;

    assert_eq!(
        snapshot.status,
        download_engine::DownloadStatus::Completed,
        "{:?}",
        snapshot.error
    );
    assert!(!snapshot.supports_ranges);
    assert_eq!(
        snapshot.segments.len(),
        1,
        "a non-range server gets one stream"
    );
    assert_eq!(snapshot.downloaded_bytes, config.body.len() as u64);
    assert_file(&destination, &config.body);
    // The probe plus one stream request. More would mean wasted connections.
    assert!(
        server.hits() <= 3,
        "unexpected request count: {}",
        server.hits()
    );
}

#[tokio::test]
async fn range_server_splits_across_workers() {
    let mut config = ServerConfig::new(2 * 1024 * 1024);
    config.ranges = true;
    let server = TestServer::start(config.clone()).await;
    let engine = make_engine(4, false);
    let dir = TempDir::new().unwrap();
    let destination = dir.path().join("payload.bin");

    engine
        .start(spec("ranged", &server.url(), &destination, 4))
        .await
        .expect("start");
    let snapshot = wait_done(&engine, "ranged").await;

    assert_eq!(
        snapshot.status,
        download_engine::DownloadStatus::Completed,
        "{:?}",
        snapshot.error
    );
    assert!(snapshot.supports_ranges);
    assert!(snapshot.segments.len() >= 2, "expected parallel segments");
    assert_file(&destination, &config.body);
}

#[tokio::test]
async fn unknown_length_stream_completes() {
    let mut config = ServerConfig::new(512 * 1024);
    config.ranges = false;
    config.unknown_length = true;
    let server = TestServer::start(config.clone()).await;
    let engine = make_engine(4, false);
    let dir = TempDir::new().unwrap();
    let destination = dir.path().join("payload.bin");

    engine
        .start(spec("unknown", &server.url(), &destination, 4))
        .await
        .expect("start");
    let snapshot = wait_done(&engine, "unknown").await;

    assert_eq!(
        snapshot.status,
        download_engine::DownloadStatus::Completed,
        "{:?}",
        snapshot.error
    );
    assert_file(&destination, &config.body);
}

#[tokio::test]
async fn redirects_are_followed() {
    let mut config = ServerConfig::new(256 * 1024);
    config.redirect = true;
    let server = TestServer::start(config.clone()).await;
    let engine = make_engine(2, false);
    let dir = TempDir::new().unwrap();
    let destination = dir.path().join("payload.bin");

    engine
        .start(spec("redirect", &server.url(), &destination, 2))
        .await
        .expect("start");
    let snapshot = wait_done(&engine, "redirect").await;

    assert_eq!(
        snapshot.status,
        download_engine::DownloadStatus::Completed,
        "{:?}",
        snapshot.error
    );
    assert!(snapshot.final_url.ends_with("/file"));
    assert_file(&destination, &config.body);
}

#[tokio::test]
async fn throttling_is_retried_after_retry_after() {
    let mut config = ServerConfig::new(512 * 1024);
    config.rate_limit_first = 2;
    let server = TestServer::start(config.clone()).await;
    let engine = make_engine(2, false);
    let dir = TempDir::new().unwrap();
    let destination = dir.path().join("payload.bin");

    engine
        .start(spec("ratelimit", &server.url(), &destination, 2))
        .await
        .expect("start");
    let snapshot = wait_done(&engine, "ratelimit").await;

    assert_eq!(
        snapshot.status,
        download_engine::DownloadStatus::Completed,
        "{:?}",
        snapshot.error
    );
    assert!(
        server.hits() >= 4,
        "expected retries, saw {} requests",
        server.hits()
    );
    assert_file(&destination, &config.body);
}

#[tokio::test]
async fn temporary_server_errors_are_retried() {
    let mut config = ServerConfig::new(256 * 1024);
    config.fail_first = 2;
    let server = TestServer::start(config.clone()).await;
    let engine = make_engine(2, false);
    let dir = TempDir::new().unwrap();
    let destination = dir.path().join("payload.bin");

    engine
        .start(spec("flaky", &server.url(), &destination, 2))
        .await
        .expect("start");
    let snapshot = wait_done(&engine, "flaky").await;

    assert_eq!(
        snapshot.status,
        download_engine::DownloadStatus::Completed,
        "{:?}",
        snapshot.error
    );
    assert_file(&destination, &config.body);
}

#[tokio::test]
async fn unsatisfiable_range_fails_without_touching_the_file() {
    let mut config = ServerConfig::new(256 * 1024);
    config.unsatisfiable = true;
    let server = TestServer::start(config.clone()).await;
    let engine = make_engine(4, false);
    let dir = TempDir::new().unwrap();
    let destination = dir.path().join("payload.bin");

    engine
        .start(spec("range416", &server.url(), &destination, 4))
        .await
        .expect("start");
    let snapshot = wait_done(&engine, "range416").await;

    assert_eq!(snapshot.status, download_engine::DownloadStatus::Failed);
    assert!(
        snapshot.error.unwrap_or_default().contains("byte range"),
        "error should name the rejected range"
    );
    assert!(
        !destination.exists(),
        "a failed download must not produce the final file"
    );
}

#[tokio::test]
async fn pause_then_resume_completes_the_file() {
    let mut config = ServerConfig::new(512 * 1024);
    config.throttle = Some((16 * 1024, Duration::from_millis(10)));
    let server = TestServer::start(config.clone()).await;
    let engine = make_engine(4, false);
    let dir = TempDir::new().unwrap();
    let destination = dir.path().join("payload.bin");

    engine
        .start(spec("pause", &server.url(), &destination, 4))
        .await
        .expect("start");

    // Wait until some bytes landed, then pause mid-flight.
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let snapshot = engine.snapshot("pause").expect("snapshot");
        if snapshot.downloaded_bytes > 0 && snapshot.downloaded_bytes < config.body.len() as u64 {
            break;
        }
        if !snapshot.status.is_active() {
            panic!(
                "download finished before it could be paused: {:?}",
                snapshot.status
            );
        }
        assert!(Instant::now() < deadline, "download never started");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    let paused = engine.pause("pause").await.expect("pause");
    assert_eq!(paused.status, download_engine::DownloadStatus::Paused);
    assert!(paused.downloaded_bytes > 0);
    assert!(
        part_path(&destination).exists(),
        "partial data must survive a pause"
    );
    assert!(!destination.exists());

    engine.release("pause");
    let resume = ResumeRecord {
        total_bytes: paused.total_bytes,
        etag: None,
        segments: paused.segments.clone(),
    };
    let mut next = spec("pause", &server.url(), &destination, 4);
    next.resume = Some(resume);
    engine.start(next).await.expect("resume");
    let snapshot = wait_done(&engine, "pause").await;

    assert_eq!(
        snapshot.status,
        download_engine::DownloadStatus::Completed,
        "{:?}",
        snapshot.error
    );
    assert_file(&destination, &config.body);
}

#[tokio::test]
async fn changed_remote_content_restarts_instead_of_splicing() {
    let mut config = ServerConfig::new(256 * 1024);
    config.etag = "\"new\"";
    let server = TestServer::start(config.clone()).await;
    let engine = make_engine(2, false);
    let dir = TempDir::new().unwrap();
    let destination = dir.path().join("payload.bin");

    // A stale part file from a previous, different remote file.
    std::fs::write(part_path(&destination), vec![0xAAu8; config.body.len()]).unwrap();
    let resume = ResumeRecord {
        total_bytes: Some(config.body.len() as u64),
        etag: Some("\"old\"".to_string()),
        segments: vec![download_engine::SegmentState {
            index: 0,
            start: 0,
            end: config.body.len() as u64 - 1,
            downloaded: (config.body.len() / 2) as u64,
        }],
    };

    let mut next = spec("changed", &server.url(), &destination, 2);
    next.resume = Some(resume);
    engine.start(next).await.expect("start");
    let snapshot = wait_done(&engine, "changed").await;

    assert_eq!(
        snapshot.status,
        download_engine::DownloadStatus::Completed,
        "{:?}",
        snapshot.error
    );
    assert_file(&destination, &config.body);
}

#[tokio::test]
async fn adaptive_scheduling_finishes_a_ranged_download() {
    let mut config = ServerConfig::new(1024 * 1024);
    config.throttle = Some((64 * 1024, Duration::from_millis(2)));
    let server = TestServer::start(config.clone()).await;
    let engine = make_engine(8, true);
    let dir = TempDir::new().unwrap();
    let destination = dir.path().join("payload.bin");

    engine
        .start(spec("adaptive", &server.url(), &destination, 8))
        .await
        .expect("start");
    let snapshot = wait_done(&engine, "adaptive").await;

    assert_eq!(
        snapshot.status,
        download_engine::DownloadStatus::Completed,
        "{:?}",
        snapshot.error
    );
    assert_file(&destination, &config.body);
}
