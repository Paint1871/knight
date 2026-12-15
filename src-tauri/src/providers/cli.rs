use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

use crate::state::{CliModelOption, DiscoveredCli};

static AUGMENTED_PATH: OnceLock<String> = OnceLock::new();

/// Builds a PATH string that includes user-local, Homebrew, Cargo, and Node bin directories
/// so macOS/Windows GUI launches find `claude`, `codex`, `agy`, etc.
pub fn build_augmented_path() -> String {
    AUGMENTED_PATH
        .get_or_init(|| {
            let mut entries: Vec<String> = Vec::new();
            let mut seen: HashSet<String> = HashSet::new();

            let mut push_dir = |dir: &str| {
                let trimmed = dir.trim();
                if !trimmed.is_empty() && seen.insert(trimmed.to_string()) {
                    entries.push(trimmed.to_string());
                }
            };

            if let Ok(current) = std::env::var("PATH") {
                for seg in std::env::split_paths(&current) {
                    push_dir(&seg.to_string_lossy());
                }
            }

            if let Some(home) = dirs::home_dir() {
                for rel in [
                    ".local/bin",
                    ".stepcode/bin",
                    ".stepcode/agent/bin",
                    ".cargo/bin",
                    "node-lts/bin",
                    ".npm-global/bin",
                    ".volta/bin",
                    ".nvm/current/bin",
                    "bin",
                ] {
                    let p = home.join(rel);
                    if p.exists() {
                        push_dir(&p.to_string_lossy());
                    }
                }
            }

            #[cfg(target_os = "macos")]
            {
                for sys in ["/opt/homebrew/bin", "/opt/homebrew/sbin", "/usr/local/bin"] {
                    if Path::new(sys).exists() {
                        push_dir(sys);
                    }
                }
                // Best-effort shell PATH probe once
                if let Ok(out) = std::process::Command::new("/bin/zsh")
                    .args(["-lc", "printf %s \"$PATH\""])
                    .output()
                {
                    if out.status.success() {
                        let shell_path = String::from_utf8_lossy(&out.stdout);
                        for seg in std::env::split_paths(shell_path.as_ref()) {
                            push_dir(&seg.to_string_lossy());
                        }
                    }
                }
            }

            std::env::join_paths(entries.iter().map(PathBuf::from))
                .map(|os| os.to_string_lossy().to_string())
                .unwrap_or_else(|_| entries.join(":"))
        })
        .clone()
}

struct CliSpec {
    id: &'static str,
    bin: &'static str,
    name: &'static str,
    default_models: &'static [&'static str],
}

const CLI_SPECS: &[CliSpec] = &[
    CliSpec {
        id: "claude",
        bin: "claude",
        name: "Claude Code CLI",
        default_models: &["opus", "sonnet", "haiku"],
    },
    CliSpec {
        id: "codex",
        bin: "codex",
        name: "Codex CLI",
        default_models: &["gpt-6.1-sol", "o3", "o4-mini"],
    },
    CliSpec {
        id: "agy",
        bin: "agy",
        name: "Antigravity CLI",
        default_models: &["auto"],
    },
    CliSpec {
        id: "step",
        bin: "step",
        name: "StepFun CLI",
        default_models: &["step-5", "step-5-preview", "step-3.7-flash", "step-3.5-flash"],
    },
    CliSpec {
        id: "gemini",
        bin: "gemini",
        name: "Gemini CLI",
        default_models: &["gemini-4-neon", "gemini-4-carbon", "gemini-2.5-pro"],
    },
    CliSpec {
        id: "ollama",
        bin: "ollama",
        name: "Ollama Local",
        default_models: &["llama3.2", "qwen2.5-coder", "deepseek-r1"],
    },
];

pub fn discover_clis() -> Vec<DiscoveredCli> {
    let aug_path = build_augmented_path();
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));

    CLI_SPECS
        .iter()
        .map(|spec| {
            let resolved = which::which_in(spec.bin, Some(&aug_path), &cwd).ok();
            let available = resolved.is_some();
            let version = resolved.as_ref().and_then(|p| probe_cli_version(p, &aug_path));
            let models = if available {
                discover_models_for_cli(spec.id, resolved.as_deref(), &aug_path, spec.default_models)
            } else {
                spec.default_models
                    .iter()
                    .map(|m| CliModelOption {
                        id: (*m).to_string(),
                        label: (*m).to_string(),
                    })
                    .collect()
            };
            let default_models = models.iter().map(|m| m.id.clone()).collect();
            DiscoveredCli {
                id: spec.id.to_string(),
                name: spec.name.to_string(),
                binary_path: resolved.map(|p| p.to_string_lossy().to_string()),
                available,
                version,
                default_models,
                models,
            }
        })
        .collect()
}

