//! Adapter-based table-talk text-to-speech.
//!
//! One adapter turns text into audio; the service caches clips by content +
//! voice and coalesces concurrent misses per key, so identical speech is only
//! synthesized (and billed) once across messages, games, replays and renders.

mod elevenlabs;
mod openai;

use std::{collections::HashMap, sync::Arc, time::Duration};

use agent_knights_core::{CachedMessageAudio, MessageAudioStore};
use async_trait::async_trait;
use chrono::Utc;
use parking_lot::Mutex;
use sha2::{Digest, Sha256};

pub use elevenlabs::ElevenLabsAdapter;
pub use openai::OpenAiAdapter;

pub const MAX_TEXT_CHARS: usize = 600;
const DEFAULT_TIMEOUT_MS: u64 = 30_000;
/// Default delivery direction for expressive adapters; `AK_TTS_INSTRUCTIONS=off` clears it.
const DEFAULT_INSTRUCTIONS: &str = "Deliver every line as a wildly animated, scenery-chewing cartoon-villain performance: huge pitch, speed and volume swings, playful menace, never monotone.";
/// Speech speed multiplier (`AK_TTS_SPEED`, 0.25..=4.0).
const DEFAULT_SPEED: f32 = 1.6;
/// Cached clips older than this are re-synthesized on their next request.
const DEFAULT_CACHE_TTL_MINUTES: u64 = 10;
/// Admin posts use the slot after the four seats, matching the client pitch ladder.
const ADMIN_SLOT: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoiceProfile {
    pub adapter: &'static str,
    pub voice_id: String,
    pub model: Option<String>,
}

/// One synthesis call: the chosen voice plus the delivery controls that only
/// change performance, never the message text itself.
pub struct TtsRequest<'a> {
    pub profile: &'a VoiceProfile,
    pub text: &'a str,
    pub instructions: Option<&'a str>,
    pub speed: f32,
}

#[derive(Clone, Debug)]
pub struct TtsAudio {
    pub cache_key: String,
    pub content_type: String,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TtsError {
    EmptyText,
    RateLimited,
    Failed,
}

impl std::fmt::Display for TtsError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TtsError::EmptyText => formatter.write_str("message has no speakable text"),
            TtsError::RateLimited => formatter.write_str("tts provider is rate limited"),
            TtsError::Failed => formatter.write_str("tts synthesis failed"),
        }
    }
}

impl std::error::Error for TtsError {}

/// One speech backend. Adding a provider means implementing this and adding a
/// [`TtsAdapterKind`] variant; the service, cache and route stay untouched.
#[async_trait]
pub trait TtsAdapter: Send + Sync {
    fn name(&self) -> &'static str;
    fn content_type(&self) -> &'static str;
    fn profile_for_slot(&self, slot: usize) -> VoiceProfile;
    async fn synthesize(&self, request: &TtsRequest<'_>) -> Result<Vec<u8>, TtsError>;
}

/// Closed set of configured adapters (`AK_TTS_ADAPTER`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TtsAdapterKind {
    ElevenLabs,
    OpenAi,
}

impl TtsAdapterKind {
    fn parse(raw: &str) -> Option<Self> {
        match raw {
            "elevenlabs" => Some(Self::ElevenLabs),
            "openai" => Some(Self::OpenAi),
            _ => None,
        }
    }

