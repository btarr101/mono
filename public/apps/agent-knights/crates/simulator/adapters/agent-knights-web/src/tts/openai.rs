use async_trait::async_trait;
use serde_json::{Value, json};

use super::{TtsAdapter, TtsError, TtsRequest, TtsSettings, VoiceProfile, voice_for_slot};

pub(super) const DEFAULT_MODEL: &str = "gpt-4o-mini-tts";
const API_URL: &str = "https://api.openai.com/v1/audio/speech";

pub struct OpenAiAdapter {
    client: reqwest::Client,
    api_key: String,
    model: String,
    voices: Vec<String>,
    admin_voice: Option<String>,
}

impl OpenAiAdapter {
    pub(super) fn new(settings: TtsSettings) -> Self {
        let client = reqwest::Client::builder()
            .timeout(settings.timeout)
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            client,
            api_key: settings.api_key,
            model: settings.model,
            voices: settings.voices,
            admin_voice: settings.admin_voice,
        }
    }
}

#[async_trait]
impl TtsAdapter for OpenAiAdapter {
    fn name(&self) -> &'static str { "openai" }

    fn content_type(&self) -> &'static str { "audio/mpeg" }

    fn profile_for_slot(&self, slot: usize) -> VoiceProfile {
        VoiceProfile {
            adapter: self.name(),
            voice_id: voice_for_slot(&self.voices, self.admin_voice.as_deref(), slot),
            model: Some(self.model.clone()),
        }
    }

    async fn synthesize(&self, request: &TtsRequest<'_>) -> Result<Vec<u8>, TtsError> {
        let mut body = json!({
            "model": request.profile.model.as_deref().unwrap_or(DEFAULT_MODEL),
            "voice": request.profile.voice_id,
            "input": request.text,
            "response_format": "mp3",
            "speed": request.speed,
        });
        if let Some(instructions) = request.instructions {
            body["instructions"] = Value::String(instructions.to_owned());
        }
        let response = self
            .client
            .post(API_URL)
            .header("Authorization", format!("Bearer {}", self.api_key))
            .json(&body)
            .send()
            .await
            .map_err(|error| {
                eprintln!("openai tts request failed: {error}");
                TtsError::Failed
            })?;
        let status = response.status();
        if status.is_success() {
            let bytes = response.bytes().await.map_err(|error| {
                eprintln!("openai tts body failed: {error}");
                TtsError::Failed
            })?;
            if bytes.is_empty() {
                return Err(TtsError::Failed);
            }
            return Ok(bytes.to_vec());
        }
        if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            return Err(TtsError::RateLimited);
        }
        eprintln!("openai tts failed with status {}", status.as_u16());
        Err(TtsError::Failed)
    }
}
