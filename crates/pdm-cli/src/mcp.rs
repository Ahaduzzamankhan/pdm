//! MCP stdio server (`pdm-cli mcp`): same exe serves agent tools via
//! newline JSON-RPC; reuses CLI inbox/commands/DB, no engine/GUI.

use std::io::{BufRead, Write};

use serde_json::{json, Value};

use crate::{
    derive_file_name, fetch_rows, fetch_settings, pdm_running_pid, pid_alive, resolve_ids,
    run_command, sanitize_file_name, write_inbox, CliError, Ctx,
};

fn cli_err(err: CliError) -> String {
    match err {
        CliError::Usage(m) | CliError::Runtime(m) => m,
    }
}

/// Rows are (pid, ppid, is_mcp_server); pick stale siblings of `mine`.
fn stale_siblings(entries: &[(i32, i32, bool)], mine: i32, parent: i32) -> Vec<i32> {
    entries
        .iter()
        .filter_map(|(pid, ppid, is_mcp)| {
            (*is_mcp && *ppid == parent && *pid != mine).then_some(*pid)
        })
        .collect()
}

#[cfg(windows)]
fn windows_snapshot() -> Vec<(i32, i32, bool)> {
    let script = "Get-CimInstance Win32_Process -Filter \"Name='pdm-cli.exe'\" | ForEach-Object { \"$($_.ProcessId) $($_.ParentProcessId) $($_.CommandLine)\" }";
    let Ok(out) = std::process::Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            script,
        ])
        .output()
    else {
        return Vec::new();
    };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let pid: i32 = parts.next()?.parse().ok()?;
            let ppid: i32 = parts.next()?.parse().ok()?;
            let is_mcp = line.split_whitespace().any(|token| token == "mcp");
            Some((pid, ppid, is_mcp))
        })
        .collect()
}

#[cfg(windows)]
fn windows_parent_pid(mine: i32) -> Option<i32> {
    let script =
        format!("(Get-CimInstance Win32_Process -Filter \"ProcessId={mine}\").ParentProcessId");
    let out = std::process::Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            &script,
        ])
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

#[cfg(target_os = "linux")]
fn linux_snapshot() -> Vec<(i32, i32, bool)> {
    let mut rows = Vec::new();
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return rows;
    };
    for entry in entries.flatten() {
        let Ok(pid) = entry.file_name().to_string_lossy().parse::<i32>() else {
            continue;
        };
        let Ok(stat) = std::fs::read_to_string(entry.path().join("stat")) else {
            continue;
        };
        let Some((_, rest)) = stat.rsplit_once(") ") else {
            continue;
        };
        let Some(ppid) = rest.split_whitespace().nth(1).and_then(|v| v.parse().ok()) else {
            continue;
        };
        let Ok(cmdline) = std::fs::read(entry.path().join("cmdline")) else {
            continue;
        };
        let args: Vec<String> = cmdline
            .split(|b| *b == 0)
            .filter(|part| !part.is_empty())
            .map(|part| String::from_utf8_lossy(part).into_owned())
            .collect();
        let is_mcp = args
            .first()
            .map(|first| first.contains("pdm-cli"))
            .unwrap_or(false)
            && args.iter().any(|arg| arg == "mcp");
        rows.push((pid, ppid, is_mcp));
    }
    rows
}

#[cfg(target_os = "macos")]
fn macos_snapshot() -> Vec<(i32, i32, bool)> {
    let Ok(out) = std::process::Command::new("ps")
        .args(["-eo", "pid=,ppid=,args="])
        .output()
    else {
        return Vec::new();
    };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let pid: i32 = parts.next()?.parse().ok()?;
            let ppid: i32 = parts.next()?.parse().ok()?;
            let args: Vec<&str> = parts.collect();
            let is_mcp = args
                .first()
                .map(|first| first.contains("pdm-cli"))
                .unwrap_or(false)
                && args.iter().any(|arg| *arg == "mcp");
            Some((pid, ppid, is_mcp))
        })
        .collect()
}

