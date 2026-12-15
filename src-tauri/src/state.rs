use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::{oneshot, Mutex};

use crate::stt::SttManager;

fn default_true() -> bool {
    true
}

fn default_knight_mode() -> String {
    "orchestrator".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowPreset {
    pub id: String,
    pub name: String,
    pub description: String,
    pub prompt_template: String,
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
}

pub fn default_workflow_presets() -> Vec<WorkflowPreset> {
    vec![
        WorkflowPreset {
            id: "3d-game".to_string(),
            name: "3D Web Game".to_string(),
            description: "Interaktives Three.js / Canvas-Game mit Sound & HUD".to_string(),
            prompt_template: "Baue ein eigenständiges, flüssiges 3D-Browser-Game in HTML/JS mit prozeduralen Assets, Sound-Effekten, Tastatur- & Touch-Steuerung sowie sauberem HUD.".to_string(),
            provider: None,
            model: None,
            reasoning_effort: Some("high".to_string()),
        },
        WorkflowPreset {
            id: "landing-page".to_string(),
            name: "Landing Page".to_string(),
            description: "Minimalistische Marketing-Seite im Linear/Raycast-Stil".to_string(),
            prompt_template: "Erstelle eine hochpolierte, responsive Landing Page mit modernem Dark-Design, feinen Mikro-Animationen und sauberem Layout ohne externe Build-Abhängigkeiten.".to_string(),
            provider: None,
            model: None,
            reasoning_effort: Some("medium".to_string()),
        },
        WorkflowPreset {
            id: "security-audit".to_string(),
            name: "Code & Security Audit".to_string(),
            description: "Prüft Bugs, Edge-Cases, Security & führt Tests aus".to_string(),
            prompt_template: "Führe ein gründliches Code-, Stabilitäts- und Security-Audit im aktiven Projekt durch, behebe gefundene Bugs direkt und führe abschließend die Tests aus.".to_string(),
            provider: None,
            model: None,
            reasoning_effort: Some("xhigh".to_string()),
        },
        WorkflowPreset {
            id: "github-release".to_string(),
            name: "GitHub Commit & Push".to_string(),
            description: "Initialisiert/prüft Git, erstellt sauberen Commit & pusht".to_string(),
            prompt_template: "Prüfe den Git-Status im aktiven Projekt, erstelle eine sinnvolle .gitignore falls nötig, committe alle Änderungen mit einer klaren Nachricht und pushe auf GitHub.".to_string(),
            provider: None,
            model: None,
            reasoning_effort: Some("low".to_string()),
        },
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DevServerInfo {
    pub project_slug: String,
    pub url: Option<String>,
    pub command: String,
    pub running: bool,
    pub logs: Vec<String>,
}

pub struct RunningDevServer {
    pub info: DevServerInfo,
    pub kill_tx: Option<oneshot::Sender<()>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnightSettings {
    pub projects_root: String,
    pub knight_provider: String,
    pub knight_model: String,
    #[serde(default)]
    pub knight_reasoning_effort: Option<String>,
    pub default_agent_provider: String,
    pub default_agent_model: String,
    #[serde(default)]
    pub default_agent_reasoning_effort: Option<String>,
    pub auto_approve_cli_edits: bool,
    #[serde(default)]
    pub auto_dispatch: bool,
    #[serde(default = "default_true")]
    pub notifications_enabled: bool,
    pub stt_provider: String,
    #[serde(default = "default_knight_mode")]
    pub knight_mode: String,
}

impl Default for KnightSettings {
    fn default() -> Self {
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
        let root = home.join("Knight Projects");
        Self {
            projects_root: root.to_string_lossy().to_string(),
            knight_provider: "stepfun".to_string(),
            knight_model: "step-5".to_string(),
            knight_reasoning_effort: Some("medium".to_string()),
            default_agent_provider: "claude".to_string(),
            default_agent_model: "opus".to_string(),
            default_agent_reasoning_effort: Some("medium".to_string()),
            auto_approve_cli_edits: false,
            auto_dispatch: false,
            notifications_enabled: true,
            stt_provider: "stub".to_string(),
            knight_mode: "orchestrator".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    OpenaiCompat,
    Anthropic,
    Google,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiProviderConfig {
    pub id: String,
    pub name: String,
    pub kind: ProviderKind,
    pub base_url: String,
    pub api_key: String,
    pub models: Vec<String>,
    pub enabled: bool,
}

pub fn default_api_providers() -> Vec<ApiProviderConfig> {
    vec![
        ApiProviderConfig {
            id: "stepfun".to_string(),
            name: "StepFun".to_string(),
            kind: ProviderKind::OpenaiCompat,
            base_url: "https://api.stepfun.com/v1".to_string(),
            api_key: String::new(),
            models: vec![
                "step-5".to_string(),
                "step-5-preview".to_string(),
                "step-3.7-flash".to_string(),
                "step-3.5-flash".to_string(),
            ],
            enabled: true,
        },
        ApiProviderConfig {
            id: "openai".to_string(),
            name: "OpenAI".to_string(),
            kind: ProviderKind::OpenaiCompat,
            base_url: "https://api.openai.com/v1".to_string(),
            api_key: String::new(),
            models: vec![
                "gpt-6.1-sol".to_string(),
                "gpt-5.4".to_string(),
                "o3".to_string(),
                "o4-mini".to_string(),
            ],
            enabled: true,
        },
        ApiProviderConfig {
            id: "anthropic".to_string(),
            name: "Anthropic".to_string(),
            kind: ProviderKind::Anthropic,
            base_url: "https://api.anthropic.com/v1".to_string(),
            api_key: String::new(),
            models: vec![
                "claude-opus-5-5".to_string(),
                "claude-sonnet-5-5".to_string(),
                "claude-haiku-4-5".to_string(),
            ],
            enabled: true,
        },
        ApiProviderConfig {
            id: "google".to_string(),
            name: "Google Gemini".to_string(),
            kind: ProviderKind::Google,
            base_url: "https://generativelanguage.googleapis.com/v1beta".to_string(),
            api_key: String::new(),
            models: vec![
                "gemini-4-neon".to_string(),
                "gemini-4-carbon".to_string(),
                "gemini-4-hydrogen".to_string(),
            ],
            enabled: true,
        },
        ApiProviderConfig {
            id: "openrouter".to_string(),
            name: "OpenRouter".to_string(),
            kind: ProviderKind::OpenaiCompat,
            base_url: "https://openrouter.ai/api/v1".to_string(),
            api_key: String::new(),
            models: vec![
                "anthropic/claude-opus-5.5".to_string(),
                "openai/gpt-6.1-sol".to_string(),
                "google/gemini-4-neon".to_string(),
            ],
            enabled: true,
        },
        ApiProviderConfig {
            id: "groq".to_string(),
            name: "Groq".to_string(),
            kind: ProviderKind::OpenaiCompat,
            base_url: "https://api.groq.com/openai/v1".to_string(),
            api_key: String::new(),
            models: vec![
                "llama-3.3-70b-versatile".to_string(),
                "qwen/qwen3-32b".to_string(),
                "openai/gpt-oss-120b".to_string(),
            ],
            enabled: true,
        },
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CliModelOption {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredCli {
    pub id: String,
    pub name: String,
    pub binary_path: Option<String>,
    pub available: bool,
    pub version: Option<String>,
    pub default_models: Vec<String>,
    pub models: Vec<CliModelOption>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AgentStatus {
    Queued,
    Running,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentRun {
    pub id: String,
    pub role: String,
    pub prompt: String,
    pub provider: String,
    pub model: String,
    pub project_slug: String,
    pub project_dir: String,
    pub status: AgentStatus,
    pub logs: Vec<String>,
    pub summary: Option<String>,
    pub preview_url: Option<String>,
    #[serde(default)]
    pub created_files: Vec<String>,
    #[serde(default)]
    pub modified_files: Vec<String>,
    #[serde(default)]
    pub current_activity: Option<String>,
    #[serde(default)]
    pub knight_note: Option<String>,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
    pub duration_ms: u64,
    pub input_tokens: u64,
    #[serde(default)]
    pub cached_tokens: u64,
    pub output_tokens: u64,
    pub estimated_cost_usd: f64,
    #[serde(default)]
    pub suggest_browser: bool,
    #[serde(default)]
    pub checkpoint_id: Option<String>,
    #[serde(default)]
    pub rolled_back: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageEntry {
    pub id: String,
    pub label: String,
    pub provider: String,
    pub model: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub project_slug: Option<String>,
    pub input_tokens: u64,
    #[serde(default)]
    pub cached_tokens: u64,
    pub output_tokens: u64,
    pub duration_ms: u64,
    #[serde(default)]
    pub tokens_per_second: f64,
    pub estimated_cost_usd: f64,
    pub started_at: DateTime<Utc>,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageSnapshot {
    pub updated_at: DateTime<Utc>,
    pub total_input_tokens: u64,
    #[serde(default)]
    pub total_cached_tokens: u64,
    pub total_output_tokens: u64,
    pub total_tokens: u64,
    pub total_duration_ms: u64,
    #[serde(default)]
    pub average_tokens_per_second: f64,
    pub total_estimated_cost_usd: f64,
    pub active_count: usize,
    pub entries: Vec<UsageEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectInfo {
    pub slug: String,
    pub path: String,
    pub has_index_html: bool,
    #[serde(default)]
    pub has_package_json: bool,
    #[serde(default)]
    pub has_memory: bool,
    pub preview_url: Option<String>,
    #[serde(default)]
    pub files: Vec<String>,
    pub modified_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatSession {
    pub id: String,
    pub title: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    #[serde(default)]
    pub active_project_slug: Option<String>,
    pub messages: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PersistedConfig {
    settings: KnightSettings,
    api_providers: Vec<ApiProviderConfig>,
    #[serde(default = "default_workflow_presets")]
    presets: Vec<WorkflowPreset>,
}

pub struct AppState {
    pub settings: Mutex<KnightSettings>,
    pub api_providers: Mutex<Vec<ApiProviderConfig>>,
    pub presets: Mutex<Vec<WorkflowPreset>>,
    pub discovered_clis: Mutex<Vec<DiscoveredCli>>,
    pub agents: Mutex<Vec<AgentRun>>,
    pub usage_entries: Mutex<Vec<UsageEntry>>,
    pub sessions: Mutex<Vec<ChatSession>>,
    pub dev_servers: Mutex<HashMap<String, RunningDevServer>>,
    pub cancel_handles: Mutex<HashMap<String, oneshot::Sender<()>>>,
    pub preview_port: Mutex<u16>,
    pub stt: Arc<Mutex<SttManager>>,
}

impl AppState {
    pub fn new() -> Self {
        let mut settings = KnightSettings::default();
        let mut api_providers = default_api_providers();
        let mut presets = default_workflow_presets();

        let root_path = PathBuf::from(&settings.projects_root);
        let knight_dir = root_path.join("_knight");
        let _ = fs::create_dir_all(&knight_dir);

        let config_path = knight_dir.join("config.json");
        if let Ok(raw) = fs::read_to_string(&config_path) {
            if let Ok(persisted) = serde_json::from_str::<PersistedConfig>(&raw) {
                settings = persisted.settings;
                if !persisted.presets.is_empty() {
                    presets = persisted.presets;
                }
                if !persisted.api_providers.is_empty() {
                    let defaults = api_providers;
                    api_providers = persisted.api_providers;
                    for def in defaults {
                        if !api_providers.iter().any(|p| p.id == def.id) {
                            api_providers.push(def);
                        }
                    }
                }
            }
        }

        // Ensure configured projects_root and _knight exist
        let active_root = PathBuf::from(&settings.projects_root);
        let _ = fs::create_dir_all(active_root.join("_knight"));

        let usage_path = active_root.join("_knight").join("usage.json");
        let mut usage_entries = Vec::new();
        if let Ok(raw) = fs::read_to_string(&usage_path) {
            if let Ok(snap) = serde_json::from_str::<UsageSnapshot>(&raw) {
                usage_entries = snap
                    .entries
                    .into_iter()
                    .map(|mut e| {
                        if e.category.is_empty() {
                            e.category = if e.label.starts_with("Knight:") {
                                "knight".to_string()
                            } else {
                                "agent".to_string()
                            };
                        }
                        if e.project_slug.is_none() && e.category == "agent" {
                            if let (Some(l), Some(r)) = (e.label.rfind('('), e.label.rfind(')')) {
                                if r > l + 1 {
                                    e.project_slug = Some(e.label[l + 1..r].to_string());
                                }
                            }
                        }
                        e
                    })
                    .collect();
            }
        }

        let sessions_path = active_root.join("_knight").join("sessions.json");
        let mut sessions = Vec::new();
        if let Ok(raw) = fs::read_to_string(&sessions_path) {
            if let Ok(parsed) = serde_json::from_str::<Vec<ChatSession>>(&raw) {
                sessions = parsed;
            }
        }

        let stt_provider = settings.stt_provider.clone();

        Self {
            settings: Mutex::new(settings),
            api_providers: Mutex::new(api_providers),
            presets: Mutex::new(presets),
            discovered_clis: Mutex::new(Vec::new()),
            agents: Mutex::new(Vec::new()),
            usage_entries: Mutex::new(usage_entries),
            sessions: Mutex::new(sessions),
            dev_servers: Mutex::new(HashMap::new()),
            cancel_handles: Mutex::new(HashMap::new()),
            preview_port: Mutex::new(0),
            stt: Arc::new(Mutex::new(SttManager::new(&stt_provider))),
        }
    }

    pub async fn persist_sessions(&self) -> Result<(), String> {
        let projects_root = self.settings.lock().await.projects_root.clone();
        let sessions = self.sessions.lock().await.clone();
        let knight_dir = PathBuf::from(&projects_root).join("_knight");
        fs::create_dir_all(&knight_dir).map_err(|e| format!("Failed creating _knight dir: {e}"))?;
        let sessions_path = knight_dir.join("sessions.json");
        let serialized = serde_json::to_string_pretty(&sessions)
            .map_err(|e| format!("Failed serializing sessions: {e}"))?;
        fs::write(&sessions_path, serialized)
            .map_err(|e| format!("Failed writing sessions.json: {e}"))?;
        Ok(())
    }

    pub async fn persist_config(&self) -> Result<(), String> {
        let settings = self.settings.lock().await.clone();
        let api_providers = self.api_providers.lock().await.clone();
        let presets = self.presets.lock().await.clone();
        let knight_dir = PathBuf::from(&settings.projects_root).join("_knight");
        fs::create_dir_all(&knight_dir).map_err(|e| format!("Failed creating _knight dir: {e}"))?;
        let config_path = knight_dir.join("config.json");
        let payload = PersistedConfig {
            settings,
            api_providers,
            presets,
        };
        let serialized = serde_json::to_string_pretty(&payload)
            .map_err(|e| format!("Failed serializing config: {e}"))?;
        fs::write(&config_path, serialized)
            .map_err(|e| format!("Failed writing config.json: {e}"))?;
        restrict_file_permissions(&config_path);
        Ok(())
    }

    pub async fn build_usage_snapshot(&self) -> UsageSnapshot {
        let entries = self.usage_entries.lock().await.clone();
        let agents = self.agents.lock().await;
        let active_count = agents
            .iter()
            .filter(|a| matches!(a.status, AgentStatus::Running | AgentStatus::Queued))
            .count();

        let total_input_tokens: u64 = entries.iter().map(|e| e.input_tokens).sum();
        let total_cached_tokens: u64 = entries.iter().map(|e| e.cached_tokens).sum();
        let total_output_tokens: u64 = entries.iter().map(|e| e.output_tokens).sum();
        let total_duration_ms: u64 = entries.iter().map(|e| e.duration_ms).sum();
        let total_estimated_cost_usd: f64 = entries.iter().map(|e| e.estimated_cost_usd).sum();

        let (speed_out, speed_ms): (u64, u64) = entries
            .iter()
            .filter(|e| e.output_tokens > 0 && e.duration_ms > 0)
            .fold((0, 0), |(tok, ms), e| (tok + e.output_tokens, ms + e.duration_ms));
        let average_tokens_per_second = if speed_ms > 0 {
            ((speed_out as f64 / (speed_ms as f64 / 1000.0)) * 10.0).round() / 10.0
        } else {
            0.0
        };

        UsageSnapshot {
            updated_at: Utc::now(),
            total_input_tokens,
            total_cached_tokens,
            total_output_tokens,
            total_tokens: total_input_tokens + total_output_tokens,
            total_duration_ms,
            average_tokens_per_second,
            total_estimated_cost_usd,
            active_count,
            entries,
        }
    }
}

#[cfg(unix)]
fn restrict_file_permissions(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(meta) = fs::metadata(path) {
        let mut perms = meta.permissions();
        perms.set_mode(0o600);
        let _ = fs::set_permissions(path, perms);
    }
}

#[cfg(not(unix))]
fn restrict_file_permissions(_path: &Path) {}
