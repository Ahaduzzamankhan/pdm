//! pdm-cli: full PDM control via data-dir inbox/commands/results +
//! read-only DB. TTY color (--no-color/NO_COLOR), --json output.

use std::collections::BTreeMap;
use std::io::{IsTerminal, Read};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::SqlitePool;

mod mcp;

// ------------------------------------------------------------------- errors

enum CliError {
    Usage(String),
    Runtime(String),
}

impl From<String> for CliError {
    fn from(msg: String) -> Self {
        CliError::Runtime(msg)
    }
}

type CliResult<T> = Result<T, CliError>;

fn usage(msg: impl Into<String>) -> CliError {
    CliError::Usage(msg.into())
}

// ------------------------------------------------------------------- color

#[derive(Clone, Copy)]
struct Paint {
    enabled: bool,
}

impl Paint {
    fn wrap(&self, code: &str, text: &str) -> String {
        if self.enabled {
            format!("\u{1b}[{code}m{text}\u{1b}[0m")
        } else {
            text.to_string()
        }
    }
    fn bold(&self, t: &str) -> String {
        self.wrap("1", t)
    }
    fn dim(&self, t: &str) -> String {
        self.wrap("2", t)
    }
    fn red(&self, t: &str) -> String {
        self.wrap("31", t)
    }
    fn green(&self, t: &str) -> String {
        self.wrap("32", t)
    }
    fn yellow(&self, t: &str) -> String {
        self.wrap("33", t)
    }
    fn blue(&self, t: &str) -> String {
        self.wrap("34", t)
    }
    fn cyan(&self, t: &str) -> String {
        self.wrap("36", t)
    }
    fn status(&self, status: &str) -> String {
        let key = status.trim();
        let label = capitalize(key);
        match key {
            "downloading" => self.blue(&self.bold(&label)),
            "connecting" => self.yellow(&self.bold(&label)),
            "paused" | "canceled" => self.yellow(&label),
            "queued" => self.dim(&label),
            "completed" => self.green(&self.bold(&label)),
            "failed" => self.red(&self.bold(&label)),
            _ => self.dim(&label),
        }
    }
    /// Status label padded to a fixed visible width, then colorized
    /// (padding inside the ANSI codes so columns stay aligned).
    fn status_padded(&self, status: &str, width: usize) -> String {
        let key = status.trim();
        let label = pad(&capitalize(key), width);
        match key {
            "downloading" => self.blue(&self.bold(&label)),
            "connecting" => self.yellow(&self.bold(&label)),
            "paused" | "canceled" => self.yellow(&label),
            "queued" => self.dim(&label),
            "completed" => self.green(&self.bold(&label)),
            "failed" => self.red(&self.bold(&label)),
            _ => self.dim(&label),
        }
    }
}

fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

// ------------------------------------------------------------------- paths

fn resolve_data_dir(override_dir: Option<&str>) -> Result<PathBuf, CliError> {
    if let Some(dir) = override_dir {
        return Ok(PathBuf::from(dir));
    }
    #[cfg(windows)]
    if let Some(roaming) = std::env::var_os("APPDATA") {
        return Ok(PathBuf::from(roaming).join("app.pdm.desktop"));
    }
    #[cfg(target_os = "macos")]
    if let Some(home) = std::env::var_os("HOME") {
        return Ok(PathBuf::from(home).join("Library/Application Support/app.pdm.desktop"));
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
            return Ok(PathBuf::from(xdg).join("app.pdm.desktop"));
        }
        if let Some(home) = std::env::var_os("HOME") {
            return Ok(PathBuf::from(home).join(".local/share/app.pdm.desktop"));
        }
    }
    Err(CliError::Runtime(
        "could not determine the PDM data directory; pass --data-dir".to_string(),
    ))
}

struct Ctx {
    paint: Paint,
    json: bool,
    data_dir: PathBuf,
}

impl Ctx {
    fn db_path(&self) -> PathBuf {
        self.data_dir.join("pdm.db")
    }
    fn inbox_dir(&self) -> PathBuf {
        self.data_dir.join("inbox")
    }
    fn commands_dir(&self) -> PathBuf {
        self.data_dir.join("commands")
    }
    fn results_dir(&self) -> PathBuf {
        self.data_dir.join("results")
    }
    fn pid_file(&self) -> PathBuf {
        self.data_dir.join("pdm.pid")
    }
    async fn pool(&self) -> CliResult<SqlitePool> {
        let db = self.db_path();
        if !db.is_file() {
            return Err(CliError::Runtime(format!(
                "PDM database not found at {} (run PDM once first, or pass --data-dir)",
                db.display()
            )));
        }
        let opts = SqliteConnectOptions::new().filename(&db).read_only(true);
        SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(opts)
            .await
            .map_err(|err| CliError::Runtime(format!("could not open database: {err}")))
    }
}

fn pdm_pid(ctx: &Ctx) -> Option<i32> {
    let text = std::fs::read_to_string(ctx.pid_file()).ok()?;
    text.trim().parse::<i32>().ok()
}

fn pid_alive(pid: i32) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = std::process::Command::new("tasklist");
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        let out = cmd.args(["/FI", &format!("PID eq {pid}"), "/NH"]).output();
        match out {
            Ok(out) => {
                let text = String::from_utf8_lossy(&out.stdout);
                let pid = pid.to_string();
                text.lines()
                    .any(|line| line.split_whitespace().any(|token| token == pid))
            }
            Err(_) => false,
        }
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
}

fn pdm_running_pid(ctx: &Ctx) -> Option<i32> {
    pdm_pid(ctx).filter(|pid| pid_alive(*pid))
}

// ------------------------------------------------------------------- rows

#[derive(Debug, Clone, sqlx::FromRow, Serialize)]
struct Row {
    id: String,
    url: String,
    final_url: Option<String>,
    file_name: String,
    destination: String,
    category: Option<String>,
    total_bytes: Option<i64>,
    downloaded_bytes: i64,
    status: String,
    error: Option<String>,
    created_at: String,
    connections: i64,
}