/// (pid, ppid, is_mcp_server) for candidate pdm-cli processes on this OS.
fn snapshot_processes() -> Vec<(i32, i32, bool)> {
    #[cfg(windows)]
    {
        windows_snapshot()
    }
    #[cfg(target_os = "linux")]
    {
        linux_snapshot()
    }
    #[cfg(target_os = "macos")]
    {
        macos_snapshot()
    }
    #[cfg(all(not(windows), not(any(target_os = "linux", target_os = "macos"))))]
    {
        Vec::new()
    }
}

fn mcp_parent_pid() -> Option<i32> {
    #[cfg(unix)]
    {
        Some(unsafe { libc::getppid() })
    }
    #[cfg(windows)]
    {
        windows_parent_pid(std::process::id() as i32)
    }
    #[cfg(not(any(unix, windows)))]
    {
        None
    }
}

fn kill_process(pid: i32) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/F"])
            .output();
    }
    #[cfg(unix)]
    {
        let _ = std::process::Command::new("kill")
            .arg(pid.to_string())
            .status();
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = pid;
    }
}

/// Reap superseded same-parent servers; exit when the parent dies.
fn supervise_mcp_process() {
    let mine = std::process::id() as i32;
    let Some(parent) = mcp_parent_pid() else {
        return;
    };
    for pid in stale_siblings(&snapshot_processes(), mine, parent) {
        kill_process(pid);
    }
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_secs(2));
        let alive = {
            #[cfg(unix)]
            {
                let ppid = unsafe { libc::getppid() };
                ppid == parent
            }
            #[cfg(windows)]
            {
                pid_alive(parent)
            }
            #[cfg(not(any(unix, windows)))]
            {
                true
            }
        };
        if !alive {
            std::process::exit(0);
        }
    });
}

/// Serve stdin requests until EOF (launched by MCP client as stdio server).
pub(crate) async fn serve(ctx: &Ctx) -> Result<(), CliError> {
    supervise_mcp_process();
    let stdin = std::io::stdin();
    let lines = stdin.lock().lines();
    let mut stdout = std::io::BufWriter::new(std::io::stdout().lock());
    for line in lines {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let request: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(_) => {
                let resp = json!({
                    "jsonrpc": "2.0",
                    "id": null,
                    "error": {"code": -32700, "message": "parse error"},
                });
                writeln!(stdout, "{resp}")
                    .map_err(|e| CliError::Runtime(format!("could not write MCP response: {e}")))?;
                stdout
                    .flush()
                    .map_err(|e| CliError::Runtime(format!("could not flush MCP response: {e}")))?;
                continue;
            }
        };
        if let Some(resp) = handle(ctx, &request).await {
            writeln!(stdout, "{resp}")
                .map_err(|e| CliError::Runtime(format!("could not write MCP response: {e}")))?;
            stdout
                .flush()
                .map_err(|e| CliError::Runtime(format!("could not flush MCP response: {e}")))?;
        }
    }
    Ok(())
}

fn ok(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn err(id: Value, code: i64, message: impl Into<String>) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {"code": code, "message": message.into()},
    })
}

async fn handle(ctx: &Ctx, req: &Value) -> Option<Value> {
    let id = req.get("id")?.clone();
    let method = req.get("method").and_then(Value::as_str).unwrap_or("");
    let params = req.get("params").cloned().unwrap_or(Value::Null);
    match method {
        "initialize" => {
            let version = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or("2024-11-05")
                .to_string();
            Some(ok(
                id,
                json!({
                    "protocolVersion": version,
                    "capabilities": { "tools": {} },
                    "serverInfo": {
                        "name": "pdm",
                        "title": "PDM Download Manager",
                        "version": env!("CARGO_PKG_VERSION"),
                    },
                }),
            ))
        }
        "ping" => Some(ok(id, json!({}))),
        "tools/list" => Some(ok(id, json!({ "tools": tools() }))),
        "tools/call" => {
            let name = params
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            match call_tool(ctx, &name, &args).await {
                Ok(value) => Some(ok(id, tool_ok(value))),
                Err(message) => Some(ok(id, tool_error(message))),
            }
        }
        other => Some(err(id, -32601, format!("method not found: {other}"))),
    }
}

