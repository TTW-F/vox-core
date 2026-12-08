//! W1-C inference lane: ONNX Runtime streaming engine, CPU affinity isolation,
//! and the shared converter contract.
//!
//! The frozen protocol trait lives in `vc-protocol::inference::VoiceConverter`;
//! this crate cannot take a path dependency on `vc-protocol` without rewriting
//! the locked `Cargo.lock` (forbidden in Wave 1), so [`VoiceConverter`] here is a
//! byte-for-byte mirror of that five-method contract, with the error type narrowed
//! to [`InferenceError`] instead of `String`. Integration wiring to the protocol
//! trait happens in W1-INT.
//!
//! ## Invariant recap
//!
//! - Pure CPU execution only. No CUDA / DirectML / dGPU provider is ever registered;
//!   the RTX 5060 Ti must stay at 0% load and 0 MB committed.
//! - Session, buffers and embeddings are constructed once, outside any real-time
//!   callback. The allocation-free hot-path reference shape lives in
//!   `vc-audio-io` / `vc-dsp`; this lane only owns initialization and inference.
//! - No workspace or third-party dependency was added in this wave.

pub mod affinity;
pub mod bypass;
pub mod error;
pub mod onnx_engine;

pub use affinity::AffinityDiagnostics;
pub use bypass::BypassConverter;
pub use error::InferenceError;
pub use onnx_engine::{ConverterOptions, InferenceStats, OnnxStreamingConverter};

/// Model inference rate, mirroring `vc-protocol::audio::INFER_SAMPLE_RATE`.
pub const INFER_SAMPLE_RATE: u32 = 16_000;
/// Samples per inference chunk (40 ms at 16 kHz), mirroring
/// `vc-protocol::audio::INFER_CHUNK_SAMPLES`.
pub const INFER_CHUNK_SAMPLES: usize = 640;
/// Speaker embedding width agreed with `models/scripts/gen_synthetic_stream_onnx.py`.
pub const EMBEDDING_DIM: usize = 64;
/// Streaming hidden-state width agreed with the synthetic model generator.
pub const STATE_LEN: usize = 128;

/// Streaming voice-conversion contract, mirroring the frozen
/// `vc_protocol::inference::VoiceConverter` trait.
pub trait VoiceConverter: Send {
    /// Number of input samples per chunk.
    fn chunk_samples(&self) -> usize;
    /// Sample rate expected by the model.
    fn sample_rate(&self) -> u32;
    /// Clears streaming state (hidden tensors, resampler history).
    fn reset_state(&mut self);
    /// Hot-swaps the speaker embedding; must complete in under 50 ms.
    fn set_speaker_embedding(&mut self, embedding: &[f32]) -> Result<(), InferenceError>;
    /// Converts one chunk; `output` holds `chunk_samples` values.
    fn process_chunk(&mut self, input: &[f32], output: &mut [f32]) -> Result<(), InferenceError>;
}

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
