//! DSP configuration and telemetry contracts frozen for Wave 1.

/// VAD state machine shared by the DSP chain and the engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VadState {
    /// No speech detected; the inference path may sleep.
    Silence,
    /// Speech detected.
    Speech,
    /// Speech ended but the hangover window is still flushing frames.
    Hangover,
}

/// Runtime configuration of the 48 kHz DSP chain.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DspConfig {
    /// Input gain in dB applied before denoise.
    pub input_gain_db: f32,
    /// Output gain in dB applied before limiting.
    pub output_gain_db: f32,
    /// RNNoise stage toggle.
    pub denoise_enabled: bool,
    /// 300 Hz - 3000 Hz walkie-talkie band-pass toggle.
    pub walkie_talkie_enabled: bool,
    /// VAD + hangover gating toggle.
    pub vad_enabled: bool,
    /// RNNoise speech-probability threshold for entering `Speech`.
    pub vad_prob_threshold: f32,
    /// How long speech must be absent before the chain sleeps, in ms.
    pub vad_hangover_ms: u32,
    /// Audio kept before speech onset to avoid clipping word starts, in ms.
    pub preroll_ms: u32,
}

impl Default for DspConfig {
    fn default() -> Self {
        Self {
            input_gain_db: 0.0,
            output_gain_db: 0.0,
            denoise_enabled: true,
            walkie_talkie_enabled: false,
            vad_enabled: true,
            vad_prob_threshold: 0.45,
            vad_hangover_ms: 200,
            preroll_ms: 40,
        }
    }
}

/// Per-frame telemetry exported to the UI.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DspTelemetry {
    /// Linear RMS of the last processed frame.
    pub rms_level: f32,
    /// RNNoise speech probability of the last processed frame.
    pub vad_probability: f32,
    /// Current VAD state.
    pub vad_state: VadState,
    /// Whether the inference thread is parked in silence.
    pub ai_sleeping: bool,
    /// Total frames processed since start.
    pub frames_processed: u64,
    /// Wall-clock microseconds spent on the last frame.
    pub last_frame_us: u64,
}

#[cfg(test)]
mod tests {
    use super::{DspConfig, DspTelemetry, VadState};

    #[test]
    fn default_config_enables_denoise_and_vad() {
        let config = DspConfig::default();
        assert!(config.denoise_enabled);
        assert!(config.vad_enabled);
        assert!(!config.walkie_talkie_enabled);
        assert_eq!(config.vad_prob_threshold, 0.45);
        assert_eq!(config.vad_hangover_ms, 200);
        assert_eq!(config.preroll_ms, 40);
    }

    #[test]
    fn telemetry_carries_vad_state() {
        let telemetry = DspTelemetry {
            rms_level: 0.25,
            vad_probability: 0.62,
            vad_state: VadState::Speech,
            ai_sleeping: false,
            frames_processed: 42,
            last_frame_us: 120,
        };
        assert_eq!(telemetry.vad_state, VadState::Speech);
        assert_eq!(telemetry.vad_probability, 0.62);
        assert!(!telemetry.ai_sleeping);
        assert_eq!(telemetry.frames_processed, 42);
    }
}
