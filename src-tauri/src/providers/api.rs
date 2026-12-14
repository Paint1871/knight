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
