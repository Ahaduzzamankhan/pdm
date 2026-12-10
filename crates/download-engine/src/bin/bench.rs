//! Loopback benchmark for the download engine.
//!
//! It serves a local file over HTTP/1.1 and downloads it with a fixed number of
//! connections, measuring wall time, average and peak throughput, and checking
//! every byte against the source. The numbers describe this machine and this
//! server, not the internet and not another product.
//!
//! Run with:
//!
//! ```text
//! cargo run --release -p download-engine --bin bench
//! cargo run --release -p download-engine --bin bench -- compare
//! ```
//!
//! `compare` runs adaptive against fixed counts several times each on a capped
//! server, which is the only way to judge the adaptive controller.

use std::net::SocketAddr;
use std::path::Path;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use download_engine::{DownloadSpec, Engine, EngineConfig, EngineEvent, EventSink};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const FILE_SIZE: usize = 64 * 1024 * 1024;
const CONNECTION_COUNTS: [u32; 5] = [1, 2, 4, 8, 16];

/// The adaptive comparison uses a larger file so the controller gets several
/// one-second samples before the transfer ends.
const COMPARE_SIZE: usize = 256 * 1024 * 1024;
const COMPARE_RUNS: usize = 3;

fn filler(size: usize) -> Arc<Vec<u8>> {
    let mut body = vec![0u8; size];
    for (index, byte) in body.iter_mut().enumerate() {
        *byte = (index % 251) as u8;
    }
    Arc::new(body)
}

/// Optional cap per socket, to imitate a network where one connection cannot
/// saturate the link. `None` measures raw loopback throughput.
#[derive(Clone, Copy)]
struct Throttle {
    chunk: usize,
    delay: Duration,
}

struct Server {
    addr: SocketAddr,
    requests: Arc<AtomicUsize>,
}

impl Server {
    async fn start(body: Arc<Vec<u8>>, throttle: Option<Throttle>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let requests = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&requests);
        tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    break;
                };
                let body = Arc::clone(&body);
                let counter = Arc::clone(&counter);
                tokio::spawn(async move {
                    let _ = serve(stream, body, counter, throttle).await;
                });
            }
        });
        Self { addr, requests }
    }

    fn url(&self) -> String {
        format!("http://{}/file", self.addr)
    }
}

async fn serve(
    mut stream: TcpStream,
    body: Arc<Vec<u8>>,
    requests: Arc<AtomicUsize>,
    throttle: Option<Throttle>,
) -> std::io::Result<()> {
    loop {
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

        requests.fetch_add(1, Ordering::Relaxed);
        let text = String::from_utf8_lossy(&request).into_owned();
        let mut lines = text.split("\r\n");
        let keep_alive = !text.to_ascii_lowercase().contains("connection: close");
        let mut range = None;
        for line in lines.by_ref() {
            if let Some((name, value)) = line.split_once(':') {
                if name.eq_ignore_ascii_case("range") {
                    range = parse_range(value.trim());
                }
            }
        }

        let total = body.len() as u64;
        let mut status = 200;
        let (start, end) = match range {
            Some((from, to)) if from < total => {
                status = 206;
                (from, to.unwrap_or(total - 1).min(total - 1))
            }
            Some(_) => {
                let head = format!(
                    "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{total}\r\nContent-Length: 0\r\n\r\n"
                );
                stream.write_all(head.as_bytes()).await?;
                continue;
            }
            None => (0, total.saturating_sub(1)),
        };
        let slice = &body[start as usize..=end as usize];

        let mut head = format!("HTTP/1.1 {status} \r\n");
        head.push_str("Accept-Ranges: bytes\r\n");
        head.push_str("ETag: \"bench\"\r\n");
        head.push_str(&format!("Content-Length: {}\r\n", slice.len()));
        if status == 206 {
            head.push_str(&format!("Content-Range: bytes {start}-{end}/{total}\r\n"));
        }
        head.push_str(if keep_alive {
            "Connection: keep-alive\r\n\r\n"
        } else {
            "Connection: close\r\n\r\n"
        });
        stream.write_all(head.as_bytes()).await?;

        match throttle {
            Some(throttle) => {
                for piece in slice.chunks(throttle.chunk.max(1)) {
                    stream.write_all(piece).await?;
                    tokio::time::sleep(throttle.delay).await;
                }
            }
            None => stream.write_all(slice).await?,
        }
        stream.flush().await?;

        if !keep_alive {
            return Ok(());
        }
    }
}

