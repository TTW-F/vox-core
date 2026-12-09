//! Low-latency cpal capture / render / loopback I/O for the vox-core engine.
//!
//! Wave 2 lane P0. cpal owns device discovery, WASAPI shared-mode stream
//! lifecycle and loopback; this crate only moves interleaved device packets
//! into / out of the mono 48 kHz SPSC rings. Buffer allocation and resampler
//! construction happen once at stream open time.
//!
//! Contract types and constants are consumed directly from `vc-protocol`;
//! W1-INT removed the temporary local mirror so the frozen protocol stays the
//! single source of truth.

pub mod device;
pub mod error;
pub mod resample;
pub mod rt_guard;
pub mod rt_loop;
pub mod stream;

pub use error::AudioIoError;
pub use rt_loop::RtCounters;
pub use vc_protocol::audio::{
    AudioEndpointInfo, EndpointFlow, StreamMetrics, DSP_FRAME_SAMPLES, INFER_CHUNK_SAMPLES,
    INFER_SAMPLE_RATE, INTERNAL_SAMPLE_RATE, RB_CAP_TO_DSP_SAMPLES, RB_INFER_TO_OUT_SAMPLES,
};