fn tool_ok(value: Value) -> Value {
    let text = serde_json::to_string_pretty(&value).unwrap_or_default();
    let structured = if value.is_object() {
        value
    } else {
        json!({ "items": value })
    };
    json!({
        "content": [{ "type": "text", "text": text }],
        "structuredContent": structured,
    })
}

fn tool_error(message: String) -> Value {
    json!({
        "content": [{ "type": "text", "text": message }],
        "isError": true,
    })
}

fn tools() -> Vec<Value> {
    let obj = |properties: Value, extra: Value| {
        let mut schema = json!({ "type": "object", "properties": properties });
        if let (Some(s), Some(e)) = (schema.as_object_mut(), extra.as_object()) {
            for (k, v) in e {
                s.insert(k.clone(), v.clone());
            }
        }
        schema
    };
    let ids_schema = json!({
        "type": "array",
        "items": { "type": "string" },
        "description": "Download id(s) or unique id prefixes (see pdm_list). Pass [\"all\"] for pause/resume/cancel-all where supported.",
        "minItems": 1,
    });
    vec![
        json!({
            "name": "pdm_add",
            "description": "Queue download URL(s) in PDM via the inbox (works even while PDM is closed; imports within ~2s once running).",
            "inputSchema": obj(json!({
                "urls": { "type": "array", "items": { "type": "string" }, "minItems": 1, "maxItems": 50, "description": "URLs to download (http/https/ftp/ftps/sftp/magnet/torrent/file)." },
                "filename": { "type": "string", "description": "File name override (single-URL calls only)." },
                "referer": { "type": "string", "description": "Optional Referer header sent to the primary host only." },
            }), json!({ "required": ["urls"] })),
        }),
        json!({
            "name": "pdm_list",
            "description": "List downloads from PDM's local database.",
            "inputSchema": obj(json!({
                "status": { "type": "string", "description": "Optional exact status filter (downloading, queued, paused, completed, failed, …)." },
                "search": { "type": "string", "description": "Optional case-insensitive substring match on file name or URL." },
                "limit": { "type": "integer", "minimum": 1, "maximum": 1000, "description": "Maximum rows to return (default 100)." },
            }), json!({})),
        }),
        json!({
            "name": "pdm_status",
            "description": "PDM running state, download counts, downloaded bytes and queue settings.",
            "inputSchema": obj(json!({}), json!({})),
        }),
        json!({
            "name": "pdm_pause",
            "description": "Pause downloads by id/prefix, or [\"all\"].",
            "inputSchema": obj(json!({ "ids": ids_schema.clone() }), json!({ "required": ["ids"] })),
        }),
        json!({
            "name": "pdm_resume",
            "description": "Resume paused downloads by id/prefix, or [\"all\"].",
            "inputSchema": obj(json!({ "ids": ids_schema.clone() }), json!({ "required": ["ids"] })),
        }),
        json!({
            "name": "pdm_cancel",
            "description": "Cancel downloads by id/prefix. [\"all\"] cancels active/queued downloads only.",
            "inputSchema": obj(json!({ "ids": ids_schema.clone() }), json!({ "required": ["ids"] })),
        }),
        json!({
            "name": "pdm_remove",
            "description": "Remove downloads by id/prefix. delete_files also deletes the files on disk (destructive).",
            "inputSchema": obj(json!({
                "ids": ids_schema.clone(),
                "delete_files": { "type": "boolean", "default": false },
            }), json!({ "required": ["ids"] })),
            "annotations": { "destructiveHint": true },
        }),
        json!({
            "name": "pdm_open",
            "description": "Open a completed download's file with its default app.",
            "inputSchema": obj(json!({ "id": { "type": "string", "description": "Download id or unique prefix." } }), json!({ "required": ["id"] })),
        }),
        json!({
            "name": "pdm_reveal",
            "description": "Reveal a download's file in the system file manager.",
            "inputSchema": obj(json!({ "id": { "type": "string", "description": "Download id or unique prefix." } }), json!({ "required": ["id"] })),
        }),
        json!({
            "name": "pdm_history",
            "description": "Recent download history rows.",
            "inputSchema": obj(json!({
                "limit": { "type": "integer", "minimum": 1, "maximum": 200, "description": "Maximum rows (default 20)." },
            }), json!({})),
        }),
        json!({
            "name": "pdm_settings",
            "description": "Read PDM settings (key/value map).",
            "inputSchema": obj(json!({}), json!({})),
        }),
        json!({
            "name": "pdm_settings_set",
            "description": "Update PDM settings by sending save_settings to the running app.",
            "inputSchema": obj(json!({
                "settings": {
                    "type": "object",
                    "additionalProperties": { "type": ["string", "number", "boolean"] },
                    "description": "Key/value pairs to save (same keys as pdm_settings and pdm-cli settings set).",
                },
            }), json!({ "required": ["settings"] })),
        }),
        json!({
            "name": "pdm_wait",
            "description": "Wait until the selected downloads reach completed, failed or canceled.",
            "inputSchema": obj(json!({
                "ids": ids_schema.clone(),
                "timeout_secs": { "type": "integer", "minimum": 1, "maximum": 300, "description": "Maximum wait time in seconds (default 30)." },
            }), json!({ "required": ["ids"] })),
        }),
    ]
}

