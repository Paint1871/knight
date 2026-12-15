mod browser;
mod checkpoint;
mod orchestrator;
mod providers;
mod state;
mod stt;
mod usage;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use serde::Serialize;
use tauri::menu::{MenuBuilder, MenuItemBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

use crate::browser::{
    open_in_external_browser, open_native_webview_window, start_preview_server,
    start_project_dev_server, stop_project_dev_server,
};
use crate::checkpoint::{compute_checkpoint_diff, rollback_checkpoint, FileDiff};
use crate::orchestrator::{
    collect_project_files, dispatch_subagent_task, run_knight_chat, ChatAttachment,
    DispatchSubagentRequest, KnightChatResponse,
};
use crate::providers::api::{encode_base64, test_provider_connection, ChatMessageInput};
use crate::providers::cli::discover_clis;
use crate::state::{
    AgentRun, ApiProviderConfig, AppState, ChatSession, DevServerInfo, DiscoveredCli,
    KnightSettings, ProjectInfo, UsageSnapshot, WorkflowPreset,
};
use crate::stt::{transcribe_with_groq, SttStatus, TranscriptionResult};
use crate::usage::{write_live_usage_dashboard, write_usage_json};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapState {
    pub settings: KnightSettings,
    pub api_providers: Vec<ApiProviderConfig>,
    pub presets: Vec<WorkflowPreset>,
    pub discovered_clis: Vec<DiscoveredCli>,
    pub agents: Vec<AgentRun>,
    pub usage: UsageSnapshot,
    pub projects: Vec<ProjectInfo>,
    pub sessions: Vec<ChatSession>,
    pub dev_servers: Vec<DevServerInfo>,
    pub preview_port: u16,
    pub stt_status: SttStatus,
}

fn scan_projects_dir(root: &str, preview_port: u16) -> Vec<ProjectInfo> {
    let root_path = Path::new(root);
    let Ok(entries) = fs::read_dir(root_path) else {
        return Vec::new();
    };
    let mut projects = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.starts_with('_') || name.starts_with('.') {
            continue;
        }
        let has_index = path.join("index.html").exists();
        let has_package_json = path.join("package.json").is_file();
        let has_memory = path.join("KNIGHT.md").is_file();
        let preview_url = if has_index && preview_port > 0 {
            Some(format!("http://127.0.0.1:{preview_port}/{name}/index.html"))
        } else {
            None
        };
        let modified_at = entry
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .map(chrono::DateTime::<chrono::Utc>::from);

        let files = collect_project_files(&path);

        projects.push(ProjectInfo {
            slug: name.to_string(),
            path: path.to_string_lossy().to_string(),
            has_index_html: has_index,
            has_package_json,
            has_memory,
            preview_url,
            files,
            modified_at,
        });
    }
    projects.sort_by(|a, b| b.modified_at.cmp(&a.modified_at));
    projects
}

#[tauri::command]
async fn get_bootstrap_state(state: State<'_, Arc<AppState>>) -> Result<BootstrapState, String> {
    let clis = discover_clis();
    {
        let mut guard = state.discovered_clis.lock().await;
        *guard = clis.clone();
    }
    let mut settings = state.settings.lock().await.clone();
    let api_providers = state.api_providers.lock().await.clone();
    let agents = state.agents.lock().await.clone();
    let preview_port = *state.preview_port.lock().await;
    let usage = state.build_usage_snapshot().await;
    let projects = scan_projects_dir(&settings.projects_root, preview_port);
    let groq_key_present = api_providers
        .iter()
        .any(|p| p.id == "groq" && !p.api_key.trim().is_empty());
    let stt_status = state.stt.lock().await.status(groq_key_present);

    // Auto-select an available CLI if the configured Knight provider has no API key yet
    let selected_api_needs_key = api_providers
        .iter()
        .find(|p| p.id == settings.knight_provider)
        .map(|p| p.api_key.trim().is_empty())
        .unwrap_or(false);
    if selected_api_needs_key {
        let preferred = ["claude", "agy", "codex"];
        let fallback_cli = preferred
            .iter()
            .find_map(|id| clis.iter().find(|c| c.id == *id && c.available))
            .or_else(|| clis.iter().find(|c| c.available));
        if let Some(cli) = fallback_cli {
            settings.knight_provider = cli.id.clone();
            if let Some(first_model) = cli.models.first() {
                settings.knight_model = first_model.id.clone();
            }
            let mut guard = state.settings.lock().await;
            *guard = settings.clone();
        }
    }

    let sessions = state.sessions.lock().await.clone();
    let presets = state.presets.lock().await.clone();
    let dev_servers = state
        .dev_servers
        .lock()
        .await
        .values()
        .map(|s| s.info.clone())
        .collect();

    Ok(BootstrapState {
        settings,
        api_providers,
        presets,
        discovered_clis: clis,
        agents,
        usage,
        projects,
        sessions,
        dev_servers,
        preview_port,
        stt_status,
    })
}

#[tauri::command]
async fn update_settings(
    state: State<'_, Arc<AppState>>,
    settings: KnightSettings,
) -> Result<KnightSettings, String> {
    let root = PathBuf::from(&settings.projects_root);
    fs::create_dir_all(root.join("_knight"))
        .map_err(|e| format!("Invalid projects root '{}': {e}", settings.projects_root))?;

    {
        let mut stt = state.stt.lock().await;
        stt.set_provider(settings.stt_provider.clone());
    }
    {
        let mut guard = state.settings.lock().await;
        *guard = settings.clone();
    }
    state.persist_config().await?;
    Ok(settings)
}

