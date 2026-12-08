//! Transport-agnostic contracts shared by every `vox-core` crate.
//!
//! Wave 1 freezes the audio / DSP / inference surface here so the parallel
//! lanes build against one truth source; the named-pipe transport arrives in
//! Wave 2.

#![forbid(unsafe_code)]

pub mod audio;
pub mod dsp;
pub mod inference;

pub use audio::{
    AudioEndpointInfo, EndpointFlow, StreamMetrics, DSP_FRAME_SAMPLES, INFER_CHUNK_SAMPLES,
    INFER_SAMPLE_RATE, INTERNAL_SAMPLE_RATE, PREROLL_FRAMES_48K, RB_CAP_TO_DSP_SAMPLES,
    RB_DSP_TO_INFER_SAMPLES, RB_INFER_TO_OUT_SAMPLES, RB_MONITOR_SAMPLES, SOLA_MAX_LAG_SAMPLES_16K,
    SOLA_OVERLAP_SAMPLES_16K,
};
pub use dsp::{DspConfig, DspTelemetry, VadState};
pub use inference::{
    InferenceBackend, InferenceConfig, InferenceMetrics, ModelKind, VoiceConverter,
};

/// Commands the UI may push down the control channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum EngineCommand {
    /// Liveness probe, answered with [`EngineInfo`].
    Ping = 1,
    /// Switch the active voice profile by stable id.
    SetProfile = 2,
    /// Ask the engine to release audio endpoints and exit.
    Shutdown = 3,
}

impl EngineCommand {
    /// Wire code carried in the pipe frame header.
    pub const fn code(self) -> u8 {
        self as u8
    }
}

/// Static capabilities reported once during handshake.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EngineInfo {
    /// Protocol revision; bumped on any frame-layout change.
    pub protocol_version: u16,
    /// Always `true`: inference is CPU-only by invariant.
    pub cpu_only: bool,
}

impl EngineInfo {
    /// Baseline handshake payload for the current protocol revision.
    pub const fn bootstrap() -> Self {
        Self {
            protocol_version: 1,
            cpu_only: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{EngineCommand, EngineInfo};

    #[test]
    fn command_codes_are_stable() {
        assert_eq!(EngineCommand::Ping.code(), 1);
        assert_eq!(EngineCommand::SetProfile.code(), 2);
        assert_eq!(EngineCommand::Shutdown.code(), 3);
    }

    #[test]
    fn bootstrap_reports_revision_one() {
        let expected = EngineInfo {
            protocol_version: 1,
            cpu_only: true,
        };
        assert_eq!(EngineInfo::bootstrap(), expected);
    }
}