fn push_unique_model(list: &mut Vec<CliModelOption>, id: &str, label: &str) {
    let trimmed = id.trim();
    if trimmed.is_empty() || list.iter().any(|m| m.id == trimmed) {
        return;
    }
    list.push(CliModelOption {
        id: trimmed.to_string(),
        label: label.trim().to_string(),
    });
}

fn discover_models_for_cli(
    cli_id: &str,
    bin_path: Option<&Path>,
    aug_path: &str,
    fallback: &[&str],
) -> Vec<CliModelOption> {
    let mut models = Vec::new();
    match cli_id {
        "agy" => {
            if let Some(bin) = bin_path {
                if let Some(out) = run_command_with_timeout(bin, &["models"], aug_path, 3500) {
                    for line in out.lines() {
                        let trimmed = line.trim();
                        if trimmed.is_empty()
                            || trimmed.starts_with("Fetching")
                            || trimmed.starts_with("Available")
                        {
                            continue;
                        }
                        if let Some((id, label)) = trimmed.split_once('\t') {
                            push_unique_model(&mut models, id, label);
                        }
                    }
                }
            }
            if models.is_empty() {
                push_unique_model(&mut models, "auto", "Auto");
            }
        }
        "codex" => {
            if let Some(home) = dirs::home_dir() {
                if let Ok(toml_str) = std::fs::read_to_string(home.join(".codex").join("config.toml")) {
                    for line in toml_str.lines() {
                        let trimmed = line.trim();
                        if let Some(rest) = trimmed.strip_prefix("model") {
                            let rest = rest.trim_start();
                            if let Some(val) = rest.strip_prefix('=') {
                                let clean = val.trim().trim_matches('"').trim_matches('\'');
                                if !clean.is_empty() {
                                    push_unique_model(&mut models, clean, clean);
                                }
                                break;
                            }
                        }
                    }
                }
            }
            push_unique_model(&mut models, "default", "Codex Default");
            for m in fallback {
                push_unique_model(&mut models, m, m);
            }
        }
        "claude" => {
            if let Some(home) = dirs::home_dir() {
                if let Ok(raw) = std::fs::read_to_string(home.join(".claude").join("settings.json")) {
                    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                        if let Some(m) = val["model"].as_str() {
                            let label = match m {
                                "opus" => "Claude Opus",
                                "sonnet" => "Claude Sonnet",
                                "haiku" => "Claude Haiku",
                                other => other,
                            };
                            push_unique_model(&mut models, m, label);
                        }
                        if let Some(obj) = val["modelSettings"].as_object() {
                            for key in obj.keys() {
                                push_unique_model(&mut models, key, key);
                            }
                        }
                    }
                }
            }
            push_unique_model(&mut models, "opus", "Claude Opus");
            push_unique_model(&mut models, "sonnet", "Claude Sonnet");
            push_unique_model(&mut models, "haiku", "Claude Haiku");
        }
        "ollama" => {
            if let Some(bin) = bin_path {
                if let Some(out) = run_command_with_timeout(bin, &["list"], aug_path, 2000) {
                    for line in out.lines().skip(1) {
                        if let Some(name) = line.split_whitespace().next() {
                            push_unique_model(&mut models, name, name);
                        }
                    }
                }
            }
            if models.is_empty() {
                for m in fallback {
                    push_unique_model(&mut models, m, m);
                }
            }
        }
        _ => {
            for m in fallback {
                push_unique_model(&mut models, m, m);
            }
        }
    }
    models
}

