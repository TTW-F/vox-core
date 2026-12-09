//! W1-C inference lane: ONNX Runtime streaming engine, CPU affinity isolation,
//! and the shared converter contract.
//!
//! The frozen protocol trait lives in `vc_protocol::inference::VoiceConverter`
//! and the chunk constants live in `vc_protocol::audio`; W1-INT wired the path
//! dependency and removed the temporary local mirrors.
//!
//! ## Invariant recap
//!
//! - Default execution is pure CPU: no CUDA / DirectML / dGPU provider is
//!   registered on the default path, so the RTX 5060 Ti stays at ~0% load and
//!   0 MB committed. The opt-in `GpuPreferred` DirectML path lands separately.
//! - Session, buffers and embeddings are constructed once, outside any real-time
//!   callback. The allocation-free hot-path reference shape lives in
//!   `vc-audio-io` / `vc-dsp`; this lane only owns initialization and inference.

pub mod affinity;
pub mod bypass;
pub mod error;
pub mod fbank;
pub mod istft;
mod meanvc2_asr;
mod meanvc2_contract;
pub mod meanvc2_engine;
mod meanvc2_support;
pub mod onnx_engine;

pub use affinity::AffinityDiagnostics;
pub use bypass::BypassConverter;
pub use error::InferenceError;
pub use fbank::Fbank;
pub use istft::Istft;
pub use meanvc2_engine::{MeanVc2OnnxConverter, MeanVc2Options, MeanVc2Paths};
pub use onnx_engine::{ConverterOptions, InferenceStats, OnnxStreamingConverter};
pub use vc_protocol::audio::{INFER_CHUNK_SAMPLES, INFER_SAMPLE_RATE};
pub use vc_protocol::inference::VoiceConverter;

/// Speaker embedding width agreed with `models/scripts/gen_synthetic_stream_onnx.py`.
pub const EMBEDDING_DIM: usize = 64;
/// Streaming hidden-state width agreed with the synthetic model generator.
pub const STATE_LEN: usize = 128;

/// Backend families fixed by the architecture decision (retained from P0-00).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackendKind {
    /// MeanVC 2 quantized streaming graph (primary backend).
    MeanVc2,
    /// LLVC low-latency graph (fallback backend).
    Llvc,
}

impl BackendKind {
    /// Model file stem expected under `models/`.
    pub const fn model_stem(self) -> &'static str {
        match self {
            Self::MeanVc2 => "meanvc2-int8",
            Self::Llvc => "llvc-fp16",
        }
    }
}

/// Lifecycle of a loaded streaming graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotState {
    /// Nothing loaded.
    Unloaded = 0,
    /// Graph mapped, warm-up frames still running.
    Warming = 1,
    /// Ready to accept real-time frames.
    Ready = 2,
}

impl SlotState {
    /// Stable code carried in status frames.
    pub const fn code(self) -> u8 {
        self as u8
    }
}

#[cfg(test)]
mod tests {
    use super::{BackendKind, SlotState, VoiceConverter};

    #[test]
    fn backend_stems_are_stable() {
        assert_eq!(BackendKind::MeanVc2.model_stem(), "meanvc2-int8");
        assert_eq!(BackendKind::Llvc.model_stem(), "llvc-fp16");
    }

    #[test]
    fn slot_codes_are_stable() {
        assert_eq!(SlotState::Unloaded.code(), 0);
        assert_eq!(SlotState::Warming.code(), 1);
        assert_eq!(SlotState::Ready.code(), 2);
    }

    #[test]
    fn converter_trait_is_object_safe() {
        let mut converter: Box<dyn VoiceConverter> = Box::new(super::BypassConverter::new());
        assert_eq!(converter.chunk_samples(), super::INFER_CHUNK_SAMPLES);
        let input = [0.25_f32; 640];
        let mut output = [0.0_f32; 640];
        assert!(converter.process_chunk(&input, &mut output).is_ok());
        assert_eq!(output[0], 0.25);
    }
}