const ROW_SELECT: &str = "SELECT d.id, d.url, d.final_url, d.file_name, d.destination, \
     c.name AS category, d.total_bytes, d.downloaded_bytes, d.status, d.error, \
     d.created_at, d.connections \
     FROM downloads d LEFT JOIN categories c ON c.id = d.category_id";

async fn fetch_rows(pool: &SqlitePool) -> CliResult<Vec<Row>> {
    sqlx::query_as::<_, Row>(&format!("{ROW_SELECT} ORDER BY d.created_at DESC"))
        .fetch_all(pool)
        .await
        .map_err(|err| CliError::Runtime(format!("could not read downloads: {err}")))
}

#[derive(Debug, Clone, sqlx::FromRow, Serialize)]
struct HistoryRow {
    file_name: String,
    url: String,
    destination: String,
    total_bytes: Option<i64>,
    status: String,
    occurred_at: String,
}

async fn fetch_settings(pool: &SqlitePool) -> CliResult<BTreeMap<String, String>> {
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT key, value FROM settings ORDER BY key")
            .fetch_all(pool)
            .await
            .map_err(|err| CliError::Runtime(format!("could not read settings: {err}")))?;
    Ok(rows.into_iter().collect())
}

// ------------------------------------------------------------------- format

fn fmt_bytes(value: i64) -> String {
    if value < 0 {
        return "—".to_string();
    }
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    let mut v = value as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{value} B")
    } else if v >= 100.0 {
        format!("{v:.0} {}", UNITS[i])
    } else {
        format!("{v:.1} {}", UNITS[i])
    }
}

fn fmt_size(total: Option<i64>) -> String {
    match total {
        Some(v) if v >= 0 => fmt_bytes(v),
        _ => "—".to_string(),
    }
}

fn truncate(text: &str, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    let mut chars = text.chars();
    let taken: String = chars.by_ref().take(width - 1).collect();
    if chars.next().is_some() {
        format!("{taken}…")
    } else {
        taken
    }
}

fn pad(text: &str, width: usize) -> String {
    let text = truncate(text, width);
    let len = text.chars().count();
    if len < width {
        format!("{text}{}", " ".repeat(width - len))
    } else {
        text
    }
}

/// Bar parts (filled, empty, percent) as plain strings; padding
/// ignores ANSI escapes.
fn progress_parts(row: &Row) -> (usize, usize, String) {
    let frac = match row.total_bytes {
        Some(total) if total > 0 => (row.downloaded_bytes as f64 / total as f64).clamp(0.0, 1.0),
        _ => 0.0,
    };
    let cells = 14usize;
    let filled = (frac * cells as f64).round() as usize;
    let pct_text = match row.total_bytes {
        Some(total) if total > 0 => format!("{}%", (frac * 100.0).round() as i64),
        _ => "—".to_string(),
    };
    (filled, cells.saturating_sub(filled), pct_text)
}

fn progress_cell(paint: &Paint, row: &Row) -> String {
    let (filled, empty, pct) = progress_parts(row);
    let filled_s = "█".repeat(filled);
    let bar = match row.status.as_str() {
        "completed" => paint.green(&filled_s),
        "failed" => paint.red(&filled_s),
        "paused" | "canceled" | "connecting" => paint.yellow(&filled_s),
        _ => paint.blue(&filled_s),
    };
    let rest = format!("{} {}", "░".repeat(empty), pct);
    format!(
        "{}{}",
        bar,
        paint.dim(&pad(&rest, 24usize.saturating_sub(filled)))
    )
}

// ------------------------------------------------------------------- queue

