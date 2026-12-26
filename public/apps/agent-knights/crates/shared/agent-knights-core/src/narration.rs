use async_trait::async_trait;

use crate::ids::SeatId;

/// Optional hook that pre-synthesizes a table-talk message's narration clip
/// into the audio cache before the submission resolves, so clients play from
/// cache instead of waiting on the TTS provider when the message arrives.
#[async_trait]
pub trait MessageNarrator: Send + Sync {
    /// Best-effort: implementations log failures and never fail the submission.
    async fn prefetch(&self, seat: SeatId, text: &str);
}
