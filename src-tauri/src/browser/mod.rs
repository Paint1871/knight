use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, WebviewUrl, WebviewWindowBuilder};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;

use crate::providers::cli::build_augmented_path;
use crate::state::{AppState, DevServerInfo, RunningDevServer};

/// Resolves a URL request path safely inside `projects_root`, blocking traversal (`..`).
pub fn resolve_safe_path(projects_root: &Path, request_path: &str) -> Option<PathBuf> {
    let clean_path = request_path
        .split('?')
        .next()
        .unwrap_or("/")
        .trim_start_matches('/');

    let decoded = percent_decode(clean_path);
    let rel = Path::new(&decoded);
    for comp in rel.components() {
        if matches!(
            comp,
            std::path::Component::ParentDir
                | std::path::Component::RootDir
                | std::path::Component::Prefix(_)
        ) {
            return None;
        }
    }

    let mut candidate = projects_root.join(rel);
    if candidate.is_dir() {
        candidate = candidate.join("index.html");
    }

    let canonical_root = std::fs::canonicalize(projects_root).ok()?;
    let canonical_file = std::fs::canonicalize(&candidate).ok()?;
    if canonical_file.starts_with(&canonical_root) && canonical_file.is_file() {
        Some(canonical_file)
    } else {
        None
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex_str, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn content_type_for(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_lowercase())
        .as_deref()
    {
        Some("html") | Some("htm") => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("js") | Some("mjs") => "application/javascript; charset=utf-8",
        Some("json") => "application/json; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("ico") => "image/x-icon",
        Some("txt") | Some("md") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

pub async fn start_preview_server(state: Arc<AppState>) -> Result<u16, String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("Failed binding preview server: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("Failed reading preview port: {e}"))?
        .port();

    tokio::spawn(async move {
        loop {
            match listener.accept().await {
                Ok((stream, _)) => {
                    let state_ref = state.clone();
                    tokio::spawn(async move {
                        let root_dir = {
                            let guard = state_ref.settings.lock().await;
                            PathBuf::from(&guard.projects_root)
                        };
                        let _ = handle_connection(stream, &root_dir).await;
                    });
                }
                Err(_) => break,
            }
        }
    });

    Ok(port)
}

async fn handle_connection(mut stream: TcpStream, projects_root: &Path) -> Result<(), String> {
    let mut buf = [0u8; 4096];
    let n = stream
        .read(&mut buf)
        .await
        .map_err(|e| format!("Read error: {e}"))?;
    if n == 0 {
        return Ok(());
    }
    let req = String::from_utf8_lossy(&buf[..n]);
    let first_line = req.lines().next().unwrap_or("");
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("/");

    if method != "GET" && method != "HEAD" {
        let resp = "HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        let _ = stream.write_all(resp.as_bytes()).await;
        return Ok(());
    }

    if let Some(file_path) = resolve_safe_path(projects_root, target) {
        if let Ok(raw_bytes) = tokio::fs::read(&file_path).await {
            let mime = content_type_for(&file_path);
            let target_clean = target.split('?').next().unwrap_or("/").trim_start_matches('/');
            let is_html = mime.starts_with("text/html") && !target_clean.starts_with("_knight/");
            let bytes = if is_html {
                inject_console_error_hook(&raw_bytes)
            } else {
                raw_bytes
            };
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n",
                bytes.len()
            );
            let _ = stream.write_all(header.as_bytes()).await;
            if method == "GET" {
                let _ = stream.write_all(&bytes).await;
            }
            return Ok(());
        }
    }

    let body = b"404 Not Found";
    let header = format!(
        "HTTP/1.1 404 Not Found\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(header.as_bytes()).await;
    if method == "GET" {
        let _ = stream.write_all(body).await;
    }
    Ok(())
}

pub fn open_in_external_browser(url: &str, target: &str) -> Result<(), String> {
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Err("Only http:// or https:// URLs can be opened in external browsers".to_string());
    }

    #[cfg(target_os = "macos")]
    {
        let mut cmd = std::process::Command::new("open");
        match target {
            "safari" => {
                cmd.args(["-a", "Safari", url]);
            }
            "chrome" => {
                cmd.args(["-a", "Google Chrome", url]);
            }
            _ => {
                cmd.arg(url);
            }
        }
        cmd.spawn()
            .map_err(|e| format!("Failed opening external browser ({target}): {e}"))?;
        return Ok(());
    }

    #[cfg(target_os = "windows")]
    {
        let mut cmd = std::process::Command::new("cmd");
        match target {
            "chrome" => {
                cmd.args(["/C", "start", "", "chrome", url]);
            }
            "edge" => {
                cmd.args(["/C", "start", "", "msedge", url]);
            }
            _ => {
                cmd.args(["/C", "start", "", url]);
            }
        }
        cmd.spawn()
            .map_err(|e| format!("Failed opening external browser ({target}): {e}"))?;
        return Ok(());
    }

    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        std::process::Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map_err(|e| format!("Failed opening external browser: {e}"))?;
        Ok(())
    }
}

pub fn open_native_webview_window(app: &AppHandle, url: &str, title: &str) -> Result<(), String> {
    let parsed: tauri::Url = url
        .parse()
        .map_err(|e| format!("Invalid URL '{url}': {e}"))?;
    let label = format!(
        "preview-{}",
        uuid::Uuid::new_v4().to_string().chars().take(8).collect::<String>()
    );
    WebviewWindowBuilder::new(app, label, WebviewUrl::External(parsed))
        .title(title)
        .inner_size(1180.0, 800.0)
        .build()
        .map_err(|e| format!("Failed creating native webview window: {e}"))?;
    Ok(())
}

const CONSOLE_HOOK_SCRIPT: &str = r#"<script>(function(){if(window.__knightHooked)return;window.__knightHooked=true;function post(msg,src,line){try{if(window.parent&&window.parent!==window){window.parent.postMessage({type:'knight-console-error',message:String(msg||'Unknown error').slice(0,500),source:src?String(src):'',line:typeof line==='number'?line:null},'*');}}catch(_){}}window.addEventListener('error',function(e){post(e.message||(e.error&&e.error.message)||'Runtime error',e.filename,e.lineno);});window.addEventListener('unhandledrejection',function(e){var r=e.reason;post((r&&r.message)?r.message:String(r||'Unhandled promise rejection'));});var orig=console.error;console.error=function(){try{var msg=Array.prototype.slice.call(arguments).map(function(a){return typeof a==='string'?a:JSON.stringify(a);}).join(' ');post(msg);}catch(_){}return orig.apply(console,arguments);};})();</script>"#;

pub fn inject_console_error_hook(html: &[u8]) -> Vec<u8> {
    let text = String::from_utf8_lossy(html);
    let lower = text.to_ascii_lowercase();
    if let Some(pos) = lower.find("</head>") {
        let mut out = String::with_capacity(text.len() + CONSOLE_HOOK_SCRIPT.len());
        out.push_str(&text[..pos]);
        out.push_str(CONSOLE_HOOK_SCRIPT);
        out.push_str(&text[pos..]);
        return out.into_bytes();
    }
    if let Some(pos) = lower.find("<body") {
        let mut out = String::with_capacity(text.len() + CONSOLE_HOOK_SCRIPT.len());
        out.push_str(&text[..pos]);
        out.push_str(CONSOLE_HOOK_SCRIPT);
        out.push_str(&text[pos..]);
        return out.into_bytes();
    }
    let mut out = String::with_capacity(text.len() + CONSOLE_HOOK_SCRIPT.len());
    out.push_str(CONSOLE_HOOK_SCRIPT);
    out.push_str(&text);
    out.into_bytes()
}

pub fn detect_dev_command(project_dir: &Path) -> Option<(String, Vec<String>)> {
    let pkg_path = project_dir.join("package.json");
    let raw = std::fs::read_to_string(&pkg_path).ok()?;
    let val: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let scripts = val["scripts"].as_object()?;

    let script_name = ["dev", "start", "preview"]
        .into_iter()
        .find(|s| scripts.contains_key(*s))?;

    let runner = if project_dir.join("pnpm-lock.yaml").exists() {
        "pnpm".to_string()
    } else {
        "npm".to_string()
    };

    let args = if runner == "pnpm" {
        vec![script_name.to_string()]
    } else {
        vec!["run".to_string(), script_name.to_string()]
    };
    Some((runner, args))
}

fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for n in chars.by_ref() {
                    if n.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn extract_local_url(line: &str) -> Option<String> {
    let clean = strip_ansi(line);
    for token in clean.split_whitespace() {
        let trimmed = token.trim_matches(|c: char| {
            !c.is_ascii_alphanumeric() && c != ':' && c != '/' && c != '.' && c != '-'
        });
        if trimmed.starts_with("http://localhost:") || trimmed.starts_with("http://127.0.0.1:") {
            return Some(trimmed.to_string());
        }
    }
    None
}

pub async fn start_project_dev_server(
    app: AppHandle,
    state: Arc<AppState>,
    project_slug: String,
) -> Result<DevServerInfo, String> {
    {
        let servers = state.dev_servers.lock().await;
        if let Some(existing) = servers.get(&project_slug) {
            if existing.info.running {
                return Ok(existing.info.clone());
            }
        }
    }

    let root = state.settings.lock().await.projects_root.clone();
    let project_dir = PathBuf::from(&root).join(&project_slug);
    if !project_dir.is_dir() {
        return Err(format!("Projekt '{project_slug}' nicht gefunden."));
    }

    let (runner, args) = detect_dev_command(&project_dir)
        .ok_or_else(|| "Kein `dev`-, `start`- oder `preview`-Script in package.json gefunden.".to_string())?;
    let command_label = format!("{} {}", runner, args.join(" "));
    let aug_path = build_augmented_path();
    let resolved_bin = which::which_in(&runner, Some(&aug_path), &project_dir)
        .unwrap_or_else(|_| PathBuf::from(&runner));

    let mut cmd = tokio::process::Command::new(resolved_bin);
    cmd.args(&args)
        .current_dir(&project_dir)
        .env("PATH", &aug_path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Dev-Server Start fehlgeschlagen ({command_label}): {e}"))?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let (kill_tx, mut kill_rx) = oneshot::channel::<()>();
    let (url_tx, mut url_rx) = oneshot::channel::<String>();
    let url_tx_opt = Arc::new(std::sync::Mutex::new(Some(url_tx)));

    let info = DevServerInfo {
        project_slug: project_slug.clone(),
        url: None,
        command: command_label,
        running: true,
        logs: vec![format!("[dev] Starte in {}...", project_dir.display())],
    };

    {
        let mut servers = state.dev_servers.lock().await;
        servers.insert(
            project_slug.clone(),
            RunningDevServer {
                info: info.clone(),
                kill_tx: Some(kill_tx),
            },
        );
    }
    let _ = app.emit("knight://dev-server-status", &info);

    let (line_tx, mut line_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    if let Some(out) = stdout {
        let tx = line_tx.clone();
        tokio::spawn(async move {
            let mut reader = BufReader::new(out).lines();
            while let Ok(Some(l)) = reader.next_line().await {
                let _ = tx.send(l);
            }
        });
    }
    if let Some(err) = stderr {
        let tx = line_tx.clone();
        tokio::spawn(async move {
            let mut reader = BufReader::new(err).lines();
            while let Ok(Some(l)) = reader.next_line().await {
                let _ = tx.send(l);
            }
        });
    }
    drop(line_tx);

    let app_bg = app.clone();
    let state_bg = state.clone();
    let slug_bg = project_slug.clone();

    tokio::spawn(async move {
        let mut child = child;
        let url_tx_holder = url_tx_opt;
        loop {
            tokio::select! {
                _ = &mut kill_rx => {
                    let _ = child.kill().await;
                    break;
                }
                maybe_line = line_rx.recv() => {
                    match maybe_line {
                        Some(raw_line) => {
                            let clean = strip_ansi(&raw_line);
                            let detected = extract_local_url(&clean);
                            let mut emit_info: Option<DevServerInfo> = None;
                            {
                                let mut servers = state_bg.dev_servers.lock().await;
                                if let Some(entry) = servers.get_mut(&slug_bg) {
                                    entry.info.logs.push(clean);
                                    if entry.info.logs.len() > 80 {
                                        let drain = entry.info.logs.len() - 80;
                                        entry.info.logs.drain(0..drain);
                                    }
                                    if let Some(ref u) = detected {
                                        if entry.info.url.is_none() {
                                            entry.info.url = Some(u.clone());
                                            emit_info = Some(entry.info.clone());
                                        }
                                    }
                                }
                            }
                            if let Some(ref u) = detected {
                                if let Some(sender) = url_tx_holder.lock().ok().and_then(|mut g| g.take()) {
                                    let _ = sender.send(u.clone());
                                }
                            }
                            if let Some(snapshot) = emit_info {
                                let _ = app_bg.emit("knight://dev-server-status", &snapshot);
                            }
                        }
                        None => break,
                    }
                }
            }
        }
        let _ = child.wait().await;
        let stopped_info = {
            let mut servers = state_bg.dev_servers.lock().await;
            if let Some(entry) = servers.get_mut(&slug_bg) {
                entry.info.running = false;
                entry.kill_tx = None;
                Some(entry.info.clone())
            } else {
                None
            }
        };
        if let Some(snapshot) = stopped_info {
            let _ = app_bg.emit("knight://dev-server-status", &snapshot);
        }
    });

    // Wait briefly (up to 10s) for Vite/Next/Webpack to print the local URL
    let _ = tokio::time::timeout(tokio::time::Duration::from_secs(10), &mut url_rx).await;

    let current = {
        let servers = state.dev_servers.lock().await;
        servers
            .get(&project_slug)
            .map(|r| r.info.clone())
            .unwrap_or(info)
    };
    Ok(current)
}

pub async fn stop_project_dev_server(
    app: AppHandle,
    state: Arc<AppState>,
    project_slug: String,
) -> Result<(), String> {
    let stopped_info = {
        let mut servers = state.dev_servers.lock().await;
        if let Some(entry) = servers.get_mut(&project_slug) {
            if let Some(tx) = entry.kill_tx.take() {
                let _ = tx.send(());
            }
            entry.info.running = false;
            Some(entry.info.clone())
        } else {
            None
        }
    };
    if let Some(snapshot) = stopped_info {
        let _ = app.emit("knight://dev-server-status", &snapshot);
    }
    Ok(())
}