async fn run_command(
    ctx: &Ctx,
    action: &str,
    extra: serde_json::Value,
) -> CliResult<serde_json::Value> {
    if pdm_running_pid(ctx).is_none() {
        return Err(CliError::Runtime(
            "PDM is not running. Start PDM first (add/list/status work offline; \
             control commands need the app)."
                .to_string(),
        ));
    }
    let commands_dir = ctx.commands_dir();
    let results_dir = ctx.results_dir();
    tokio::fs::create_dir_all(&commands_dir)
        .await
        .map_err(|err| {
            CliError::Runtime(format!(
                "could not create {}: {err}",
                commands_dir.display()
            ))
        })?;
    tokio::fs::create_dir_all(&results_dir)
        .await
        .map_err(|err| {
            CliError::Runtime(format!("could not create {}: {err}", results_dir.display()))
        })?;
    let id = uuid::Uuid::new_v4().to_string();
    let mut payload = serde_json::json!({ "id": id, "action": action });
    if let (Some(dst), Some(src)) = (payload.as_object_mut(), extra.as_object()) {
        for (k, v) in src {
            dst.insert(k.clone(), v.clone());
        }
    }
    let tmp_path = commands_dir.join(format!(".{id}.tmp"));
    let cmd_path = commands_dir.join(format!("{id}.json"));
    tokio::fs::write(&tmp_path, payload.to_string())
        .await
        .map_err(|err| CliError::Runtime(format!("could not write command: {err}")))?;
    tokio::fs::rename(&tmp_path, &cmd_path)
        .await
        .map_err(|err| CliError::Runtime(format!("could not queue command: {err}")))?;
    let result_path = results_dir.join(format!("{id}.result.json"));
    let deadline = std::time::Instant::now() + Duration::from_secs(8);
    loop {
        if let Ok(text) = tokio::fs::read_to_string(&result_path).await {
            let _ = tokio::fs::remove_file(&result_path).await;
            let value: serde_json::Value = serde_json::from_str(&text)
                .map_err(|_| CliError::Runtime("PDM returned an unreadable result".into()))?;
            if value.get("ok").and_then(|v| v.as_bool()) == Some(true) {
                return Ok(value);
            }
            let msg = value
                .get("error")
                .and_then(|v| v.as_str())
                .unwrap_or("command failed")
                .to_string();
            return Err(CliError::Runtime(msg));
        }
        if std::time::Instant::now() > deadline {
            if cmd_path.is_file() {
                return Err(CliError::Runtime(
                    "PDM is running but did not pick up the command (older build \
                     without CLI support?)"
                        .to_string(),
                ));
            }
            return Err(CliError::Runtime(
                "PDM did not respond within 8s".to_string(),
            ));
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

async fn resolve_ids(_ctx: &Ctx, pool: &SqlitePool, args: &[String]) -> CliResult<Vec<String>> {
    let rows = fetch_rows(pool).await?;
    let mut out: Vec<String> = Vec::new();
    for arg in args {
        let matches: Vec<&Row> = rows
            .iter()
            .filter(|r| r.id.starts_with(arg.as_str()))
            .collect();
        match matches.len() {
            0 => {
                return Err(CliError::Runtime(format!(
                    "no download matches '{arg}' (try: pdm-cli list)"
                )))
            }
            1 => {
                if !out.contains(&matches[0].id) {
                    out.push(matches[0].id.clone());
                }
            }
            n => {
                let names: Vec<String> = matches
                    .iter()
                    .take(5)
                    .map(|r| format!("{} ({})", &r.id[..8], r.file_name))
                    .collect();
                return Err(CliError::Runtime(format!(
                    "ambiguous id '{arg}' matches {n} downloads: {}",
                    names.join(", ")
                )));
            }
        }
    }
    Ok(out)
}

// ------------------------------------------------------------------- add

fn sanitize_file_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| if "\\/:*?\"<>|".contains(c) { '_' } else { c })
        .collect();
    let clean = clean.trim().trim_end_matches('.');
    if clean.is_empty() {
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        format!("download-{secs}")
    } else {
        clean.to_string()
    }
}

fn derive_file_name(raw_url: &str) -> String {
    if let Some(inner) = raw_url.strip_prefix("torrent:") {
        if !inner.starts_with("file:") {
            return derive_file_name(inner);
        }
    }
    if let Some(query) = raw_url
        .strip_prefix("magnet:")
        .and_then(|rest| rest.split_once('?'))
    {
        if let Some(name) = query
            .1
            .split('&')
            .find_map(|pair| pair.strip_prefix("dn="))
            .filter(|name| !name.trim().is_empty())
        {
            return name.replace('+', " ");
        }
    }
    if raw_url.starts_with("file:") || raw_url.starts_with("torrent:file:") {
        let path = raw_url
            .trim_start_matches("torrent:")
            .trim_start_matches("file:///");
        if let Some(name) = path
            .rsplit(['/', '\\'])
            .next()
            .filter(|name| !name.is_empty())
        {
            return name.to_string();
        }
    }
    if let Ok(parsed) = url::Url::parse(raw_url) {
        if let Some(last) = parsed.path_segments().and_then(|mut s| s.next_back()) {
            if !last.is_empty() {
                return last.to_string();
            }
        }
    }
    "download".to_string()
}

async fn write_inbox(ctx: &Ctx, payload: &serde_json::Value) -> CliResult<PathBuf> {
    let inbox = ctx.inbox_dir();
    tokio::fs::create_dir_all(&inbox)
        .await
        .map_err(|err| CliError::Runtime(format!("could not create {}: {err}", inbox.display())))?;
    let id = uuid::Uuid::new_v4().to_string();
    let tmp = inbox.join(format!(".agent-{id}.tmp"));
    let target = inbox.join(format!("{id}.json"));
    // Windows scanners can transiently lock new files; retry briefly.
    let mut last: Option<CliError> = None;
    for attempt in 0..3 {
        let outcome = async {
            tokio::fs::write(&tmp, payload.to_string())
                .await
                .map_err(|err| CliError::Runtime(format!("could not write capture file: {err}")))?;
            tokio::fs::rename(&tmp, &target)
                .await
                .map_err(|err| CliError::Runtime(format!("could not queue capture: {err}")))?;
            Ok::<(), CliError>(())
        }
        .await;
        match outcome {
            Ok(()) => return Ok(target),
            Err(err) => {
                last = Some(err);
                if attempt < 2 {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            }
        }
    }
    Err(last.unwrap_or_else(|| CliError::Runtime("could not queue capture".to_string())))
}

// ------------------------------------------------------------------- commands

fn flag_value(args: &[String], name: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == name).map(|w| w[1].clone())
}

fn has_flag(args: &[String], name: &str) -> bool {
    args.iter().any(|a| a == name)
}

fn positionals(args: &[String], skip_values: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        if skip_values.contains(&arg.as_str()) {
            i += 2;
            continue;
        }
        if arg.starts_with("--") {
            i += 1;
            continue;
        }
        out.push(arg.clone());
        i += 1;
    }
    out
}

fn parse_url_list(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::to_string)
        .collect()
}

async fn read_url_source(source: &str) -> CliResult<String> {
    if source == "-" {
        let mut buf = String::new();
        let mut stdin = std::io::stdin();
        stdin
            .read_to_string(&mut buf)
            .map_err(|err| CliError::Runtime(format!("could not read URLs from stdin: {err}")))?;
        Ok(buf)
    } else {
        tokio::fs::read_to_string(source)
            .await
            .map_err(|err| CliError::Runtime(format!("could not read {source}: {err}")))
    }
}