fn string_array(args: &Value, key: &str) -> Result<Vec<String>, String> {
    let arr = args
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| format!("'{key}' must be an array of strings"))?;
    let mut out = Vec::new();
    for item in arr {
        let s = item
            .as_str()
            .ok_or_else(|| format!("'{key}' must contain only strings"))?;
        if !s.is_empty() {
            out.push(s.to_string());
        }
    }
    if out.is_empty() {
        return Err(format!("'{key}' must not be empty"));
    }
    Ok(out)
}

async fn call_tool(ctx: &Ctx, name: &str, args: &Value) -> Result<Value, String> {
    match name {
        "pdm_add" => tool_add(ctx, args).await,
        "pdm_list" => tool_list(ctx, args).await,
        "pdm_status" => tool_status(ctx).await,
        "pdm_pause" => tool_control(ctx, "pause", args, false).await,
        "pdm_resume" => tool_control(ctx, "resume", args, false).await,
        "pdm_cancel" => tool_control(ctx, "cancel", args, false).await,
        "pdm_remove" => tool_control(ctx, "remove", args, true).await,
        "pdm_open" => tool_open_reveal(ctx, "open_file", args).await,
        "pdm_reveal" => tool_open_reveal(ctx, "reveal", args).await,
        "pdm_history" => tool_history(ctx, args).await,
        "pdm_settings" => tool_settings(ctx).await,
        "pdm_settings_set" => tool_settings_set(ctx, args).await,
        "pdm_wait" => tool_wait(ctx, args).await,
        other => Err(format!("unknown tool: {other}")),
    }
}

async fn tool_add(ctx: &Ctx, args: &Value) -> Result<Value, String> {
    let urls = string_array(args, "urls")?;
    if urls.len() > 50 {
        return Err("'urls' supports at most 50 URLs".to_string());
    }
    let filename = args.get("filename").and_then(Value::as_str);
    let referer = args.get("referer").and_then(Value::as_str);
    let mut queued: Vec<Value> = Vec::new();
    for raw_url in &urls {
        let parsed = url::Url::parse(raw_url).map_err(|_| format!("invalid URL: {raw_url}"))?;
        if !matches!(
            parsed.scheme(),
            "http" | "https" | "ftp" | "ftps" | "sftp" | "magnet" | "torrent" | "file"
        ) {
            return Err(format!("unsupported URL scheme in {raw_url}"));
        }
        let derived = if urls.len() == 1 {
            filename
                .map(str::to_string)
                .unwrap_or_else(|| derive_file_name(raw_url))
        } else {
            derive_file_name(raw_url)
        };
        let name = sanitize_file_name(&derived);
        let mut payload = json!({ "url": raw_url, "filename": name });
        if let Some(r) = referer {
            payload["referer"] = Value::String(r.to_string());
        }
        write_inbox(ctx, &payload).await.map_err(cli_err)?;
        queued.push(json!({ "url": raw_url, "filename": name }));
    }
    Ok(json!({
        "queued": queued,
        "count": queued.len(),
        "pdm_running": pdm_running_pid(ctx).is_some(),
        "note": "Imports land in PDM within ~2s once running; queued offline otherwise.",
    }))
}

