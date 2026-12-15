use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;

use crate::state::{ApiProviderConfig, ProviderKind};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImagePayload {
    pub mime_type: String,
    pub base64_data: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessageInput {
    pub role: String,
    pub content: String,
    #[serde(default)]
    pub images: Vec<ImagePayload>,
}

/// Zero-dependency RFC 4648 base64 encoder.
pub fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(((input.len() + 2) / 3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[derive(Debug, Clone)]
pub struct ApiCompletionResult {
    pub text: String,
    pub input_tokens: u64,
    pub cached_tokens: u64,
    pub output_tokens: u64,
}

pub fn estimate_tokens_from_text(text: &str) -> u64 {
    ((text.chars().count() as f64) / 4.0).ceil() as u64
}

pub async fn complete_chat(
    provider: &ApiProviderConfig,
    model: &str,
    system_prompt: Option<&str>,
    messages: &[ChatMessageInput],
    reasoning_effort: Option<&str>,
) -> Result<ApiCompletionResult, String> {
    if provider.api_key.trim().is_empty() {
        return Err(format!("API key for provider '{}' is missing", provider.name));
    }

    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(600))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    match provider.kind {
        ProviderKind::OpenaiCompat => {
            call_openai_compat(&client, provider, model, system_prompt, messages, reasoning_effort).await
        }
        ProviderKind::Anthropic => {
            call_anthropic(&client, provider, model, system_prompt, messages).await
        }
        ProviderKind::Google => {
            call_google(&client, provider, model, system_prompt, messages).await
        }
    }
}

pub async fn complete_chat_streaming<F>(
    provider: &ApiProviderConfig,
    model: &str,
    system_prompt: Option<&str>,
    messages: &[ChatMessageInput],
    reasoning_effort: Option<&str>,
    mut on_delta: F,
) -> Result<ApiCompletionResult, String>
where
    F: FnMut(&str) + Send,
{
    if provider.api_key.trim().is_empty() {
        return Err(format!("API key for provider '{}' is missing", provider.name));
    }

    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(600))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    match provider.kind {
        ProviderKind::OpenaiCompat => {
            call_openai_compat_streaming(
                &client,
                provider,
                model,
                system_prompt,
                messages,
                reasoning_effort,
                on_delta,
            )
            .await
        }
        ProviderKind::Anthropic => {
            call_anthropic_streaming(&client, provider, model, system_prompt, messages, on_delta).await
        }
        ProviderKind::Google => {
            let res = call_google(&client, provider, model, system_prompt, messages).await?;
            if !res.text.is_empty() {
                on_delta(&res.text);
            }
            Ok(res)
        }
    }
}

fn build_openai_compat_messages(
    system_prompt: Option<&str>,
    messages: &[ChatMessageInput],
) -> Vec<Value> {
    let mut msg_list: Vec<Value> = Vec::new();
    if let Some(sys) = system_prompt {
        msg_list.push(json!({ "role": "system", "content": sys }));
    }
    for m in messages {
        if m.images.is_empty() {
            msg_list.push(json!({ "role": m.role, "content": m.content }));
        } else {
            let mut parts: Vec<Value> = vec![json!({ "type": "text", "text": m.content })];
            for img in &m.images {
                parts.push(json!({
                    "type": "image_url",
                    "image_url": {
                        "url": format!("data:{};base64,{}", img.mime_type, img.base64_data)
                    }
                }));
            }
            msg_list.push(json!({ "role": m.role, "content": parts }));
        }
    }
    msg_list
}

async fn call_openai_compat_streaming<F>(
    client: &reqwest::Client,
    provider: &ApiProviderConfig,
    model: &str,
    system_prompt: Option<&str>,
    messages: &[ChatMessageInput],
    reasoning_effort: Option<&str>,
    mut on_delta: F,
) -> Result<ApiCompletionResult, String>
where
    F: FnMut(&str) + Send,
{
    let base = provider.base_url.trim_end_matches('/');
    let url = format!("{base}/chat/completions");
    let msg_list = build_openai_compat_messages(system_prompt, messages);

    let mut body = json!({
        "model": model,
        "messages": msg_list,
        "temperature": 0.4,
        "stream": true,
        "stream_options": { "include_usage": true }
    });

    if let Some(eff) = reasoning_effort
        .map(str::trim)
        .filter(|e| !e.is_empty() && *e != "off" && *e != "none")
    {
        body["reasoning_effort"] = json!(eff);
    }

    let mut resp = client
        .post(&url)
        .bearer_auth(provider.api_key.trim())
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("Request to {} failed: {e}", provider.name))?;

    let status = resp.status();
    if !status.is_success() {
        let raw_err = resp.text().await.unwrap_or_default();
        let msg = serde_json::from_str::<Value>(&raw_err)
            .ok()
            .and_then(|v| v["error"]["message"].as_str().map(String::from))
            .unwrap_or_else(|| if raw_err.is_empty() { "Unknown API error".to_string() } else { raw_err });
        return Err(format!("{} HTTP {}: {}", provider.name, status, msg));
    }

    let mut full_text = String::new();
    let mut raw_prompt_tokens: Option<u64> = None;
    let mut cached_tokens: u64 = 0;
    let mut output_tokens: Option<u64> = None;
    let mut buf: Vec<u8> = Vec::new();

    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("Stream read error from {}: {e}", provider.name))?
    {
        buf.extend_from_slice(&chunk);
        while let Some(pos) = buf.iter().position(|&b| b == b'\n') {
            let line_bytes: Vec<u8> = buf.drain(..=pos).collect();
            let line = String::from_utf8_lossy(&line_bytes).trim().to_string();
            let Some(data) = line.strip_prefix("data:") else {
                continue;
            };
            let data = data.trim();
            if data.is_empty() || data == "[DONE]" {
                continue;
            }
            if let Ok(val) = serde_json::from_str::<Value>(data) {
                if let Some(delta) = val["choices"][0]["delta"]["content"].as_str() {
                    if !delta.is_empty() {
                        full_text.push_str(delta);
                        on_delta(delta);
                    }
                }
                if let Some(u) = val["usage"].as_object() {
                    if let Some(pt) = u.get("prompt_tokens").and_then(|v| v.as_u64()) {
                        raw_prompt_tokens = Some(pt);
                    }
                    if let Some(ct) = u
                        .get("prompt_tokens_details")
                        .and_then(|d| d.get("cached_tokens"))
                        .and_then(|v| v.as_u64())
                        .or_else(|| u.get("cached_tokens").and_then(|v| v.as_u64()))
                    {
                        cached_tokens = ct;
                    }
                    if let Some(ot) = u.get("completion_tokens").and_then(|v| v.as_u64()) {
                        output_tokens = Some(ot);
                    }
                }
            }
        }
    }

    let prompt_chars: usize = messages.iter().map(|m| m.content.len()).sum::<usize>()
        + system_prompt.map(str::len).unwrap_or(0);
    let fallback_in = (prompt_chars as u64).div_ceil(4);
    let input_tokens = raw_prompt_tokens.unwrap_or(fallback_in).saturating_sub(cached_tokens);
    let out_tok = output_tokens.unwrap_or_else(|| estimate_tokens_from_text(&full_text));

    Ok(ApiCompletionResult {
        text: full_text,
        input_tokens,
        cached_tokens,
        output_tokens: out_tok,
    })
}