async fn cmd_add(ctx: &Ctx, args: &[String]) -> CliResult<()> {
    let filename = flag_value(args, "--filename");
    let referer = flag_value(args, "--referer");
    let cookies = flag_value(args, "--cookies");
    let from_file = flag_value(args, "--from-file");
    let dry_run = has_flag(args, "--dry-run");
    let wait = has_flag(args, "--wait");
    let mut urls = positionals(
        args,
        &["--filename", "--referer", "--cookies", "--from-file"],
    );
    if let Some(source) = &from_file {
        let text = read_url_source(source).await?;
        urls.extend(parse_url_list(&text));
    }
    if urls.is_empty() {
        return Err(usage(
            "add needs at least one URL (or --from-file <path|->)",
        ));
    }
    let mut written: Vec<PathBuf> = Vec::new();
    let mut items: Vec<serde_json::Value> = Vec::new();
    for raw_url in &urls {
        let parsed =
            url::Url::parse(raw_url).map_err(|_| usage(format!("invalid URL: {raw_url}")))?;
        if !matches!(
            parsed.scheme(),
            "http" | "https" | "ftp" | "ftps" | "sftp" | "magnet" | "torrent" | "file"
        ) {
            return Err(usage(format!("unsupported URL scheme in {raw_url}")));
        }
        let derived = if urls.len() == 1 {
            filename
                .clone()
                .unwrap_or_else(|| derive_file_name(raw_url))
        } else {
            derive_file_name(raw_url)
        };
        let name = sanitize_file_name(&derived);
        let mut payload = serde_json::json!({ "url": raw_url, "filename": name });
        if let Some(r) = &referer {
            payload["referer"] = serde_json::Value::String(r.clone());
        }
        if let Some(c) = &cookies {
            payload["cookies"] = serde_json::Value::String(c.clone());
        }
        if dry_run {
            if !ctx.json {
                println!(
                    "{} {} {}",
                    ctx.paint.yellow("[dry-run]"),
                    ctx.paint.cyan(&name),
                    ctx.paint.dim(&payload.to_string())
                );
            }
            items.push(serde_json::json!({
                "url": raw_url,
                "filename": name,
                "dry_run": true,
            }));
        } else {
            let path = write_inbox(ctx, &payload).await?;
            written.push(path);
            if !ctx.json {
                println!(
                    "{} {} {}",
                    ctx.paint.green("queued:"),
                    ctx.paint.bold(&name),
                    ctx.paint.dim(raw_url)
                );
            }
            items.push(serde_json::json!({
                "url": raw_url,
                "filename": name,
            }));
        }
    }
    if dry_run {
        if ctx.json {
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "dry_run": true,
                    "count": items.len(),
                    "items": items,
                }))
                .unwrap_or_default()
            );
        }
        return Ok(());
    }
    let running_pid = pdm_running_pid(ctx);
    let mut wait_state: Option<&str> = None;
    match running_pid {
        Some(pid) => {
            if !ctx.json {
                println!(
                    "{}",
                    ctx.paint.dim(&format!(
                        "PDM running (pid {pid}) — imports land within ~2s."
                    ))
                );
            }
            if wait {
                let deadline = std::time::Instant::now() + Duration::from_secs(10);
                loop {
                    let remaining = written.iter().filter(|p| p.exists()).count();
                    if remaining == 0 {
                        wait_state = Some("imported");
                        if !ctx.json {
                            println!("{}", ctx.paint.green("✓ imported by PDM"));
                        }
                        break;
                    }
                    if std::time::Instant::now() > deadline {
                        wait_state = Some("still_queued");
                        if !ctx.json {
                            println!("{} (still queued after 10s)", ctx.paint.yellow("… waiting"));
                        }
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(400)).await;
                }
            }
        }
        None => {
            if wait {
                wait_state = Some("queued_offline");
            }
            if !ctx.json {
                println!(
                    "{}",
                    ctx.paint.yellow(
                        "PDM is not running — files wait in the inbox and import on next launch."
                    )
                );
            }
        }
    }
    if ctx.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "queued": items,
                "count": items.len(),
                "pdm_running": running_pid.is_some(),
                "wait": wait_state,
            }))
            .unwrap_or_default()
        );
    }
    Ok(())
}

async fn cmd_list(ctx: &Ctx, args: &[String]) -> CliResult<()> {
    let pool = ctx.pool().await?;
    let mut rows = fetch_rows(&pool).await?;
    if let Some(status) = flag_value(args, "--status") {
        rows.retain(|r| r.status == status);
    }
    if let Some(search) = flag_value(args, "--search") {
        let needle = search.to_lowercase();
        rows.retain(|r| {
            r.file_name.to_lowercase().contains(&needle) || r.url.to_lowercase().contains(&needle)
        });
    }
    if let Some(limit_s) = flag_value(args, "--limit") {
        let limit: usize = limit_s
            .parse()
            .map_err(|_| usage("--limit needs a number"))?;
        rows.truncate(limit);
    }
    if ctx.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&rows).unwrap_or_else(|_| "[]".to_string())
        );
        return Ok(());
    }
    if rows.is_empty() {
        println!("{}", ctx.paint.yellow("No downloads found."));
        return Ok(());
    }
    let p = &ctx.paint;
    println!(
        "{}  {} {} {} {} {}",
        p.cyan(&p.bold(&pad("ID", 8))),
        p.cyan(&p.bold(&pad("Name", 36))),
        p.cyan(&p.bold(&pad("Status", 12))),
        p.cyan(&p.bold(&pad("Progress", 24))),
        p.cyan(&p.bold(&pad("Size", 10))),
        p.cyan(&p.bold("Speed"))
    );
    for row in &rows {
        println!(
            "{}  {} {} {} {} {}",
            p.cyan(&pad(&row.id[..8.min(row.id.len())], 8)),
            pad(&row.file_name, 36),
            p.status_padded(&row.status, 12),
            progress_cell(p, row),
            p.dim(&pad(&fmt_size(row.total_bytes), 10)),
            p.dim("—") // live speed exists only in the running app (see `status` in GUI)
        );
        if row.status == "failed" {
            if let Some(err) = &row.error {
                println!("{}  {}", p.dim("↳"), p.red(&truncate(err, 90)));
            }
        }
    }
    println!("{}", p.dim(&format!("{} download(s) shown", rows.len())));
    Ok(())
}