async fn tool_list(ctx: &Ctx, args: &Value) -> Result<Value, String> {
    let pool = ctx.pool().await.map_err(cli_err)?;
    let mut rows = fetch_rows(&pool).await.map_err(cli_err)?;
    if let Some(status) = args.get("status").and_then(Value::as_str) {
        rows.retain(|r| r.status == status);
    }
    if let Some(search) = args.get("search").and_then(Value::as_str) {
        let needle = search.to_lowercase();
        rows.retain(|r| {
            r.file_name.to_lowercase().contains(&needle) || r.url.to_lowercase().contains(&needle)
        });
    }
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(100)
        .clamp(1, 1000) as usize;
    rows.truncate(limit);
    serde_json::to_value(&rows).map_err(|e| e.to_string())
}

async fn tool_status(ctx: &Ctx) -> Result<Value, String> {
    let pool = ctx.pool().await.map_err(cli_err)?;
    let rows = fetch_rows(&pool).await.map_err(cli_err)?;
    let settings = fetch_settings(&pool).await.map_err(cli_err)?;
    let mut counts: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    let mut downloaded_total: i64 = 0;
    for r in &rows {
        *counts.entry(r.status.clone()).or_default() += 1;
        downloaded_total += r.downloaded_bytes.max(0);
    }
    let running = pdm_running_pid(ctx);
    Ok(json!({
        "running": running.is_some(),
        "pid": running,
        "total": rows.len(),
        "counts": counts,
        "downloaded_bytes": downloaded_total,
        "settings": settings,
    }))
}

async fn tool_control(
    ctx: &Ctx,
    action: &str,
    args: &Value,
    allow_delete_files: bool,
) -> Result<Value, String> {
    let ids = string_array(args, "ids")?;
    let pool = ctx.pool().await.map_err(cli_err)?;
    if ids.len() == 1 && ids[0] == "all" {
        let (cmd_action, resolved) = match action {
            "pause" => ("pause_all", Vec::new()),
            "resume" => ("resume_all", Vec::new()),
            "cancel" => {
                let rows = fetch_rows(&pool).await.map_err(cli_err)?;
                let active: Vec<String> = rows
                    .iter()
                    .filter(|r| {
                        matches!(r.status.as_str(), "downloading" | "connecting" | "queued")
                    })
                    .map(|r| r.id.clone())
                    .collect();
                if active.is_empty() {
                    return Ok(
                        json!({ "ok": true, "action": action, "ids": [], "note": "nothing active to cancel" }),
                    );
                }
                ("cancel", active)
            }
            _ => {
                return Err(format!(
                    "'{action}' does not support \"all\"; pass explicit ids"
                ))
            }
        };
        let result = run_command(ctx, cmd_action, json!({ "ids": resolved.clone() }))
            .await
            .map_err(cli_err)?;
        return Ok(json!({ "ok": true, "action": action, "ids": resolved, "result": result }));
    }
    let resolved = resolve_ids(ctx, &pool, &ids).await.map_err(cli_err)?;
    let mut extra = json!({ "ids": resolved.clone() });
    if allow_delete_files {
        extra["delete_files"] = Value::Bool(
            args.get("delete_files")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        );
    }
    let result = run_command(ctx, action, extra).await.map_err(cli_err)?;
    Ok(json!({ "ok": true, "action": action, "ids": resolved, "result": result }))
}

async fn tool_open_reveal(ctx: &Ctx, action: &str, args: &Value) -> Result<Value, String> {
    let id = args
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| "'id' (string) is required".to_string())?;
    let pool = ctx.pool().await.map_err(cli_err)?;
    let resolved = resolve_ids(ctx, &pool, &[id.to_string()])
        .await
        .map_err(cli_err)?;
    let result = run_command(ctx, action, json!({ "ids": resolved.clone() }))
        .await
        .map_err(cli_err)?;
    Ok(json!({ "ok": true, "action": action, "ids": resolved, "result": result }))
}

