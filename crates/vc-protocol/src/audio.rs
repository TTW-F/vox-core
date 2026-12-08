//! Audio endpoint and stream contracts frozen for Wave 1.

/// Engine-internal processing rate; every DSP block runs at 48 kHz.
pub const INTERNAL_SAMPLE_RATE: u32 = 48_000;

/// One DSP frame: 10 ms at 48 kHz (480 samples).
pub const DSP_FRAME_SAMPLES: usize = 480;

/// Sample rate expected by the voice-conversion models.
pub const INFER_SAMPLE_RATE: u32 = 16_000;

/// One inference chunk: 40 ms at 16 kHz (640 samples).
pub const INFER_CHUNK_SAMPLES: usize = 640;

/// Pre-roll history: 4 frames of 480 samples (40 ms at 48 kHz).
pub const PREROLL_FRAMES_48K: usize = 4;

/// SOLA overlap window: 10 ms at 16 kHz (160 samples).
pub const SOLA_OVERLAP_SAMPLES_16K: usize = 160;

/// SOLA maximum correlation lag: 4 ms at 16 kHz (64 samples).
pub const SOLA_MAX_LAG_SAMPLES_16K: usize = 64;

/// Capture-to-DSP ring buffer: 100 ms at 48 kHz.
pub const RB_CAP_TO_DSP_SAMPLES: usize = 4_800;

/// DSP-to-inference ring buffer: 200 ms at 16 kHz.
pub const RB_DSP_TO_INFER_SAMPLES: usize = 3_200;

/// Inference-to-output ring buffer: 100 ms at 48 kHz.
pub const RB_INFER_TO_OUT_SAMPLES: usize = 4_800;

/// Monitor (earback) bypass ring buffer: 100 ms at 48 kHz.
pub const RB_MONITOR_SAMPLES: usize = 4_800;

/// Direction of a WASAPI endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndpointFlow {
    /// Microphone or virtual capture endpoint.
    Capture,
    /// Speaker or virtual render endpoint.
    Render,
    /// Render endpoint observed through loopback capture.
    Loopback,
}

/// Snapshot of a single audio endpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioEndpointInfo {
    /// Stable WASAPI device id string.
    pub id: String,
    /// Friendly name shown to the user.
    pub name: String,
    /// Capture / render / loopback direction.
    pub flow: EndpointFlow,
    /// Whether this endpoint is the current default for its direction.
    pub is_default: bool,
    /// Native mix-format sample rate in Hz.
    pub sample_rate: u32,
    /// Native channel count.
    pub channels: u16,
}

/// Metrics negotiated when an audio stream is initialized.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StreamMetrics {
    /// Hardware period actually granted by WASAPI, in milliseconds.
    pub negotiated_period_ms: f32,
    /// Negotiated sample rate in Hz.
    pub sample_rate: u32,
    /// Negotiated channel count.
    pub channels: u16,
    /// Frames dropped because the SPSC queue was full.
    pub overruns: u64,
    /// Frames padded with silence because the SPSC queue ran dry.
    pub underruns: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_constants_match_time_budget() {
        assert_eq!(DSP_FRAME_SAMPLES, 480);
        assert_eq!(DSP_FRAME_SAMPLES * 1000 / INTERNAL_SAMPLE_RATE as usize, 10);
        assert_eq!(INFER_CHUNK_SAMPLES, 640);
        assert_eq!(INFER_CHUNK_SAMPLES * 1000 / INFER_SAMPLE_RATE as usize, 40);
    }

    #[test]
    fn preroll_and_sola_constants_match_contract() {
        assert_eq!(PREROLL_FRAMES_48K, 4);
        assert_eq!(
            PREROLL_FRAMES_48K * DSP_FRAME_SAMPLES * 1000 / INTERNAL_SAMPLE_RATE as usize,
            40
        );
        assert_eq!(SOLA_OVERLAP_SAMPLES_16K, 160);
        assert_eq!(
            SOLA_OVERLAP_SAMPLES_16K * 1000 / INFER_SAMPLE_RATE as usize,
            10
        );
        assert_eq!(SOLA_MAX_LAG_SAMPLES_16K, 64);
        assert_eq!(
            SOLA_MAX_LAG_SAMPLES_16K * 1000 / INFER_SAMPLE_RATE as usize,
            4
        );
    }

    #[test]
    fn ring_buffer_capacities_match_contract() {
        assert_eq!(RB_CAP_TO_DSP_SAMPLES, 4_800);
        assert_eq!(
            RB_CAP_TO_DSP_SAMPLES * 1000 / INTERNAL_SAMPLE_RATE as usize,
            100
        );
        assert_eq!(RB_DSP_TO_INFER_SAMPLES, 3_200);
        assert_eq!(
            RB_DSP_TO_INFER_SAMPLES * 1000 / INFER_SAMPLE_RATE as usize,
            200
        );
        assert_eq!(RB_INFER_TO_OUT_SAMPLES, 4_800);
        assert_eq!(
            RB_INFER_TO_OUT_SAMPLES * 1000 / INTERNAL_SAMPLE_RATE as usize,
            100
        );
        assert_eq!(RB_MONITOR_SAMPLES, 4_800);
        assert_eq!(
            RB_MONITOR_SAMPLES * 1000 / INTERNAL_SAMPLE_RATE as usize,
            100
        );
    }

    #[test]
    fn endpoint_info_carries_native_format() {
        let info = AudioEndpointInfo {
            id: "endpoint-1".to_string(),
            name: "Voicemeeter Input".to_string(),
            flow: EndpointFlow::Render,
            is_default: true,
            sample_rate: INTERNAL_SAMPLE_RATE,
            channels: 2,
        };
        assert_eq!(info.flow, EndpointFlow::Render);
        assert_eq!(info.sample_rate, INTERNAL_SAMPLE_RATE);
        assert_eq!(info.channels, 2);
    }

    #[test]
    fn stream_metrics_defaults_to_zero_counters() {
        let metrics = StreamMetrics {
            negotiated_period_ms: 10.0,
            sample_rate: INTERNAL_SAMPLE_RATE,
            channels: 2,
            overruns: 0,
            underruns: 0,
        };
        assert_eq!(metrics.overruns, 0);
        assert_eq!(metrics.underruns, 0);
    }
}