async fn cmd_status(ctx: &Ctx) -> CliResult<()> {
    let pool = ctx.pool().await?;
    let rows = fetch_rows(&pool).await?;
    let settings = fetch_settings(&pool).await?;
    let get = |k: &str, d: &str| settings.get(k).cloned().unwrap_or_else(|| d.to_string());
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut downloaded_total: i64 = 0;
    for r in &rows {
        *counts.entry(r.status.clone()).or_default() += 1;
        downloaded_total += r.downloaded_bytes.max(0);
    }
    let running = pdm_running_pid(ctx);
    let limit = match settings.get("global_speed_limit") {
        Some(v) if v.chars().any(|c| c.is_ascii_digit()) && v != "0" && !v.is_empty() => {
            format!("{} B/s", v)
        }
        _ => "unlimited".to_string(),
    };
    if ctx.json {
        let value = serde_json::json!({
            "running": running.is_some(),
            "pid": running,
            "total": rows.len(),
            "counts": counts,
            "downloaded_bytes": downloaded_total,
            "settings": {
                "max_concurrent": get("max_concurrent", "3"),
                "max_connections": get("max_connections", "32"),
                "max_total_connections": get("max_total_connections", "64"),
                "global_speed_limit": limit,
            },
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&value).unwrap_or_default()
        );
        return Ok(());
    }
    let p = &ctx.paint;
    match running {
        Some(pid) => println!("{} PDM running (pid {})", p.green("●"), pid),
        None => println!("{} PDM not running", p.red("●")),
    }
    let parts: Vec<String> = [
        "downloading",
        "connecting",
        "queued",
        "paused",
        "completed",
        "failed",
        "canceled",
    ]
    .iter()
    .filter_map(|s| counts.get(*s).map(|n| format!("{} {}", n, p.status(s))))
    .collect();
    println!(
        "{} {} {}",
        p.bold(&format!("{} total", rows.len())),
        p.dim("·"),
        parts.join(&p.dim(" · "))
    );
    println!(
        "{} {} · {} {}",
        p.dim("Downloaded:"),
        p.bold(&fmt_bytes(downloaded_total)),
        p.dim("Limit:"),
        p.cyan(&limit)
    );
    println!(
        "{} {} concurrent · {} conn/file · {} total budget",
        p.dim("Queue:"),
        p.cyan(&get("max_concurrent", "3")),
        p.cyan(&get("max_connections", "32")),
        p.cyan(&get("max_total_connections", "64"))
    );
    Ok(())
}

async fn cmd_control(ctx: &Ctx, action: &str, args: &[String]) -> CliResult<()> {
    let pool = ctx.pool().await?;
    let positional = positionals(args, &[]);
    if positional.len() == 1 && positional[0] == "all" && action != "cancel" {
        let (cmd_action, label) = match action {
            "pause" => ("pause_all", "Paused all downloads"),
            "resume" => ("resume_all", "Resumed all paused downloads"),
            _ => (action, ""),
        };
        run_command(ctx, cmd_action, serde_json::json!({})).await?;
        println!("{}", ctx.paint.green(label));
        return Ok(());
    }
    if positional.len() == 1 && positional[0] == "all" && action == "cancel" {
        let rows = fetch_rows(&pool).await?;
        let ids: Vec<String> = rows
            .iter()
            .filter(|r| matches!(r.status.as_str(), "downloading" | "connecting" | "queued"))
            .map(|r| r.id.clone())
            .collect();
        if ids.is_empty() {
            println!("{}", ctx.paint.yellow("Nothing to cancel."));
            return Ok(());
        }
        run_command(ctx, "cancel", serde_json::json!({ "ids": ids })).await?;
        println!(
            "{}",
            ctx.paint.green("Cancelled all active/queued downloads")
        );
        return Ok(());
    }
    if positional.is_empty() {
        return Err(usage(format!(
            "{action} needs an id (prefix ok), several ids, or 'all'"
        )));
    }
    let ids = resolve_ids(ctx, &pool, &positional).await?;
    let count = ids.len();
    let mut extra = serde_json::json!({ "ids": ids });
    if action == "remove" {
        extra["delete_files"] = serde_json::Value::Bool(has_flag(args, "--delete-files"));
    }
    run_command(ctx, action, extra).await?;
    let verb = match action {
        "pause" => "Paused",
        "resume" => "Resumed",
        "cancel" => "Cancelled",
        "remove" => "Removed",
        _ => action,
    };
    println!("{} {} download(s)", ctx.paint.green(verb), count);
    Ok(())
}

fn is_terminal_status(status: &str) -> bool {
    matches!(status, "completed" | "failed" | "canceled")
}

async fn cmd_wait(ctx: &Ctx, args: &[String]) -> CliResult<()> {
    let timeout: u64 = match flag_value(args, "--timeout") {
        Some(text) => text.parse().map_err(|_| usage("--timeout needs seconds"))?,
        None => 300,
    };
    let positional = positionals(args, &["--timeout"]);
    if positional.is_empty() {
        return Err(usage("wait needs at least one id (prefix ok)"));
    }
    let pool = ctx.pool().await?;
    let ids = resolve_ids(ctx, &pool, &positional).await?;
    let deadline = std::time::Instant::now() + Duration::from_secs(timeout);
    loop {
        let rows = fetch_rows(&pool).await?;
        let selected: Vec<Row> = ids
            .iter()
            .filter_map(|id| rows.iter().find(|r| &r.id == id).cloned())
            .collect();
        let done = selected.len() == ids.len()
            && selected.iter().all(|row| is_terminal_status(&row.status));
        if done {
            let failed = selected.iter().any(|row| row.status == "failed");
            let canceled = selected.iter().any(|row| row.status == "canceled");
            if ctx.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&selected).unwrap_or_else(|_| "[]".to_string())
                );
            } else {
                for row in &selected {
                    println!(
                        "{} {} {}",
                        ctx.paint.status(&row.status),
                        pad(&row.file_name, 36),
                        ctx.paint.dim(&row.id[..8.min(row.id.len())])
                    );
                    if row.status == "failed" {
                        if let Some(err) = &row.error {
                            println!(
                                "{}  {}",
                                ctx.paint.dim("↳"),
                                ctx.paint.red(&truncate(err, 90))
                            );
                        }
                    }
                }
                if !failed && !canceled {
                    println!("{}", ctx.paint.green("✓ all selected downloads completed"));
                }
            }
            if failed {
                return Err(CliError::Runtime(
                    "one or more downloads failed".to_string(),
                ));
            }
            if canceled {
                return Err(CliError::Runtime(
                    "one or more downloads were canceled".to_string(),
                ));
            }
            return Ok(());
        }
        if std::time::Instant::now() >= deadline {
            if ctx.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "timed_out": true,
                        "downloads": selected,
                    }))
                    .unwrap_or_default()
                );
            }
            return Err(CliError::Runtime(format!(
                "timed out after {timeout}s waiting for downloads"
            )));
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