async fn tool_history(ctx: &Ctx, args: &Value) -> Result<Value, String> {
    let pool = ctx.pool().await.map_err(cli_err)?;
    let limit = args
        .get("limit")
        .and_then(Value::as_i64)
        .unwrap_or(20)
        .clamp(1, 200);
    let rows: Vec<crate::HistoryRow> = sqlx::query_as(
        "SELECT file_name, url, destination, total_bytes, status, occurred_at \
         FROM download_history ORDER BY occurred_at DESC, id DESC LIMIT ?",
    )
    .bind(limit)
    .fetch_all(&pool)
    .await
    .map_err(|err| format!("could not read history: {err}"))?;
    serde_json::to_value(&rows).map_err(|e| e.to_string())
}

async fn tool_settings(ctx: &Ctx) -> Result<Value, String> {
    let pool = ctx.pool().await.map_err(cli_err)?;
    let settings = fetch_settings(&pool).await.map_err(cli_err)?;
    Ok(json!({ "settings": settings }))
}

async fn tool_settings_set(ctx: &Ctx, args: &Value) -> Result<Value, String> {
    let map = args
        .get("settings")
        .and_then(Value::as_object)
        .ok_or_else(|| "'settings' must be an object of key/value pairs".to_string())?;
    if map.is_empty() {
        return Err("'settings' must not be empty".to_string());
    }
    let mut payload = serde_json::Map::new();
    for (key, value) in map {
        if key.trim().is_empty() {
            return Err("setting keys must not be empty".to_string());
        }
        let text = match value {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            Value::Bool(b) => b.to_string(),
            _ => {
                return Err(format!(
                    "setting '{key}' must be a string, number or boolean"
                ))
            }
        };
        payload.insert(key.trim().to_string(), Value::String(text));
    }
    let saved = payload.clone();
    let result = run_command(ctx, "save_settings", json!({ "settings": payload }))
        .await
        .map_err(cli_err)?;
    Ok(json!({ "ok": true, "settings": saved, "result": result }))
}

