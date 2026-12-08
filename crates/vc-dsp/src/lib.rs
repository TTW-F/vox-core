//! Zero-allocation 48 kHz DSP chain for vox-core Wave 1 lane B.
//!
//! Stages: RNNoise denoise -> probability/energy VAD with 40 ms pre-roll and
//! hangover sleep gate -> gain/band-pass/soft-clip/limiter effects -> SOLA
//! seam smoothing. All reusable buffers are allocated once at construction;
//! the per-frame real-time path performs stack arithmetic only.

#![forbid(unsafe_code)]

mod construct;

pub mod contract;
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
pub use contract::{
    DspConfig, DspTelemetry, VadState, DSP_FRAME_SAMPLES, INFER_CHUNK_SAMPLES, INFER_SAMPLE_RATE,
    INTERNAL_SAMPLE_RATE,
};
pub use error::DspError;
pub use framer::FrameAssembler;
pub use pipeline::DspPipeline;
pub use resample::RateConverter;