async fn cmd_open_reveal(ctx: &Ctx, action: &str, args: &[String]) -> CliResult<()> {
    let pool = ctx.pool().await?;
    let positional = positionals(args, &[]);
    if positional.len() != 1 {
        return Err(usage(format!("{action} needs exactly one id")));
    }
    let ids = resolve_ids(ctx, &pool, &positional).await?;
    run_command(ctx, action, serde_json::json!({ "ids": ids })).await?;
    println!(
        "{}",
        ctx.paint.green(if action == "open_file" {
            "Opened file"
        } else {
            "Revealed in folder"
        })
    );
    Ok(())
}

async fn cmd_settings(ctx: &Ctx, args: &[String]) -> CliResult<()> {
    let pool = ctx.pool().await?;
    if args.first().map(|s| s.as_str()) == Some("set") {
        let pairs: Vec<String> = args[1..].to_vec();
        if pairs.is_empty() {
            return Err(usage("settings set needs at least one key=value pair"));
        }
        let mut map = serde_json::Map::new();
        for pair in &pairs {
            let (key, value) = pair
                .split_once('=')
                .ok_or_else(|| usage(format!("expected key=value, got '{pair}'")))?;
            if key.trim().is_empty() {
                return Err(usage(format!("empty key in '{pair}'")));
            }
            map.insert(
                key.trim().to_string(),
                serde_json::Value::String(value.trim().to_string()),
            );
        }
        run_command(ctx, "save_settings", serde_json::json!({ "settings": map })).await?;
        for (k, v) in &map {
            println!(
                "{} {} = {}",
                ctx.paint.green("✓"),
                ctx.paint.cyan(k),
                v.as_str().unwrap_or("")
            );
        }
        return Ok(());
    }
    if !args.is_empty() {
        return Err(usage("usage: pdm-cli settings [set key=value ...]"));
    }
    let settings = fetch_settings(&pool).await?;
    if ctx.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&settings).unwrap_or_else(|_| "{}".to_string())
        );
        return Ok(());
    }
    if settings.is_empty() {
        println!(
            "{}",
            ctx.paint
                .yellow("No settings stored yet (PDM defaults apply).")
        );
        return Ok(());
    }
    for (key, value) in &settings {
        println!("{} {}", ctx.paint.cyan(&pad(key, 28)), value);
    }
    Ok(())
}

async fn cmd_history(ctx: &Ctx, args: &[String]) -> CliResult<()> {
    let pool = ctx.pool().await?;
    let limit: i64 = flag_value(args, "--limit")
        .and_then(|v| v.parse().ok())
        .unwrap_or(20);
    let rows: Vec<HistoryRow> = sqlx::query_as(
        "SELECT file_name, url, destination, total_bytes, status, occurred_at \
         FROM download_history ORDER BY occurred_at DESC, id DESC LIMIT ?",
    )
    .bind(limit)
    .fetch_all(&pool)
    .await
    .map_err(|err| CliError::Runtime(format!("could not read history: {err}")))?;
    if ctx.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&rows).unwrap_or_else(|_| "[]".to_string())
        );
        return Ok(());
    }
    if rows.is_empty() {
        println!("{}", ctx.paint.yellow("No history yet."));
        return Ok(());
    }
    for r in &rows {
        println!(
            "{} {} {} {}",
            ctx.paint.dim(&r.occurred_at),
            ctx.paint.status(&r.status),
            pad(&r.file_name, 36),
            ctx.paint.dim(&fmt_size(r.total_bytes))
        );
    }
    Ok(())
}

async fn cmd_quit(ctx: &Ctx) -> CliResult<()> {
    run_command(ctx, "exit", serde_json::json!({})).await?;
    println!("{}", ctx.paint.green("PDM is shutting down…"));
    Ok(())
}

#[derive(Clone, serde::Deserialize)]
struct DeltaManifestFile {
    path: String,
    sha256: String,
    size: u64,
}

#[derive(Clone, serde::Deserialize)]
struct DeltaManifest {
    #[allow(dead_code)]
    base_version: String,
    #[allow(dead_code)]
    target_version: String,
    #[serde(default)]
    files: Vec<DeltaManifestFile>,
    #[serde(default)]
    removed: Vec<String>,
}

/// Portable relative path only: no absolute, drive, backslash, or traversal.
fn delta_path_is_safe(path: &str) -> bool {
    if path.is_empty() || path.contains('\\') || path.contains('\0') {
        return false;
    }
    let bytes = path.as_bytes();
    if bytes.first() == Some(&b'/') {
        return false;
    }
    if bytes.len() >= 2 && bytes[1] == b':' {
        return false;
    }
    path.split('/')
        .all(|component| !component.is_empty() && component != "." && component != "..")
}

fn delta_safe_join(base: &std::path::Path, relative: &str) -> Option<PathBuf> {
    if !delta_path_is_safe(relative) {
        return None;
    }
    let mut joined = base.to_path_buf();
    for component in relative.split('/') {
        joined.push(component);
    }
    Some(joined)
}

fn sha256_hex_file(path: &std::path::Path) -> CliResult<String> {
    use sha2::{Digest, Sha256};
    let mut file = std::fs::File::open(path)
        .map_err(|err| CliError::Runtime(format!("delta file {}: {err}", path.display())))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|err| CliError::Runtime(format!("delta file {}: {err}", path.display())))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

/// Copy beside destination, swap into place, restore backup on failure.
fn swap_delta_file(src: &std::path::Path, dest: &std::path::Path) -> CliResult<()> {
    let parent = dest
        .parent()
        .ok_or_else(|| CliError::Runtime("delta destination has no parent".to_string()))?;
    std::fs::create_dir_all(parent)
        .map_err(|err| CliError::Runtime(format!("delta dir {}: {err}", parent.display())))?;
    let file_name = dest
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_string());
    let tmp = parent.join(format!(".pdm-delta-tmp-{}-{file_name}", std::process::id()));
    let backup = parent.join(format!(".pdm-delta-bak-{}-{file_name}", std::process::id()));
    std::fs::copy(src, &tmp)
        .map_err(|err| CliError::Runtime(format!("delta stage {}: {err}", tmp.display())))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        if file_name.starts_with("pdm") {
            let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755));
        }
    }
    let _ = std::fs::remove_file(&backup);
    let had_existing = dest.exists();
    if had_existing {
        std::fs::rename(dest, &backup).map_err(|err| {
            let _ = std::fs::remove_file(&tmp);
            CliError::Runtime(format!("delta move current {}: {err}", dest.display()))
        })?;
    }
    match std::fs::rename(&tmp, dest) {
        Ok(()) => {
            let _ = std::fs::remove_file(&backup);
            Ok(())
        }
        Err(err) => {
            if had_existing {
                let _ = std::fs::rename(&backup, dest);
            }
            let _ = std::fs::remove_file(&tmp);
            Err(CliError::Runtime(format!(
                "delta install {}: {err}",
                dest.display()
            )))
        }
    }
}

