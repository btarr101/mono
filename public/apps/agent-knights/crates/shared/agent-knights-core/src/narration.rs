use async_trait::async_trait;

use crate::ids::SeatId;

/// Valid range for a text-to-speech speed multiplier.
pub const TTS_SPEED_MIN: f32 = 0.25;
pub const TTS_SPEED_MAX: f32 = 4.0;

/// Per-game narration request controls: whether narration is enabled and the
/// optional generation overrides (falling back to the server defaults).
#[derive(Clone, Debug, PartialEq)]
pub struct NarrationOptions {
    pub enabled: bool,
    pub speed: Option<f32>,
    pub instructions: Option<String>,
}

/// Optional hook that pre-synthesizes a table-talk message's narration clip
/// into the audio cache before the submission resolves, so clients play from
/// cache instead of waiting on the TTS provider when the message arrives.
#[async_trait]
pub trait MessageNarrator: Send + Sync {
    /// Best-effort: implementations log failures and never fail the submission.
    async fn prefetch(&self, seat: SeatId, text: &str, options: &NarrationOptions);
}
