use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::{AppHandle, WebviewUrl, WebviewWindowBuilder};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use crate::state::AppState;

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
        if let Ok(bytes) = tokio::fs::read(&file_path).await {
            let mime = content_type_for(&file_path);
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