fn apply_delta(delta_dir: &std::path::Path, install_dir: &std::path::Path) -> CliResult<()> {
    let raw = std::fs::read(delta_dir.join("delta-manifest.json"))
        .map_err(|err| CliError::Runtime(format!("delta manifest: {err}")))?;
    let manifest: DeltaManifest = serde_json::from_slice(&raw)
        .map_err(|err| CliError::Runtime(format!("delta manifest: {err}")))?;
    if manifest.files.is_empty() || manifest.files.len() > 512 || manifest.removed.len() > 512 {
        return Err(CliError::Runtime(
            "delta manifest rejected: bad entry count".to_string(),
        ));
    }
    // Verify everything first; swap only after all hashes pass.
    for file in &manifest.files {
        if !delta_path_is_safe(&file.path)
            || file.sha256.len() != 64
            || !file.sha256.chars().all(|c| c.is_ascii_hexdigit())
        {
            return Err(CliError::Runtime(format!(
                "unsafe delta entry: {}",
                file.path
            )));
        }
        let src = delta_safe_join(delta_dir, &file.path)
            .ok_or_else(|| CliError::Runtime("unsafe delta path".to_string()))?;
        if std::fs::metadata(&src).ok().map(|meta| meta.len()) != Some(file.size) {
            return Err(CliError::Runtime(format!(
                "delta size mismatch: {}",
                file.path
            )));
        }
        if !sha256_hex_file(&src)?.eq_ignore_ascii_case(&file.sha256) {
            return Err(CliError::Runtime(format!(
                "delta hash mismatch: {}",
                file.path
            )));
        }
    }
    for file in &manifest.files {
        let src = delta_safe_join(delta_dir, &file.path)
            .ok_or_else(|| CliError::Runtime("unsafe delta path".to_string()))?;
        let dest = delta_safe_join(install_dir, &file.path)
            .ok_or_else(|| CliError::Runtime("unsafe delta path".to_string()))?;
        swap_delta_file(&src, &dest)?;
    }
    for removed in &manifest.removed {
        if !delta_path_is_safe(removed) {
            return Err(CliError::Runtime(format!(
                "unsafe delta removal: {removed}"
            )));
        }
        if let Some(path) = delta_safe_join(install_dir, removed) {
            let _ = std::fs::remove_file(path);
        }
    }
    Ok(())
}

async fn cmd_update_apply(ctx: &Ctx, args: &[String]) -> CliResult<()> {
    let delta_dir = PathBuf::from(
        flag_value(args, "--delta-dir").ok_or_else(|| usage("--delta-dir needs a path"))?,
    );
    let install_dir = PathBuf::from(
        flag_value(args, "--install-dir").ok_or_else(|| usage("--install-dir needs a path"))?,
    );
    if let Some(pid) = flag_value(args, "--pid").and_then(|value| value.parse::<i32>().ok()) {
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        while pid_alive(pid) && std::time::Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        if pid_alive(pid) {
            return Err(CliError::Runtime(
                "timed out waiting for PDM to exit".to_string(),
            ));
        }
    }
    match apply_delta(&delta_dir, &install_dir) {
        Ok(()) => {
            for relative in ["pdm.exe", "pdm", "Contents/MacOS/pdm"] {
                let exe = install_dir.join(relative);
                if exe.is_file() {
                    std::process::Command::new(&exe).spawn().map_err(|err| {
                        CliError::Runtime(format!("launch {}: {err}", exe.display()))
                    })?;
                    break;
                }
            }
            println!("{}", ctx.paint.green("Delta update applied"));
            Ok(())
        }
        Err(err) => {
            let message = match &err {
                CliError::Usage(message) | CliError::Runtime(message) => message.clone(),
            };
            let _ = std::fs::write(delta_dir.join("apply-error.txt"), message);
            Err(err)
        }
    }
}

fn print_help(paint: &Paint) {
    let c = |s: &str| paint.cyan(s);
    let b = |s: &str| paint.bold(s);
    println!(
        "{}",
        b("pdm-cli") + &paint.dim(" — full control of PDM from the terminal")
    );
    println!();
    println!("{}", c("USAGE"));
    println!("  pdm-cli [global flags] <command> [args]");
    println!();
    println!("{}", c("COMMANDS"));
    println!("  {}            Queue URL(s) in PDM (inbox). Flags: --filename, --referer, --cookies, --from-file <path|->, --dry-run, --wait, --json", b("add <url>…"));
    println!(
        "  {}       List downloads. Flags: --status <s>, --search <text>, --limit <n>",
        b("list")
    );
    println!(
        "  {}          Summary: counts, downloaded bytes, queue, PDM running?",
        b("status")
    );
    println!(
        "  {}       Pause by id prefix (or 'all')",
        b("pause <id…|all>")
    );
    println!(
        "  {}      Resume by id prefix (or 'all')",
        b("resume <id…|all>")
    );
    println!(
        "  {}      Cancel by id prefix (or 'all' for active/queued)",
        b("cancel <id…|all>")
    );
    println!(
        "  {}          Wait until downloads finish. Flag: --timeout <secs>",
        b("wait <id…>")
    );
    println!(
        "  {}   Remove by id prefix. Flag: --delete-files",
        b("remove <id…>")
    );
    println!("  {}    Open the completed file for <id>", b("open <id>"));
    println!("  {}  Reveal <id> in the file manager", b("reveal <id>"));
    println!(
        "  {}            Show settings, or: settings set key=value …",
        b("settings")
    );
    println!(
        "  {}      Recent download history. Flag: --limit <n>",
        b("history")
    );
    println!("  {}            Ask PDM to shut down cleanly", b("quit"));
    println!(
        "  {}   Apply a verified delta update bundle, then relaunch PDM (internal)",
        b("update-apply")
    );
    println!(
        "  {}              Start the MCP stdio server for AI agents (pdm_add, pdm_list, pdm_pause, …)",
        b("mcp")
    );
    println!("  {}           This help", b("help"));
    println!();
    println!("{}", c("GLOBAL FLAGS"));
    println!(
        "  {}   Machine-readable JSON output (list/status/history/settings)",
        b("--json")
    );
    println!(
        "  {}        Disable colors (also honors NO_COLOR)",
        b("--no-color")
    );
    println!("  {}  Use a different PDM data dir", b("--data-dir <path>"));
    println!();
    println!("{}", c("EXAMPLES"));
    println!("  pdm-cli add https://example.com/big.iso --wait");
    println!("  pdm-cli add --from-file urls.txt --json");
    println!("  pdm-cli wait a1b2c3 --timeout 600");
    println!("  pdm-cli list --status downloading");
    println!("  pdm-cli pause a1b2c3");
    println!("  pdm-cli resume all");
    println!("  pdm-cli settings set max_concurrent=4 theme=dark");
    println!("  pdm-cli status --json");
    println!("  pdm-cli mcp   # MCP server (stdio) for Claude Desktop / Cursor / Codex / OpenCode");
}