async fn tool_wait(ctx: &Ctx, args: &Value) -> Result<Value, String> {
    let ids = string_array(args, "ids")?;
    let timeout = args
        .get("timeout_secs")
        .and_then(Value::as_u64)
        .unwrap_or(30)
        .clamp(1, 300);
    let pool = ctx.pool().await.map_err(cli_err)?;
    let resolved = resolve_ids(ctx, &pool, &ids).await.map_err(cli_err)?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(timeout);
    loop {
        let rows = fetch_rows(&pool).await.map_err(cli_err)?;
        let selected: Vec<&crate::Row> = resolved
            .iter()
            .filter_map(|id| rows.iter().find(|row| &row.id == id))
            .collect();
        let done = selected.len() == resolved.len()
            && selected
                .iter()
                .all(|row| crate::is_terminal_status(&row.status));
        if done {
            let downloads = serde_json::to_value(&selected).map_err(|e| e.to_string())?;
            return Ok(json!({
                "done": true,
                "ids": resolved,
                "downloads": downloads,
            }));
        }
        if std::time::Instant::now() >= deadline {
            let downloads = serde_json::to_value(&selected).map_err(|e| e.to_string())?;
            return Err(format!(
                "timed out after {timeout}s waiting for downloads: {}",
                serde_json::to_string(&downloads).unwrap_or_default()
            ));
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Paint;

    fn test_ctx() -> (Ctx, std::path::PathBuf) {
        // Unique per test even when threads start together.
        static TEST_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = TEST_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("pdm-mcp-test-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        (
            Ctx {
                paint: Paint { enabled: false },
                json: false,
                data_dir: dir.clone(),
            },
            dir,
        )
    }

    fn req(id: u64, method: &str, params: Value) -> Value {
        json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
    }

    #[tokio::test]
    async fn initialize_shape() {
        let (ctx, dir) = test_ctx();
        let resp = handle(
            &ctx,
            &req(1, "initialize", json!({ "protocolVersion": "2024-11-05" })),
        )
        .await
        .expect("response");
        assert_eq!(resp["result"]["serverInfo"]["name"], "pdm");
        assert_eq!(resp["result"]["protocolVersion"], "2024-11-05");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn tools_list_has_core_tools() {
        let (ctx, dir) = test_ctx();
        let resp = handle(&ctx, &req(2, "tools/list", json!({})))
            .await
            .expect("response");
        let names: Vec<&str> = resp["result"]["tools"]
            .as_array()
            .expect("tools array")
            .iter()
            .filter_map(|t| t.get("name").and_then(Value::as_str))
            .collect();
        for expected in [
            "pdm_add",
            "pdm_list",
            "pdm_status",
            "pdm_pause",
            "pdm_cancel",
            "pdm_remove",
            "pdm_settings_set",
            "pdm_wait",
        ] {
            assert!(names.contains(&expected), "missing tool {expected}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn unknown_method_and_notification() {
        let (ctx, dir) = test_ctx();
        let resp = handle(&ctx, &req(3, "bogus/method", json!({})))
            .await
            .expect("response");
        assert_eq!(resp["error"]["code"], -32601);
        // Notifications (no id) get no response.
        let notif = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
        assert!(handle(&ctx, &notif).await.is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn add_tool_writes_inbox_and_rejects_bad_scheme() {
        let (ctx, dir) = test_ctx();
        let resp = handle(
            &ctx,
            &req(
                4,
                "tools/call",
                json!({
                    "name": "pdm_add",
                    "arguments": { "urls": ["https://example.com/big.iso"] },
                }),
            ),
        )
        .await
        .expect("response");
        assert_ne!(resp["result"]["isError"], true);
        let inbox = dir.join("inbox");
        let files: Vec<_> = std::fs::read_dir(&inbox)
            .expect("inbox")
            .filter_map(|e| e.ok())
            .collect();
        assert_eq!(files.len(), 1);
        let text = std::fs::read_to_string(files[0].path()).expect("capture json");
        let payload: Value = serde_json::from_str(&text).expect("valid json");
        assert_eq!(payload["url"], "https://example.com/big.iso");
        assert_eq!(payload["filename"], "big.iso");

        let bad = handle(
            &ctx,
            &req(
                5,
                "tools/call",
                json!({
                    "name": "pdm_add",
                    "arguments": { "urls": ["javascript:alert(1)"] },
                }),
            ),
        )
        .await
        .expect("response");
        assert_eq!(bad["result"]["isError"], true);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn settings_set_rejects_empty_payload() {
        let (ctx, dir) = test_ctx();
        let resp = handle(
            &ctx,
            &req(
                7,
                "tools/call",
                json!({"name": "pdm_settings_set", "arguments": {"settings": {}}}),
            ),
        )
        .await
        .expect("response");
        assert_eq!(resp["result"]["isError"], true);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn stale_sibling_selection() {
        let entries = vec![
            (100, 42, true),
            (101, 42, true),
            (102, 42, false),
            (103, 99, true),
            (104, 42, true),
        ];
        assert_eq!(stale_siblings(&entries, 104, 42), vec![100, 101]);
        assert!(stale_siblings(&entries, 100, 42).contains(&104));
    }

    #[tokio::test]
    async fn list_result_structured_content_is_object() {
        let (ctx, dir) = test_ctx();
        // Seed an empty database so pdm_list returns an empty array.
        let seed_pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(
                sqlx::sqlite::SqliteConnectOptions::new()
                    .filename(dir.join("pdm.db"))
                    .create_if_missing(true),
            )
            .await
            .expect("seed db");
        for stmt in [
            "CREATE TABLE categories (id TEXT PRIMARY KEY, name TEXT NOT NULL)",
            "CREATE TABLE downloads (id TEXT PRIMARY KEY, url TEXT NOT NULL, final_url TEXT, file_name TEXT NOT NULL, destination TEXT NOT NULL, category_id TEXT, total_bytes INTEGER, downloaded_bytes INTEGER NOT NULL, status TEXT NOT NULL, error TEXT, created_at TEXT NOT NULL, connections INTEGER NOT NULL)",
        ] {
            sqlx::query(stmt)
                .execute(&seed_pool)
                .await
                .expect("seed table");
        }
        seed_pool.close().await;
        let resp = handle(
            &ctx,
            &req(
                6,
                "tools/call",
                json!({ "name": "pdm_list", "arguments": {} }),
            ),
        )
        .await
        .expect("response");
        assert_ne!(resp["result"]["isError"], true);
        assert!(resp["result"]["structuredContent"].is_object());
        let _ = std::fs::remove_dir_all(dir);
    }
}