    const fn default_model(self) -> &'static str {
        match self {
            TtsAdapterKind::ElevenLabs => elevenlabs::DEFAULT_MODEL,
            TtsAdapterKind::OpenAi => openai::DEFAULT_MODEL,
        }
    }

    fn build(self, settings: TtsSettings) -> Arc<dyn TtsAdapter> {
        match self {
            TtsAdapterKind::ElevenLabs => Arc::new(ElevenLabsAdapter::new(settings)),
            TtsAdapterKind::OpenAi => Arc::new(OpenAiAdapter::new(settings)),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TtsSettings {
    pub kind: TtsAdapterKind,
    pub api_key: String,
    pub model: String,
    pub voices: Vec<String>,
    pub admin_voice: Option<String>,
    pub timeout: Duration,
    pub cache_ttl: Option<Duration>,
    pub instructions: Option<String>,
    pub speed: f32,
}

impl TtsSettings {
    /// `None` keeps narration on the browser voice fallback (TTS disabled).
    pub fn from_env() -> Option<Self> {
        Self::from_lookup(|key| std::env::var(key).ok())
    }

    pub fn from_lookup(mut lookup: impl FnMut(&str) -> Option<String>) -> Option<Self> {
        let raw = lookup("AK_TTS_ADAPTER")?;
        let raw = raw.trim().to_ascii_lowercase();
        if raw.is_empty() || raw == "off" {
            return None;
        }
        let Some(kind) = TtsAdapterKind::parse(&raw) else {
            eprintln!("warning: ignoring unknown AK_TTS_ADAPTER={raw:?}");
            return None;
        };
        let Some(api_key) = lookup("AK_TTS_API_KEY")
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
        else {
            eprintln!("warning: AK_TTS_ADAPTER={raw:?} needs AK_TTS_API_KEY; TTS disabled");
            return None;
        };
        let voices = lookup("AK_TTS_VOICES")
            .map(|raw| {
                raw.split(',')
                    .map(str::trim)
                    .filter(|voice| !voice.is_empty())
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if voices.is_empty() {
            eprintln!("warning: AK_TTS_ADAPTER={raw:?} needs AK_TTS_VOICES (comma-separated voice ids); TTS disabled");
            return None;
        }
        let model = lookup("AK_TTS_MODEL")
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| kind.default_model().to_owned());
        let admin_voice = lookup("AK_TTS_ADMIN_VOICE")
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());
        let timeout = lookup("AK_TTS_TIMEOUT_MS")
            .and_then(|raw| raw.trim().parse::<u64>().ok())
            .filter(|milliseconds| *milliseconds > 0)
            .map(Duration::from_millis)
            .unwrap_or(Duration::from_millis(DEFAULT_TIMEOUT_MS));
        let cache_ttl_minutes = match lookup("AK_TTS_CACHE_TTL_MINUTES") {
            Some(raw) => raw.trim().parse::<u64>().unwrap_or_else(|_| {
                eprintln!("warning: ignoring invalid AK_TTS_CACHE_TTL_MINUTES={raw:?}");
                DEFAULT_CACHE_TTL_MINUTES
            }),
            None => DEFAULT_CACHE_TTL_MINUTES,
        };
        let cache_ttl = (cache_ttl_minutes > 0).then(|| Duration::from_secs(cache_ttl_minutes.saturating_mul(60)));
        let instructions = match lookup("AK_TTS_INSTRUCTIONS") {
            Some(raw) => {
                let trimmed = raw.trim();
                if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("off") || trimmed.eq_ignore_ascii_case("none") {
                    None
                } else {
                    Some(trimmed.to_owned())
                }
            }
            None => Some(DEFAULT_INSTRUCTIONS.to_owned()),
        };
        let speed = match lookup("AK_TTS_SPEED") {
            Some(raw) => raw
                .trim()
                .parse::<f32>()
                .ok()
                .filter(|value| (0.25..=4.0).contains(value))
                .unwrap_or_else(|| {
                    eprintln!("warning: ignoring invalid AK_TTS_SPEED={raw:?} (expected 0.25..4.0)");
                    DEFAULT_SPEED
                }),
            None => DEFAULT_SPEED,
        };
        Some(Self {
            kind,
            api_key,
            model,
            voices,
            admin_voice,
            timeout,
            cache_ttl,
            instructions,
            speed,
        })
    }

    pub fn build(self) -> Arc<dyn TtsAdapter> {
        let kind = self.kind;
        kind.build(self)
    }
}

fn voice_for_slot(voices: &[String], admin_voice: Option<&str>, slot: usize) -> String {
    if slot == ADMIN_SLOT {
        if let Some(admin) = admin_voice {
            return admin.to_owned();
        }
    }
    voices[slot % voices.len()].clone()
}

/// Collapse whitespace and cut long messages at a word boundary, mirroring the
/// client's speech-text normalization.
pub fn normalize_narration_text(text: &str, max_chars: usize) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= max_chars {
        return collapsed;
    }
    let chars: Vec<char> = collapsed.chars().collect();
    let slice: String = chars[..max_chars].iter().collect();
    match slice.rfind(' ') {
        Some(position) if position * 100 > max_chars * 60 => slice[..position].trim_end().to_owned(),
        _ => slice.trim_end().to_owned(),
    }
}

/// The cache key covers everything that changes the audio: adapter, voice id,
/// model, normalized text, delivery instructions and speed.
pub fn cache_key(profile: &VoiceProfile, normalized_text: &str, instructions: Option<&str>, speed: f32) -> String {
    let mut hasher = Sha256::new();
    for part in [
        profile.adapter.as_bytes(),
        profile.voice_id.as_bytes(),
        profile.model.as_deref().unwrap_or_default().as_bytes(),
        instructions.unwrap_or_default().as_bytes(),
        format!("{speed:.3}").as_bytes(),
    ] {
        hasher.update(part);
        hasher.update([0]);
    }
    hasher.update(normalized_text.as_bytes());
    format!("{:x}", hasher.finalize())
}

pub struct TtsService {
    adapter: Arc<dyn TtsAdapter>,
    store: Option<Arc<dyn MessageAudioStore>>,
    cache_ttl: Option<Duration>,
    instructions: Option<String>,
    speed: f32,
    in_flight: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

impl TtsService {
    pub fn new(
        adapter: Arc<dyn TtsAdapter>,
        store: Option<Arc<dyn MessageAudioStore>>,
        cache_ttl: Option<Duration>,
        instructions: Option<String>,
        speed: f32,
    ) -> Self {
        Self {
            adapter,
            store,
            cache_ttl,
            instructions,
            speed,
            in_flight: Mutex::new(HashMap::new()),
        }
    }

    pub fn from_env(store: Option<Arc<dyn MessageAudioStore>>) -> Option<Arc<Self>> {
        let settings = TtsSettings::from_env()?;
        let cache_ttl = settings.cache_ttl;
        let instructions = settings.instructions.clone();
        let speed = settings.speed;
        Some(Arc::new(Self::new(settings.build(), store, cache_ttl, instructions, speed)))
    }

    /// Return the clip for `text` spoken by the voice assigned to `slot`,
    /// serving from the content-addressed cache until the clip's TTL expires.
    pub async fn clip_for(&self, slot: usize, text: &str) -> Result<TtsAudio, TtsError> {
        let normalized = normalize_narration_text(text, MAX_TEXT_CHARS);
        if normalized.is_empty() {
            return Err(TtsError::EmptyText);
        }
        let profile = self.adapter.profile_for_slot(slot);
        let key = cache_key(&profile, &normalized, self.instructions.as_deref(), self.speed);
        if let Some(cached) = self.cached(&key).await {
            if !self.is_expired(&cached) {
                return Ok(Self::playable(cached));
            }
        }
        let key_lock = self.key_lock(&key);
        let audio = {
            let _guard = key_lock.lock().await;
            // Another request for the same text+voice may have filled it while we waited.
            if let Some(cached) = self.cached(&key).await {
                if !self.is_expired(&cached) {
                    return Ok(Self::playable(cached));
                }
            }
            let request = TtsRequest {
                profile: &profile,
                text: &normalized,
                instructions: self.instructions.as_deref(),
                speed: self.speed,
            };
            let bytes = self.adapter.synthesize(&request).await?;
            let audio = CachedMessageAudio {
                cache_key: key.clone(),
                content_type: self.adapter.content_type().to_owned(),
                bytes,
                created_at: Utc::now(),
            };
            if let Some(store) = &self.store {
                if let Err(error) = store.store_message_audio(&audio).await {
                    eprintln!("warning: failed to cache message audio: {error}");
                }
            }
            Self::playable(audio)
        };
        self.in_flight.lock().remove(&key);
        Ok(audio)
    }

    fn playable(audio: CachedMessageAudio) -> TtsAudio {
        TtsAudio {
            cache_key: audio.cache_key,
            content_type: audio.content_type,
            bytes: audio.bytes,
        }
    }

    fn is_expired(&self, audio: &CachedMessageAudio) -> bool {
        let Some(ttl) = self.cache_ttl else {
            return false;
        };
        match Utc::now().signed_duration_since(audio.created_at).to_std() {
            Ok(age) => age >= ttl,
            Err(_) => false,
        }
    }

    async fn cached(&self, cache_key: &str) -> Option<CachedMessageAudio> {
        let store = self.store.as_ref()?;
        match store.message_audio(cache_key).await {
            Ok(Some(audio)) => Some(audio),
            Ok(None) => None,
            Err(error) => {
                eprintln!("warning: failed to read cached message audio: {error}");
                None
            }
        }
    }

    fn key_lock(&self, key: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut in_flight = self.in_flight.lock();
        in_flight
            .entry(key.to_owned())
            .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
            .clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings_from(pairs: &[(&str, &str)]) -> Option<TtsSettings> {
        TtsSettings::from_lookup(|key| {
            pairs
                .iter()
                .find(|(name, _)| *name == key)
                .map(|(_, value)| (*value).to_owned())
        })
    }

    #[test]
    fn settings_need_adapter_key_and_voices() {
        assert!(settings_from(&[]).is_none());
        assert!(settings_from(&[("AK_TTS_ADAPTER", "off")]).is_none());
        assert!(settings_from(&[("AK_TTS_ADAPTER", "nope")]).is_none());
        assert!(settings_from(&[("AK_TTS_ADAPTER", "elevenlabs")]).is_none());
        assert!(settings_from(&[("AK_TTS_ADAPTER", "elevenlabs"), ("AK_TTS_API_KEY", "k")]).is_none());
        let settings = settings_from(&[
            ("AK_TTS_ADAPTER", "ElevenLabs"),
            ("AK_TTS_API_KEY", "k"),
            ("AK_TTS_VOICES", "v0, v1 ,"),
        ])
        .expect("valid settings");
        assert_eq!(settings.kind, TtsAdapterKind::ElevenLabs);
        assert_eq!(settings.model, "eleven_v4");
        assert_eq!(settings.voices, vec!["v0".to_owned(), "v1".to_owned()]);
        assert_eq!(settings.timeout, Duration::from_millis(DEFAULT_TIMEOUT_MS));
        assert_eq!(settings.cache_ttl, Some(Duration::from_secs(DEFAULT_CACHE_TTL_MINUTES * 60)));
        let custom = settings_from(&[
            ("AK_TTS_ADAPTER", "elevenlabs"),
            ("AK_TTS_API_KEY", "k"),
            ("AK_TTS_VOICES", "v0"),
            ("AK_TTS_CACHE_TTL_MINUTES", "60"),
        ])
        .expect("valid settings");
        assert_eq!(custom.cache_ttl, Some(Duration::from_secs(60 * 60)));
        let no_expiry = settings_from(&[
            ("AK_TTS_ADAPTER", "elevenlabs"),
            ("AK_TTS_API_KEY", "k"),
            ("AK_TTS_VOICES", "v0"),
            ("AK_TTS_CACHE_TTL_MINUTES", "0"),
        ])
        .expect("valid settings");
        assert_eq!(no_expiry.cache_ttl, None);
        assert_eq!(settings.speed, DEFAULT_SPEED);
        assert_eq!(settings.instructions.as_deref(), Some(DEFAULT_INSTRUCTIONS));

        let openai = settings_from(&[
            ("AK_TTS_ADAPTER", "OpenAI"),
            ("AK_TTS_API_KEY", "k"),
            ("AK_TTS_VOICES", "onyx,nova"),
            ("AK_TTS_SPEED", "1.25"),
            ("AK_TTS_INSTRUCTIONS", "off"),
        ])
        .expect("valid openai settings");
        assert_eq!(openai.kind, TtsAdapterKind::OpenAi);
        assert_eq!(openai.model, "gpt-4o-mini-tts");
        assert_eq!(openai.speed, 1.25);
        assert_eq!(openai.instructions, None);
        let bad_speed = settings_from(&[
            ("AK_TTS_ADAPTER", "openai"),
            ("AK_TTS_API_KEY", "k"),
            ("AK_TTS_VOICES", "onyx"),
            ("AK_TTS_SPEED", "9"),
        ])
        .expect("valid openai settings");
        assert_eq!(bad_speed.speed, DEFAULT_SPEED);
    }

    #[test]
    fn slots_cycle_voices_and_admin_uses_its_own() {
        let voices = vec!["v0".to_owned(), "v1".to_owned(), "v2".to_owned()];
        assert_eq!(voice_for_slot(&voices, None, 0), "v0");
        assert_eq!(voice_for_slot(&voices, None, 2), "v2");
        assert_eq!(voice_for_slot(&voices, None, 3), "v0");
        assert_eq!(voice_for_slot(&voices, Some("admin"), ADMIN_SLOT), "admin");
        assert_eq!(voice_for_slot(&voices, None, ADMIN_SLOT), "v1");
    }

    #[test]
    fn narration_text_collapses_whitespace_and_cuts_at_word_boundary() {
        assert_eq!(normalize_narration_text("  hi\n\n there  ", 600), "hi there");
        let long = "word ".repeat(300);
        let normalized = normalize_narration_text(&long, MAX_TEXT_CHARS);
        assert!(normalized.chars().count() <= MAX_TEXT_CHARS);
        assert!(normalized.ends_with("word"));
        assert!(long.trim_end().starts_with(&normalized));
    }

    #[test]
    fn cache_key_covers_every_audio_input() {
        let base = VoiceProfile {
            adapter: "elevenlabs",
            voice_id: "v0".to_owned(),
            model: Some("eleven_v4".to_owned()),
        };
        let key = cache_key(&base, "hello", None, 1.0);
        assert_eq!(key, cache_key(&base, "hello", None, 1.0));
        assert_ne!(key, cache_key(&base, "hello there", None, 1.0));
        assert_ne!(key, cache_key(&base, "hello", Some("loud"), 1.0));
        assert_ne!(key, cache_key(&base, "hello", None, 1.6));
        assert_ne!(
            key,
            cache_key(
                &VoiceProfile {
                    voice_id: "v1".to_owned(),
                    ..base.clone()
                },
                "hello",
                None,
                1.0
            )
        );
        assert_ne!(
            key,
            cache_key(
                &VoiceProfile {
                    model: Some("eleven_v3".to_owned()),
                    ..base.clone()
                },
                "hello",
                None,
                1.0
            )
        );
    }

    struct FakeAdapter {
        calls: std::sync::atomic::AtomicUsize,
    }

    #[async_trait]
    impl TtsAdapter for FakeAdapter {
        fn name(&self) -> &'static str { "fake" }

        fn content_type(&self) -> &'static str { "audio/wav" }

        fn profile_for_slot(&self, slot: usize) -> VoiceProfile {
            VoiceProfile {
                adapter: self.name(),
                voice_id: format!("v{slot}"),
                model: None,
            }
        }

        async fn synthesize(&self, request: &TtsRequest<'_>) -> Result<Vec<u8>, TtsError> {
            self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(request.text.as_bytes().to_vec())
        }
    }

    #[derive(Default)]
    struct MemoryAudioStore {
        clips: parking_lot::Mutex<HashMap<String, CachedMessageAudio>>,
    }

    #[async_trait]
    impl MessageAudioStore for MemoryAudioStore {
        async fn message_audio(&self, cache_key: &str) -> Result<Option<CachedMessageAudio>, agent_knights_core::CoreError> {
            Ok(self.clips.lock().get(cache_key).cloned())
        }

        async fn store_message_audio(&self, audio: &CachedMessageAudio) -> Result<(), agent_knights_core::CoreError> {
            self.clips.lock().insert(audio.cache_key.clone(), audio.clone());
            Ok(())
        }
    }

    #[tokio::test]
    async fn clips_hit_the_cache_and_reuse_bytes() {
        let adapter = Arc::new(FakeAdapter {
            calls: std::sync::atomic::AtomicUsize::new(0),
        });
        let store = Arc::new(MemoryAudioStore::default());
        let service = TtsService::new(adapter.clone(), Some(store), None, None, 1.0);
        let first = service.clip_for(0, "hello table").await.unwrap();
        assert_eq!(first.bytes, b"hello table");
        assert_eq!(adapter.calls.load(std::sync::atomic::Ordering::SeqCst), 1);
        let second = service.clip_for(0, "hello   table ").await.unwrap();
        assert_eq!(second.cache_key, first.cache_key);
        assert_eq!(second.bytes, first.bytes);
        assert_eq!(
            adapter.calls.load(std::sync::atomic::Ordering::SeqCst),
            1,
            "normalized text must reuse the cached clip"
        );
        let other = service.clip_for(1, "hello table").await.unwrap();
        assert_ne!(other.cache_key, first.cache_key, "another seat voice is a different clip");
        assert_eq!(adapter.calls.load(std::sync::atomic::Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn expired_clips_become_cold_requests() {
        let adapter = Arc::new(FakeAdapter {
            calls: std::sync::atomic::AtomicUsize::new(0),
        });
        let store = Arc::new(MemoryAudioStore::default());
        let service = TtsService::new(adapter.clone(), Some(store), Some(Duration::ZERO), None, 1.0);
        let _ = service.clip_for(0, "hello table").await.unwrap();
        let _ = service.clip_for(0, "hello table").await.unwrap();
        assert_eq!(adapter.calls.load(std::sync::atomic::Ordering::SeqCst), 2);
    }
}