// ------------------------------------------------------------------- main

async fn run() -> CliResult<()> {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let mut json = false;
    let mut no_color = false;
    let mut data_dir_override: Option<String> = None;
    let mut rest: Vec<String> = Vec::new();
    let mut i = 0;
    while i < raw.len() {
        match raw[i].as_str() {
            "--json" => json = true,
            "--no-color" => no_color = true,
            "--data-dir" => {
                if i + 1 >= raw.len() {
                    return Err(usage("--data-dir needs a path"));
                }
                data_dir_override = Some(raw[i + 1].clone());
                i += 2;
                continue;
            }
            other => rest.push(other.to_string()),
        }
        i += 1;
    }
    let color_enabled = !no_color
        && !json
        && std::env::var_os("NO_COLOR").is_none()
        && std::io::stdout().is_terminal();
    let paint = Paint {
        enabled: color_enabled,
    };
    let ctx = Ctx {
        paint,
        json,
        data_dir: resolve_data_dir(data_dir_override.as_deref())?,
    };
    let Some(command) = rest.first() else {
        print_help(&paint);
        return Err(usage("no command given"));
    };
    let args: Vec<String> = rest[1..].to_vec();
    match command.as_str() {
        "help" | "-h" | "--help" => {
            print_help(&paint);
            Ok(())
        }
        "mcp" => mcp::serve(&ctx).await,
        "add" => cmd_add(&ctx, &args).await,
        "list" | "ls" => cmd_list(&ctx, &args).await,
        "status" => cmd_status(&ctx).await,
        "pause" => cmd_control(&ctx, "pause", &args).await,
        "resume" => cmd_control(&ctx, "resume", &args).await,
        "cancel" => cmd_control(&ctx, "cancel", &args).await,
        "wait" => cmd_wait(&ctx, &args).await,
        "remove" => cmd_control(&ctx, "remove", &args).await,
        "open" => cmd_open_reveal(&ctx, "open_file", &args).await,
        "reveal" => cmd_open_reveal(&ctx, "reveal", &args).await,
        "settings" => cmd_settings(&ctx, &args).await,
        "history" => cmd_history(&ctx, &args).await,
        "quit" | "exit" => cmd_quit(&ctx).await,
        "update-apply" => cmd_update_apply(&ctx, &args).await,
        "version" | "-V" | "--version" => {
            println!("pdm-cli {}", env!("CARGO_PKG_VERSION"));
            println!(
                "{}",
                ctx.paint
                    .dim(&format!("data dir: {}", ctx.data_dir.display()))
            );
            match pdm_running_pid(&ctx) {
                Some(pid) => println!("{} PDM running (pid {})", ctx.paint.green("●"), pid),
                None => println!("{} PDM not running", ctx.paint.red("●")),
            }
            Ok(())
        }
        other => Err(usage(format!(
            "unknown command '{other}' — try: pdm-cli help"
        ))),
    }
}

fn error_label(code: &str) -> String {
    let colored = std::io::stderr().is_terminal() && std::env::var_os("NO_COLOR").is_none();
    if colored {
        format!("\u{1b}[{code}merror:\u{1b}[0m")
    } else {
        "error:".to_string()
    }
}

#[tokio::main(flavor = "multi_thread")]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::from(0),
        Err(CliError::Usage(msg)) => {
            eprintln!("{} {msg}", error_label("1;33"));
            ExitCode::from(2)
        }
        Err(CliError::Runtime(msg)) => {
            eprintln!("{} {msg}", error_label("1;31"));
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_file_lines_skip_blanks_and_comments() {
        let urls = parse_url_list(" https://a.example/1 \n\n# note\nhttps://b.example/2\n");
        assert_eq!(
            urls,
            vec![
                "https://a.example/1".to_string(),
                "https://b.example/2".to_string()
            ]
        );
    }

    #[test]
    fn terminal_statuses_are_explicit() {
        assert!(is_terminal_status("completed"));
        assert!(is_terminal_status("failed"));
        assert!(is_terminal_status("canceled"));
        assert!(!is_terminal_status("downloading"));
        assert!(!is_terminal_status("paused"));
    }

    #[test]
    fn delta_paths_reject_traversal() {
        for bad in ["../evil", "/abs", "a\\b", "C:/evil", "a//b", "./x", ""] {
            assert!(!delta_path_is_safe(bad), "{bad}");
            assert!(delta_safe_join(&PathBuf::from("base"), bad).is_none());
        }
        assert!(delta_path_is_safe("pdm.exe"));
        assert!(delta_path_is_safe("sub/dir/file.bin"));
        assert!(delta_safe_join(&PathBuf::from("base"), "sub/file.bin").is_some());
    }
}