#[tauri::command]
async fn list_projects(state: State<'_, Arc<AppState>>) -> Result<Vec<ProjectInfo>, String> {
    let root = state.settings.lock().await.projects_root.clone();
    let port = *state.preview_port.lock().await;
    Ok(scan_projects_dir(&root, port))
}

#[tauri::command]
async fn scan_clis(state: State<'_, Arc<AppState>>) -> Result<Vec<DiscoveredCli>, String> {
    let clis = discover_clis();
    let mut guard = state.discovered_clis.lock().await;
    *guard = clis.clone();
    Ok(clis)
}

#[tauri::command]
async fn save_api_provider(
    state: State<'_, Arc<AppState>>,
    provider: ApiProviderConfig,
) -> Result<Vec<ApiProviderConfig>, String> {
    let is_groq_with_key = provider.id == "groq" && !provider.api_key.trim().is_empty();
    let updated = {
        let mut guard = state.api_providers.lock().await;
        if let Some(existing) = guard.iter_mut().find(|p| p.id == provider.id) {
            *existing = provider;
        } else {
            guard.push(provider);
        }
        guard.clone()
    };
    if is_groq_with_key {
        let mut settings = state.settings.lock().await;
        if settings.stt_provider == "stub" || settings.stt_provider.trim().is_empty() {
            settings.stt_provider = "groq".to_string();
            let mut stt = state.stt.lock().await;
            stt.set_provider("groq".to_string());
        }
    }
    state.persist_config().await?;
    Ok(updated)
}

#[tauri::command]
async fn test_api_provider(provider: ApiProviderConfig) -> Result<String, String> {
    test_provider_connection(&provider).await
}

#[tauri::command]
async fn knight_chat(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    message: String,
    history: Vec<ChatMessageInput>,
    attachments: Option<Vec<ChatAttachment>>,
    provider: Option<String>,
    model: Option<String>,
    reasoning_effort: Option<String>,
    active_project_slug: Option<String>,
) -> Result<KnightChatResponse, String> {
    run_knight_chat(
        &app,
        state.inner(),
        message,
        history,
        attachments.unwrap_or_default(),
        provider,
        model,
        reasoning_effort,
        active_project_slug,
    )
    .await
}

fn image_mime_for_path(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        "gif" => Some("image/gif"),
        _ => None,
    }
}

pub fn inspect_dropped_paths_sync(paths: &[String]) -> Vec<ChatAttachment> {
    const MAX_PREVIEW_BYTES: u64 = 15 * 1024 * 1024;
    let mut out = Vec::new();

    for raw in paths {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let p = Path::new(trimmed);
        if !p.exists() {
            continue;
        }
        let name = p
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(trimmed)
            .to_string();
        let abs_str = p
            .canonicalize()
            .unwrap_or_else(|_| p.to_path_buf())
            .to_string_lossy()
            .to_string();

        if p.is_dir() {
            let files_preview = collect_project_files(p).into_iter().take(24).collect();
            out.push(ChatAttachment {
                id: uuid::Uuid::new_v4().to_string(),
                kind: "folder".to_string(),
                name,
                path: abs_str,
                mime_type: None,
                preview_data_url: None,
                files_preview,
                size_bytes: None,
            });
        } else if p.is_file() {
            let size = fs::metadata(p).map(|m| m.len()).ok();
            if let Some(mime) = image_mime_for_path(p) {
                let preview_data_url = if size.unwrap_or(u64::MAX) <= MAX_PREVIEW_BYTES {
                    fs::read(p)
                        .ok()
                        .map(|bytes| format!("data:{mime};base64,{}", encode_base64(&bytes)))
                } else {
                    None
                };
                out.push(ChatAttachment {
                    id: uuid::Uuid::new_v4().to_string(),
                    kind: "image".to_string(),
                    name,
                    path: abs_str,
                    mime_type: Some(mime.to_string()),
                    preview_data_url,
                    files_preview: Vec::new(),
                    size_bytes: size,
                });
            } else {
                out.push(ChatAttachment {
                    id: uuid::Uuid::new_v4().to_string(),
                    kind: "file".to_string(),
                    name,
                    path: abs_str,
                    mime_type: None,
                    preview_data_url: None,
                    files_preview: Vec::new(),
                    size_bytes: size,
                });
            }
        }
    }
    out
}

#[tauri::command]
async fn inspect_dropped_paths(paths: Vec<String>) -> Result<Vec<ChatAttachment>, String> {
    Ok(inspect_dropped_paths_sync(&paths))
}

#[tauri::command]
async fn save_pasted_image(
    state: State<'_, Arc<AppState>>,
    bytes: Vec<u8>,
    mime_type: String,
    file_name: Option<String>,
) -> Result<ChatAttachment, String> {
    const MAX_PASTE_BYTES: usize = 15 * 1024 * 1024;
    if bytes.is_empty() {
        return Err("Clipboard image was empty.".to_string());
    }
    if bytes.len() > MAX_PASTE_BYTES {
        return Err("Clipboard image exceeds 15 MB limit.".to_string());
    }

    let clean_mime = match mime_type.trim().to_ascii_lowercase().as_str() {
        "image/jpeg" | "image/jpg" => "image/jpeg",
        "image/webp" => "image/webp",
        "image/gif" => "image/gif",
        _ => "image/png",
    };
    let ext = match clean_mime {
        "image/jpeg" => "jpg",
        "image/webp" => "webp",
        "image/gif" => "gif",
        _ => "png",
    };

    let root = state.settings.lock().await.projects_root.clone();
    let attach_dir = PathBuf::from(&root).join("_knight").join("attachments");
    fs::create_dir_all(&attach_dir)
        .map_err(|e| format!("Failed creating attachments directory: {e}"))?;

    let id = uuid::Uuid::new_v4().to_string();
    let ts = chrono::Utc::now().timestamp();
    let default_name = format!("paste-{ts}-{}.{}", &id[..6], ext);
    let display_name = file_name
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| default_name.clone());
    let file_path = attach_dir.join(&default_name);
    fs::write(&file_path, &bytes).map_err(|e| format!("Failed saving pasted image: {e}"))?;

    let preview_data_url = format!("data:{clean_mime};base64,{}", encode_base64(&bytes));

    Ok(ChatAttachment {
        id,
        kind: "image".to_string(),
        name: display_name,
        path: file_path.to_string_lossy().to_string(),
        mime_type: Some(clean_mime.to_string()),
        preview_data_url: Some(preview_data_url),
        files_preview: Vec::new(),
        size_bytes: Some(bytes.len() as u64),
    })
}

