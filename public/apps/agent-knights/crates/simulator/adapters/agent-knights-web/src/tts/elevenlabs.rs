use async_trait::async_trait;
use serde_json::json;

use super::{TtsAdapter, TtsError, TtsRequest, TtsSettings, VoiceProfile, voice_for_slot};

pub(super) const DEFAULT_MODEL: &str = "eleven_v4";
const API_BASE: &str = "https://api.elevenlabs.io/v1/text-to-speech";
const OUTPUT_FORMAT: &str = "mp3_44100_128";
// ElevenLabs' character/drama preset: low stability gives more emotional variation.
const STABILITY: f32 = 0.3;
const SIMILARITY_BOOST: f32 = 0.8;

pub struct ElevenLabsAdapter {
    client: reqwest::Client,
    api_key: String,
    model: String,
    voices: Vec<String>,
    admin_voice: Option<String>,
}

impl ElevenLabsAdapter {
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
impl TtsAdapter for ElevenLabsAdapter {
    fn name(&self) -> &'static str {
        "elevenlabs"
    }

    fn content_type(&self) -> &'static str {
        "audio/mpeg"
    }

    fn profile_for_slot(&self, slot: usize) -> VoiceProfile {
        VoiceProfile {
            adapter: self.name(),
            voice_id: voice_for_slot(&self.voices, self.admin_voice.as_deref(), slot),
            model: Some(self.model.clone()),
        }
    }

    async fn synthesize(&self, request: &TtsRequest<'_>) -> Result<Vec<u8>, TtsError> {
        let url = format!("{API_BASE}/{}?output_format={OUTPUT_FORMAT}", request.profile.voice_id);
        let body = json!({
            "text": request.text,
            "model_id": request.profile.model.as_deref().unwrap_or(DEFAULT_MODEL),
            "voice_settings": {
                "stability": STABILITY,
                "similarity_boost": SIMILARITY_BOOST,
            },
        });
        let response = self
            .client
            .post(url)
            .header("xi-api-key", self.api_key.as_str())
            .json(&body)
            .send()
            .await
            .map_err(|error| {
                eprintln!("elevenlabs tts request failed: {error}");
                TtsError::Failed
            })?;
        let status = response.status();
        if status.is_success() {
            let bytes = response.bytes().await.map_err(|error| {
                eprintln!("elevenlabs tts body failed: {error}");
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
        eprintln!("elevenlabs tts failed with status {}", status.as_u16());
        Err(TtsError::Failed)
    }
}
