//! Frozen DSP contract mirrored from `vc-protocol` for the W1-B lane.
//!
//! The Wave 1 dependency freeze forbids adding new Cargo dependencies, so this
//! crate cannot depend on `vc-protocol` yet. The definitions below are a
//! byte-for-byte mirror of `vc_protocol::dsp` and `vc_protocol::audio`; the
//! W1-INT integration replaces them with the protocol-owned types without
//! touching the DSP kernels.

/// Engine-internal processing rate; every DSP block runs at 48 kHz.
pub const INTERNAL_SAMPLE_RATE: u32 = 48_000;

/// One DSP frame: 10 ms at 48 kHz (480 samples).
pub const DSP_FRAME_SAMPLES: usize = 480;

/// Sample rate expected by the voice-conversion models.
pub const INFER_SAMPLE_RATE: u32 = 16_000;

/// One inference chunk: 40 ms at 16 kHz (640 samples).
pub const INFER_CHUNK_SAMPLES: usize = 640;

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
    /// Current VAD state.
    pub vad_state: VadState,
    /// Total frames processed since start.
    pub frames_processed: u64,
    /// Wall-clock microseconds spent on the last frame.
    pub last_frame_us: u64,
}

#[cfg(test)]
mod tests {
    use super::{DspConfig, DspTelemetry, VadState, DSP_FRAME_SAMPLES, INFER_CHUNK_SAMPLES};

    #[test]
    fn default_config_matches_frozen_contract() {
        let config = DspConfig::default();
        assert!(config.denoise_enabled);
        assert!(config.vad_enabled);
        assert!(!config.walkie_talkie_enabled);
        assert_eq!(config.vad_hangover_ms, 200);
        assert_eq!(config.preroll_ms, 40);
        assert_eq!(DSP_FRAME_SAMPLES, 480);
        assert_eq!(INFER_CHUNK_SAMPLES, 640);
    }

    #[test]
    fn telemetry_carries_vad_state() {
        let telemetry = DspTelemetry {
            rms_level: 0.25,
            vad_state: VadState::Speech,
            frames_processed: 42,
            last_frame_us: 120,
        };
        assert_eq!(telemetry.vad_state, VadState::Speech);
        assert_eq!(telemetry.frames_processed, 42);
    }
}