#[tauri::command]
async fn dispatch_subagent(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    request: DispatchSubagentRequest,
) -> Result<AgentRun, String> {
    dispatch_subagent_task(app, state.inner().clone(), request).await
}

#[tauri::command]
async fn cancel_subagent(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    agent_id: String,
) -> Result<(), String> {
    let sender = {
        let mut handles = state.cancel_handles.lock().await;
        handles.remove(&agent_id)
    };
    if let Some(tx) = sender {
        let _ = tx.send(());
        let mut agents = state.agents.lock().await;
        if let Some(a) = agents.iter_mut().find(|x| x.id == agent_id) {
            a.logs.push("[knight] Cancellation requested...".to_string());
            let _ = app.emit("knight://agent-status", a.clone());
        }
    }
    Ok(())
}

#[tauri::command]
async fn list_agents(state: State<'_, Arc<AppState>>) -> Result<Vec<AgentRun>, String> {
    Ok(state.agents.lock().await.clone())
}

#[tauri::command]
async fn get_usage_snapshot(state: State<'_, Arc<AppState>>) -> Result<UsageSnapshot, String> {
    Ok(state.build_usage_snapshot().await)
}

#[tauri::command]
async fn delete_usage_entry(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    entry_id: String,
) -> Result<UsageSnapshot, String> {
    {
        let mut usage = state.usage_entries.lock().await;
        usage.retain(|e| e.id != entry_id);
    }
    let root = state.settings.lock().await.projects_root.clone();
    let snapshot = state.build_usage_snapshot().await;
    write_usage_json(Path::new(&root), &snapshot)?;
    let _ = app.emit("knight://usage-updated", &snapshot);
    Ok(snapshot)
}

#[tauri::command]
async fn clear_usage(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    category: Option<String>,
    project_slug: Option<String>,
) -> Result<UsageSnapshot, String> {
    {
        let mut usage = state.usage_entries.lock().await;
        let cat_filter = category.as_deref().filter(|s| !s.is_empty() && *s != "all");
        let proj_filter = project_slug.as_deref().filter(|s| !s.is_empty() && *s != "all");
        if cat_filter.is_none() && proj_filter.is_none() {
            usage.clear();
        } else {
            usage.retain(|e| {
                let matches_cat = cat_filter.map(|c| e.category == c).unwrap_or(true);
                let matches_proj = proj_filter
                    .map(|p| e.project_slug.as_deref() == Some(p))
                    .unwrap_or(true);
                !(matches_cat && matches_proj)
            });
        }
    }
    let root = state.settings.lock().await.projects_root.clone();
    let snapshot = state.build_usage_snapshot().await;
    write_usage_json(Path::new(&root), &snapshot)?;
    let _ = app.emit("knight://usage-updated", &snapshot);
    Ok(snapshot)
}

#[tauri::command]
async fn read_project_file(
    state: State<'_, Arc<AppState>>,
    project_slug: String,
    rel_path: String,
) -> Result<String, String> {
    let root = state.settings.lock().await.projects_root.clone();
    let project_dir = PathBuf::from(&root).join(&project_slug);
    let canonical_project = fs::canonicalize(&project_dir)
        .map_err(|_| format!("Project '{project_slug}' not found"))?;
    let target = canonical_project.join(&rel_path);
    let canonical_file = fs::canonicalize(&target)
        .map_err(|_| format!("File '{rel_path}' not found"))?;
    if !canonical_file.starts_with(&canonical_project) || !canonical_file.is_file() {
        return Err("Access denied: invalid project file path".to_string());
    }
    let bytes = fs::read(&canonical_file).map_err(|e| format!("Failed reading file: {e}"))?;
    let limit = 200 * 1024;
    if bytes.len() > limit {
        let mut text = String::from_utf8_lossy(&bytes[..limit]).to_string();
        text.push_str("\n\n... [truncated at 200 KB]");
        Ok(text)
    } else {
        Ok(String::from_utf8_lossy(&bytes).to_string())
    }
}

#[tauri::command]
async fn open_project_folder(
    state: State<'_, Arc<AppState>>,
    project_slug: String,
) -> Result<(), String> {
    let root = state.settings.lock().await.projects_root.clone();
    let project_dir = PathBuf::from(&root).join(&project_slug);
    let canonical_root = fs::canonicalize(&root).map_err(|e| format!("Invalid root: {e}"))?;
    let canonical_proj = fs::canonicalize(&project_dir)
        .map_err(|_| format!("Project '{project_slug}' not found"))?;
    if !canonical_proj.starts_with(&canonical_root) {
        return Err("Access denied".to_string());
    }

    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&canonical_proj)
            .spawn()
            .map_err(|e| format!("Failed opening Finder: {e}"))?;
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(&canonical_proj)
            .spawn()
            .map_err(|e| format!("Failed opening Explorer: {e}"))?;
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        std::process::Command::new("xdg-open")
            .arg(&canonical_proj)
            .spawn()
            .map_err(|e| format!("Failed opening folder: {e}"))?;
    }
    Ok(())
}

