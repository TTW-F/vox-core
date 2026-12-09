//! Zero-allocation 48 kHz DSP chain for vox-core Wave 1 lane B.
//!
//! Stages: DeepFilterNet3 denoise (RNNoise 0.2 fallback) -> probability/energy
//! VAD with 40 ms pre-roll and hangover sleep gate -> gain/band-pass/soft-clip/
//! limiter effects. All reusable buffers are allocated once at construction;
//! the per-frame real-time path performs stack arithmetic only. Chunk-seam SOLA
//! belongs to the 16 kHz inference lane, never to this continuous 48 kHz path.

#![deny(unsafe_code)]

mod construct;
mod dfn3;
#[cfg(feature = "rnnoise-fallback")]
mod rnnoise_ffi;

pub mod denoise;
pub mod effects;
pub mod error;
pub mod framer;
pub mod pipeline;
pub mod resample;
pub mod rt_guard;
pub mod sola;
pub mod vad_gate;

pub use construct::build_pipeline;
pub use denoise::{DenoiseBackend, DenoiseStage};
pub use error::DspError;
pub use framer::FrameAssembler;
pub use pipeline::DspPipeline;
pub use resample::RateConverter;
pub use vc_protocol::audio::{
    DSP_FRAME_SAMPLES, INFER_CHUNK_SAMPLES, INFER_SAMPLE_RATE, INTERNAL_SAMPLE_RATE,
    PREROLL_FRAMES_48K, RB_CAP_TO_DSP_SAMPLES, RB_DSP_TO_INFER_SAMPLES, RB_INFER_TO_OUT_SAMPLES,
    RB_MONITOR_SAMPLES, SOLA_MAX_LAG_SAMPLES_16K, SOLA_OVERLAP_SAMPLES_16K,
};
pub use vc_protocol::dsp::{DspConfig, DspTelemetry, VadState};
