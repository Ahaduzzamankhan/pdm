//! Chaos-server tests for the speed paths: segment stealing, multi-mirror,
//! and the stall watchdog. Each test compares a generous elapsed bound
//! against what the un-fixed engine would need, plus byte-exact output.

use std::net::SocketAddr;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use download_engine::{DownloadSnapshot, DownloadSpec, Engine, EngineConfig, NullSink};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

#[derive(Clone)]
struct ChaosConfig {
    body: Arc<Vec<u8>>,
    /// `(chunk, delay)` applied to every transfer connection.
    throttle: Option<(usize, Duration)>,
    /// Extra per-chunk delay only for the segment starting at byte 0.
    slow_first_segment: Option<(usize, Duration)>,
    /// Sleep before answering the first transfer request (watchdog test).
    stall_first_request: Duration,
}

impl ChaosConfig {
    fn new(size: usize) -> Self {
        let mut body = Vec::with_capacity(size);
        for index in 0..size {
            body.push((index % 251) as u8);
        }
        Self {
            body: Arc::new(body),
            throttle: None,
            slow_first_segment: None,
            stall_first_request: Duration::ZERO,
        }
    }
}

struct ChaosServer {
    addr: SocketAddr,
    hits: Arc<AtomicUsize>,
}

impl ChaosServer {
    async fn start(config: ChaosConfig) -> Self {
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
    config: &ChaosConfig,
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
    let _ = lines.next();
    let mut range = None;
    for line in lines {
        match line.split_once(':') {
            Some((name, value)) if name.eq_ignore_ascii_case("range") => {
                range = parse_range(value.trim());
            }
            _ => {}
        }
    }

    let hit = hits.fetch_add(1, Ordering::SeqCst) + 1;
    let attempt = hit.saturating_sub(1); // hit 1 is the probe
    if attempt == 1 && !config.stall_first_request.is_zero() {
        tokio::time::sleep(config.stall_first_request).await;
    }

    let total = config.body.len() as u64;
    let mut status = 200;
    let mut headers = vec![
        ("ETag".to_string(), "\"chaos\"".to_string()),
        ("Accept-Ranges".to_string(), "bytes".to_string()),
        ("Connection".to_string(), "close".to_string()),
    ];
    let mut start = 0u64;
    let mut end = total.saturating_sub(1);
    if let Some((from, to)) = range {
        if from >= total {
            return write_head(&mut stream, 200, &[("Content-Length".into(), "0".into())]).await;
        }
        start = from;
        end = to.unwrap_or(total - 1).min(total - 1);
        status = 206;
        headers.push((
            "Content-Range".to_string(),
            format!("bytes {start}-{end}/{total}"),
        ));
    }
    let body = &config.body[start as usize..=end as usize];
    headers.push(("Content-Length".to_string(), body.len().to_string()));
    write_head(&mut stream, status, &headers).await?;

    let slow_first = start == 0 && config.slow_first_segment.is_some();
    let (chunk, delay) = if slow_first {
        config.slow_first_segment.expect("checked above")
    } else {
        config.throttle.unwrap_or((usize::MAX, Duration::ZERO))
    };
    if delay.is_zero() {
        stream.write_all(body).await?;
    } else {
        for piece in body.chunks(chunk.max(1)) {
            stream.write_all(piece).await?;
            tokio::time::sleep(delay).await;
        }
    }
    stream.flush().await
}

fn engine() -> Arc<Engine> {
    Engine::new(
        EngineConfig {
            adaptive_connections: false,
            ..Default::default()
        },
        Arc::new(NullSink),
    )
    .expect("engine")
}

fn spec(
    id: &str,
    url: &str,
    urls: Vec<String>,
    destination: &Path,
    connections: u32,
) -> DownloadSpec {
    DownloadSpec {
        id: id.to_string(),
        url: url.to_string(),
        urls,
        headers: Vec::new(),
        destination: destination.to_path_buf(),
        connections,
        speed_limit: None,
        max_retries: 5,
        resume: None,
    }
}

async fn wait_done(engine: &Arc<Engine>, id: &str) -> (DownloadSnapshot, Duration) {
    let started = Instant::now();
    let deadline = started + Duration::from_secs(60);
    loop {
        let snapshot = engine.snapshot(id).expect("snapshot");
        if snapshot.status.is_terminal() {
            return (snapshot, started.elapsed());
        }
        assert!(
            Instant::now() < deadline,
            "download timed out: {snapshot:?}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn expected_body(size: usize) -> Vec<u8> {
    (0..size).map(|index| (index % 251) as u8).collect()
}

#[tokio::test]
async fn stealing_recovers_from_a_slow_first_segment() {
    let size = 8 * 1024 * 1024;
    let server = ChaosServer::start(ChaosConfig {
        slow_first_segment: Some((16 * 1024, Duration::from_millis(120))),
        ..ChaosConfig::new(size)
    })
    .await;

    let directory = TempDir::new().expect("tempdir");
    let destination = directory.path().join("slow-first.bin");
    let engine = engine();
    engine
        .start(spec("steal", &server.url(), Vec::new(), &destination, 4))
        .await
        .expect("start");

    let (snapshot, elapsed) = wait_done(&engine, "steal").await;
    assert_eq!(snapshot.status.as_str(), "completed", "{snapshot:?}");
    let downloaded = tokio::fs::read(&destination).await.expect("read result");
    assert_eq!(downloaded, expected_body(size));
    // Without stealing, the 1 MiB first segment alone needs ~7.7s at
    // 16 KiB per 120 ms. Splitting its tail in half bounds it near ~4s.
    assert!(
        elapsed < Duration::from_secs(6),
        "stealing should bound the slow segment; took {elapsed:?}"
    );
}

#[tokio::test]
async fn mirrors_split_work_with_a_throttled_primary() {
    let size = 8 * 1024 * 1024;
    let primary = ChaosServer::start(ChaosConfig {
        throttle: Some((16 * 1024, Duration::from_millis(60))),
        ..ChaosConfig::new(size)
    })
    .await;
    let mirror = ChaosServer::start(ChaosConfig::new(size)).await;

    let directory = TempDir::new().expect("tempdir");
    let destination = directory.path().join("mirrored.bin");
    let engine = engine();
    engine
        .start(spec(
            "mirror",
            &primary.url(),
            vec![mirror.url()],
            &destination,
            4,
        ))
        .await
        .expect("start");

    let (snapshot, elapsed) = wait_done(&engine, "mirror").await;
    assert_eq!(snapshot.status.as_str(), "completed", "{snapshot:?}");
    let downloaded = tokio::fs::read(&destination).await.expect("read result");
    assert_eq!(downloaded, expected_body(size));
    // The fast mirror must actually serve segments (probe + transfers),
    // and the total must beat the throttled primary alone (~8s).
    assert!(mirror.hits() >= 3, "mirror hits: {}", mirror.hits());
    assert!(
        elapsed < Duration::from_secs(6),
        "mirrors should beat the throttled primary alone; took {elapsed:?}"
    );
}

#[tokio::test]
async fn watchdog_recovers_from_a_stalled_first_request() {
    let size = 2 * 1024 * 1024;
    let server = ChaosServer::start(ChaosConfig {
        stall_first_request: Duration::from_secs(20),
        ..ChaosConfig::new(size)
    })
    .await;

    let directory = TempDir::new().expect("tempdir");
    let destination = directory.path().join("stalled.bin");
    let engine = engine();
    engine
        .start(spec("watchdog", &server.url(), Vec::new(), &destination, 2))
        .await
        .expect("start");

    let (snapshot, elapsed) = wait_done(&engine, "watchdog").await;
    assert_eq!(snapshot.status.as_str(), "completed", "{snapshot:?}");
    let downloaded = tokio::fs::read(&destination).await.expect("read result");
    assert_eq!(downloaded, expected_body(size));
    // The 10s chunk watchdog must abandon the stalled request and retry
    // instead of waiting out the full 20s stall.
    assert!(
        elapsed < Duration::from_secs(15),
        "watchdog should recover before the stall ends; took {elapsed:?}"
    );
}