fn parse_range(value: &str) -> Option<(u64, Option<u64>)> {
    let rest = value.trim().strip_prefix("bytes=")?;
    let (start, end) = rest.split_once('-')?;
    let start = start.trim().parse::<u64>().ok()?;
    let end = end.trim();
    if end.is_empty() {
        Some((start, None))
    } else {
        Some((start, Some(end.parse::<u64>().ok()?)))
    }
}

/// Records the highest speed and the highest live worker count the engine
/// reported, so both are measured and not estimated after the fact.
#[derive(Default)]
struct PeakSink {
    peak: Mutex<u64>,
    peak_workers: AtomicU32,
}

impl EventSink for PeakSink {
    fn emit(&self, event: EngineEvent) {
        let speed = event.snapshot.speed;
        self.peak_workers
            .fetch_max(event.snapshot.active_connections, Ordering::Relaxed);
        let mut peak = self.peak.lock().expect("peak sink");
        if speed > *peak {
            *peak = speed;
        }
    }
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in bytes {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x100_0000_01b3);
    }
    hash
}

struct Result {
    connections: u32,
    elapsed: Duration,
    average: f64,
    peak: u64,
    peak_workers: u32,
    segments: usize,
    verified: bool,
}

async fn run_case(
    url: &str,
    source: &Arc<Vec<u8>>,
    directory: &Path,
    label: &str,
    connections: u32,
    cap: u32,
    adaptive: bool,
) -> Result {
    let tag: String = label
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let destination = directory.join(format!("bench-{tag}.bin"));
    let _ = std::fs::remove_file(&destination);
    let _ = std::fs::remove_file(download_engine::part_path(&destination));

    let sink = Arc::new(PeakSink::default());
    let engine = Engine::new(
        EngineConfig {
            default_connections: connections,
            min_connections: 1,
            max_connections: cap,
            adaptive_connections: adaptive,
            ..Default::default()
        },
        sink.clone(),
    )
    .expect("engine");

    let id = format!("bench-{connections}");
    let spec = DownloadSpec {
        id: id.clone(),
        url: url.to_string(),
        urls: Vec::new(),
        headers: Vec::new(),
        destination: destination.clone(),
        connections,
        speed_limit: None,
        max_retries: 3,
        resume: None,
    };

    let started = Instant::now();
    engine.start(spec).await.expect("start download");
    let snapshot = loop {
        let snapshot = engine.snapshot(&id).expect("snapshot");
        if !snapshot.status.is_active() {
            break snapshot;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    };
    let elapsed = started.elapsed();

    let bytes = std::fs::read(&destination).unwrap_or_default();
    let verified = bytes.as_slice() == source.as_slice() && fnv1a(&bytes) == fnv1a(source);
    let seconds = elapsed.as_secs_f64().max(0.000_001);
    let average = bytes.len() as f64 / seconds / (1024.0 * 1024.0);
    let peak = *sink.peak.lock().expect("peak");

    Result {
        connections,
        elapsed,
        average,
        peak,
        peak_workers: sink.peak_workers.load(Ordering::Relaxed),
        segments: snapshot.segments.len(),
        verified,
    }
}

fn print_table(title: &str, rows: &[Result]) {
    println!("\n{title}");
    println!(
        "{:>4}  {:>9}  {:>11}  {:>11}  {:>7}  {:>8}  {:>7}",
        "conns", "time (s)", "avg (MB/s)", "peak (MB/s)", "workers", "segments", "ok"
    );
    for row in rows {
        println!(
            "{:>4}  {:>9.2}  {:>11.1}  {:>11.1}  {:>7}  {:>8}  {:>7}",
            row.connections,
            row.elapsed.as_secs_f64(),
            row.average,
            row.peak as f64 / (1024.0 * 1024.0),
            row.peak_workers,
            row.segments,
            if row.verified { "yes" } else { "NO" }
        );
    }
    if let Some(first) = rows.first() {
        if first.average > 0.0 {
            let best = rows.iter().max_by(|a, b| a.average.total_cmp(&b.average));
            if let Some(best) = best {
                println!(
                    "best: {} connections at {:.1} MB/s ({:.2}x vs 1 connection)",
                    best.connections,
                    best.average,
                    best.average / first.average
                );
            }
        }
    }
}

/// Adaptive against fixed, several runs each, same file and same server.
/// A controller that is worth its complexity must beat the best fixed count
/// and must not lose to a plain fixed count of the same size.
async fn compare_cases() {
    let source = filler(COMPARE_SIZE);
    let directory = std::env::temp_dir().join(format!("pdm-compare-{}", std::process::id()));
    std::fs::create_dir_all(&directory).expect("compare directory");
    let server = Server::start(
        Arc::clone(&source),
        Some(Throttle {
            chunk: 256 * 1024,
            delay: Duration::from_millis(3),
        }),
    )
    .await;

    println!(
        "\nAdaptive vs fixed: {} MiB, one socket capped near 14 MB/s, {} runs each",
        COMPARE_SIZE / (1024 * 1024),
        COMPARE_RUNS
    );
    println!(
        "{:<12}  {:>4}  {:>4}  {:>8}  {:>9}  {:>9}  {:>9}  {:>7}  {:>7}",
        "mode", "conns", "cap", "runs", "min", "median", "max", "workers", "ok"
    );

    // `cap` is the engine's maximum worker count. `adaptive 8 cap 8` is what
    // the app asks for today; `adaptive 8 cap 16` is the same start with room
    // to grow.
    let configs: [(&str, u32, u32, bool); 6] = [
        ("fixed", 2, 2, false),
        ("fixed", 4, 4, false),
        ("fixed", 8, 8, false),
        ("fixed", 16, 16, false),
        ("adaptive", 8, 8, true),
        ("adaptive", 8, 16, true),
    ];
    let mut best_fixed = 0.0f64;
    let mut best_adaptive = 0.0f64;
    for (mode, connections, cap, adaptive) in configs {
        let mut speeds = Vec::with_capacity(COMPARE_RUNS);
        let mut workers = 0u32;
        let mut ok = true;
        for run in 1..=COMPARE_RUNS {
            let label = format!("{mode}-{connections}-{cap}-{run}");
            let result = run_case(
                &server.url(),
                &source,
                &directory,
                &label,
                connections,
                cap,
                adaptive,
            )
            .await;
            speeds.push(result.average);
            workers = workers.max(result.peak_workers);
            ok &= result.verified;
        }
        speeds.sort_by(f64::total_cmp);
        let median = speeds[speeds.len() / 2];
        if adaptive {
            best_adaptive = best_adaptive.max(median);
        } else {
            best_fixed = best_fixed.max(median);
        }
        println!(
            "{:<12}  {:>4}  {:>4}  {:>8}  {:>9.1}  {:>9.1}  {:>9.1}  {:>7}  {:>7}",
            mode,
            connections,
            cap,
            speeds.len(),
            speeds[0],
            median,
            speeds[speeds.len() - 1],
            workers,
            if ok { "yes" } else { "NO" }
        );
    }
    println!(
        "best fixed median {:.1} MB/s, best adaptive median {:.1} MB/s",
        best_fixed, best_adaptive
    );
    let _ = std::fs::remove_dir_all(&directory);
}

#[tokio::main]
async fn main() {
    if std::env::args().nth(1).as_deref() == Some("compare") {
        compare_cases().await;
        return;
    }

    let source = filler(FILE_SIZE);
    let directory = std::env::temp_dir().join(format!("pdm-bench-{}", std::process::id()));
    std::fs::create_dir_all(&directory).expect("bench directory");

    println!(
        "PDM engine benchmark: {} MiB over loopback HTTP/1.1, {} CPU",
        FILE_SIZE / (1024 * 1024),
        std::env::consts::ARCH
    );

    let plain = Server::start(Arc::clone(&source), None).await;
    let mut rows = Vec::new();
    for connections in CONNECTION_COUNTS {
        let label = format!("plain-{connections}");
        rows.push(
            run_case(
                &plain.url(),
                &source,
                &directory,
                &label,
                connections,
                16,
                false,
            )
            .await,
        );
    }
    print_table("Unthrottled loopback (fixed connections)", &rows);
    println!(
        "server requests: {}",
        plain.requests.load(Ordering::Relaxed)
    );

    let throttled = Server::start(
        Arc::clone(&source),
        Some(Throttle {
            chunk: 256 * 1024,
            delay: Duration::from_millis(3),
        }),
    )
    .await;
    let mut limited = Vec::new();
    for connections in CONNECTION_COUNTS {
        let label = format!("capped-{connections}");
        limited.push(
            run_case(
                &throttled.url(),
                &source,
                &directory,
                &label,
                connections,
                16,
                false,
            )
            .await,
        );
    }
    print_table(
        "Per-connection cap ~85 MB/s (a link one socket cannot fill)",
        &limited,
    );
    println!(
        "server requests: {}",
        throttled.requests.load(Ordering::Relaxed)
    );

    let adaptive = run_case(
        &throttled.url(),
        &source,
        &directory,
        "adaptive-8-16",
        8,
        16,
        true,
    )
    .await;
    print_table(
        "Adaptive controller starting at 8, cap 16, on the capped server",
        &[adaptive],
    );

    let _ = std::fs::remove_dir_all(&directory);

    compare_cases().await;
}