#[tauri::command]
async fn launch_usage_dashboard(state: State<'_, Arc<AppState>>) -> Result<String, String> {
    let root = state.settings.lock().await.projects_root.clone();
    let port = *state.preview_port.lock().await;
    let snapshot = state.build_usage_snapshot().await;
    write_live_usage_dashboard(Path::new(&root), &snapshot)?;
    if port > 0 {
        Ok(format!("http://127.0.0.1:{port}/_knight/usage.html"))
    } else {
        Err("Local preview server port is not active".to_string())
    }
}

#[tauri::command]
async fn open_external_browser(url: String, target: String) -> Result<(), String> {
    open_in_external_browser(&url, &target)
}

#[tauri::command]
async fn open_native_webview(
    app: AppHandle,
    url: String,
    title: Option<String>,
) -> Result<(), String> {
    open_native_webview_window(&app, &url, title.as_deref().unwrap_or("Knight Browser"))
}

async fn has_groq_key(state: &Arc<AppState>) -> bool {
    let guard = state.api_providers.lock().await;
    guard
        .iter()
        .any(|p| p.id == "groq" && !p.api_key.trim().is_empty())
}

#[tauri::command]
async fn get_stt_status(state: State<'_, Arc<AppState>>) -> Result<SttStatus, String> {
    let groq_ok = has_groq_key(state.inner()).await;
    Ok(state.stt.lock().await.status(groq_ok))
}

#[tauri::command]
async fn set_stt_provider(
    state: State<'_, Arc<AppState>>,
    provider_id: String,
) -> Result<SttStatus, String> {
    {
        let mut stt = state.stt.lock().await;
        stt.set_provider(provider_id.clone());
    }
    {
        let mut settings = state.settings.lock().await;
        settings.stt_provider = provider_id;
    }
    state.persist_config().await?;
    let groq_ok = has_groq_key(state.inner()).await;
    Ok(state.stt.lock().await.status(groq_ok))
}

#[tauri::command]
async fn list_sessions(state: State<'_, Arc<AppState>>) -> Result<Vec<ChatSession>, String> {
    Ok(state.sessions.lock().await.clone())
}

#[tauri::command]
async fn save_session(
    state: State<'_, Arc<AppState>>,
    session: ChatSession,
) -> Result<Vec<ChatSession>, String> {
    let updated = {
        let mut sessions = state.sessions.lock().await;
        if let Some(existing) = sessions.iter_mut().find(|s| s.id == session.id) {
            *existing = session;
        } else {
            sessions.insert(0, session);
        }
        sessions.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        if sessions.len() > 50 {
            sessions.truncate(50);
        }
        sessions.clone()
    };
    state.persist_sessions().await?;
    Ok(updated)
}

#[tauri::command]
async fn delete_session(
    state: State<'_, Arc<AppState>>,
    session_id: String,
) -> Result<Vec<ChatSession>, String> {
    let updated = {
        let mut sessions = state.sessions.lock().await;
        sessions.retain(|s| s.id != session_id);
        sessions.clone()
    };
    state.persist_sessions().await?;
    Ok(updated)
}

#[tauri::command]
async fn transcribe_audio(
    state: State<'_, Arc<AppState>>,
    audio_bytes: Vec<u8>,
    sample_rate: Option<u32>,
    mime_type: Option<String>,
) -> Result<TranscriptionResult, String> {
    let active_provider = state.stt.lock().await.active_provider.clone();
    if active_provider == "groq" {
        let groq_key = {
            let guard = state.api_providers.lock().await;
            guard
                .iter()
                .find(|p| p.id == "groq")
                .map(|p| p.api_key.clone())
                .unwrap_or_default()
        };
        if !groq_key.trim().is_empty() {
            return transcribe_with_groq(&groq_key, audio_bytes, mime_type.as_deref()).await;
        }
    }
    state
        .stt
        .lock()
        .await
        .transcribe(&audio_bytes, sample_rate.unwrap_or(16000))
}

#[tauri::command]
async fn get_agent_diff(
    state: State<'_, Arc<AppState>>,
    agent_id: String,
) -> Result<Vec<FileDiff>, String> {
    let root = state.settings.lock().await.projects_root.clone();
    compute_checkpoint_diff(Path::new(&root), &agent_id)
}

#[tauri::command]
async fn rollback_agent_checkpoint(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    agent_id: String,
) -> Result<String, String> {
    let root = state.settings.lock().await.projects_root.clone();
    let msg = rollback_checkpoint(Path::new(&root), &agent_id)?;
    let updated = {
        let mut agents = state.agents.lock().await;
        if let Some(a) = agents.iter_mut().find(|x| x.id == agent_id) {
            a.rolled_back = true;
            a.logs.push(format!("[knight] {msg}"));
            Some(a.clone())
        } else {
            None
        }
    };
    if let Some(a) = updated {
        let _ = app.emit("knight://agent-status", &a);
    }
    Ok(msg)
}

#[tauri::command]
async fn start_dev_server(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    project_slug: String,
) -> Result<DevServerInfo, String> {
    start_project_dev_server(app, state.inner().clone(), project_slug).await
}

