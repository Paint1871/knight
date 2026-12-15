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

use crate::checkpoint::create_checkpoint;
use crate::providers::api::{
    complete_chat, complete_chat_streaming, encode_base64, ChatMessageInput, ImagePayload,
};
use crate::providers::cli::{build_augmented_path, run_cli_streaming, CliStreamEvent};
use crate::state::{
    AgentRun, AgentStatus, ApiProviderConfig, AppState, DiscoveredCli, UsageEntry,
};
use crate::usage::{estimate_cost_usd, write_usage_json};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatAttachment {
    pub id: String,
    pub kind: String, // "folder" | "image" | "file"
    pub name: String,
    pub path: String,
    #[serde(default)]
    pub mime_type: Option<String>,
    #[serde(default)]
    pub preview_data_url: Option<String>,
    #[serde(default)]
    pub files_preview: Vec<String>,
    #[serde(default)]
    pub size_bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProposedSubtask {
    pub role: String,
    pub prompt: String,
    pub project_slug: String,
    pub provider: Option<String>,
    pub model: Option<String>,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    #[serde(default)]
    pub stage: Option<u32>,
    #[serde(default)]
    pub working_dir: Option<String>,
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
    pub cached_tokens: u64,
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
    #[serde(default)]
    pub working_dir: Option<String>,
    #[serde(default)]
    pub attachments: Vec<ChatAttachment>,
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
    cached_tokens: u64,
    output_tokens: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct AgentCompletedEvent {
    agent: AgentRun,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct KnightStreamEvent {
    kind: String, // "status" | "delta" | "reset"
    text: String,
}

fn emit_knight_stream(app: Option<&AppHandle>, kind: &str, text: &str) {
    if let Some(a) = app {
        let _ = a.emit(
            "knight://chat-stream",
            KnightStreamEvent {
                kind: kind.to_string(),
                text: text.to_string(),
            },
        );
    }
}

pub fn read_project_memory_text(project_dir: &Path) -> Option<String> {
    let mem_path = project_dir.join("KNIGHT.md");
    let raw = fs::read_to_string(mem_path).ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.chars().take(4000).collect())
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

struct StreamBuffer {
    acc: String,
    emitted_len: usize,
    suppressed: bool,
    app: Option<AppHandle>,
}

impl StreamBuffer {
    fn new(app: Option<&AppHandle>) -> Self {
        Self {
            acc: String::new(),
            emitted_len: 0,
            suppressed: false,
            app: app.cloned(),
        }
    }

    fn push(&mut self, delta: &str) {
        if delta.is_empty() {
            return;
        }
        self.acc.push_str(delta);
        if self.suppressed || self.app.is_none() {
            return;
        }
        if let Some(idx) = self.acc.find("```knight-") {
            if idx > self.emitted_len {
                emit_knight_stream(self.app.as_ref(), "delta", &self.acc[self.emitted_len..idx]);
            }
            self.emitted_len = idx;
            self.suppressed = true;
            return;
        }
        let target = self.acc.len().saturating_sub(14);
        let safe_end = (0..=target)
            .rev()
            .find(|&i| self.acc.is_char_boundary(i))
            .unwrap_or(0);
        if safe_end > self.emitted_len {
            emit_knight_stream(
                self.app.as_ref(),
                "delta",
                &self.acc[self.emitted_len..safe_end],
            );
            self.emitted_len = safe_end;
        }
    }

    fn finish(self) {
        if self.suppressed || self.app.is_none() {
            return;
        }
        let end = self.acc.find("```knight-").unwrap_or(self.acc.len());
        if end > self.emitted_len {
            emit_knight_stream(self.app.as_ref(), "delta", &self.acc[self.emitted_len..end]);
        }
    }
}

async fn invoke_knight_model(
    provider_id: &str,
    model_id: &str,
    reasoning_effort: Option<&str>,
    system_prompt: &str,
    messages: &[ChatMessageInput],
    api_providers: &[ApiProviderConfig],
    clis: &[DiscoveredCli],
    work_dir: &Path,
    allow_direct_tools: bool,
    stream_app: Option<&AppHandle>,
) -> Result<(String, u64, u64, u64), String> {
    if let Some(api_cfg) = api_providers.iter().find(|p| p.id == provider_id) {
        if stream_app.is_some() {
            let mut sbuf = StreamBuffer::new(stream_app);
            let res = complete_chat_streaming(
                api_cfg,
                model_id,
                Some(system_prompt),
                messages,
                reasoning_effort,
                |delta| sbuf.push(delta),
            )
            .await?;
            sbuf.finish();
            Ok((res.text, res.input_tokens, res.cached_tokens, res.output_tokens))
        } else {
            let res = complete_chat(
                api_cfg,
                model_id,
                Some(system_prompt),
                messages,
                reasoning_effort,
            )
            .await?;
            Ok((res.text, res.input_tokens, res.cached_tokens, res.output_tokens))
        }
    } else if clis.iter().any(|c| c.id == provider_id && c.available) {
        let transcript = messages
            .iter()
            .map(|m| format!("[{}]: {}", m.role, m.content))
            .collect::<Vec<_>>()
            .join("\n\n");
        let full_prompt = format!("{system_prompt}\n\nConversation:\n{transcript}");
        let _ = fs::create_dir_all(work_dir);
        let (_tx, rx) = oneshot::channel();
        let mut sbuf = StreamBuffer::new(stream_app);
        let out = run_cli_streaming(
            provider_id,
            &full_prompt,
            Some(model_id),
            reasoning_effort,
            work_dir,
            allow_direct_tools,
            rx,
            |ev| {
                if let Some(ref d) = ev.text_delta {
                    sbuf.push(d);
                } else if let Some(ref act) = ev.activity {
                    emit_knight_stream(stream_app, "status", act);
                }
            },
        )
        .await?;
        sbuf.finish();
        Ok((out.text, out.input_tokens, out.cached_tokens, out.output_tokens))
    } else {
        Err(format!(
            "Selected Knight provider '{provider_id}' is not configured or not available on this machine. Add an API key or select an installed CLI in Providers."
        ))
    }
}

pub async fn run_knight_chat(
    app: &AppHandle,
    state: &Arc<AppState>,
    user_message: String,
    history: Vec<ChatMessageInput>,
    attachments: Vec<ChatAttachment>,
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
1. You coordinate work cleanly and reply like a helpful, natural assistant in flowing prose in the user's language (German or English). Avoid robotic headers, rigid status labels, or giant raw file dumps.
2. PROJECT CONTINUITY RULE (CRITICAL):
   - Existing project folders in workspace `{}`: [{}].
   - Currently active/focused project: `{}`.
   - Whenever the user asks to improve, change, fix, upgrade, or continue working on the current or an existing project, you MUST reuse that exact existing `projectSlug`! Only invent a new `projectSlug` when the user clearly starts a brand-new project.
3. MINI-TASKS VS. SUB-AGENT DELEGATION (IMPORTANT):
   - Handle **small direct workspace/git/CLI mini-tasks** YOURSELF instead of spawning a heavy Sub-Agent! Examples: `git status`, `git init -b main && git add . && git commit`, `gh repo create ... --push`, `git push`, running `npm test` or `node --check`, or inspecting a file.
   - If your own session has a shell/bash tool available, run those mini-task commands **directly** inside the target project subfolder (under `{}`) and report the real result in flowing prose.
   - If your session has NO shell tool (e.g. a pure text API model or restricted mode), NEVER refuse or say "read-only" and NEVER ask the user to copy-paste commands — output ONE ```knight-exec``` block instead so Knight's host runtime runs the commands automatically and returns the real output to you:
```knight-exec
{{
  "projectSlug": "optional-existing-slug-or-empty",
  "commands": ["git status -s", "gh repo view --json url"]
}}
```
   - NEVER output both ```knight-exec``` and ```knight-plan``` in the same reply, and NEVER tell the user about internal `knight-exec` / JSON syntax.
4. ATTACHED FOLDERS, FILES & IMAGES:
   - Users can drag-and-drop folders, files, or images directly into chat, or paste screenshots via Cmd+V.
   - If the user attaches an existing **project folder** and asks to work on/fix/extend it, reuse its exact folder via `"workingDir": "/absolute/path"` in `knight-plan` tasks (and set `"projectSlug"` to its folder name).
   - If the user attaches a folder as a **reference** for a new or active project, keep building in `~/Knight Projects/<projectSlug>` and pass the reference folder's exact path inside the sub-agent's `prompt` so the sub-agent can inspect it.
   - If **images** are attached, either analyze them directly (when received as multimodal vision inputs) or inspect/pass their exact on-disk path.
5. DELEGATION TO SUB-AGENTS (```knight-plan```):
   - For **substantial engineering work** (building apps/games, multi-file refactors, UI/3D features, deep codebase audits), do NOT write code yourself — delegate execution to specialized Sub-Agents inside subfolders of `{}` (or an attached `"workingDir"`).
   - Available local CLIs: [{}]. Available configured APIs: [{}]. Default agent provider: `{}` (`{}`).
   - When delegating or opening tools, include ONE fenced JSON block tagged ```knight-plan``` at the end of your reply:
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
   - Use `"stage": 1`, `"stage": 2`, etc. when tasks should run sequentially as a pipeline. Optional `"workingDir"` on a task overrides the workspace path when working directly inside a user-dropped external folder. Only include `actions` (`open_usage_counter`, `open_browser` with `url`) when actually requested/appropriate. If the user is just chatting or asking a question, reply directly without any fenced command block."#,
        settings.projects_root,
        if existing_projects.is_empty() {
            "none yet".to_string()
        } else {
            existing_projects.join(", ")
        },
        clean_active_project.as_deref().unwrap_or("none"),
        settings.projects_root,
        settings.projects_root,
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

    let knight_work_dir = if clean_active_project.is_some() {
        resolve_safe_exec_dir(&settings.projects_root, clean_active_project.as_deref())
    } else if let Some(folder_att) = attachments
        .iter()
        .find(|a| a.kind == "folder" && Path::new(&a.path).is_dir())
    {
        PathBuf::from(&folder_att.path)
    } else {
        resolve_safe_exec_dir(&settings.projects_root, None)
    };

    let memory_section = read_project_memory_text(&knight_work_dir)
        .map(|m| format!("\n\n[PROJECT MEMORY (KNIGHT.md) in `{}`]\n{}", knight_work_dir.display(), m))
        .unwrap_or_default();
    let full_system_prompt = format!("{system_prompt}{memory_section}");

    let (attached_context, attached_images) = build_attachment_payloads(&attachments);
    let effective_user_content = if attached_context.is_empty() {
        user_message.clone()
    } else {
        format!("{user_message}\n\n{attached_context}")
    };

    let mut messages = history;
    messages.push(ChatMessageInput {
        role: "user".to_string(),
        content: effective_user_content,
        images: attached_images,
    });

    emit_knight_stream(Some(app), "status", "Knight denkt nach...");
    let (mut raw_text, mut input_tokens, mut cached_tokens, mut output_tokens) = invoke_knight_model(
        &provider_id,
        &model_id,
        reasoning_effort.as_deref(),
        &full_system_prompt,
        &messages,
        &api_providers,
        &clis,
        &knight_work_dir,
        settings.auto_approve_cli_edits,
        Some(app),
    )
    .await?;

    let (text_after_exec_strip, exec_opt) = parse_knight_exec(&raw_text);
    if let Some(exec_block) = exec_opt {
        if !exec_block.commands.is_empty() {
            emit_knight_stream(Some(app), "reset", "");
            emit_knight_stream(Some(app), "status", "Führt Befehle direkt aus...");
            let target_slug = exec_block
                .project_slug
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .or(clean_active_project.as_deref());
            let exec_dir = resolve_safe_exec_dir(&settings.projects_root, target_slug);
            let cmd_output = run_direct_shell_commands(&exec_dir, &exec_block.commands).await;

            let mut followup_messages = messages;
            followup_messages.push(ChatMessageInput {
                role: "assistant".to_string(),
                content: if text_after_exec_strip.is_empty() {
                    "Ich führe das kurz aus.".to_string()
                } else {
                    text_after_exec_strip
                },
                images: Vec::new(),
            });
            followup_messages.push(ChatMessageInput {
                role: "user".to_string(),
                content: format!(
                    "[SYSTEM COMMAND OUTPUT in `{}`]\n{}\n\nNow reply naturally to the user in flowing prose (same language as the user, no JSON blocks, no giant file lists, no robotic formatting) summarizing the concrete result or reporting any error clearly.",
                    exec_dir.display(),
                    cmd_output
                ),
                images: Vec::new(),
            });

            emit_knight_stream(Some(app), "status", "Formuliert Antwort...");
            if let Ok((followup_text, in2, cache2, out2)) = invoke_knight_model(
                &provider_id,
                &model_id,
                reasoning_effort.as_deref(),
                "You are Knight, a concise, natural AI assistant. Summarize the executed command result clearly for the user in flowing prose without code-block commands.",
                &followup_messages,
                &api_providers,
                &clis,
                &exec_dir,
                false,
                Some(app),
            )
            .await
            {
                let (stripped_followup, _) = parse_knight_exec(&followup_text);
                raw_text = stripped_followup;
                input_tokens += in2;
                cached_tokens += cache2;
                output_tokens += out2;
            } else {
                raw_text = format!("Ausgeführt in `{}`:\n\n```text\n{}\n```", exec_dir.display(), cmd_output);
            }
        }
    }

    let duration_ms = start.elapsed().as_millis() as u64;
    let estimated_cost_usd = estimate_cost_usd(&model_id, input_tokens, cached_tokens, output_tokens);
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
            cached_tokens,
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
        cached_tokens,
        output_tokens,
        duration_ms,
        estimated_cost_usd,
    })
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct KnightExecBlock {
    #[serde(default)]
    pub project_slug: Option<String>,
    #[serde(default)]
    pub commands: Vec<String>,
}

pub fn parse_knight_exec(raw: &str) -> (String, Option<KnightExecBlock>) {
    let start_marker = "```knight-exec";
    if let Some(start_idx) = raw.find(start_marker) {
        let after_marker = &raw[start_idx + start_marker.len()..];
        if let Some(end_offset) = after_marker.find("```") {
            let json_block = after_marker[..end_offset].trim();
            if let Ok(exec_block) = serde_json::from_str::<KnightExecBlock>(json_block) {
                let before = raw[..start_idx].trim();
                let after = after_marker[end_offset + 3..].trim();
                let combined = match (before.is_empty(), after.is_empty()) {
                    (false, false) => format!("{before}\n\n{after}"),
                    (false, true) => before.to_string(),
                    (true, false) => after.to_string(),
                    (true, true) => String::new(),
                };
                return (combined, Some(exec_block));
            }
        }
    }
    (raw.to_string(), None)
}

fn resolve_safe_exec_dir(projects_root: &str, slug_opt: Option<&str>) -> PathBuf {
    let root = PathBuf::from(projects_root);
    let _ = fs::create_dir_all(&root);
    if let Some(slug) = slug_opt.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(rel) = is_safe_relative_path(slug) {
            if rel.components().count() == 1 {
                let candidate = root.join(rel);
                if candidate.is_dir() {
                    return candidate;
                }
            }
        }
    }
    root
}

async fn run_direct_shell_commands(work_dir: &Path, commands: &[String]) -> String {
    let aug_path = build_augmented_path();
    let mut sections = Vec::new();

    for raw_cmd in commands.iter().take(4) {
        let cmd_str = raw_cmd.trim();
        if cmd_str.is_empty() {
            continue;
        }
        #[cfg(not(windows))]
        let mut cmd = {
            let mut c = tokio::process::Command::new("/bin/zsh");
            c.args(["-lc", cmd_str]);
            c
        };
        #[cfg(windows)]
        let mut cmd = {
            let mut c = tokio::process::Command::new("cmd");
            c.args(["/C", cmd_str]);
            c
        };

        cmd.current_dir(work_dir).env("PATH", &aug_path);

        let result = tokio::time::timeout(Duration::from_secs(60), cmd.output()).await;
        match result {
            Ok(Ok(out)) => {
                let code = out.status.code().unwrap_or(-1);
                let stdout = String::from_utf8_lossy(&out.stdout);
                let stderr = String::from_utf8_lossy(&out.stderr);
                let mut block = format!("$ {cmd_str}\n[exit {code}]");
                if !stdout.trim().is_empty() {
                    block.push('\n');
                    block.push_str(stdout.trim());
                }
                if !stderr.trim().is_empty() {
                    block.push_str("\n[stderr] ");
                    block.push_str(stderr.trim());
                }
                sections.push(block);
            }
            Ok(Err(e)) => {
                sections.push(format!("$ {cmd_str}\n[spawn error: {e}]"));
            }
            Err(_) => {
                sections.push(format!("$ {cmd_str}\n[timeout after 60s]"));
            }
        }
    }

    let joined = sections.join("\n\n");
    if joined.chars().count() > 3500 {
        let mut s: String = joined.chars().take(3500).collect();
        s.push_str("\n...[truncated]");
        s
    } else {
        joined
    }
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

    let custom_dir = req
        .working_dir
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_dir());

    let (slug, project_dir, inside_projects_root) = if let Some(dir) = custom_dir {
        let derived_slug = if req.project_slug.trim().is_empty() {
            dir.file_name()
                .and_then(|n| n.to_str())
                .map(sanitize_slug)
                .unwrap_or_else(|| sanitize_slug("external-project"))
        } else {
            sanitize_slug(&req.project_slug)
        };
        let inside = dir.starts_with(Path::new(&settings.projects_root));
        (derived_slug, dir, inside)
    } else {
        let s = sanitize_slug(&req.project_slug);
        let dir = PathBuf::from(&settings.projects_root).join(&s);
        fs::create_dir_all(&dir).map_err(|e| format!("Failed creating project directory: {e}"))?;
        (s, dir, true)
    };

    let agent_id = Uuid::new_v4().to_string();
    let started_at = Utc::now();

    let checkpoint_id = if create_checkpoint(Path::new(&settings.projects_root), &agent_id, &project_dir).is_ok() {
        Some(agent_id.clone())
    } else {
        None
    };

    let (attached_ctx, attached_images) = build_attachment_payloads(&req.attachments);
    let base_with_mem = match read_project_memory_text(&project_dir) {
        Some(mem) => format!("[PROJECT MEMORY (KNIGHT.md)]\n{mem}\n\n[TASK]\n{}", req.prompt),
        None => req.prompt.clone(),
    };
    let subagent_prompt = if attached_ctx.is_empty() {
        base_with_mem
    } else {
        format!("{base_with_mem}\n\n{attached_ctx}")
    };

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
        cached_tokens: 0,
        output_tokens: 0,
        estimated_cost_usd: 0.0,
        suggest_browser: false,
        checkpoint_id,
        rolled_back: false,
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
            cached_tokens: 0,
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

        let result: Result<(String, u64, u64, u64, Vec<String>), String> = if let Some(api_cfg) = api_cfg_opt {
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
                content: subagent_prompt.clone(),
                images: attached_images,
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
                    cached_tokens: 0,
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
                        (r.text, r.input_tokens, r.cached_tokens, r.output_tokens, written)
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
                            if ev.cached_tokens_total > 0 {
                                a.cached_tokens = ev.cached_tokens_total;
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

                    if activity_changed
                        || ev.input_tokens_total > 0
                        || ev.cached_tokens_total > 0
                        || ev.output_tokens_total > 0
                    {
                        let _ = log_task_app.emit(
                            "knight://agent-activity",
                            AgentActivityEvent {
                                agent_id: log_task_id.clone(),
                                activity: ev.activity.clone(),
                                input_tokens: ev.input_tokens_total,
                                cached_tokens: ev.cached_tokens_total,
                                output_tokens: ev.output_tokens_total,
                            },
                        );
                    }

                    if (ev.input_tokens_total > 0
                        || ev.cached_tokens_total > 0
                        || ev.output_tokens_total > 0)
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
                            ev.cached_tokens_total,
                            ev.output_tokens_total,
                        );
                        {
                            let mut usage = log_task_state.usage_entries.lock().await;
                            if let Some(entry) = usage.iter_mut().find(|u| u.id == log_task_id) {
                                entry.input_tokens = ev.input_tokens_total;
                                entry.cached_tokens = ev.cached_tokens_total;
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
                &subagent_prompt,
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
            cli_res.map(|out| {
                (
                    out.text,
                    out.input_tokens,
                    out.cached_tokens,
                    out.output_tokens,
                    Vec::new(),
                )
            })
        };

        {
            let mut handles = state.cancel_handles.lock().await;
            handles.remove(&agent_id);
        }

        let duration_ms = timer.elapsed().as_millis() as u64;
        let finished_at = Utc::now();

        let (final_status, summary_text, in_tokens, cache_tokens, out_tokens, written_files, raw_output_for_logs) = match result {
            Ok((text, in_t, cache_t, out_t, written)) => {
                let snippet = text.lines().rev().take(6).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n");
                let summary = if !written.is_empty() {
                    format!("Created files: {}", written.join(", "))
                } else if snippet.trim().is_empty() {
                    format!("{} finished cleanly.", req.role)
                } else {
                    snippet
                };
                (AgentStatus::Completed, summary, in_t, cache_t, out_t, written, Some(text))
            }
            Err(err) => {
                let status = if err.contains("Cancelled") {
                    AgentStatus::Cancelled
                } else {
                    AgentStatus::Failed
                };
                (status, err, 0, 0, 0, Vec::new(), None)
            }
        };

        let after_mtimes = snapshot_file_mtimes(&project_dir);
        let modified_files = diff_modified_files(&before_mtimes, &after_mtimes);
        let created_files = collect_project_files(&project_dir);
        let cost = estimate_cost_usd(&req.model, in_tokens, cache_tokens, out_tokens);
        let tokens_per_second = if duration_ms > 0 && out_tokens > 0 {
            ((out_tokens as f64 / (duration_ms as f64 / 1000.0)) * 10.0).round() / 10.0
        } else {
            0.0
        };
        let preview_url = if inside_projects_root {
            detect_preview_url(&project_dir, &slug, preview_port, &summary_text)
        } else {
            detect_preview_url(&project_dir, &slug, 0, &summary_text)
        };

        let (knight_note, suggest_browser) = generate_knight_review(
            &state,
            &req.role,
            &req.prompt,
            &req.provider,
            &req.model,
            &final_status,
            &modified_files,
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
                a.cached_tokens = cache_tokens;
                a.output_tokens = out_tokens;
                a.estimated_cost_usd = cost;
                a.summary = Some(summary_text.clone());
                a.preview_url = preview_url.clone();
                a.created_files = created_files.clone();
                a.modified_files = modified_files.clone();
                a.current_activity = None;
                a.knight_note = Some(knight_note.clone());
                a.suggest_browser = suggest_browser;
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
                            "[knight] Completed in {:.1}s ({} in / {} cached / {} out · {:.1} tok/s)",
                            duration_ms as f64 / 1000.0,
                            in_tokens,
                            cache_tokens,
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
                existing.cached_tokens = cache_tokens;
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
                    cached_tokens: cache_tokens,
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

fn build_attachment_payloads(attachments: &[ChatAttachment]) -> (String, Vec<ImagePayload>) {
    if attachments.is_empty() {
        return (String::new(), Vec::new());
    }
    let mut lines = vec!["[ATTACHED CONTEXT]".to_string()];
    let mut images = Vec::new();
    const MAX_IMAGE_BYTES: u64 = 15 * 1024 * 1024;

    for att in attachments {
        match att.kind.as_str() {
            "folder" => {
                let files_hint = if att.files_preview.is_empty() {
                    "empty or nested".to_string()
                } else {
                    att.files_preview.iter().take(16).cloned().collect::<Vec<_>>().join(", ")
                };
                lines.push(format!(
                    "- Folder `{}` at `{}` (files: {})",
                    att.name, att.path, files_hint
                ));
            }
            "image" => {
                lines.push(format!("- Image `{}` saved at `{}`", att.name, att.path));
                if let Some(data_url) = &att.preview_data_url {
                    if let Some((meta, b64)) = data_url.split_once(";base64,") {
                        let mime = meta
                            .strip_prefix("data:")
                            .map(str::to_string)
                            .or_else(|| att.mime_type.clone())
                            .unwrap_or_else(|| "image/png".to_string());
                        if !b64.is_empty() {
                            images.push(ImagePayload {
                                mime_type: mime,
                                base64_data: b64.to_string(),
                            });
                            continue;
                        }
                    }
                }
                if let Ok(meta) = fs::metadata(&att.path) {
                    if meta.len() <= MAX_IMAGE_BYTES {
                        if let Ok(bytes) = fs::read(&att.path) {
                            let mime = att
                                .mime_type
                                .clone()
                                .unwrap_or_else(|| "image/png".to_string());
                            images.push(ImagePayload {
                                mime_type: mime,
                                base64_data: encode_base64(&bytes),
                            });
                        }
                    }
                }
            }
            _ => {
                lines.push(format!("- File `{}` at `{}`", att.name, att.path));
            }
        }
    }

    (lines.join("\n"), images)
}

pub fn parse_review_response(raw: &str, preview_available: bool) -> (String, bool) {
    let trimmed = raw.trim();
    let lower = trimmed.to_lowercase();
    let marker = "[show_browser]";
    if let Some(idx) = lower.find(marker) {
        let before = trimmed[..idx].trim();
        let after = trimmed[idx + marker.len()..].trim();
        let cleaned = match (before.is_empty(), after.is_empty()) {
            (false, false) => format!("{before} {after}"),
            (false, true) => before.to_string(),
            (true, false) => after.to_string(),
            (true, true) => String::new(),
        };
        return (cleaned, preview_available);
    }
    (trimmed.to_string(), false)
}

fn touched_web_files(modified_files: &[String]) -> bool {
    modified_files.iter().any(|f| {
        let lower = f.to_lowercase();
        lower.ends_with(".html")
            || lower.ends_with(".htm")
            || lower.ends_with(".css")
            || lower.ends_with(".js")
            || lower.ends_with(".jsx")
            || lower.ends_with(".ts")
            || lower.ends_with(".tsx")
            || lower.ends_with(".svelte")
            || lower.ends_with(".vue")
    })
}

async fn generate_knight_review(
    state: &Arc<AppState>,
    role: &str,
    task_prompt: &str,
    _provider: &str,
    _model: &str,
    status: &AgentStatus,
    modified_files: &[String],
    preview_url: Option<&str>,
    summary: &str,
) -> (String, bool) {
    let preview_available = preview_url.is_some();
    let fallback_suggest_browser = preview_available && touched_web_files(modified_files);

    let fallback_text = match status {
        AgentStatus::Completed => {
            if fallback_suggest_browser {
                format!(
                    "Der {role} ist durch und hat die Änderungen umgesetzt. Möchtest du das Ergebnis direkt im In-App-Browser ansehen?"
                )
            } else {
                format!(
                    "{role} ist fertig und hat die Aufgabe abgeschlossen."
                )
            }
        }
        AgentStatus::Failed => format!(
            "Beim {role} ist leider ein Fehler aufgetreten: {summary}"
        ),
        AgentStatus::Cancelled => format!("Ich habe den {role} gestoppt."),
        _ => format!("{role} wurde beendet."),
    };

    let settings = state.settings.lock().await.clone();
    let api_providers = state.api_providers.lock().await.clone();
    let clis = state.discovered_clis.lock().await.clone();

    let modified_str = if modified_files.is_empty() {
        "none".to_string()
    } else {
        modified_files.iter().take(12).cloned().collect::<Vec<_>>().join(", ")
    };

    let review_prompt = format!(
        "Sub-Agent `{role}` finished.\nOriginal task: {}\nStatus: {:?}\nFiles actually created/modified in this run: {}\nWeb preview URL exists: {}\nAgent final output:\n{}\n\nWrite a short, natural reply in German (1–3 sentences of conversational prose) summarizing what actually happened or what changed. NEVER use robotic prefixes like 'Agent X ist fertig' and NEVER dump a raw list of files.\nIf — and ONLY if — a visual web app/UI/HTML preview was built or updated so opening the In-App Browser makes genuine sense right now, append `[SHOW_BROWSER]` at the very end of your message. For GitHub pushes, git commands, tests, backend logic, or audits, do NOT append `[SHOW_BROWSER]`.",
        task_prompt.chars().take(400).collect::<String>(),
        status,
        modified_str,
        preview_available,
        summary.chars().take(800).collect::<String>()
    );

    let review_dir = PathBuf::from(&settings.projects_root).join("_knight");
    match invoke_knight_model(
        &settings.knight_provider,
        &settings.knight_model,
        Some("low"),
        "You are Knight, a natural, helpful German-speaking AI assistant summarizing a completed task in smooth prose.",
        &[ChatMessageInput {
            role: "user".to_string(),
            content: review_prompt,
            images: Vec::new(),
        }],
        &api_providers,
        &clis,
        &review_dir,
        false,
        None,
    )
    .await
    {
        Ok((text, _, _, _)) if !text.trim().is_empty() => {
            parse_review_response(&text, preview_available)
        }
        _ => (fallback_text, fallback_suggest_browser),
    }
}