fn run_command_with_timeout(
    bin_path: &Path,
    args: &[&str],
    aug_path: &str,
    timeout_ms: u64,
) -> Option<String> {
    let mut child = std::process::Command::new(bin_path)
        .args(args)
        .env("PATH", aug_path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;

    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => {
                let output = child.wait_with_output().ok()?;
                return Some(String::from_utf8_lossy(&output.stdout).to_string());
            }
            Ok(None) => {
                if start.elapsed().as_millis() as u64 >= timeout_ms {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(std::time::Duration::from_millis(40));
            }
            Err(_) => return None,
        }
    }
}

fn probe_cli_version(bin_path: &Path, aug_path: &str) -> Option<String> {
    let out = std::process::Command::new(bin_path)
        .arg("--version")
        .env("PATH", aug_path)
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let first = text.lines().next().unwrap_or("").trim();
    if first.is_empty() {
        let err = String::from_utf8_lossy(&out.stderr);
        let err_first = err.lines().next().unwrap_or("").trim();
        if err_first.is_empty() {
            None
        } else {
            Some(err_first.chars().take(64).collect())
        }
    } else {
        Some(first.chars().take(64).collect())
    }
}

pub fn build_cli_args(
    cli_id: &str,
    prompt: &str,
    model: Option<&str>,
    reasoning_effort: Option<&str>,
    auto_approve: bool,
) -> Vec<String> {
    let clean_model = model
        .map(str::trim)
        .filter(|m| !m.is_empty() && *m != "auto" && *m != "default");
    let clean_effort = reasoning_effort
        .map(str::trim)
        .filter(|e| !e.is_empty() && *e != "off" && *e != "none");

    match cli_id {
        "claude" => {
            let mut args = vec![
                "-p".to_string(),
                prompt.to_string(),
                "--output-format".to_string(),
                "stream-json".to_string(),
                "--verbose".to_string(),
            ];
            if let Some(m) = clean_model {
                args.push("--model".to_string());
                args.push(m.to_string());
            }
            if auto_approve {
                args.push("--dangerously-skip-permissions".to_string());
            }
            args
        }
        "codex" => {
            let mut args = vec!["exec".to_string(), "--json".to_string()];
            if let Some(m) = clean_model {
                args.push("-m".to_string());
                args.push(m.to_string());
            }
            if let Some(eff) = clean_effort {
                args.push("-c".to_string());
                args.push(format!("model_reasoning_effort=\"{eff}\""));
            }
            if auto_approve {
                args.push("--full-auto".to_string());
            }
            args.push(prompt.to_string());
            args
        }
        "agy" => {
            let mut args = vec![
                "-p".to_string(),
                prompt.to_string(),
                "--output-format".to_string(),
                "stream-json".to_string(),
            ];
            if let Some(m) = clean_model {
                args.push("--model".to_string());
                args.push(m.to_string());
            }
            if auto_approve {
                args.push("--mode".to_string());
                args.push("auto".to_string());
            }
            args
        }
        "step" => {
            let mut args = vec![
                "-p".to_string(),
                prompt.to_string(),
                "--mode".to_string(),
                "json".to_string(),
            ];
            if let Some(m) = clean_model {
                args.push("--model".to_string());
                args.push(m.to_string());
            }
            if let Some(eff) = clean_effort {
                args.push("--thinking".to_string());
                args.push(eff.to_string());
            }
            if auto_approve {
                args.push("--approval-mode".to_string());
                args.push("auto".to_string());
                args.push("--non-interactive-approval".to_string());
                args.push("allow".to_string());
            } else {
                args.push("--tools".to_string());
                args.push("read,grep,find,ls".to_string());
            }
            args
        }
        "ollama" => {
            let m = clean_model.unwrap_or("llama3.2");
            vec!["run".to_string(), m.to_string(), prompt.to_string()]
        }
        _ => {
            let mut args = vec!["-p".to_string(), prompt.to_string()];
            if let Some(m) = clean_model {
                args.push("--model".to_string());
                args.push(m.to_string());
            }
            args
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct CliStreamEvent {
    pub log_line: Option<String>,
    pub activity: Option<String>,
    pub text_delta: Option<String>,
    pub input_tokens_total: u64,
    pub cached_tokens_total: u64,
    pub output_tokens_total: u64,
}

#[derive(Debug, Clone)]
pub struct CliRunOutput {
    pub text: String,
    pub input_tokens: u64,
    pub cached_tokens: u64,
    pub output_tokens: u64,
}

#[derive(Debug, Default)]
pub struct CliStreamAccumulator {
    pub input_tokens: u64,
    pub cached_tokens: u64,
    pub output_tokens: u64,
    pub authoritative_result: Option<String>,
    pub text_chunks: Vec<String>,
    pub plain_lines: Vec<String>,
}

fn format_tool_activity(name: &str, args: &serde_json::Value) -> String {
    let target = args["path"]
        .as_str()
        .or_else(|| args["file_path"].as_str())
        .or_else(|| args["file"].as_str())
        .or_else(|| args["command"].as_str())
        .or_else(|| args["pattern"].as_str())
        .unwrap_or("");
    let short_target: String = target.chars().take(48).collect();
    if short_target.is_empty() {
        format!("Tool: {name}")
    } else {
        format!("Tool: {name} · {short_target}")
    }
}

pub fn parse_cli_json_line(
    cli_id: &str,
    line: &str,
    acc: &mut CliStreamAccumulator,
) -> Option<CliStreamEvent> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }

    if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
        let ev_type = val["type"].as_str().unwrap_or("");
        let agy_event = val["event"].as_str().unwrap_or("");

        // 0. Antigravity CLI (`agy --output-format stream-json`: emits `event: init | step_update | result`)
        if !agy_event.is_empty() {
            match agy_event {
                "init" => return None,
                "step_update" => {
                    let su = &val["step_update"];
                    let mut activity: Option<String> = None;
                    let mut changed = false;

                    if let Some(u) = su["usage"].as_object() {
                        let raw_in = u.get("input_tokens").and_then(|v| v.as_u64()).unwrap_or(0);
                        let cache_t = u
                            .get("cache_read_tokens")
                            .and_then(|v| v.as_u64())
                            .unwrap_or(0);
                        let in_t = raw_in.saturating_sub(cache_t);
                        let out_t = u.get("output_tokens").and_then(|v| v.as_u64()).unwrap_or(0);
                        if in_t > 0 {
                            acc.input_tokens = acc.input_tokens.max(in_t);
                            changed = true;
                        }
                        if cache_t > 0 {
                            acc.cached_tokens = acc.cached_tokens.max(cache_t);
                            changed = true;
                        }
                        if out_t > 0 {
                            acc.output_tokens = acc.output_tokens.max(out_t);
                            changed = true;
                        }
                    }

                    let mut text_delta: Option<String> = None;
                    let step_type = su["step_type"].as_str().unwrap_or("");
                    if step_type == "agent_response" {
                        if let Some(delta) = su["text_delta"].as_str() {
                            if !delta.is_empty() {
                                if acc.text_chunks.is_empty() {
                                    acc.text_chunks.push(delta.to_string());
                                } else {
                                    acc.text_chunks[0].push_str(delta);
                                }
                                text_delta = Some(delta.to_string());
                                activity = Some("Responding...".to_string());
                                changed = true;
                            }
                        }
                    } else if !step_type.is_empty() && step_type != "user_input" {
                        activity = Some(format!("Step: {step_type}"));
                        changed = true;
                    }

                    if changed {
                        return Some(CliStreamEvent {
                            log_line: None,
                            activity,
                            text_delta,
                            input_tokens_total: acc.input_tokens,
                            cached_tokens_total: acc.cached_tokens,
                            output_tokens_total: acc.output_tokens,
                        });
                    }
                    return None;
                }
                "result" => {
                    let res = &val["result"];
                    if let Some(resp) = res["response"].as_str() {
                        if !resp.trim().is_empty() {
                            acc.authoritative_result = Some(resp.trim().to_string());
                        }
                    }
                    if let Some(u) = res["usage"].as_object() {
                        let raw_in = u.get("input_tokens").and_then(|v| v.as_u64()).unwrap_or(0);
                        let cache_t = u
                            .get("cache_read_tokens")
                            .and_then(|v| v.as_u64())
                            .unwrap_or(0);
                        let in_t = raw_in.saturating_sub(cache_t);
                        let out_t = u.get("output_tokens").and_then(|v| v.as_u64()).unwrap_or(0);
                        if in_t > 0 {
                            acc.input_tokens = in_t;
                        }
                        if cache_t > 0 {
                            acc.cached_tokens = cache_t;
                        }
                        if out_t > 0 {
                            acc.output_tokens = out_t;
                        }
                    }
                    return Some(CliStreamEvent {
                        log_line: None,
                        activity: Some("Finalizing...".to_string()),
                        text_delta: None,
                        input_tokens_total: acc.input_tokens,
                        cached_tokens_total: acc.cached_tokens,
                        output_tokens_total: acc.output_tokens,
                    });
                }
                _ => return None,
            }
        }

        // 1. StepFun CLI (`step --mode json`)
        if cli_id == "step"
            || ev_type == "message_end"
            || ev_type == "message_update"
            || ev_type == "tool_execution_start"
        {
            match ev_type {
                "turn_start" => {
                    return Some(CliStreamEvent {
                        log_line: None,
                        activity: Some("Thinking...".to_string()),
                        text_delta: None,
                        input_tokens_total: acc.input_tokens,
                        cached_tokens_total: acc.cached_tokens,
                        output_tokens_total: acc.output_tokens,
                    });
                }
                "tool_execution_start" => {
                    let tool = val["toolName"]
                        .as_str()
                        .or_else(|| val["name"].as_str())
                        .unwrap_or("tool");
                    let act = format_tool_activity(tool, &val["args"]);
                    return Some(CliStreamEvent {
                        log_line: Some(format!("[step] {act}")),
                        activity: Some(act),
                        text_delta: None,
                        input_tokens_total: acc.input_tokens,
                        cached_tokens_total: acc.cached_tokens,
                        output_tokens_total: acc.output_tokens,
                    });
                }
                "message_update" => {
                    if val["assistantMessageEvent"]["type"].as_str() == Some("text_delta") {
                        if let Some(delta) = val["assistantMessageEvent"]["delta"].as_str() {
                            if !delta.is_empty() {
                                return Some(CliStreamEvent {
                                    log_line: None,
                                    activity: Some("Responding...".to_string()),
                                    text_delta: Some(delta.to_string()),
                                    input_tokens_total: acc.input_tokens,
                                    cached_tokens_total: acc.cached_tokens,
                                    output_tokens_total: acc.output_tokens,
                                });
                            }
                        }
                    }
                    return None;
                }
                "message_end" => {
                    if val["message"]["role"].as_str() == Some("assistant") {
                        let in_tok = val["message"]["usage"]["input"].as_u64().unwrap_or(0);
                        let cache_tok = val["message"]["usage"]["cacheRead"].as_u64().unwrap_or(0);
                        let out_tok = val["message"]["usage"]["output"].as_u64().unwrap_or(0);
                        acc.input_tokens += in_tok;
                        acc.cached_tokens += cache_tok;
                        acc.output_tokens += out_tok;

                        let mut activity: Option<String> = None;
                        let mut log_lines: Vec<String> = Vec::new();
                        if let Some(content) = val["message"]["content"].as_array() {
                            for block in content {
                                match block["type"].as_str().unwrap_or("") {
                                    "text" => {
                                        if let Some(t) = block["text"].as_str() {
                                            if !t.trim().is_empty() {
                                                acc.text_chunks.push(t.to_string());
                                                let preview: String = t.lines().next().unwrap_or("").chars().take(140).collect();
                                                if !preview.is_empty() {
                                                    log_lines.push(preview);
                                                }
                                            }
                                        }
                                    }
                                    "toolCall" | "tool_use" => {
                                        let name = block["name"].as_str().unwrap_or("tool");
                                        let act = format_tool_activity(name, &block["arguments"]);
                                        activity = Some(act.clone());
                                        log_lines.push(format!("[step] {act}"));
                                    }
                                    "thinking" => {
                                        if activity.is_none() {
                                            activity = Some("Thinking...".to_string());
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }

                        return Some(CliStreamEvent {
                            log_line: if log_lines.is_empty() {
                                None
                            } else {
                                Some(log_lines.join("\n"))
                            },
                            activity,
                            text_delta: None,
                            input_tokens_total: acc.input_tokens,
                            cached_tokens_total: acc.cached_tokens,
                            output_tokens_total: acc.output_tokens,
                        });
                    }
                    return None;
                }
                "session" | "entry_appended" | "agent_start" | "message_start" | "turn_end"
                | "agent_end" | "agent_settled" => {
                    return None;
                }
                _ => {}
            }
        }

        // 2. Claude Code / Antigravity (`stream-json`)
        if ev_type == "assistant" {
            let mut activity: Option<String> = None;
            let mut log_lines: Vec<String> = Vec::new();
            if let Some(u) = val["message"]["usage"].as_object() {
                let in_t = u.get("input_tokens").and_then(|v| v.as_u64()).unwrap_or(0);
                let cache_t = u
                    .get("cache_read_input_tokens")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                let out_t = u.get("output_tokens").and_then(|v| v.as_u64()).unwrap_or(0);
                if in_t > 0 {
                    acc.input_tokens = acc.input_tokens.max(in_t);
                }
                if cache_t > 0 {
                    acc.cached_tokens = acc.cached_tokens.max(cache_t);
                }
                if out_t > 0 {
                    acc.output_tokens += out_t;
                }
            }
            let mut emitted_text: Option<String> = None;
            if let Some(content) = val["message"]["content"].as_array() {
                for block in content {
                    match block["type"].as_str().unwrap_or("") {
                        "text" => {
                            if let Some(t) = block["text"].as_str() {
                                if !t.trim().is_empty() {
                                    acc.text_chunks.push(t.to_string());
                                    log_lines.push(t.chars().take(160).collect());
                                    emitted_text = Some(t.to_string());
                                }
                            }
                        }
                        "tool_use" => {
                            let name = block["name"].as_str().unwrap_or("tool");
                            let act = format_tool_activity(name, &block["input"]);
                            activity = Some(act.clone());
                            log_lines.push(format!("[{cli_id}] {act}"));
                        }
                        _ => {}
                    }
                }
            }
            return Some(CliStreamEvent {
                log_line: if log_lines.is_empty() {
                    None
                } else {
                    Some(log_lines.join("\n"))
                },
                activity,
                text_delta: emitted_text,
                input_tokens_total: acc.input_tokens,
                cached_tokens_total: acc.cached_tokens,
                output_tokens_total: acc.output_tokens,
            });
        }

        if ev_type == "result" {
            if let Some(res_text) = val["result"].as_str() {
                if !res_text.trim().is_empty() {
                    acc.authoritative_result = Some(res_text.to_string());
                }
            }
            if let Some(u) = val["usage"].as_object() {
                let in_t = u.get("input_tokens").and_then(|v| v.as_u64()).unwrap_or(0);
                let cache_t = u
                    .get("cache_read_input_tokens")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                let out_t = u.get("output_tokens").and_then(|v| v.as_u64()).unwrap_or(0);
                if in_t > 0 {
                    acc.input_tokens = in_t;
                }
                if cache_t > 0 {
                    acc.cached_tokens = cache_t;
                }
                if out_t > 0 {
                    acc.output_tokens = out_t;
                }
            }
            return Some(CliStreamEvent {
                log_line: None,
                activity: Some("Finalizing...".to_string()),
                text_delta: None,
                input_tokens_total: acc.input_tokens,
                cached_tokens_total: acc.cached_tokens,
                output_tokens_total: acc.output_tokens,
            });
        }

        // 3. Codex (`exec --json`)
        if ev_type == "item.completed" {
            let item_type = val["item"]["type"].as_str().unwrap_or("");
            if item_type == "agent_message" {
                if let Some(t) = val["item"]["text"].as_str() {
                    acc.text_chunks.push(t.to_string());
                    return Some(CliStreamEvent {
                        log_line: Some(t.chars().take(160).collect()),
                        activity: Some("Writing response...".to_string()),
                        text_delta: Some(t.to_string()),
                        input_tokens_total: acc.input_tokens,
                        cached_tokens_total: acc.cached_tokens,
                        output_tokens_total: acc.output_tokens,
                    });
                }
            } else if item_type == "command_execution" {
                let cmd = val["item"]["command"].as_str().unwrap_or("shell");
                let act = format!("Command: {}", cmd.chars().take(48).collect::<String>());
                return Some(CliStreamEvent {
                    log_line: Some(format!("[codex] {act}")),
                    activity: Some(act),
                    text_delta: None,
                    input_tokens_total: acc.input_tokens,
                    cached_tokens_total: acc.cached_tokens,
                    output_tokens_total: acc.output_tokens,
                });
            }
            return None;
        }

        if ev_type == "turn.completed" {
            let raw_in = val["usage"]["input_tokens"].as_u64().unwrap_or(0);
            let cache_t = val["usage"]["cached_input_tokens"].as_u64().unwrap_or(0);
            let in_t = raw_in.saturating_sub(cache_t);
            let out_t = val["usage"]["output_tokens"].as_u64().unwrap_or(0);
            acc.input_tokens = acc.input_tokens.max(in_t);
            acc.cached_tokens = acc.cached_tokens.max(cache_t);
            acc.output_tokens += out_t;
            return Some(CliStreamEvent {
                log_line: None,
                activity: None,
                text_delta: None,
                input_tokens_total: acc.input_tokens,
                cached_tokens_total: acc.cached_tokens,
                output_tokens_total: acc.output_tokens,
            });
        }

        return None;
    }

    // Non-JSON plain output or stderr
    acc.plain_lines.push(line.to_string());
    Some(CliStreamEvent {
        log_line: Some(line.to_string()),
        activity: None,
        text_delta: None,
        input_tokens_total: acc.input_tokens,
        cached_tokens_total: acc.cached_tokens,
        output_tokens_total: acc.output_tokens,
    })
}

pub async fn run_cli_streaming<F>(
    cli_id: &str,
    prompt: &str,
    model: Option<&str>,
    reasoning_effort: Option<&str>,
    work_dir: &Path,
    auto_approve: bool,
    mut cancel_rx: tokio::sync::oneshot::Receiver<()>,
    mut on_event: F,
) -> Result<CliRunOutput, String>
where
    F: FnMut(CliStreamEvent) + Send,
{
    let aug_path = build_augmented_path();
    let bin_path = which::which_in(cli_id, Some(&aug_path), work_dir)
        .map_err(|_| format!("CLI '{cli_id}' not found in PATH"))?;
    let args = build_cli_args(cli_id, prompt, model, reasoning_effort, auto_approve);

    let mut cmd = Command::new(bin_path);
    cmd.args(&args)
        .current_dir(work_dir)
        .env("PATH", &aug_path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed spawning '{cli_id}': {e}"))?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    if let Some(out) = stdout {
        let tx_out = tx.clone();
        tokio::spawn(async move {
            let mut reader = BufReader::new(out).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                let _ = tx_out.send(line);
            }
        });
    }
    if let Some(err) = stderr {
        let tx_err = tx.clone();
        tokio::spawn(async move {
            let mut reader = BufReader::new(err).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                let _ = tx_err.send(format!("[stderr] {line}"));
            }
        });
    }
    drop(tx);

    let mut acc = CliStreamAccumulator::default();
    let mut cancelled = false;

    loop {
        tokio::select! {
            _ = &mut cancel_rx => {
                cancelled = true;
                let _ = child.kill().await;
                break;
            }
            maybe_line = rx.recv() => {
                match maybe_line {
                    Some(line) => {
                        if let Some(ev) = parse_cli_json_line(cli_id, &line, &mut acc) {
                            on_event(ev);
                        }
                    }
                    None => break,
                }
            }
        }
    }

    if cancelled {
        return Err("Cancelled by user".to_string());
    }

    let status = child
        .wait()
        .await
        .map_err(|e| format!("Failed waiting for '{cli_id}': {e}"))?;

    let final_text = if let Some(auth) = acc.authoritative_result {
        auth
    } else if !acc.text_chunks.is_empty() {
        acc.text_chunks.join("\n")
    } else {
        acc.plain_lines.join("\n")
    };

    if !status.success() {
        return Err(format!(
            "CLI '{cli_id}' exited with status {}:\n{}",
            status,
            final_text.chars().take(800).collect::<String>()
        ));
    }

    let in_tokens = if acc.input_tokens > 0 {
        acc.input_tokens
    } else {
        ((prompt.chars().count() as f64) / 4.0).ceil() as u64
    };
    let out_tokens = if acc.output_tokens > 0 {
        acc.output_tokens
    } else {
        ((final_text.chars().count() as f64) / 4.0).ceil() as u64
    };

    Ok(CliRunOutput {
        text: final_text,
        input_tokens: in_tokens,
        cached_tokens: acc.cached_tokens,
        output_tokens: out_tokens,
    })
}