async fn call_anthropic_streaming<F>(
    client: &reqwest::Client,
    provider: &ApiProviderConfig,
    model: &str,
    system_prompt: Option<&str>,
    messages: &[ChatMessageInput],
    mut on_delta: F,
) -> Result<ApiCompletionResult, String>
where
    F: FnMut(&str) + Send,
{
    let base = provider.base_url.trim_end_matches('/');
    let url = format!("{base}/messages");

    let msg_list: Vec<Value> = messages
        .iter()
        .filter(|m| m.role == "user" || m.role == "assistant")
        .map(|m| {
            if m.images.is_empty() {
                json!({ "role": m.role, "content": m.content })
            } else {
                let mut blocks: Vec<Value> = m
                    .images
                    .iter()
                    .map(|img| {
                        json!({
                            "type": "image",
                            "source": {
                                "type": "base64",
                                "media_type": img.mime_type,
                                "data": img.base64_data,
                            }
                        })
                    })
                    .collect();
                blocks.push(json!({ "type": "text", "text": m.content }));
                json!({ "role": m.role, "content": blocks })
            }
        })
        .collect();

    let mut body = json!({
        "model": model,
        "max_tokens": 4096,
        "messages": msg_list,
        "stream": true
    });
    if let Some(sys) = system_prompt {
        body["system"] = json!(sys);
    }

    let mut resp = client
        .post(&url)
        .header("x-api-key", provider.api_key.trim())
        .header("anthropic-version", "2023-06-01")
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("Anthropic request failed: {e}"))?;

    let status = resp.status();
    if !status.is_success() {
        let raw_err = resp.text().await.unwrap_or_default();
        return Err(format!("Anthropic HTTP {}: {}", status, raw_err));
    }

    let mut full_text = String::new();
    let mut input_tokens = 0u64;
    let mut cached_tokens = 0u64;
    let mut output_tokens = 0u64;
    let mut buf: Vec<u8> = Vec::new();

    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("Anthropic stream error: {e}"))?
    {
        buf.extend_from_slice(&chunk);
        while let Some(pos) = buf.iter().position(|&b| b == b'\n') {
            let line_bytes: Vec<u8> = buf.drain(..=pos).collect();
            let line = String::from_utf8_lossy(&line_bytes).trim().to_string();
            let Some(data) = line.strip_prefix("data:") else {
                continue;
            };
            let data = data.trim();
            if data.is_empty() || data == "[DONE]" {
                continue;
            }
            if let Ok(val) = serde_json::from_str::<Value>(data) {
                match val["type"].as_str().unwrap_or("") {
                    "content_block_delta" => {
                        if let Some(delta) = val["delta"]["text"].as_str() {
                            if !delta.is_empty() {
                                full_text.push_str(delta);
                                on_delta(delta);
                            }
                        }
                    }
                    "message_start" => {
                        if let Some(u) = val["message"]["usage"].as_object() {
                            input_tokens = u.get("input_tokens").and_then(|v| v.as_u64()).unwrap_or(input_tokens);
                            cached_tokens = u.get("cache_read_input_tokens").and_then(|v| v.as_u64()).unwrap_or(cached_tokens);
                        }
                    }
                    "message_delta" => {
                        if let Some(u) = val["usage"].as_object() {
                            output_tokens = u.get("output_tokens").and_then(|v| v.as_u64()).unwrap_or(output_tokens);
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    if output_tokens == 0 {
        output_tokens = estimate_tokens_from_text(&full_text);
    }

    Ok(ApiCompletionResult {
        text: full_text,
        input_tokens,
        cached_tokens,
        output_tokens,
    })
}

async fn call_openai_compat(
    client: &reqwest::Client,
    provider: &ApiProviderConfig,
    model: &str,
    system_prompt: Option<&str>,
    messages: &[ChatMessageInput],
    reasoning_effort: Option<&str>,
) -> Result<ApiCompletionResult, String> {
    let base = provider.base_url.trim_end_matches('/');
    let url = format!("{base}/chat/completions");
    let msg_list = build_openai_compat_messages(system_prompt, messages);

    let mut body = json!({
        "model": model,
        "messages": msg_list,
        "temperature": 0.4
    });

    if let Some(eff) = reasoning_effort
        .map(str::trim)
        .filter(|e| !e.is_empty() && *e != "off" && *e != "none")
    {
        body["reasoning_effort"] = json!(eff);
    }

    let resp = client
        .post(&url)
        .bearer_auth(provider.api_key.trim())
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("Request to {} failed: {e}", provider.name))?;

    let status = resp.status();
    let payload: Value = resp
        .json()
        .await
        .map_err(|e| format!("Invalid JSON from {}: {e}", provider.name))?;

    if !status.is_success() {
        let msg = payload["error"]["message"]
            .as_str()
            .unwrap_or_else(|| payload.as_str().unwrap_or("Unknown API error"));
        return Err(format!("{} HTTP {}: {}", provider.name, status, msg));
    }

    let text = payload["choices"][0]["message"]["content"]
        .as_str()
        .unwrap_or("")
        .to_string();

    let prompt_chars: usize = messages.iter().map(|m| m.content.len()).sum::<usize>()
        + system_prompt.map(str::len).unwrap_or(0);
    let fallback_in = (prompt_chars as u64).div_ceil(4);
    let cached_tokens = payload["usage"]["prompt_tokens_details"]["cached_tokens"]
        .as_u64()
        .or_else(|| payload["usage"]["cached_tokens"].as_u64())
        .unwrap_or(0);
    let raw_prompt_tokens = payload["usage"]["prompt_tokens"]
        .as_u64()
        .unwrap_or(fallback_in);
    let input_tokens = raw_prompt_tokens.saturating_sub(cached_tokens);
    let output_tokens = payload["usage"]["completion_tokens"]
        .as_u64()
        .unwrap_or_else(|| estimate_tokens_from_text(&text));

    Ok(ApiCompletionResult {
        text,
        input_tokens,
        cached_tokens,
        output_tokens,
    })
}

async fn call_anthropic(
    client: &reqwest::Client,
    provider: &ApiProviderConfig,
    model: &str,
    system_prompt: Option<&str>,
    messages: &[ChatMessageInput],
) -> Result<ApiCompletionResult, String> {
    let base = provider.base_url.trim_end_matches('/');
    let url = format!("{base}/messages");

    let msg_list: Vec<Value> = messages
        .iter()
        .filter(|m| m.role == "user" || m.role == "assistant")
        .map(|m| {
            if m.images.is_empty() {
                json!({ "role": m.role, "content": m.content })
            } else {
                let mut blocks: Vec<Value> = m
                    .images
                    .iter()
                    .map(|img| {
                        json!({
                            "type": "image",
                            "source": {
                                "type": "base64",
                                "media_type": img.mime_type,
                                "data": img.base64_data,
                            }
                        })
                    })
                    .collect();
                blocks.push(json!({ "type": "text", "text": m.content }));
                json!({ "role": m.role, "content": blocks })
            }
        })
        .collect();

    let mut body = json!({
        "model": model,
        "max_tokens": 4096,
        "messages": msg_list,
    });
    if let Some(sys) = system_prompt {
        body["system"] = json!(sys);
    }

    let resp = client
        .post(&url)
        .header("x-api-key", provider.api_key.trim())
        .header("anthropic-version", "2023-06-01")
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("Anthropic request failed: {e}"))?;

    let status = resp.status();
    let payload: Value = resp
        .json()
        .await
        .map_err(|e| format!("Invalid Anthropic JSON: {e}"))?;

    if !status.is_success() {
        let msg = payload["error"]["message"]
            .as_str()
            .unwrap_or("Anthropic API error");
        return Err(format!("Anthropic HTTP {}: {}", status, msg));
    }

    let text = payload["content"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|item| item["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default();

    let input_tokens = payload["usage"]["input_tokens"].as_u64().unwrap_or(0);
    let cached_tokens = payload["usage"]["cache_read_input_tokens"]
        .as_u64()
        .unwrap_or(0);
    let output_tokens = payload["usage"]["output_tokens"]
        .as_u64()
        .unwrap_or_else(|| estimate_tokens_from_text(&text));

    Ok(ApiCompletionResult {
        text,
        input_tokens,
        cached_tokens,
        output_tokens,
    })
}

async fn call_google(
    client: &reqwest::Client,
    provider: &ApiProviderConfig,
    model: &str,
    system_prompt: Option<&str>,
    messages: &[ChatMessageInput],
) -> Result<ApiCompletionResult, String> {
    let base = provider.base_url.trim_end_matches('/');
    let url = format!(
        "{base}/models/{model}:generateContent?key={}",
        provider.api_key.trim()
    );

    let contents: Vec<Value> = messages
        .iter()
        .map(|m| {
            let role = if m.role == "assistant" { "model" } else { "user" };
            let mut parts: Vec<Value> = vec![json!({ "text": m.content })];
            for img in &m.images {
                parts.push(json!({
                    "inlineData": {
                        "mimeType": img.mime_type,
                        "data": img.base64_data,
                    }
                }));
            }
            json!({
                "role": role,
                "parts": parts
            })
        })
        .collect();

    let mut body = json!({ "contents": contents });
    if let Some(sys) = system_prompt {
        body["systemInstruction"] = json!({
            "parts": [{ "text": sys }]
        });
    }

    let resp = client
        .post(&url)
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("Google Gemini request failed: {e}"))?;

    let status = resp.status();
    let payload: Value = resp
        .json()
        .await
        .map_err(|e| format!("Invalid Gemini JSON: {e}"))?;

    if !status.is_success() {
        let msg = payload["error"]["message"]
            .as_str()
            .unwrap_or("Gemini API error");
        return Err(format!("Gemini HTTP {}: {}", status, msg));
    }

    let text = payload["candidates"][0]["content"]["parts"][0]["text"]
        .as_str()
        .unwrap_or("")
        .to_string();

    let cached_tokens = payload["usageMetadata"]["cachedContentTokenCount"]
        .as_u64()
        .unwrap_or(0);
    let raw_prompt = payload["usageMetadata"]["promptTokenCount"]
        .as_u64()
        .unwrap_or(0);
    let input_tokens = raw_prompt.saturating_sub(cached_tokens);
    let output_tokens = payload["usageMetadata"]["candidatesTokenCount"]
        .as_u64()
        .unwrap_or_else(|| estimate_tokens_from_text(&text));

    Ok(ApiCompletionResult {
        text,
        input_tokens,
        cached_tokens,
        output_tokens,
    })
}

pub async fn test_provider_connection(provider: &ApiProviderConfig) -> Result<String, String> {
    let model = provider
        .models
        .first()
        .map(String::as_str)
        .unwrap_or("gpt-4o-mini");
    let res = complete_chat(
        provider,
        model,
        Some("Reply with OK only."),
        &[ChatMessageInput {
            role: "user".to_string(),
            content: "ping".to_string(),
            images: Vec::new(),
        }],
        None,
    )
    .await?;
    Ok(format!(
        "Connected ({} tokens in / {} out): {}",
        res.input_tokens,
        res.output_tokens,
        res.text.chars().take(48).collect::<String>()
    ))
}
