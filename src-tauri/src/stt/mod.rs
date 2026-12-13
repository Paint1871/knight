use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SttProviderInfo {
    pub id: String,
    pub name: String,
    pub status: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SttStatus {
    pub active_provider: String,
    pub ready: bool,
    pub message: String,
    pub available_providers: Vec<SttProviderInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptionResult {
    pub ok: bool,
    pub provider: String,
    pub text: String,
    pub message: String,
}

#[allow(dead_code)]
pub trait SpeechToTextProvider: Send + Sync {
    fn id(&self) -> &str;
    fn name(&self) -> &str;
    fn is_configured(&self) -> bool;
    fn transcribe_pcm(&self, _audio_bytes: &[u8], _sample_rate: u32) -> Result<TranscriptionResult, String>;
}

pub struct NoopStubProvider {
    pub selected_id: String,
}

impl SpeechToTextProvider for NoopStubProvider {
    fn id(&self) -> &str {
        &self.selected_id
    }

    fn name(&self) -> &str {
        "Prepared STT Stub"
    }

    fn is_configured(&self) -> bool {
        false
    }

    fn transcribe_pcm(&self, _audio_bytes: &[u8], _sample_rate: u32) -> Result<TranscriptionResult, String> {
        Ok(TranscriptionResult {
            ok: false,
            provider: self.selected_id.clone(),
            text: String::new(),
            message: format!(
                "Speech-to-Text scaffold is ready (selected: '{}'). Connect a Groq API key in Providers to transcribe.",
                self.selected_id
            ),
        })
    }
}

pub struct SttManager {
    pub active_provider: String,
}

impl SttManager {
    pub fn new(initial: &str) -> Self {
        let active = if initial.trim().is_empty() {
            "stub".to_string()
        } else {
            initial.to_string()
        };
        Self {
            active_provider: active,
        }
    }

    pub fn set_provider(&mut self, provider_id: String) {
        self.active_provider = provider_id;
    }

    pub fn status(&self, groq_key_present: bool) -> SttStatus {
        let groq_ready = self.active_provider == "groq" && groq_key_present;
        let providers = vec![
            SttProviderInfo {
                id: "groq".to_string(),
                name: "Groq Whisper (whisper-large-v3-turbo)".to_string(),
                status: if groq_key_present { "ready" } else { "needs_key" }.to_string(),
                description: "Ultraschnelle Transkription über deinen Groq API-Key.".to_string(),
            },
            SttProviderInfo {
                id: "stub".to_string(),
                name: "Scaffold / Unconfigured".to_string(),
                status: "ready_stub".to_string(),
                description: "Vorbereitete Schnittstelle ohne aktiven Provider.".to_string(),
            },
            SttProviderInfo {
                id: "whisper-local".to_string(),
                name: "Whisper Local (whisper.cpp)".to_string(),
                status: "planned".to_string(),
                description: "Offline transcription via local Whisper model.".to_string(),
            },
            SttProviderInfo {
                id: "openai-whisper".to_string(),
                name: "OpenAI Whisper API".to_string(),
                status: "planned".to_string(),
                description: "Cloud transcription using OpenAI audio endpoint.".to_string(),
            },
            SttProviderInfo {
                id: "deepgram".to_string(),
                name: "Deepgram Nova".to_string(),
                status: "planned".to_string(),
                description: "Ultra-low-latency streaming speech recognition.".to_string(),
            },
            SttProviderInfo {
                id: "apple-speech".to_string(),
                name: "macOS Native Speech".to_string(),
                status: "planned".to_string(),
                description: "On-device Apple Speech framework integration.".to_string(),
            },
        ];

        let message = if groq_ready {
            "Groq Whisper (whisper-large-v3-turbo) ist aktiv. Klicke auf das Mikrofon im Composer zum Aufnehmen.".to_string()
        } else if groq_key_present {
            "Groq API-Key erkannt — wähle 'Groq Whisper' in den Settings zum Aktivieren.".to_string()
        } else {
            "Hinterlege deinen Groq API-Key unter Providers, um Speech-to-Text sofort freizuschalten.".to_string()
        };

        SttStatus {
            active_provider: self.active_provider.clone(),
            ready: groq_ready,
            message,
            available_providers: providers,
        }
    }

    pub fn transcribe(&self, audio_bytes: &[u8], sample_rate: u32) -> Result<TranscriptionResult, String> {
        let stub = NoopStubProvider {
            selected_id: self.active_provider.clone(),
        };
        stub.transcribe_pcm(audio_bytes, sample_rate)
    }
}

pub async fn transcribe_with_groq(
    api_key: &str,
    audio_bytes: Vec<u8>,
    mime_type: Option<&str>,
) -> Result<TranscriptionResult, String> {
    if api_key.trim().is_empty() {
        return Err("Groq API key is missing".to_string());
    }
    if audio_bytes.is_empty() {
        return Err("Empty audio recording".to_string());
    }

    let mime = mime_type.unwrap_or("audio/webm");
    let ext = if mime.contains("mp4") || mime.contains("m4a") {
        "m4a"
    } else if mime.contains("wav") {
        "wav"
    } else if mime.contains("ogg") {
        "ogg"
    } else {
        "webm"
    };
    let filename = format!("recording.{ext}");

    let file_part = reqwest::multipart::Part::bytes(audio_bytes)
        .file_name(filename)
        .mime_str(mime)
        .map_err(|e| format!("Invalid audio mime type: {e}"))?;

    let form = reqwest::multipart::Form::new()
        .part("file", file_part)
        .text("model", "whisper-large-v3-turbo")
        .text("response_format", "json");

    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let resp = client
        .post("https://api.groq.com/openai/v1/audio/transcriptions")
        .bearer_auth(api_key.trim())
        .multipart(form)
        .send()
        .await
        .map_err(|e| format!("Groq STT request failed: {e}"))?;

    let status = resp.status();
    let payload: Value = resp
        .json()
        .await
        .map_err(|e| format!("Invalid Groq STT JSON: {e}"))?;

    if !status.is_success() {
        let msg = payload["error"]["message"]
            .as_str()
            .unwrap_or("Groq transcription error");
        return Err(format!("Groq STT HTTP {status}: {msg}"));
    }

    let text = payload["text"].as_str().unwrap_or("").trim().to_string();
    Ok(TranscriptionResult {
        ok: true,
        provider: "groq".to_string(),
        text,
        message: "Transcribed via Groq Whisper".to_string(),
    })
}
