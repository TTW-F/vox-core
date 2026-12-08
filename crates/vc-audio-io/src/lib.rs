//! Low-latency WASAPI capture / render / loopback I/O for the vox-core engine.
//!
//! Wave 1 lane A. The streaming thread only touches preallocated buffers,
//! atomic counters and an SPSC ring; COM setup, resampler construction and all
//! buffer allocation happen once at stream open time.
//!
//! The audio contract is mirrored locally in `contract.rs`: the Wave 1 lock
//! forbids adding a crate dependency, and `vc-protocol` stays read-only here.

mod contract;

pub mod device;
pub mod error;
pub mod resample;
pub mod rt_guard;
pub mod rt_loop;
pub mod stream;

pub use contract::{
    AudioEndpointInfo, EndpointFlow, StreamMetrics, DSP_FRAME_SAMPLES, INFER_CHUNK_SAMPLES,
    INFER_SAMPLE_RATE, INTERNAL_SAMPLE_RATE,
};
pub use error::AudioIoError;
pub use rt_loop::RtCounters;
