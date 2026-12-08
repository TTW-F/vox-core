//! Local mirror of the frozen `vc-protocol` audio contract.
//!
//! Wave-1 dependency lock forbids adding crate dependencies or changing
//! `Cargo.toml`; these definitions are kept byte-for-byte aligned with
//! `crates/vc-protocol/src/audio.rs` until the W1-INT integration lane wires
//! the protocol crate in.

/// Engine-internal processing rate; every DSP block runs at 48 kHz.
pub const INTERNAL_SAMPLE_RATE: u32 = 48_000;

/// One DSP frame: 10 ms at 48 kHz (480 samples).
pub const DSP_FRAME_SAMPLES: usize = 480;

/// Sample rate expected by the voice-conversion models.
pub const INFER_SAMPLE_RATE: u32 = 16_000;

/// One inference chunk: 40 ms at 16 kHz (640 samples).
pub const INFER_CHUNK_SAMPLES: usize = 640;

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
