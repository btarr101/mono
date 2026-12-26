use async_trait::async_trait;

use crate::{error::CoreError, ids::SeatId};

/// Valid range for a text-to-speech speed multiplier.
pub const TTS_SPEED_MIN: f32 = 0.25;
pub const TTS_SPEED_MAX: f32 = 4.0;

/// Per-game text-to-speech narration configuration. Disabled games carry no
/// generation overrides; enabled games may override speed and instructions.
#[derive(Clone, Debug, PartialEq)]
pub enum NarrationSettings {
    Disabled,
    Enabled {
        speed: Option<f32>,
        instructions: Option<String>,
    },
}

impl Default for NarrationSettings {
    fn default() -> Self {
        Self::Enabled {
            speed: None,
            instructions: None,
        }
    }
}

impl NarrationSettings {
    pub const fn is_enabled(&self) -> bool {
        match self {
            NarrationSettings::Disabled => false,
            NarrationSettings::Enabled { .. } => true,
        }
    }

    pub fn validate(&self) -> Result<(), CoreError> {
        match self {
            NarrationSettings::Disabled => Ok(()),
            NarrationSettings::Enabled { speed: Some(speed), .. } => {
                if !speed.is_finite() || !(TTS_SPEED_MIN..=TTS_SPEED_MAX).contains(speed) {
                    return Err(CoreError::InvalidGameSetup {
                        reason: format!("tts_speed must be between {TTS_SPEED_MIN} and {TTS_SPEED_MAX}"),
                    });
                }
                Ok(())
            }
            NarrationSettings::Enabled { speed: None, .. } => Ok(()),
        }
    }

    /// Trim instructions (empty clears the override) and validate the speed.
    pub fn normalized(self) -> Result<Self, CoreError> {
        let settings = match self {
            NarrationSettings::Disabled => NarrationSettings::Disabled,
            NarrationSettings::Enabled { speed, instructions } => NarrationSettings::Enabled {
                speed,
                instructions: instructions
                    .map(|text| text.trim().to_owned())
                    .filter(|text| !text.is_empty()),
            },
        };
        settings.validate()?;
        Ok(settings)
    }
}

/// Optional hook that pre-synthesizes a table-talk message's narration clip
/// into the audio cache before the submission resolves, so clients play from
/// cache instead of waiting on the TTS provider when the message arrives.
#[async_trait]
pub trait MessageNarrator: Send + Sync {
    /// Best-effort: implementations log failures and never fail the submission.
    async fn prefetch(&self, seat: SeatId, text: &str, settings: &NarrationSettings);
}
