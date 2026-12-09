//! Streaming inference contracts frozen for Wave 1.

/// Execution backend selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InferenceBackend {
    /// Pure CPU execution: the default, and the only mode that guarantees the
    /// discrete GPU stays at ~0% / 0 MB.
    CpuOnly,
    /// Opt-in GPU acceleration through the DirectML execution provider, which
    /// covers both integrated and discrete adapters. Falls back to CPU when no
    /// adapter is usable or initialization fails; never panics.
    GpuPreferred,
    /// Compatibility alias for [`Self::GpuPreferred`], kept so existing callers
    /// and wire payloads keep compiling.
    AutoIgpu,
}

impl InferenceBackend {
    /// Resolves legacy aliases to the canonical selection.
    pub const fn canonical(self) -> Self {
        match self {
            Self::AutoIgpu => Self::GpuPreferred,
            other => other,
        }
    }

    /// Returns `true` only when the caller explicitly opted into GPU use.
    pub const fn is_gpu_preferred(self) -> bool {
        matches!(self.canonical(), Self::GpuPreferred)
    }
}

// The frozen contract mandates an explicit `Default` impl; keep it even though
// `clippy::derivable_impls` would prefer `#[derive(Default)]`.
#[allow(clippy::derivable_impls)]
impl Default for InferenceBackend {
    fn default() -> Self {
        Self::CpuOnly
    }
}

/// Model family driving the converter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelKind {
    /// Zero-cost pass-through, used when no model is loaded.
    Bypass,
    /// MeanVC 2 quantized streaming graph.
    MeanVc2,
    /// LLVC low-latency fallback graph.
    Llvc,
}

/// Configuration handed to an inference engine at construction time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InferenceConfig {
    /// Model family to run.
    pub model: ModelKind,
    /// Execution backend; `CpuOnly` unless an experiment opts in.
    pub backend: InferenceBackend,
    /// Hard cap on ORT worker threads.
    pub max_threads: usize,
    /// Pin inference threads to efficiency cores on hybrid CPUs.
    pub pin_efficiency_cores: bool,
    /// Chunk size in milliseconds (40 ms by contract).
    pub chunk_ms: u32,
}

impl Default for InferenceConfig {
    fn default() -> Self {
        Self {
            model: ModelKind::Bypass,
            backend: InferenceBackend::CpuOnly,
            max_threads: 2,
            pin_efficiency_cores: true,
            chunk_ms: 40,
        }
    }
}

/// Rolling metrics for the inference thread.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InferenceMetrics {
    /// Chunk duration in milliseconds.
    pub chunk_ms: f32,
    /// Mean inference time per chunk, in milliseconds.
    pub avg_infer_ms: f32,
    /// 99th percentile inference time, in milliseconds.
    pub p99_infer_ms: f32,
    /// Real-time factor: inference time / chunk duration.
    pub rtf: f32,
    /// Chunks processed since start.
    pub chunks_processed: u64,
}

/// Streaming voice-conversion contract implemented by every backend.
pub trait VoiceConverter: Send {
    /// Number of input samples per chunk.
    fn chunk_samples(&self) -> usize;
    /// Sample rate expected by the model.
    fn sample_rate(&self) -> u32;
    /// Clears streaming state (hidden tensors, resampler history).
    fn reset_state(&mut self);
    /// Hot-swaps the speaker embedding; must complete in under 50 ms.
    fn set_speaker_embedding(&mut self, embedding: &[f32]) -> Result<(), String>;
    /// Converts one chunk; `output` holds `chunk_samples` values.
    fn process_chunk(&mut self, input: &[f32], output: &mut [f32]) -> Result<(), String>;
}

#[cfg(test)]
mod tests {
    use super::{InferenceBackend, InferenceConfig, InferenceMetrics, ModelKind, VoiceConverter};

    /// Minimal pass-through converter proving the trait is object safe.
    struct NullConverter;

    impl VoiceConverter for NullConverter {
        fn chunk_samples(&self) -> usize {
            crate::audio::INFER_CHUNK_SAMPLES
        }
        fn sample_rate(&self) -> u32 {
            crate::audio::INFER_SAMPLE_RATE
        }
        fn reset_state(&mut self) {}
        fn set_speaker_embedding(&mut self, _embedding: &[f32]) -> Result<(), String> {
            Ok(())
        }
        fn process_chunk(&mut self, input: &[f32], output: &mut [f32]) -> Result<(), String> {
            let n = input.len().min(output.len());
            output[..n].copy_from_slice(&input[..n]);
            Ok(())
        }
    }

    #[test]
    fn default_config_is_cpu_only_and_cheap() {
        let config = InferenceConfig::default();
        assert_eq!(config.backend, InferenceBackend::CpuOnly);
        assert_eq!(config.model, ModelKind::Bypass);
        assert_eq!(config.max_threads, 2);
        assert!(config.pin_efficiency_cores);
        assert_eq!(config.chunk_ms, 40);
    }

    #[test]
    fn gpu_preferred_is_opt_in_and_auto_igpu_is_alias() {
        assert_eq!(InferenceBackend::default(), InferenceBackend::CpuOnly);
        assert!(!InferenceBackend::CpuOnly.is_gpu_preferred());
        assert!(InferenceBackend::GpuPreferred.is_gpu_preferred());
        assert_eq!(
            InferenceBackend::AutoIgpu.canonical(),
            InferenceBackend::GpuPreferred
        );
        assert!(InferenceBackend::AutoIgpu.is_gpu_preferred());
    }

    #[test]
    fn converter_trait_is_object_safe() {
        let mut converter: Box<dyn VoiceConverter> = Box::new(NullConverter);
        assert_eq!(converter.chunk_samples(), 640);
        let input = [0.25_f32; 640];
        let mut output = [0.0_f32; 640];
        assert!(converter.process_chunk(&input, &mut output).is_ok());
        assert_eq!(output[0], 0.25);
    }

    #[test]
    fn metrics_report_rtf() {
        let metrics = InferenceMetrics {
            chunk_ms: 40.0,
            avg_infer_ms: 12.0,
            p99_infer_ms: 18.0,
            rtf: 0.3,
            chunks_processed: 100,
        };
        assert!(metrics.rtf < 0.65);
    }
}
