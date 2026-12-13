use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};
use tauri::{AppHandle, Emitter};
use tokio::sync::oneshot;
use uuid::Uuid;

use crate::providers::api::{complete_chat, ChatMessageInput};
use crate::providers::cli::{run_cli_streaming, CliStreamEvent};
use crate::state::{AgentRun, AgentStatus, AppState, UsageEntry};
use crate::usage::{estimate_cost_usd, write_usage_json};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProposedSubtask {
    pub role: String,
    pub prompt: String,
    pub project_slug: String,
    pub provider: Option<String>,
    pub model: Option<String>,
    #[serde(default)]
    pub stage: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnightAction {
    pub kind: String, // "open_usage_counter" | "open_browser"
    pub url: Option<String>,
    pub label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnightChatResponse {
    pub reply: String,
    pub proposed_tasks: Vec<ProposedSubtask>,
    pub actions: Vec<KnightAction>,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub duration_ms: u64,
    pub estimated_cost_usd: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DispatchSubagentRequest {
    pub role: String,
    pub prompt: String,
    pub project_slug: String,
    pub provider: String,
    pub model: String,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct AgentLogEvent {
    agent_id: String,
    line: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct AgentActivityEvent {
    agent_id: String,
    activity: Option<String>,
    input_tokens: u64,
    output_tokens: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct AgentCompletedEvent {
    agent: AgentRun,
}

pub fn sanitize_slug(raw: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in raw.chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_alphanumeric() {
            out.push(lower);
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() || trimmed == "_knight" {
        format!("project-{}", &Uuid::new_v4().to_string()[..6])
    } else {
        trimmed
    }
}

pub async fn run_knight_chat(
    app: &AppHandle,
    state: &Arc<AppState>,
    user_message: String,
    history: Vec<ChatMessageInput>,
    override_provider: Option<String>,
    override_model: Option<String>,
    override_reasoning_effort: Option<String>,
    active_project_slug: Option<String>,
) -> Result<KnightChatResponse, String> {
    let start = Instant::now();
    let settings = state.settings.lock().await.clone();
    let api_providers = state.api_providers.lock().await.clone();
    let clis = state.discovered_clis.lock().await.clone();

    let provider_id = override_provider
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| settings.knight_provider.clone());
    let model_id = override_model
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| settings.knight_model.clone());
    let reasoning_effort = override_reasoning_effort
        .filter(|s| !s.trim().is_empty())
        .or_else(|| settings.knight_reasoning_effort.clone());

    let clean_active_project = active_project_slug
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let existing_projects: Vec<String> = fs::read_dir(&settings.projects_root)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().to_str().map(String::from))
        .filter(|n| !n.starts_with('_') && !n.starts_with('.'))
        .collect();

    let cli_summary: Vec<String> = clis
        .iter()
        .filter(|c| c.available)
        .map(|c| format!("{} (models: {})", c.id, c.default_models.join(", ")))
        .collect();

    let api_summary: Vec<String> = api_providers
        .iter()
        .filter(|p| p.enabled && !p.api_key.trim().is_empty())
        .map(|p| format!("{} (models: {})", p.id, p.models.join(", ")))
        .collect();

    let system_prompt = format!(
        r#"You are Knight — the user's central AI Orchestrator & Command Center.
Rules:
1. You NEVER build code yourself inside your own directory. You evaluate what the user wants, break work down cleanly, and delegate execution to specialized Sub-Agents working inside subfolders of `{}`.
2. PROJECT CONTINUITY RULE (CRITICAL):
   - Existing project folders in workspace: [{}].
   - Currently active/focused project: `{}`.
   - Whenever the user asks to improve, change, fix, upgrade (e.g. "make it 3D", "fix bug", "add sound"), or continue working on the current or an existing project, you MUST reuse that exact existing `projectSlug`! NEVER invent a new folder name when iterating on an existing project. Only create a brand-new `projectSlug` if the user clearly starts a completely separate project.
3. Keep replies crisp, helpful, and in the user's language (German or English).
4. Available local CLIs: [{}]. Available configured APIs: [{}]. Default agent provider: `{}` (`{}`).
5. Whenever the user asks to build, create, modify, or investigate a project, or asks to open the usage counter or browser, include ONE fenced JSON block tagged ```knight-plan``` at the end of your reply with this exact schema:
```knight-plan
{{
  "tasks": [
    {{
      "role": "Frontend Builder",
      "projectSlug": "short-kebab-name",
      "provider": "{}",
      "model": "{}",
      "stage": 1,
      "prompt": "Detailed self-contained instructions for the sub-agent..."
    }}
  ],
  "actions": [
    {{ "kind": "open_usage_counter" }}
  ]
}}
```
Use optional `"stage": 1`, `"stage": 2`, etc. when tasks should run sequentially as a pipeline (e.g., Builder in stage 1, then QA/Audit in stage 2). Only include `tasks` when delegation is requested/useful, and only include `actions` (`open_usage_counter`, `open_browser` with `url`) when appropriate. If the user is just chatting or asking a question, reply directly without a `knight-plan` block."#,
        settings.projects_root,
        if existing_projects.is_empty() {
            "none yet".to_string()
        } else {
            existing_projects.join(", ")
        },
        clean_active_project.as_deref().unwrap_or("none"),
        if cli_summary.is_empty() {
            "none detected".to_string()
        } else {
            cli_summary.join("; ")
        },
        if api_summary.is_empty() {
            "none with API key yet".to_string()
        } else {
            api_summary.join("; ")
        },
        settings.default_agent_provider,
        settings.default_agent_model,
        settings.default_agent_provider,
        settings.default_agent_model,
    );

    let mut messages = history;
    messages.push(ChatMessageInput {
        role: "user".to_string(),
        content: user_message.clone(),
    });

    let (raw_text, input_tokens, output_tokens) =
        if let Some(api_cfg) = api_providers.iter().find(|p| p.id == provider_id) {
            let res = complete_chat(
                api_cfg,
                &model_id,
                Some(&system_prompt),
                &messages,
                reasoning_effort.as_deref(),
            )
            .await?;
            (res.text, res.input_tokens, res.output_tokens)
        } else if clis.iter().any(|c| c.id == provider_id && c.available) {
            let transcript = messages
                .iter()
                .map(|m| format!("[{}]: {}", m.role, m.content))
                .collect::<Vec<_>>()
                .join("\n\n");
            let full_prompt = format!("{system_prompt}\n\nConversation:\n{transcript}");
            let knight_dir = PathBuf::from(&settings.projects_root).join("_knight");
            let _ = fs::create_dir_all(&knight_dir);
            let (_tx, rx) = oneshot::channel();
            let out = run_cli_streaming(
                &provider_id,
                &full_prompt,
                Some(&model_id),
                reasoning_effort.as_deref(),
                &knight_dir,
                false,
                rx,
                |_| {},
            )
            .await?;
            (out.text, out.input_tokens, out.output_tokens)
        } else {
            return Err(format!(
                "Selected Knight provider '{provider_id}' is not configured or not available on this machine. Add an API key or select an installed CLI in Providers."
            ));
        };

    let duration_ms = start.elapsed().as_millis() as u64;
    let estimated_cost_usd = estimate_cost_usd(&model_id, input_tokens, output_tokens);
    let tokens_per_second = if duration_ms > 0 && output_tokens > 0 {
        ((output_tokens as f64 / (duration_ms as f64 / 1000.0)) * 10.0).round() / 10.0
    } else {
        0.0
    };

    let (clean_reply, proposed_tasks, actions) = parse_knight_plan(&raw_text);

    // Record usage
    {
        let mut usage = state.usage_entries.lock().await;
        usage.push(UsageEntry {
            id: Uuid::new_v4().to_string(),
            label: format!("Knight: {}", user_message.chars().take(42).collect::<String>()),
            provider: provider_id,
            model: model_id,
            category: "knight".to_string(),
            project_slug: clean_active_project,
            input_tokens,
            output_tokens,
            duration_ms,
            tokens_per_second,
            estimated_cost_usd,
            started_at: Utc::now(),
            status: "completed".to_string(),
        });
    }
    let snapshot = state.build_usage_snapshot().await;
    let _ = write_usage_json(Path::new(&settings.projects_root), &snapshot);
    let _ = app.emit("knight://usage-updated", &snapshot);

    Ok(KnightChatResponse {
        reply: clean_reply,
        proposed_tasks,
        actions,
        input_tokens,
        output_tokens,
        duration_ms,
        estimated_cost_usd,
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawKnightPlan {
    #[serde(default)]
    tasks: Vec<ProposedSubtask>,
    #[serde(default)]
    actions: Vec<KnightAction>,
}

pub fn parse_knight_plan(raw: &str) -> (String, Vec<ProposedSubtask>, Vec<KnightAction>) {
    let start_marker = "```knight-plan";
    if let Some(start_idx) = raw.find(start_marker) {
        let after_marker = &raw[start_idx + start_marker.len()..];
        if let Some(end_offset) = after_marker.find("```") {
            let json_block = after_marker[..end_offset].trim();
            if let Ok(plan) = serde_json::from_str::<RawKnightPlan>(json_block) {
                let before = raw[..start_idx].trim();
                let after = after_marker[end_offset + 3..].trim();
                let combined = match (before.is_empty(), after.is_empty()) {
                    (false, false) => format!("{before}\n\n{after}"),
                    (false, true) => before.to_string(),
                    (true, false) => after.to_string(),
                    (true, true) => String::new(),
                };
                return (combined, plan.tasks, plan.actions);
            }
        }
    }
    (raw.to_string(), Vec::new(), Vec::new())
}

pub async fn dispatch_subagent_task(
    app: AppHandle,
    state: Arc<AppState>,
    req: DispatchSubagentRequest,
) -> Result<AgentRun, String> {
    let settings = state.settings.lock().await.clone();
    let api_providers = state.api_providers.lock().await.clone();
    let preview_port = *state.preview_port.lock().await;

    let slug = sanitize_slug(&req.project_slug);
    let project_dir = PathBuf::from(&settings.projects_root).join(&slug);
    fs::create_dir_all(&project_dir)
        .map_err(|e| format!("Failed creating project directory: {e}"))?;

    let agent_id = Uuid::new_v4().to_string();
    let started_at = Utc::now();

    let agent = AgentRun {
        id: agent_id.clone(),
        role: req.role.clone(),
        prompt: req.prompt.clone(),
        provider: req.provider.clone(),
        model: req.model.clone(),
        project_slug: slug.clone(),
        project_dir: project_dir.to_string_lossy().to_string(),
        status: AgentStatus::Running,
        logs: vec![format!(
            "[knight] Dispatched '{}' using {} ({}) in {}",
            req.role,
            req.provider,
            req.model,
            project_dir.display()
        )],
        summary: None,
        preview_url: None,
        created_files: Vec::new(),
        modified_files: Vec::new(),
        current_activity: Some("Starting...".to_string()),
        knight_note: None,
        started_at,
        finished_at: None,
        duration_ms: 0,
        input_tokens: 0,
        output_tokens: 0,
        estimated_cost_usd: 0.0,
    };

    {
        let mut agents = state.agents.lock().await;
        agents.insert(0, agent.clone());
    }
    let _ = app.emit("knight://agent-status", &agent);

    // Record running UsageEntry immediately from second 0
    {
        let mut usage = state.usage_entries.lock().await;
        usage.push(UsageEntry {
            id: agent_id.clone(),
            label: format!("{} ({})", req.role, slug),
            provider: req.provider.clone(),
            model: req.model.clone(),
            category: "agent".to_string(),
            project_slug: Some(slug.clone()),
            input_tokens: 0,
            output_tokens: 0,
            duration_ms: 0,
            tokens_per_second: 0.0,
            estimated_cost_usd: 0.0,
            started_at,
            status: "running".to_string(),
        });
    }
    {
        let snapshot = state.build_usage_snapshot().await;
        let _ = write_usage_json(Path::new(&settings.projects_root), &snapshot);
        let _ = app.emit("knight://usage-updated", &snapshot);
    }

    let (cancel_tx, cancel_rx) = oneshot::channel::<()>();
    {
        let mut handles = state.cancel_handles.lock().await;
        handles.insert(agent_id.clone(), cancel_tx);
    }

    let initial_return = agent.clone();
    let api_cfg_opt = api_providers.into_iter().find(|p| p.id == req.provider);
    let before_mtimes = snapshot_file_mtimes(&project_dir);

    tokio::spawn(async move {
        let timer = Instant::now();
        let app_for_logs = app.clone();
        let state_for_logs = state.clone();
        let id_for_logs = agent_id.clone();

        let result: Result<(String, u64, u64, Vec<String>), String> = if let Some(api_cfg) = api_cfg_opt {
            let sys = format!(
                r#"You are a focused Sub-Agent ({}) working on project '{}' inside `{}`.
IMPORTANT RUNTIME RULE:
- You are running via a pure text API without direct shell or filesystem tools.
- NEVER claim you lack file access or refuse the task. Knight's runtime automatically writes every file you output to `{}`.
- Output complete, runnable files using fenced code blocks with the exact header `file:<relative-path>`, for example:
```file:index.html
<!doctype html>
...complete code...
```
- Provide complete, self-contained, working code without placeholders or TODOs."#,
                req.role,
                slug,
                project_dir.display(),
                project_dir.display()
            );
            let msgs = vec![ChatMessageInput {
                role: "user".to_string(),
                content: req.prompt.clone(),
            }];
            {
                let mut agents = state.agents.lock().await;
                if let Some(a) = agents.iter_mut().find(|x| x.id == agent_id) {
                    a.current_activity = Some(format!("Calling {} ({})...", req.provider, req.model));
                    a.logs.push(format!("[api] Sending request to {} ({})...", req.provider, req.model));
                }
            }
            let _ = app.emit(
                "knight://agent-activity",
                AgentActivityEvent {
                    agent_id: agent_id.clone(),
                    activity: Some(format!("Calling {} ({})...", req.provider, req.model)),
                    input_tokens: 0,
                    output_tokens: 0,
                },
            );
            let _ = app.emit(
                "knight://agent-log",
                AgentLogEvent {
                    agent_id: agent_id.clone(),
                    line: format!("[api] Sending request to {} ({})...", req.provider, req.model),
                },
            );
            tokio::select! {
                _ = cancel_rx => Err("Cancelled by user".to_string()),
                res = complete_chat(&api_cfg, &req.model, Some(&sys), &msgs, req.reasoning_effort.as_deref()) => {
                    res.map(|r| {
                        let written = materialize_api_files(&project_dir, &r.text);
                        (r.text, r.input_tokens, r.output_tokens, written)
                    })
                }
            }
        } else {
            let (ev_tx, mut ev_rx) = tokio::sync::mpsc::unbounded_channel::<CliStreamEvent>();
            let log_task_app = app_for_logs.clone();
            let log_task_state = state_for_logs.clone();
            let log_task_id = id_for_logs.clone();
            let log_model = req.model.clone();
            let log_projects_root = settings.projects_root.clone();

            let log_forwarder = tokio::spawn(async move {
                let mut last_usage_emit = Instant::now() - Duration::from_secs(2);
                while let Some(ev) = ev_rx.recv().await {
                    let mut activity_changed = false;
                    {
                        let mut agents = log_task_state.agents.lock().await;
                        if let Some(a) = agents.iter_mut().find(|x| x.id == log_task_id) {
                            if let Some(line) = &ev.log_line {
                                for l in line.lines() {
                                    a.logs.push(l.to_string());
                                }
                            }
                            if let Some(act) = &ev.activity {
                                a.current_activity = Some(act.clone());
                                activity_changed = true;
                            }
                            if ev.input_tokens_total > 0 {
                                a.input_tokens = ev.input_tokens_total;
                            }
                            if ev.output_tokens_total > 0 {
                                a.output_tokens = ev.output_tokens_total;
                            }
                        }
                    }

                    if let Some(line) = ev.log_line {
                        let _ = log_task_app.emit(
                            "knight://agent-log",
                            AgentLogEvent {
                                agent_id: log_task_id.clone(),
                                line,
                            },
                        );
                    }

                    if activity_changed || ev.input_tokens_total > 0 || ev.output_tokens_total > 0 {
                        let _ = log_task_app.emit(
                            "knight://agent-activity",
                            AgentActivityEvent {
                                agent_id: log_task_id.clone(),
                                activity: ev.activity.clone(),
                                input_tokens: ev.input_tokens_total,
                                output_tokens: ev.output_tokens_total,
                            },
                        );
                    }

                    if (ev.input_tokens_total > 0 || ev.output_tokens_total > 0)
                        && last_usage_emit.elapsed() >= Duration::from_millis(900)
                    {
                        last_usage_emit = Instant::now();
                        let elapsed_ms = timer.elapsed().as_millis() as u64;
                        let tps = if elapsed_ms > 0 && ev.output_tokens_total > 0 {
                            ((ev.output_tokens_total as f64 / (elapsed_ms as f64 / 1000.0)) * 10.0)
                                .round()
                                / 10.0
                        } else {
                            0.0
                        };
                        let cost = estimate_cost_usd(
                            &log_model,
                            ev.input_tokens_total,
                            ev.output_tokens_total,
                        );
                        {
                            let mut usage = log_task_state.usage_entries.lock().await;
                            if let Some(entry) = usage.iter_mut().find(|u| u.id == log_task_id) {
                                entry.input_tokens = ev.input_tokens_total;
                                entry.output_tokens = ev.output_tokens_total;
                                entry.duration_ms = elapsed_ms;
                                entry.tokens_per_second = tps;
                                entry.estimated_cost_usd = cost;
                            }
                        }
                        let snap = log_task_state.build_usage_snapshot().await;
                        let _ = write_usage_json(Path::new(&log_projects_root), &snap);
                        let _ = log_task_app.emit("knight://usage-updated", &snap);
                    }
                }
            });

            let cli_res = run_cli_streaming(
                &req.provider,
                &req.prompt,
                Some(&req.model),
                req.reasoning_effort.as_deref(),
                &project_dir,
                settings.auto_approve_cli_edits,
                cancel_rx,
                move |ev| {
                    let _ = ev_tx.send(ev);
                },
            )
            .await;

            let _ = log_forwarder.await;
            cli_res.map(|out| (out.text, out.input_tokens, out.output_tokens, Vec::new()))
        };

        {
            let mut handles = state.cancel_handles.lock().await;
            handles.remove(&agent_id);
        }

        let duration_ms = timer.elapsed().as_millis() as u64;
        let finished_at = Utc::now();

        let (final_status, summary_text, in_tokens, out_tokens, written_files, raw_output_for_logs) = match result {
            Ok((text, in_t, out_t, written)) => {
                let snippet = text.lines().rev().take(6).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n");
                let summary = if !written.is_empty() {
                    format!("Created files: {}", written.join(", "))
                } else if snippet.trim().is_empty() {
                    format!("{} finished cleanly.", req.role)
                } else {
                    snippet
                };
                (AgentStatus::Completed, summary, in_t, out_t, written, Some(text))
            }
            Err(err) => {
                let status = if err.contains("Cancelled") {
                    AgentStatus::Cancelled
                } else {
                    AgentStatus::Failed
                };
                (status, err, 0, 0, Vec::new(), None)
            }
        };

        let after_mtimes = snapshot_file_mtimes(&project_dir);
        let modified_files = diff_modified_files(&before_mtimes, &after_mtimes);
        let created_files = collect_project_files(&project_dir);
        let cost = estimate_cost_usd(&req.model, in_tokens, out_tokens);
        let tokens_per_second = if duration_ms > 0 && out_tokens > 0 {
            ((out_tokens as f64 / (duration_ms as f64 / 1000.0)) * 10.0).round() / 10.0
        } else {
            0.0
        };
        let preview_url = detect_preview_url(&project_dir, &slug, preview_port, &summary_text);

        let knight_note = generate_knight_review(
            &state,
            &req.role,
            &req.provider,
            &req.model,
            &final_status,
            &created_files,
            preview_url.as_deref(),
            &summary_text,
        )
        .await;

        let updated_agent = {
            let mut agents = state.agents.lock().await;
            if let Some(a) = agents.iter_mut().find(|x| x.id == agent_id) {
                a.status = final_status.clone();
                a.finished_at = Some(finished_at);
                a.duration_ms = duration_ms;
                a.input_tokens = in_tokens;
                a.output_tokens = out_tokens;
                a.estimated_cost_usd = cost;
                a.summary = Some(summary_text.clone());
                a.preview_url = preview_url.clone();
                a.created_files = created_files.clone();
                a.modified_files = modified_files.clone();
                a.current_activity = None;
                a.knight_note = Some(knight_note.clone());
                for f in &written_files {
                    a.logs.push(format!("[knight] Materialized file: {f}"));
                }
                if written_files.is_empty() {
                    if let Some(raw_text) = &raw_output_for_logs {
                        for line in raw_text.lines().take(24) {
                            a.logs.push(line.to_string());
                        }
                    }
                }
                match final_status {
                    AgentStatus::Completed => {
                        a.logs.push(format!(
                            "[knight] Completed in {:.1}s ({} in / {} out · {:.1} tok/s)",
                            duration_ms as f64 / 1000.0,
                            in_tokens,
                            out_tokens,
                            tokens_per_second
                        ));
                    }
                    AgentStatus::Failed => {
                        a.logs.push(format!("[error] {}", summary_text));
                    }
                    _ => {}
                }
                a.logs.push(format!("[knight] Finished with status {:?}", final_status));
                Some(a.clone())
            } else {
                None
            }
        };

        {
            let mut usage = state.usage_entries.lock().await;
            if let Some(existing) = usage.iter_mut().find(|u| u.id == agent_id) {
                existing.input_tokens = in_tokens;
                existing.output_tokens = out_tokens;
                existing.duration_ms = duration_ms;
                existing.tokens_per_second = tokens_per_second;
                existing.estimated_cost_usd = cost;
                existing.status = format!("{:?}", final_status).to_lowercase();
            } else {
                usage.push(UsageEntry {
                    id: agent_id.clone(),
                    label: format!("{} ({})", req.role, slug),
                    provider: req.provider.clone(),
                    model: req.model.clone(),
                    category: "agent".to_string(),
                    project_slug: Some(slug.clone()),
                    input_tokens: in_tokens,
                    output_tokens: out_tokens,
                    duration_ms,
                    tokens_per_second,
                    estimated_cost_usd: cost,
                    started_at,
                    status: format!("{:?}", final_status).to_lowercase(),
                });
            }
        }

        let snapshot = state.build_usage_snapshot().await;
        let _ = write_usage_json(Path::new(&settings.projects_root), &snapshot);
        let _ = app.emit("knight://usage-updated", &snapshot);

        if settings.notifications_enabled {
            let notif_title = format!("Knight · {}", req.role);
            let notif_body = match final_status {
                AgentStatus::Completed => {
                    if !modified_files.is_empty() {
                        format!("{slug}: {} aktualisiert", modified_files.join(", "))
                    } else {
                        format!("{slug} ist fertig.")
                    }
                }
                AgentStatus::Failed => format!("{slug} fehlgeschlagen."),
                AgentStatus::Cancelled => format!("{slug} abgebrochen."),
                _ => format!("{slug} beendet."),
            };
            send_native_notification(&notif_title, &notif_body);
        }

        if let Some(agent_snapshot) = updated_agent {
            let _ = app.emit("knight://agent-status", &agent_snapshot);
            let _ = app.emit(
                "knight://agent-completed",
                AgentCompletedEvent {
                    agent: agent_snapshot,
                },
            );
        }
    });

    Ok(initial_return)
}

fn detect_preview_url(
    project_dir: &Path,
    slug: &str,
    preview_port: u16,
    output: &str,
) -> Option<String> {
    if project_dir.join("index.html").exists() && preview_port > 0 {
        return Some(format!("http://127.0.0.1:{preview_port}/{slug}/index.html"));
    }
    for token in output.split_whitespace() {
        let trimmed = token.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != ':' && c != '/' && c != '.');
        if trimmed.starts_with("http://localhost:") || trimmed.starts_with("http://127.0.0.1:") {
            return Some(trimmed.to_string());
        }
    }
    None
}

fn extract_html_block(text: &str) -> Option<String> {
    let lower = text.to_lowercase();
    if let Some(start) = lower.find("```html") {
        let rest = &text[start + 7..];
        let after_newline = rest.find('\n').map(|i| &rest[i + 1..]).unwrap_or(rest);
        if let Some(end) = after_newline.find("```") {
            let html = after_newline[..end].trim();
            if !html.is_empty() {
                return Some(html.to_string());
            }
        }
    }
    if let Some(doc_start) = lower.find("<!doctype html") {
        if let Some(doc_end_rel) = lower[doc_start..].rfind("</html>") {
            let html = text[doc_start..doc_start + doc_end_rel + 7].trim();
            if !html.is_empty() {
                return Some(html.to_string());
            }
        }
    }
    None
}

fn is_safe_relative_path(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim().trim_matches('"').trim_matches('\'');
    if trimmed.is_empty() || trimmed.starts_with('/') || trimmed.contains(':') {
        return None;
    }
    let rel = Path::new(trimmed);
    let mut clean = PathBuf::new();
    for comp in rel.components() {
        match comp {
            std::path::Component::Normal(p) => clean.push(p),
            std::path::Component::CurDir => {}
            _ => return None,
        }
    }
    if clean.as_os_str().is_empty() {
        None
    } else {
        Some(clean)
    }
}

pub fn materialize_api_files(project_dir: &Path, text: &str) -> Vec<String> {
    let mut written = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;

    while i < lines.len() {
        let trimmed = lines[i].trim();
        let lower = trimmed.to_lowercase();
        if let Some(raw_rel) = lower.strip_prefix("```file:") {
            let orig_rel = &trimmed[8..];
            let _ = raw_rel;
            let mut body_lines = Vec::new();
            i += 1;
            while i < lines.len() && lines[i].trim() != "```" {
                body_lines.push(lines[i]);
                i += 1;
            }
            if let Some(rel_path) = is_safe_relative_path(orig_rel) {
                let target = project_dir.join(&rel_path);
                if let Some(parent) = target.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                if fs::write(&target, body_lines.join("\n")).is_ok() {
                    written.push(rel_path.to_string_lossy().to_string());
                }
            }
        }
        i += 1;
    }

    if written.is_empty() {
        if let Some(html) = extract_html_block(text) {
            if fs::write(project_dir.join("index.html"), html).is_ok() {
                written.push("index.html".to_string());
            }
        }
    }

    written
}

fn collect_project_files_inner(base: &Path, dir: &Path, depth: usize, out: &mut Vec<String>) {
    if depth > 4 || out.len() >= 40 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name == ".git" || name == "node_modules" || name == "target" {
            continue;
        }
        if path.is_dir() {
            collect_project_files_inner(base, &path, depth + 1, out);
        } else if path.is_file() {
            if let Ok(rel) = path.strip_prefix(base) {
                out.push(rel.to_string_lossy().to_string());
            }
        }
    }
}

pub fn collect_project_files(project_dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    collect_project_files_inner(project_dir, project_dir, 0, &mut out);
    out.sort();
    out
}

fn snapshot_file_mtimes_inner(
    base: &Path,
    dir: &Path,
    depth: usize,
    out: &mut HashMap<String, Option<SystemTime>>,
) {
    if depth > 4 || out.len() >= 100 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name == ".git" || name == "node_modules" || name == "target" {
            continue;
        }
        if path.is_dir() {
            snapshot_file_mtimes_inner(base, &path, depth + 1, out);
        } else if path.is_file() {
            if let Ok(rel) = path.strip_prefix(base) {
                let mtime = entry.metadata().ok().and_then(|m| m.modified().ok());
                out.insert(rel.to_string_lossy().to_string(), mtime);
            }
        }
    }
}

fn snapshot_file_mtimes(project_dir: &Path) -> HashMap<String, Option<SystemTime>> {
    let mut out = HashMap::new();
    snapshot_file_mtimes_inner(project_dir, project_dir, 0, &mut out);
    out
}

fn diff_modified_files(
    before: &HashMap<String, Option<SystemTime>>,
    after: &HashMap<String, Option<SystemTime>>,
) -> Vec<String> {
    let mut changed = Vec::new();
    for (path, after_t) in after {
        match before.get(path) {
            None => changed.push(path.clone()),
            Some(before_t) if before_t != after_t => changed.push(path.clone()),
            _ => {}
        }
    }
    changed.sort();
    changed
}

fn send_native_notification(title: &str, body: &str) {
    #[cfg(target_os = "macos")]
    {
        let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
        let script = format!(
            "display notification \"{}\" with title \"{}\" sound name \"Glass\"",
            esc(body),
            esc(title)
        );
        let _ = std::process::Command::new("osascript")
            .args(["-e", &script])
            .spawn();
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (title, body);
    }
}

async fn generate_knight_review(
    state: &Arc<AppState>,
    role: &str,
    provider: &str,
    model: &str,
    status: &AgentStatus,
    created_files: &[String],
    preview_url: Option<&str>,
    summary: &str,
) -> String {
    let files_str = if created_files.is_empty() {
        "none".to_string()
    } else {
        created_files.join(", ")
    };
    let fallback = match status {
        AgentStatus::Completed => {
            if let Some(_url) = preview_url {
                format!(
                    "**{role}** ({provider} / `{model}`) ist fertig — Dateien erstellt (`{files_str}`). Willst du das Ergebnis im In-App-Browser öffnen?"
                )
            } else if !created_files.is_empty() {
                format!(
                    "**{role}** ({provider} / `{model}`) ist fertig — erstellt: `{files_str}`."
                )
            } else {
                format!(
                    "**{role}** ({provider} / `{model}`) ist fertig, hat aber keine Dateien im Projektordner angelegt. Details findest du in den Logs."
                )
            }
        }
        AgentStatus::Failed => format!(
            "**{role}** ({provider} / `{model}`) ist fehlgeschlagen: {summary}"
        ),
        AgentStatus::Cancelled => format!("**{role}** wurde abgebrochen."),
        _ => format!("**{role}** beendet ({:?}).", status),
    };

    let settings = state.settings.lock().await.clone();
    let api_providers = state.api_providers.lock().await.clone();

    let Some(api_cfg) = api_providers
        .iter()
        .find(|p| p.id == settings.knight_provider && !p.api_key.trim().is_empty())
        .cloned()
    else {
        return fallback;
    };

    let review_prompt = format!(
        "Sub-Agent `{role}` ({provider}/{model}) finished.\nStatus: {:?}\nFiles in project folder: {files_str}\nPreview URL available: {}\nAgent output summary:\n{}\n\nWrite a crisp 1-2 sentence update to the user in German. Mention concretely what happened or what files were created. If a Preview URL is available, ask if the user wants to open it in the In-App-Browser. If no files were created despite completion, tell the user clearly and suggest checking the logs or retrying.",
        status,
        preview_url.is_some(),
        summary.chars().take(600).collect::<String>()
    );

    match complete_chat(
        &api_cfg,
        &settings.knight_model,
        Some("You are Knight, a concise German-speaking AI Orchestrator reporting a sub-agent result."),
        &[ChatMessageInput {
            role: "user".to_string(),
            content: review_prompt,
        }],
        Some("low"),
    )
    .await
    {
        Ok(res) if !res.text.trim().is_empty() => res.text.trim().to_string(),
        _ => fallback,
    }
}