#[tauri::command]
async fn stop_dev_server(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    project_slug: String,
) -> Result<(), String> {
    stop_project_dev_server(app, state.inner().clone(), project_slug).await
}

#[tauri::command]
async fn list_dev_servers(state: State<'_, Arc<AppState>>) -> Result<Vec<DevServerInfo>, String> {
    Ok(state
        .dev_servers
        .lock()
        .await
        .values()
        .map(|s| s.info.clone())
        .collect())
}

#[tauri::command]
async fn read_project_memory(
    state: State<'_, Arc<AppState>>,
    project_slug: String,
) -> Result<String, String> {
    let root = state.settings.lock().await.projects_root.clone();
    let project_dir = PathBuf::from(&root).join(&project_slug);
    let canonical_root = fs::canonicalize(&root).map_err(|e| format!("Invalid root: {e}"))?;
    let canonical_proj = fs::canonicalize(&project_dir)
        .map_err(|_| format!("Project '{project_slug}' not found"))?;
    if !canonical_proj.starts_with(&canonical_root) {
        return Err("Access denied".to_string());
    }
    let mem_path = canonical_proj.join("KNIGHT.md");
    Ok(fs::read_to_string(mem_path).unwrap_or_default())
}

#[tauri::command]
async fn write_project_memory(
    state: State<'_, Arc<AppState>>,
    project_slug: String,
    content: String,
) -> Result<(), String> {
    let root = state.settings.lock().await.projects_root.clone();
    let project_dir = PathBuf::from(&root).join(&project_slug);
    let canonical_root = fs::canonicalize(&root).map_err(|e| format!("Invalid root: {e}"))?;
    let canonical_proj = fs::canonicalize(&project_dir)
        .map_err(|_| format!("Project '{project_slug}' not found"))?;
    if !canonical_proj.starts_with(&canonical_root) {
        return Err("Access denied".to_string());
    }
    let mem_path = canonical_proj.join("KNIGHT.md");
    if content.trim().is_empty() {
        let _ = fs::remove_file(mem_path);
    } else {
        fs::write(&mem_path, content).map_err(|e| format!("Failed writing KNIGHT.md: {e}"))?;
    }
    Ok(())
}

#[tauri::command]
async fn save_workflow_preset(
    state: State<'_, Arc<AppState>>,
    preset: WorkflowPreset,
) -> Result<Vec<WorkflowPreset>, String> {
    let updated = {
        let mut presets = state.presets.lock().await;
        if let Some(existing) = presets.iter_mut().find(|p| p.id == preset.id) {
            *existing = preset;
        } else {
            presets.push(preset);
        }
        presets.clone()
    };
    state.persist_config().await?;
    Ok(updated)
}

#[tauri::command]
async fn delete_workflow_preset(
    state: State<'_, Arc<AppState>>,
    preset_id: String,
) -> Result<Vec<WorkflowPreset>, String> {
    let updated = {
        let mut presets = state.presets.lock().await;
        presets.retain(|p| p.id != preset_id);
        presets.clone()
    };
    state.persist_config().await?;
    Ok(updated)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app_state = Arc::new(AppState::new());

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(app_state.clone())
        .setup(move |app| {
            let state_ref = app.state::<Arc<AppState>>().inner().clone();
            tauri::async_runtime::spawn(async move {
                if let Ok(port) = start_preview_server(state_ref.clone()).await {
                    let mut p = state_ref.preview_port.lock().await;
                    *p = port;
                }
            });

            // System Tray with Quick Open / New Chat / Quit
            if let Ok(open_item) = MenuItemBuilder::with_id("open", "Knight öffnen (⌥⇧K)").build(app) {
                if let (Ok(new_item), Ok(quit_item)) = (
                    MenuItemBuilder::with_id("new_chat", "Neuer Chat").build(app),
                    MenuItemBuilder::with_id("quit", "Beenden").build(app),
                ) {
                    if let Ok(menu) = MenuBuilder::new(app)
                        .item(&open_item)
                        .item(&new_item)
                        .separator()
                        .item(&quit_item)
                        .build()
                    {
                        let mut tray_builder = TrayIconBuilder::new()
                            .menu(&menu)
                            .show_menu_on_left_click(false)
                            .on_menu_event(|app, event| match event.id().as_ref() {
                                "open" => {
                                    if let Some(win) = app.get_webview_window("main") {
                                        let _ = win.show();
                                        let _ = win.unminimize();
                                        let _ = win.set_focus();
                                        let _ = app.emit("knight://quick-focus", ());
                                    }
                                }
                                "new_chat" => {
                                    if let Some(win) = app.get_webview_window("main") {
                                        let _ = win.show();
                                        let _ = win.unminimize();
                                        let _ = win.set_focus();
                                        let _ = app.emit("knight://new-session", ());
                                    }
                                }
                                "quit" => app.exit(0),
                                _ => {}
                            })
                            .on_tray_icon_event(|tray, event| {
                                if let TrayIconEvent::Click {
                                    button: MouseButton::Left,
                                    button_state: MouseButtonState::Up,
                                    ..
                                } = event
                                {
                                    let app = tray.app_handle();
                                    if let Some(win) = app.get_webview_window("main") {
                                        let _ = win.show();
                                        let _ = win.unminimize();
                                        let _ = win.set_focus();
                                        let _ = app.emit("knight://quick-focus", ());
                                    }
                                }
                            });
                        if let Some(icon) = app.default_window_icon().cloned() {
                            tray_builder = tray_builder.icon(icon);
                        }
                        let _ = tray_builder.build(app);
                    }
                }
            }

            // Global Raycast-style hotkey: Option+Shift+K (Alt+Shift+K)
            let shortcut = Shortcut::new(Some(Modifiers::ALT | Modifiers::SHIFT), Code::KeyK);
            let _ = app.global_shortcut().on_shortcut(shortcut, |app, _sc, event| {
                if event.state() == ShortcutState::Pressed {
                    if let Some(win) = app.get_webview_window("main") {
                        let visible = win.is_visible().unwrap_or(true);
                        let focused = win.is_focused().unwrap_or(false);
                        if visible && focused {
                            let _ = win.hide();
                        } else {
                            let _ = win.show();
                            let _ = win.unminimize();
                            let _ = win.set_focus();
                            let _ = app.emit("knight://quick-focus", ());
                        }
                    }
                }
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_bootstrap_state,
            update_settings,
            list_projects,
            scan_clis,
            save_api_provider,
            test_api_provider,
            knight_chat,
            inspect_dropped_paths,
            save_pasted_image,
            dispatch_subagent,
            cancel_subagent,
            list_agents,
            get_agent_diff,
            rollback_agent_checkpoint,
            start_dev_server,
            stop_dev_server,
            list_dev_servers,
            read_project_memory,
            write_project_memory,
            save_workflow_preset,
            delete_workflow_preset,
            get_usage_snapshot,
            delete_usage_entry,
            clear_usage,
            read_project_file,
            open_project_folder,
            launch_usage_dashboard,
            open_external_browser,
            open_native_webview,
            get_stt_status,
            set_stt_provider,
            transcribe_audio,
            list_sessions,
            save_session,
            delete_session,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Knight");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::{detect_dev_command, inject_console_error_hook, resolve_safe_path};
    use crate::checkpoint::{create_checkpoint, compute_checkpoint_diff, rollback_checkpoint};
    use crate::orchestrator::{
        materialize_api_files, parse_knight_exec, parse_knight_plan, parse_review_response,
        sanitize_slug,
    };
    use crate::providers::cli::{
        build_augmented_path, build_cli_args, parse_cli_json_line, CliStreamAccumulator,
    };
    use crate::stt::SttManager;
    use crate::usage::estimate_cost_usd;

    #[test]
    fn test_augmented_path_is_non_empty() {
        let p = build_augmented_path();
        assert!(!p.is_empty());
    }

    #[test]
    fn test_cli_arg_builders() {
        let claude_args = build_cli_args("claude", "build app", Some("sonnet"), None, false);
        assert_eq!(
            claude_args,
            vec![
                "-p",
                "build app",
                "--output-format",
                "stream-json",
                "--verbose",
                "--model",
                "sonnet"
            ]
        );
        let codex_args = build_cli_args("codex", "fix bug", Some("o3"), Some("high"), true);
        assert_eq!(
            codex_args,
            vec![
                "exec",
                "--json",
                "-m",
                "o3",
                "-c",
                "model_reasoning_effort=\"high\"",
                "--full-auto",
                "fix bug"
            ]
        );
        let agy_args = build_cli_args("agy", "make site", Some("auto"), None, true);
        assert_eq!(
            agy_args,
            vec!["-p", "make site", "--output-format", "stream-json", "--mode", "auto"]
        );
        let step_args = build_cli_args("step", "build 3d game", Some("step-5"), Some("xhigh"), true);
        assert_eq!(
            step_args,
            vec![
                "-p",
                "build 3d game",
                "--mode",
                "json",
                "--model",
                "step-5",
                "--thinking",
                "xhigh",
                "--approval-mode",
                "auto",
                "--non-interactive-approval",
                "allow"
            ]
        );
        let step_ro_args = build_cli_args("step", "plan task", Some("step-5"), None, false);
        assert_eq!(
            step_ro_args,
            vec![
                "-p",
                "plan task",
                "--mode",
                "json",
                "--model",
                "step-5",
                "--tools",
                "read,grep,find,ls"
            ]
        );
    }

    #[test]
    fn test_parse_step_json_events() {
        let mut acc = CliStreamAccumulator::default();
        let tool_ev = r#"{"type":"tool_execution_start","toolName":"write","args":{"path":"game.js"}}"#;
        let ev1 = parse_cli_json_line("step", tool_ev, &mut acc).unwrap();
        assert_eq!(ev1.activity.as_deref(), Some("Tool: write · game.js"));

        let msg_ev = r#"{"type":"message_end","message":{"role":"assistant","content":[{"type":"text","text":"Done!"}],"usage":{"input":2734,"output":420,"cacheRead":9000}}}"#;
        let ev2 = parse_cli_json_line("step", msg_ev, &mut acc).unwrap();
        assert_eq!(ev2.input_tokens_total, 2734);
        assert_eq!(ev2.cached_tokens_total, 9000);
        assert_eq!(ev2.output_tokens_total, 420);
        assert_eq!(acc.text_chunks, vec!["Done!"]);
    }

    #[test]
    fn test_parse_agy_stream_json_events() {
        let mut acc = CliStreamAccumulator::default();
        assert!(parse_cli_json_line("agy", r#"{"event":"init","conversation_id":"1"}"#, &mut acc).is_none());

        let delta1 = r#"{"event":"step_update","step_update":{"step_index":1,"state":"ACTIVE","step_type":"agent_response","text_delta":"Hallo! "}}"#;
        let ev1 = parse_cli_json_line("agy", delta1, &mut acc).unwrap();
        assert_eq!(ev1.activity.as_deref(), Some("Responding..."));
        assert_eq!(ev1.text_delta.as_deref(), Some("Hallo! "));

        let step_delta = r#"{"type":"message_update","assistantMessageEvent":{"type":"text_delta","delta":"Hi "}}"#;
        let mut step_acc = CliStreamAccumulator::default();
        let ev_step = parse_cli_json_line("step", step_delta, &mut step_acc).unwrap();
        assert_eq!(ev_step.text_delta.as_deref(), Some("Hi "));

        let delta2 = r#"{"event":"step_update","step_update":{"step_index":1,"state":"DONE","step_type":"agent_response","text_delta":"Alles gut!","usage":{"input_tokens":13715,"output_tokens":37,"cache_read_tokens":5000}}}"#;
        let ev2 = parse_cli_json_line("agy", delta2, &mut acc).unwrap();
        assert_eq!(ev2.input_tokens_total, 8715);
        assert_eq!(ev2.cached_tokens_total, 5000);
        assert_eq!(ev2.output_tokens_total, 37);

        let res_ev = r#"{"event":"result","result":{"status":"SUCCESS","response":"Hallo! Alles gut!\n","usage":{"input_tokens":13715,"output_tokens":37,"cache_read_tokens":5000}}}"#;
        let ev3 = parse_cli_json_line("agy", res_ev, &mut acc).unwrap();
        assert_eq!(ev3.input_tokens_total, 8715);
        assert_eq!(ev3.cached_tokens_total, 5000);
        assert_eq!(ev3.output_tokens_total, 37);
        assert_eq!(acc.authoritative_result.as_deref(), Some("Hallo! Alles gut!"));
    }

    #[test]
    fn test_cost_estimation_and_live_dashboard_write() {
        // step-5: 1M uncached input ($0.80) + 1M cached ($0.08) + 1M output ($2.40) = $3.28
        let cost = estimate_cost_usd("step-5", 1_000_000, 1_000_000, 1_000_000);
        assert!((cost - 3.28).abs() < 0.001);

        let cached_only = estimate_cost_usd("step-5", 0, 1_000_000, 0);
        assert!((cached_only - 0.08).abs() < 0.001);

        let temp_root = std::env::temp_dir().join(format!("knight_test_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&temp_root).unwrap();
        let snap = UsageSnapshot {
            updated_at: chrono::Utc::now(),
            total_input_tokens: 100,
            total_cached_tokens: 500,
            total_output_tokens: 200,
            total_tokens: 300,
            total_duration_ms: 1200,
            average_tokens_per_second: 166.7,
            total_estimated_cost_usd: 0.0012,
            active_count: 0,
            entries: vec![],
        };
        let html_path = write_live_usage_dashboard(&temp_root, &snap).unwrap();
        assert!(Path::new(&html_path).exists());
        assert!(temp_root.join("_knight").join("usage.json").exists());
        let _ = fs::remove_dir_all(&temp_root);
    }

    #[test]
    fn test_preview_server_blocks_path_traversal() {
        let temp_root = std::env::temp_dir().join(format!("knight_srv_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(temp_root.join("demo")).unwrap();
        fs::write(temp_root.join("demo").join("index.html"), "<h1>ok</h1>").unwrap();

        assert!(resolve_safe_path(&temp_root, "/demo/index.html").is_some());
        assert!(resolve_safe_path(&temp_root, "/demo/").is_some());
        assert!(resolve_safe_path(&temp_root, "/../etc/passwd").is_none());
        assert!(resolve_safe_path(&temp_root, "/demo/../../etc/passwd").is_none());
        let _ = fs::remove_dir_all(&temp_root);
    }

    #[test]
    fn test_stt_stub_and_plan_parsing() {
        let stt = SttManager::new("whisper-local");
        let res = stt.transcribe(&[0, 1, 2], 16000).unwrap();
        assert!(!res.ok);
        assert_eq!(res.provider, "whisper-local");

        assert_eq!(sanitize_slug("My Cool Website!"), "my-cool-website");

        let raw = "Ich teile das auf.\n```knight-plan\n{\"tasks\":[{\"role\":\"UI\",\"projectSlug\":\"landing-page\",\"prompt\":\"Build it\"}],\"actions\":[{\"kind\":\"open_usage_counter\"}]}\n```";
        let (reply, tasks, actions) = parse_knight_plan(raw);
        assert_eq!(reply, "Ich teile das auf.");
        assert_eq!(tasks.len(), 1);
        assert_eq!(actions.len(), 1);

        let exec_raw = "Ich pushe das direkt auf GitHub.\n```knight-exec\n{\"projectSlug\":\"metro-rush-3d\",\"commands\":[\"git status -s\",\"git push\"]}\n```";
        let (exec_reply, exec_opt) = parse_knight_exec(exec_raw);
        assert_eq!(exec_reply, "Ich pushe das direkt auf GitHub.");
        let exec_block = exec_opt.unwrap();
        assert_eq!(exec_block.project_slug.as_deref(), Some("metro-rush-3d"));
        assert_eq!(exec_block.commands, vec!["git status -s", "git push"]);

        let (rev1, show1) = parse_review_response("Die neuen Effekte sind drin. [SHOW_BROWSER]", true);
        assert_eq!(rev1, "Die neuen Effekte sind drin.");
        assert!(show1);

        let (rev2, show2) = parse_review_response("Der Push auf GitHub hat geklappt.", true);
        assert_eq!(rev2, "Der Push auf GitHub hat geklappt.");
        assert!(!show2);

        let (rev3, show3) = parse_review_response("Fertig! [SHOW_BROWSER]", false);
        assert_eq!(rev3, "Fertig!");
        assert!(!show3);
    }

    #[test]
    fn test_materialize_api_files_and_traversal_guard() {
        let temp_root = std::env::temp_dir().join(format!("knight_mat_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&temp_root).unwrap();

        let multi = "Here you go:\n```file:index.html\n<h1>Hi</h1>\n```\n```file:css/app.css\nbody{}\n```\n```file:../escape.txt\nbad\n```";
        let written = materialize_api_files(&temp_root, multi);
        assert_eq!(written, vec!["index.html", "css/app.css"]);
        assert!(temp_root.join("index.html").exists());
        assert!(temp_root.join("css").join("app.css").exists());
        assert!(!temp_root.parent().unwrap().join("escape.txt").exists());

        let temp_fallback = std::env::temp_dir().join(format!("knight_mat2_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&temp_fallback).unwrap();
        let html_only = "```HTML\n<!doctype html><html><body>ok</body></html>\n```";
        let written2 = materialize_api_files(&temp_fallback, html_only);
        assert_eq!(written2, vec!["index.html"]);
        assert!(temp_fallback.join("index.html").exists());

        let _ = fs::remove_dir_all(&temp_root);
        let _ = fs::remove_dir_all(&temp_fallback);
    }

    #[test]
    fn test_encode_base64_and_inspect_dropped_paths() {
        assert_eq!(encode_base64(b"Knight"), "S25pZ2h0");
        assert_eq!(encode_base64(b"hi"), "aGk=");
        assert_eq!(encode_base64(b""), "");

        let temp_root = std::env::temp_dir().join(format!("knight_drop_{}", uuid::Uuid::new_v4()));
        let folder = temp_root.join("sample-proj");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("index.html"), "<h1>ok</h1>").unwrap();
        let img_path = temp_root.join("shot.png");
        fs::write(&img_path, &[137u8, 80, 78, 71, 13, 10, 26, 10]).unwrap();
        let txt_path = temp_root.join("notes.txt");
        fs::write(&txt_path, "hello").unwrap();

        let items = inspect_dropped_paths_sync(&[
            folder.to_string_lossy().to_string(),
            img_path.to_string_lossy().to_string(),
            txt_path.to_string_lossy().to_string(),
            temp_root.join("missing.txt").to_string_lossy().to_string(),
        ]);
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].kind, "folder");
        assert_eq!(items[0].files_preview, vec!["index.html"]);
        assert_eq!(items[1].kind, "image");
        assert_eq!(items[1].mime_type.as_deref(), Some("image/png"));
        assert!(items[1]
            .preview_data_url
            .as_deref()
            .unwrap_or("")
            .starts_with("data:image/png;base64,"));
        assert_eq!(items[2].kind, "file");
        assert_eq!(items[2].size_bytes, Some(5));

        let _ = fs::remove_dir_all(&temp_root);
    }

    #[test]
    fn test_checkpoint_diff_and_rollback() {
        let root = std::env::temp_dir().join(format!("knight_cp_{}", uuid::Uuid::new_v4()));
        let proj = root.join("demo-app");
        fs::create_dir_all(&proj).unwrap();
        fs::write(proj.join("app.js"), "const a = 1;\nconst b = 2;\n").unwrap();
        fs::write(proj.join("remove-me.txt"), "bye").unwrap();

        create_checkpoint(&root, "agent-1", &proj).unwrap();

        // Simulate sub-agent edits
        fs::write(proj.join("app.js"), "const a = 1;\nconst b = 42;\nconst c = 3;\n").unwrap();
        fs::write(proj.join("added.txt"), "new file").unwrap();
        fs::remove_file(proj.join("remove-me.txt")).unwrap();

        let diffs = compute_checkpoint_diff(&root, "agent-1").unwrap();
        assert_eq!(diffs.len(), 3);
        assert_eq!(diffs[0].path, "added.txt");
        assert_eq!(diffs[0].status, "added");
        assert_eq!(diffs[1].path, "app.js");
        assert_eq!(diffs[1].status, "modified");
        assert_eq!(diffs[2].path, "remove-me.txt");
        assert_eq!(diffs[2].status, "deleted");

        rollback_checkpoint(&root, "agent-1").unwrap();
        assert_eq!(
            fs::read_to_string(proj.join("app.js")).unwrap(),
            "const a = 1;\nconst b = 2;\n"
        );
        assert_eq!(fs::read_to_string(proj.join("remove-me.txt")).unwrap(), "bye");
        assert!(!proj.join("added.txt").exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_inject_console_error_hook_and_dev_script_detection() {
        let html = b"<html><head><title>Test</title></head><body><h1>Hi</h1></body></html>";
        let injected = String::from_utf8(inject_console_error_hook(html)).unwrap();
        assert!(injected.contains("knight-console-error"));
        assert!(injected.contains("</head>"));

        let temp_proj = std::env::temp_dir().join(format!("knight_dev_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&temp_proj).unwrap();
        fs::write(
            temp_proj.join("package.json"),
            r#"{"name":"app","scripts":{"dev":"vite","build":"vite build"}}"#,
        )
        .unwrap();
        let (runner, args) = detect_dev_command(&temp_proj).unwrap();
        assert_eq!(runner, "npm");
        assert_eq!(args, vec!["run", "dev"]);

        fs::write(temp_proj.join("pnpm-lock.yaml"), "").unwrap();
        let (runner2, args2) = detect_dev_command(&temp_proj).unwrap();
        assert_eq!(runner2, "pnpm");
        assert_eq!(args2, vec!["dev"]);

        let _ = fs::remove_dir_all(&temp_proj);
    }
}
